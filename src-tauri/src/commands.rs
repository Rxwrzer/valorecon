/// Tauri command layer — bridges Svelte invoke() calls to the tracker and Riot APIs.
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tauri::{State, Emitter};

use crate::AppTracker;
use crate::models::{AppSettings, AppState, PullStatus};

use crate::store::profile::{ProfileStore, profile_store_dir};
use crate::riot::parse::{parse_rank_from_updates, parse_competitive_updates};
use crate::henrik::{HenrikClient, parse_account, parse_mmr, parse_matches, parse_mvp_map};

// ── Live state ─────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn get_state(tracker: State<'_, AppTracker>) -> Result<AppState, String> {
    Ok(tracker.lock().await.state.clone())
}

#[tauri::command]
pub async fn refresh_now(tracker: State<'_, AppTracker>, app: tauri::AppHandle) -> Result<(), String> {
    // Force an immediate poll (detect phase/lobby changes now, don't wait ~7s).
    let t = tracker.inner().clone();
    crate::tracker::force_poll(t, app).await;
    Ok(())
}

// ── Profile ─────────────────────────────────────────────────────────────────

/// Build the RR-history rows the Profile view renders: map/tier names from
/// content, and per-game agent/KDA/HS%/result merged from the store when present.
fn build_history(
    content: Option<&crate::riot::content::Content>,
    store: &ProfileStore,
    rows: &[crate::riot::parse::CompUpdateRow],
) -> Vec<serde_json::Value> {
    rows.iter().map(|r| {
        let map_name = content.map(|c| c.map(&r.map).name).filter(|n| !n.is_empty())
            .unwrap_or_else(|| r.map.rsplit('/').next().unwrap_or("").to_string());
        let tier_name = content.map(|c| c.tier(r.tier).name).unwrap_or_default();
        let result = match store.record(&r.match_id) {
            Some(rec) => {
                if rec.get("draw").and_then(|v| v.as_bool()).unwrap_or(false) { "draw" }
                else if rec.get("won").and_then(|v| v.as_bool()).unwrap_or(false) { "win" }
                else { "loss" }
            }
            None => "",
        };
        let (agent, agent_icon, kills, deaths, assists, hs_pct) = match store.record(&r.match_id) {
            Some(rec) => {
                let k = rec.get("kills").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let d = rec.get("deaths").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let a = rec.get("assists").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let hs = rec.get("headshots").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let bs = rec.get("bodyshots").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let ls = rec.get("legshots").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let total = hs + bs + ls;
                let hs_pct = if total > 0.0 { (hs / total * 100.0).round() as i64 } else { 0 };
                let agent_id = rec.get("agent").and_then(|v| v.as_str()).unwrap_or("");
                let ai = content.map(|c| c.agent(agent_id));
                let agent_name = ai.as_ref().map(|a| a.name.clone()).unwrap_or_default();
                let agent_icon = ai.map(|a| a.icon).unwrap_or_default();
                (agent_name, agent_icon, k as i64, d as i64, a as i64, hs_pct)
            }
            None => (String::new(), String::new(), -1, -1, -1, -1),
        };
        serde_json::json!({
            "match_id": r.match_id, "map_name": map_name, "tier": r.tier, "tier_name": tier_name,
            "rr_after": r.rr_after, "rr_change": r.rr_change, "elo": r.elo, "date_ms": r.date_ms,
            "agent": agent, "agent_icon": agent_icon, "result": result,
            "kills": kills, "deaths": deaths, "assists": assists, "hs": hs_pct,
        })
    }).collect()
}

#[tauri::command]
pub async fn refresh_profile(tracker: State<'_, AppTracker>) -> Result<serde_json::Value, String> {
    let (puuid, season, creds, limiter) = {
        let t = tracker.lock().await;
        let creds = t.creds.clone().ok_or("Not connected — launch VALORANT first")?;
        let season = t.content.as_ref().map(|c| c.current_season.clone()).unwrap_or_default();
        (creds.puuid.clone(), season, creds, t.limiter.clone())
    };

    let http = remote_client();
    let mut riot = crate::riot::client::RiotClient::new(http.clone(), creds.clone(), limiter);

    // Fetch competitive updates
    let updates = riot.competitive_updates(&puuid, 20, 0).await
        .map_err(|e| e.to_string())?;

    let parsed = parse_rank_from_updates(&updates, &season);
    let history_rows = parse_competitive_updates(&updates);

    // Get profile store for deep stats
    let dir = profile_store_dir();
    let store = ProfileStore::open(&dir, &puuid);

    // Build RR history points (map/tier names + per-game stats from the store).
    let history: Vec<serde_json::Value> = {
        let t = tracker.lock().await;
        build_history(t.content.as_ref(), &store, &history_rows)
    };
    let window = { tracker.lock().await.content.as_ref().and_then(|c| c.act_window(&season)) };
    let act_stats = store.aggregate(&season, window);
    let lifetime_stats = store.aggregate("", None);

    let deep = serde_json::json!({
        "games_total": lifetime_stats.games,
        "games_act": act_stats.games,
        "lifetime": lifetime_stats.agg,
        "act": act_stats.agg,
        "oldest_ms": store.oldest_ms(),
        "newest_ms": store.newest_ms(),
        "scanned": store.scanned(),
    });

    // Resolve rank info from content
    let (tier_name, tier_color, tier_icon) = {
        let t = tracker.lock().await;
        if let Some(ref c) = t.content {
            let ti = c.tier(parsed.tier);
            (ti.name, ti.color, ti.icon)
        } else {
            (String::new(), "#8b90a0".into(), String::new())
        }
    };
    let (peak_name, peak_color, peak_icon) = {
        let t = tracker.lock().await;
        if let Some(ref c) = t.content {
            let ti = c.tier(parsed.peak_tier);
            (ti.name, ti.color, ti.icon)
        } else {
            (String::new(), "#8b90a0".into(), String::new())
        }
    };

    Ok(serde_json::json!({
        "puuid": puuid,
        "name": tracker.lock().await.state.self_name.clone(),
        "current": {
            "tier": parsed.tier,
            "tier_name": tier_name,
            "rr": parsed.rr,
            "tier_color": tier_color,
            "tier_icon": tier_icon,
        },
        "peak": {
            "tier": parsed.peak_tier,
            "tier_name": peak_name,
            "rr": 0,
            "tier_color": peak_color,
            "tier_icon": peak_icon,
        },
        "wins": parsed.wins,
        "history": history,
        "deep": deep,
    }))
}

/// Auto-fill: fetch match details for the recent competitive games that aren't
/// in the store yet (the ones showing as "—"), store the self line, cache the
/// full scoreboard, then return the freshly-filled history. Only fetches the
/// missing recent games, so it's cheap in practice.
#[tauri::command]
pub async fn profile_fill_recent(tracker: State<'_, AppTracker>) -> Result<serde_json::Value, String> {
    use crate::riot::parse::extract_all_match_stats;
    let (puuid, season, creds, limiter) = {
        let t = tracker.lock().await;
        // A running pull saves its own copy of the store over the file and
        // would drop what this adds; it fetches these games anyway.
        if t.pull_status.running {
            return Ok(serde_json::json!({ "history": [], "filled": 0 }));
        }
        let creds = t.creds.clone().ok_or("Not connected — launch VALORANT first")?;
        let season = t.content.as_ref().map(|c| c.current_season.clone()).unwrap_or_default();
        (creds.puuid.clone(), season, creds, t.limiter.clone())
    };
    let http = remote_client();
    let mut riot = crate::riot::client::RiotClient::new(http, creds, limiter);
    let updates = riot.competitive_updates(&puuid, 20, 0).await.map_err(|e| e.to_string())?;
    let rows = parse_competitive_updates(&updates);

    let dir = profile_store_dir();
    let mut store = ProfileStore::open(&dir, &puuid);
    let known = store.known_ids();
    let skipped = store.skipped_ids();
    let mut filled = 0i32;

    for r in &rows {
        if known.contains(&r.match_id) || skipped.contains(&r.match_id) { continue; }
        match riot.match_details(&r.match_id).await {
            Ok(Some(details)) => {
                let all = extract_all_match_stats(&details);
                if let Some(own) = all.get(&puuid).cloned() {
                    let mut val = own;
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert("match_id".into(), r.match_id.clone().into());
                        obj.insert("start_ms".into(), r.date_ms.into());
                        let game_season = if r.season_id.is_empty() { season.clone() } else { r.season_id.clone() };
                        obj.insert("season".into(), game_season.into());
                    }
                    store.add(&r.match_id, val);
                    filled += 1;
                } else {
                    store.mark_skipped(&r.match_id);
                }
                // Cache the full scoreboard too — powers the match-detail modal.
                let mut t = tracker.lock().await;
                t.match_stats_cache.insert(r.match_id.clone(), all);
            }
            Ok(None) => { store.mark_skipped(&r.match_id); }
            Err(_) => {}
        }
    }
    if filled > 0 { store.set_scanned(store.count().max(store.scanned())); store.save(); }
    tracker.lock().await.match_stats_cache.maybe_save();

    let history = {
        let t = tracker.lock().await;
        build_history(t.content.as_ref(), &store, &rows)
    };
    Ok(serde_json::json!({ "history": history, "filled": filled }))
}

// ── Profile deep pull ────────────────────────────────────────────────────────

#[tauri::command]
pub async fn profile_pull_start(
    tracker: State<'_, AppTracker>,
    app: tauri::AppHandle,
    count: i32,
    want_max: bool,
) -> Result<serde_json::Value, String> {
    {
        let mut t = tracker.lock().await;
        if t.pull_status.running {
            return Ok(serde_json::json!({ "error": "Pull already running" }));
        }
        t.pull_status = PullStatus {
            running: true,
            target: if want_max { 0 } else { count },
            want_max,
            ..Default::default()
        };
    }

    let tracker_clone = Arc::clone(&tracker);
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        run_profile_pull(tracker_clone, app_clone, count, want_max).await;
    });

    Ok(serde_json::json!({ "ok": true }))
}

#[tauri::command]
pub async fn profile_pull_status(tracker: State<'_, AppTracker>) -> Result<PullStatus, String> {
    Ok(tracker.lock().await.pull_status.clone())
}

#[tauri::command]
pub async fn profile_pull_cancel(tracker: State<'_, AppTracker>) -> Result<(), String> {
    tracker.lock().await.pull_status.running = false;
    Ok(())
}

#[tauri::command]
pub async fn profile_stats(tracker: State<'_, AppTracker>) -> Result<serde_json::Value, String> {
    let puuid = {
        let t = tracker.lock().await;
        t.creds.as_ref().map(|c| c.puuid.clone()).ok_or("Not connected")?
    };
    let season = tracker.lock().await.content.as_ref().map(|c| c.current_season.clone()).unwrap_or_default();

    let dir = profile_store_dir();
    let store = ProfileStore::open(&dir, &puuid);
    let window = tracker.lock().await.content.as_ref().and_then(|c| c.act_window(&season));
    let lifetime = store.aggregate("", None);
    let act = store.aggregate(&season, window);

    Ok(serde_json::json!({
        "games_total": lifetime.games,
        "games_act": act.games,
        "lifetime": lifetime.agg,
        "act": act.agg,
        "oldest_ms": store.oldest_ms(),
        "newest_ms": store.newest_ms(),
        "scanned": store.scanned(),
    }))
}

#[tauri::command]
pub async fn profile_delete_oldest(
    tracker: State<'_, AppTracker>,
    n: usize,
) -> Result<i32, String> {
    let puuid = {
        let t = tracker.lock().await;
        // A running pull holds its own copy of the store and saves it over
        // the file, which would silently put the deleted games back.
        if t.pull_status.running {
            return Err("Stop the running pull first".into());
        }
        t.creds.as_ref().map(|c| c.puuid.clone()).ok_or("Not connected")?
    };
    let dir = profile_store_dir();
    let mut store = ProfileStore::open(&dir, &puuid);
    let removed = store.delete_oldest(n);
    store.save();
    Ok(removed)
}

// ── Player lookup ─────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn lookup(
    tracker: State<'_, AppTracker>,
    riot_id: String,
    force: Option<bool>,
) -> Result<serde_json::Value, String> {
    // Pasted IDs often carry stray spaces around the name or the tag.
    let (name, tag) = match riot_id.trim().split_once('#') {
        Some((n, t)) if !n.trim().is_empty() && !t.trim().is_empty() => {
            (n.trim().to_string(), t.trim().to_string())
        }
        _ => return Ok(serde_json::json!({ "error": "Enter a Riot ID like Name#TAG" })),
    };

    // Serve a recent cached lookup (10 min) unless the caller forced a refresh.
    let cache_key = format!("{}#{}", name, tag).to_lowercase();
    if !force.unwrap_or(false) {
        let t = tracker.lock().await;
        if let Some((at, v)) = t.lookup_cache.get(&cache_key) {
            if at.elapsed().as_secs() < 600 {
                let mut v = v.clone();
                if let Some(o) = v.as_object_mut() { o.insert("cached".into(), true.into()); }
                return Ok(v);
            }
        }
    }

    let (key, region) = {
        let t = tracker.lock().await;
        let k = t.settings.henrik_key.clone();
        let r = t.settings.region_override.clone();
        (k, r)
    };

    if key.is_empty() {
        return Ok(serde_json::json!({ "error": "No HenrikDev key set — add one in Settings." }));
    }

    let henrik_limiter = { tracker.lock().await.henrik_limiter.clone() };
    let http = remote_client();
    let henrik = HenrikClient::new(http, key, henrik_limiter);

    let account = match henrik.account(&name, &tag).await {
        Ok(v) => v,
        Err(e) => return Ok(serde_json::json!({ "error": lookup_error_text(&e, &name, &tag) })),
    };
    let account_parsed = match parse_account(&account) {
        Some(v) => v,
        None => return Ok(serde_json::json!({ "error": "Failed to parse account response." })),
    };

    let effective_region = if !region.is_empty() {
        region.clone()
    } else {
        account_parsed.get("region")
            .and_then(|v| v.as_str())
            .unwrap_or("eu")
            .to_string()
    };

    let mmr = henrik.mmr(&effective_region, &name, &tag).await;
    let mut mmr_parsed = mmr.ok().map(|m| parse_mmr(&m));

    // Enrich mmr with tier colors/icons from content so the Lookup hero card can
    // render a rank shield (same resolution the profile command uses).
    if let Some(ref mut m) = mmr_parsed {
        let cur_tier = m.get("current_tier").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let peak_tier = m.get("peak_tier").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let (cc, ci, pc, pi) = {
            let t = tracker.lock().await;
            if let Some(ref c) = t.content {
                let ct = c.tier(cur_tier);
                let pt = c.tier(peak_tier);
                (ct.color, ct.icon, pt.color, pt.icon)
            } else {
                ("#8b90a0".to_string(), String::new(), "#8b90a0".to_string(), String::new())
            }
        };
        m.insert("current_tier_color".into(), cc.into());
        m.insert("current_tier_icon".into(), ci.into());
        m.insert("peak_tier_color".into(), pc.into());
        m.insert("peak_tier_icon".into(), pi.into());
    }

    let matches = henrik.matches(&effective_region, &name, &tag).await.ok()
        .map(|m| parse_matches(&m, &name, &tag))
        .unwrap_or_default();

    // One extra call: full scoreboards for recent games → match/team MVP overlay.
    let puuid = account_parsed.get("puuid").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mvp = henrik.matches_full(&effective_region, &name, &tag, 10).await.ok()
        .map(|m| parse_mvp_map(&m, &puuid, &name, &tag))
        .unwrap_or_default();
    let matches: Vec<serde_json::Value> = matches.into_iter().map(|mut row| {
        let mid = row.get("match_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if let Some(label) = mvp.get(&mid) {
            row.insert("mvp".into(), label.clone().into());
        }
        serde_json::Value::Object(row)
    }).collect();

    let result = serde_json::json!({
        "account": account_parsed,
        "mmr": mmr_parsed,
        "matches": matches,
    });
    // Cache successful lookups (those with an account) for instant repeats.
    if result.get("account").map(|a| !a.is_null()).unwrap_or(false) {
        let mut t = tracker.lock().await;
        // Entries are only served for 10 minutes; drop expired ones so a long
        // session of lookups does not keep every result in memory.
        t.lookup_cache.retain(|_, (at, _)| at.elapsed().as_secs() < 600);
        t.lookup_cache.insert(cache_key, (std::time::Instant::now(), result.clone()));
    }
    Ok(result)
}

/// "HDEV…ab12" for the settings field: enough to recognise the key without
/// showing it. Counted in characters, not bytes: byte slicing panicked on a
/// pasted key containing a non-ASCII character.
fn key_hint(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() > 8 {
        let head: String = chars[..4].iter().collect();
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("{head}…{tail}")
    } else if !chars.is_empty() {
        "set".into()
    } else {
        String::new()
    }
}

/// A plain sentence for a failed account lookup, instead of "Not found" or a
/// raw HTTP body.
fn lookup_error_text(e: &crate::henrik::HenrikError, name: &str, tag: &str) -> String {
    use crate::henrik::HenrikError;
    match e {
        HenrikError::NotFound => format!(
            "No account named {name}#{tag}. Check the spelling; Riot IDs can be renamed."
        ),
        HenrikError::RateLimited => {
            "HenrikDev rate limit reached. Try again in a minute.".to_string()
        }
        HenrikError::Status(401 | 403, _) => {
            "HenrikDev rejected the API key. Check it in Settings.".to_string()
        }
        other => other.to_string(),
    }
}

// ── Match scoreboard + cached player drilldown ─────────────────────────────────

/// Full scoreboard for a match: every player's agent, stats, team and party.
/// Uses the persistent match cache; if the match isn't cached it fetches the
/// details once (needs VALORANT running). Names fill in best-effort — agents and
/// stats always render.
#[tauri::command]
pub async fn match_scoreboard(
    tracker: State<'_, AppTracker>,
    match_id: String,
) -> Result<serde_json::Value, String> {
    use crate::riot::parse::{extract_all_match_stats, parse_name_service};

    // 1. Statlines — cached, else fetch details once and cache them.
    let cached = { tracker.lock().await.match_stats_cache.get_lines(&match_id) };
    let (statmap, not_cached) = match cached {
        Some(m) => (m, false),
        None => {
            let (creds, limiter) = {
                let t = tracker.lock().await;
                (t.creds.clone().ok_or("Launch VALORANT to load this match")?, t.limiter.clone())
            };
            let http = remote_client();
            let mut riot = crate::riot::client::RiotClient::new(http, creds, limiter);
            match riot.match_details(&match_id).await {
                Ok(Some(details)) => {
                    let m = extract_all_match_stats(&details);
                    let mut t = tracker.lock().await;
                    t.match_stats_cache.insert(match_id.clone(), m.clone());
                    t.match_stats_cache.maybe_save();
                    (m, true)
                }
                _ => return Err("Match details unavailable".into()),
            }
        }
    };
    if statmap.is_empty() { return Err("No scoreboard for this match".into()); }

    // 2. Resolve missing names (best-effort).
    let missing: Vec<String> = {
        let t = tracker.lock().await;
        statmap.keys().filter(|p| !t.name_cache.contains_key(*p)).cloned().collect()
    };
    if !missing.is_empty() {
        let (creds, limiter) = { let t = tracker.lock().await; (t.creds.clone(), t.limiter.clone()) };
        if let Some(creds) = creds {
            let http = remote_client();
            let mut riot = crate::riot::client::RiotClient::new(http, creds, limiter);
            if let Ok(raw) = riot.name_service(&missing).await {
                let mut t = tracker.lock().await;
                for (puuid, name) in parse_name_service(&raw) { t.name_cache.insert(puuid, name); }
            }
        }
    }

    // 3. Party groups within this match.
    let mut by_party: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for (puuid, line) in &statmap {
        let pid = line.get("party").and_then(|v| v.as_str()).unwrap_or("");
        if !pid.is_empty() { by_party.entry(pid.to_string()).or_default().push(puuid.clone()); }
    }
    let mut groups: Vec<Vec<String>> = by_party.into_values().filter(|g| g.len() >= 2).collect();
    groups.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.iter().min().cmp(&b.iter().min())));
    let mut party_group: std::collections::HashMap<String, i32> = std::collections::HashMap::new();
    for (i, g) in groups.into_iter().enumerate() {
        for p in g { party_group.entry(p).or_insert(i as i32 + 1); }
    }

    // 4. Build rows.
    let t = tracker.lock().await;
    let self_puuid = t.creds.as_ref().map(|c| c.puuid.clone()).unwrap_or_default();
    let players: Vec<serde_json::Value> = statmap.iter().map(|(puuid, line)| {
        let f = |k: &str| line.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let rounds = f("rounds");
        let shots = f("headshots") + f("bodyshots") + f("legshots");
        let acs = if rounds > 0.0 { (f("score") / rounds).round() as i64 } else { 0 };
        let adr = if rounds > 0.0 { (f("damage") / rounds).round() as i64 } else { 0 };
        let hs = if shots > 0.0 { (f("headshots") / shots * 100.0).round() as i64 } else { 0 };
        let agent_id = line.get("agent").and_then(|v| v.as_str()).unwrap_or("");
        let (agent_name, agent_icon) = t.content.as_ref()
            .map(|c| { let a = c.agent(agent_id); (a.name, a.icon) }).unwrap_or_default();
        serde_json::json!({
            "puuid": puuid,
            "name": t.name_cache.get(puuid).cloned().unwrap_or_default(),
            "team": line.get("team").and_then(|v| v.as_str()).unwrap_or(""),
            "agent": agent_name,
            "agent_icon": agent_icon,
            "kills": line.get("kills"), "deaths": line.get("deaths"), "assists": line.get("assists"),
            "acs": acs, "adr": adr, "hs": hs, "won": line.get("won"), "draw": line.get("draw"),
            "party_group": party_group.get(puuid).copied().unwrap_or(0),
            "is_self": *puuid == self_puuid,
        })
    }).collect();

    Ok(serde_json::json!({ "players": players, "not_cached": not_cached }))
}

/// A player's aggregate stats built only from locally cached matches (no API call).
#[tauri::command]
pub async fn player_cached_stats(
    tracker: State<'_, AppTracker>,
    puuid: String,
) -> Result<serde_json::Value, String> {
    use crate::riot::parse::aggregate_stats;
    let t = tracker.lock().await;
    let mut lines: Vec<Option<serde_json::Value>> = vec![];
    let mut agent_ct: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for statmap in t.match_stats_cache.values_lines() {
        if let Some(line) = statmap.get(&puuid) {
            lines.push(Some(line.clone()));
            if let Some(a) = line.get("agent").and_then(|v| v.as_str()) {
                if !a.is_empty() { *agent_ct.entry(a.to_string()).or_insert(0) += 1; }
            }
        }
    }
    if lines.is_empty() { return Err("No cached games for this player".into()); }
    let agg = aggregate_stats(&lines);
    let (top_agent, top_agent_icon) = agent_ct.into_iter().max_by_key(|(_, c)| *c)
        .and_then(|(id, _)| t.content.as_ref().map(|c| { let a = c.agent(&id); (a.name, a.icon) }))
        .unwrap_or_default();
    Ok(serde_json::json!({
        "name": t.name_cache.get(&puuid).cloned().unwrap_or_default(),
        "games": lines.len(),
        "stats": agg,
        "top_agent": top_agent,
        "top_agent_icon": top_agent_icon,
    }))
}

// ── Settings ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn get_settings(tracker: State<'_, AppTracker>) -> Result<AppSettings, String> {
    let t = tracker.lock().await;
    let s = &t.settings;
    Ok(AppSettings {
        region_override: s.region_override.clone(),
        poll_seconds: s.poll_seconds,
        has_key: !s.henrik_key.is_empty(),
        key_hint: key_hint(&s.henrik_key),
        profile_pull_target: s.profile_pull_target,
        pull_source: s.pull_source.clone(),
        always_on_top: s.always_on_top,
        henrik_rate_limit: s.henrik_rate_limit,
        live_use_henrik: s.live_use_henrik,
        cache_cap_mb: s.cache_cap_mb,
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

#[tauri::command]
pub async fn save_settings(
    tracker: State<'_, AppTracker>,
    data: serde_json::Value,
) -> Result<AppSettings, String> {
    let mut t = tracker.lock().await;
    if let Some(v) = data.get("region_override").and_then(|v| v.as_str()) {
        t.settings.region_override = v.to_string();
    }
    if let Some(v) = data.get("poll_seconds").and_then(|v| v.as_u64()) {
        t.settings.poll_seconds = v.max(3);
    }
    if let Some(v) = data.get("henrik_key").and_then(|v| v.as_str()) {
        t.settings.henrik_key = v.to_string();
    }
    if let Some(v) = data.get("profile_pull_target").and_then(|v| v.as_i64()) {
        t.settings.profile_pull_target = v as i32;
    }
    if let Some(v) = data.get("pull_source").and_then(|v| v.as_str()) {
        t.settings.pull_source = v.to_string();
    }
    if let Some(v) = data.get("henrik_rate_limit").and_then(|v| v.as_u64()) {
        let new_limit = (v.clamp(10, 300)) as u32;
        if t.settings.henrik_rate_limit != new_limit {
            t.settings.henrik_rate_limit = new_limit;
            t.henrik_limiter = crate::henrik::new_henrik_limiter(new_limit);
        }
    }
    if let Some(v) = data.get("live_use_henrik").and_then(|v| v.as_bool()) {
        t.settings.live_use_henrik = v;
    }
    if let Some(v) = data.get("cache_cap_mb").and_then(|v| v.as_u64()) {
        let new_cap = v.clamp(5, 500);
        if t.settings.cache_cap_mb != new_cap {
            t.settings.cache_cap_mb = new_cap;
            t.match_stats_cache.set_cap_mb(new_cap);
        }
    }
    t.settings.save();
    let s = &t.settings;
    Ok(AppSettings {
        region_override: s.region_override.clone(),
        poll_seconds: s.poll_seconds,
        has_key: !s.henrik_key.is_empty(),
        key_hint: key_hint(&s.henrik_key),
        profile_pull_target: s.profile_pull_target,
        pull_source: s.pull_source.clone(),
        always_on_top: s.always_on_top,
        henrik_rate_limit: s.henrik_rate_limit,
        live_use_henrik: s.live_use_henrik,
        cache_cap_mb: s.cache_cap_mb,
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

// ── Local cache (on-disk, this PC only) ────────────────────────────────────────

/// Sum of file sizes under %APPDATA%/ValoRecon/profile (your own pulled games).
fn profile_bytes() -> u64 {
    let dir = crate::store::profile::profile_store_dir();
    std::fs::read_dir(&dir).ok().map(|rd| {
        rd.filter_map(|e| e.ok())
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum()
    }).unwrap_or(0)
}

#[tauri::command]
pub async fn cache_info(tracker: State<'_, AppTracker>) -> Result<serde_json::Value, String> {
    let t = tracker.lock().await;
    Ok(serde_json::json!({
        "cache_bytes": t.match_stats_cache.used_bytes(),
        "cache_matches": t.match_stats_cache.matches(),
        "profile_bytes": profile_bytes(),
        "cap_bytes": t.match_stats_cache.cap_bytes(),
    }))
}

/// Free at least `mb` MB of cached lobby data, oldest first.
#[tauri::command]
pub async fn cache_free(tracker: State<'_, AppTracker>, mb: u64) -> Result<serde_json::Value, String> {
    let mut t = tracker.lock().await;
    let freed = t.match_stats_cache.free_bytes(mb.saturating_mul(1024 * 1024));
    Ok(serde_json::json!({
        "freed_bytes": freed,
        "cache_bytes": t.match_stats_cache.used_bytes(),
        "cache_matches": t.match_stats_cache.matches(),
    }))
}

/// Wipe all cached lobby data (does NOT touch your profile store).
#[tauri::command]
pub async fn cache_clear(tracker: State<'_, AppTracker>) -> Result<serde_json::Value, String> {
    let mut t = tracker.lock().await;
    t.match_stats_cache.clear();
    Ok(serde_json::json!({ "cache_bytes": 0, "cache_matches": 0 }))
}

#[tauri::command]
pub async fn set_always_on_top(
    tracker: State<'_, AppTracker>,
    app: tauri::AppHandle,
    on: bool,
) -> Result<(), String> {
    use tauri::Manager;
    let window = app.get_webview_window("main")
        .ok_or("Window not found")?;
    window.set_always_on_top(on).map_err(|e| e.to_string())?;
    let mut t = tracker.lock().await;
    t.settings.always_on_top = on;
    let _ = t.settings.save();
    Ok(())
}

// ── Internal: profile deep pull ───────────────────────────────────────────────

async fn run_profile_pull(tracker: Arc<Mutex<crate::tracker::Tracker>>, app: tauri::AppHandle, count: i32, want_max: bool) {
    // want_max pulls until history is exhausted; otherwise stop at `count`.
    let target = if want_max { i32::MAX } else { count };
    let (puuid, creds, season, henrik_key, region, pull_source) = {
        let creds_opt = tracker.lock().await.creds.clone();
        let creds = match creds_opt {
            Some(c) => c,
            None => {
                let mut t = tracker.lock().await;
                t.pull_status.running = false;
                t.pull_status.error = "Not connected".into();
                t.pull_status.done = true;
                return;
            }
        };
        let t = tracker.lock().await;
        let season = t.content.as_ref().map(|c| c.current_season.clone()).unwrap_or_default();
        let key = t.settings.henrik_key.clone();
        let region = t.settings.region_override.clone();
        let src = t.settings.pull_source.clone();
        (creds.puuid.clone(), creds, season, key, region, src)
    };

    let dir = profile_store_dir();
    let http = remote_client();

    // HenrikDev needs a play region (na/eu/ap/kr). Fall back to the region
    // detected from the game client when the user left it on Auto-detect —
    // otherwise the stored-matches URL is malformed and returns nothing.
    let henrik_region = if region.is_empty() { creds.region.clone() } else { region.clone() };

    let added = if pull_source == "henrik" && !henrik_key.is_empty() {
        pull_via_henrik(&tracker, &app, &http, &henrik_key, &puuid, &henrik_region, &dir, target, &season).await
    } else {
        pull_via_riot(&tracker, &app, &http, &creds, &puuid, &dir, target, &season).await
    };

    let mut t = tracker.lock().await;
    t.pull_status.running = false;
    t.pull_status.done = true;
    t.pull_status.added = added;
    let _ = app.emit("pull-status", &t.pull_status);
}

async fn pull_via_riot(
    tracker: &Arc<Mutex<crate::tracker::Tracker>>,
    app: &tauri::AppHandle,
    http: &reqwest::Client,
    creds: &crate::riot::local::Credentials,
    puuid: &str,
    dir: &std::path::Path,
    target: i32,
    season: &str,
) -> i32 {
    let mut store = ProfileStore::open(dir, puuid);
    let known = store.known_ids();
    let skipped = store.skipped_ids();
    let limiter = { tracker.lock().await.limiter.clone() };
    let mut riot = crate::riot::client::RiotClient::new(http.clone(), creds.clone(), limiter);
    let mut added = 0i32;
    let mut start = 0u32;
    let batch_size = 20u32;

    loop {
        {
            let t = tracker.lock().await;
            if !t.pull_status.running { break; }
        }
        if added >= target { break; }

        let updates = match riot.competitive_updates(puuid, batch_size, start).await {
            Ok(v) => v,
            Err(_) => break,
        };
        let rows = crate::riot::parse::parse_competitive_updates(&updates);
        if rows.is_empty() { break; }

        for row in &rows {
            if known.contains(&row.match_id) || skipped.contains(&row.match_id) {
                continue;
            }
            if added >= target { break; }

            tokio::time::sleep(Duration::from_millis(600)).await;
            match riot.match_details(&row.match_id).await {
                Ok(Some(details)) => {
                    if let Some(statline) = crate::riot::parse::extract_own_game(&details, puuid) {
                        let mut val = statline;
                        if let Some(obj) = val.as_object_mut() {
                            obj.insert("match_id".into(), row.match_id.clone().into());
                            obj.insert("start_ms".into(), row.date_ms.into());
                            // The game's own Act, so act filtering is right for
                            // older games; the current act only as a fallback.
                            let game_season = if row.season_id.is_empty() {
                                season.to_string()
                            } else {
                                row.season_id.clone()
                            };
                            obj.insert("season".into(), game_season.into());
                        }
                        store.add(&row.match_id, val);
                        added += 1;
                        // A pull takes minutes; keep what it has so far if the
                        // app closes before it finishes.
                        if added % 10 == 0 {
                            store.save();
                        }
                        {
                            let mut t = tracker.lock().await;
                            t.pull_status.added = added;
                            t.pull_status.total_games = store.count();
                        }
                        let _ = app.emit("pull-status", &tracker.lock().await.pull_status);
                    } else {
                        store.mark_skipped(&row.match_id);
                    }
                }
                Ok(None) => { store.mark_skipped(&row.match_id); }
                Err(_) => {}
            }
        }
        start += batch_size;
    }

    store.set_scanned(store.count());
    store.save();
    added
}

async fn pull_via_henrik(
    tracker: &Arc<Mutex<crate::tracker::Tracker>>,
    app: &tauri::AppHandle,
    http: &reqwest::Client,
    key: &str,
    puuid: &str,
    region: &str,
    dir: &std::path::Path,
    target: i32,
    season: &str,
) -> i32 {
    let henrik_limiter = { tracker.lock().await.henrik_limiter.clone() };
    let henrik = HenrikClient::new(http.clone(), key.to_string(), henrik_limiter);
    let mut store = ProfileStore::open(dir, puuid);
    let known = store.known_ids();
    let mut added = 0i32;
    let mut healed = 0i32;
    let mut page = 1u32; // HenrikDev stored-matches is 1-indexed (page=0 → HTTP 400)

    loop {
        {
            let t = tracker.lock().await;
            if !t.pull_status.running { break; }
        }
        if added >= target { break; }

        // Rate limiting is now handled by HenrikClient::gate() inside get().

        let result = match henrik.stored_matches_by_puuid(region, puuid, page, 20).await {
            Ok(v) => v,
            Err(e) => {
                // Only report if we got nothing at all — a mid-pagination error
                // just means we've reached the end of what's available.
                if added == 0 {
                    let mut t = tracker.lock().await;
                    t.pull_status.error = format!("HenrikDev: {e}");
                }
                break;
            }
        };

        let (games, after) = crate::henrik::parse_stored_matches(&result, puuid);
        if games.is_empty() { break; }

        for game in &games {
            let match_id = game.get("match_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if known.contains(&match_id) {
                // Games stored before the draw flag existed say only won=false
                // for a draw. Henrik's per-team rounds settle it: heal them.
                if store.heal_result(&match_id, game) {
                    healed += 1;
                }
                continue;
            }
            if added >= target { break; }

            let mut val = serde_json::Value::Object(game.clone());
            if let Some(obj) = val.as_object_mut() {
                obj.entry("start_ms").or_insert(0u64.into());
                // Keep the game's real season from the parser; only fall back to
                // the current act if it's somehow missing.
                obj.entry("season").or_insert(season.to_string().into());
            }
            store.add(&match_id, val);
            added += 1;
            if added % 10 == 0 {
                store.save();
            }
            {
                let mut t = tracker.lock().await;
                t.pull_status.added = added;
                t.pull_status.history_seen += 1;
                t.pull_status.total_games = store.count();
            }
            let _ = app.emit("pull-status", &tracker.lock().await.pull_status);
        }

        if after == 0 {
            tracker.lock().await.pull_status.history_end = true;
            break;
        }
        page += 1;
    }

    if healed > 0 {
        tracing::info!("healed the result of {healed} stored games from HenrikDev rounds");
    }
    store.set_scanned(store.count());
    store.save();
    added
}

fn remote_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("Failed to build HTTP client")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::henrik::HenrikError;

    #[test]
    fn history_rows_take_their_result_and_stats_from_the_store() {
        use crate::riot::parse::CompUpdateRow;
        let dir = std::env::temp_dir().join(format!("valorecon-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut store = ProfileStore::open(&dir, "me");
        store.add("won", serde_json::json!({ "won": true, "draw": false, "kills": 20, "deaths": 10,
            "assists": 3, "headshots": 25, "bodyshots": 70, "legshots": 5 }));
        // A draw stored the new way: draw wins over won.
        store.add("drawn", serde_json::json!({ "won": false, "draw": true, "kills": 9, "deaths": 9 }));

        let row = |id: &str, rr: i32| CompUpdateRow {
            match_id: id.into(), tier: 12, rr_after: 50, rr_change: rr, elo: 1250,
            map: "/Game/Maps/Ascent/Ascent".into(), date_ms: 1, season_id: String::new(),
        };
        let rows = vec![row("won", 18), row("drawn", 0), row("missing", -15)];
        let h = build_history(None, &store, &rows);

        assert_eq!(h[0]["result"], "win");
        assert_eq!(h[0]["kills"], 20);
        assert_eq!(h[0]["hs"], 25);
        assert_eq!(h[1]["result"], "draw");
        // Not in the store: no result and no stats, so the row shows "—"
        // and the frontend falls back to the RR sign.
        assert_eq!(h[2]["result"], "");
        assert_eq!(h[2]["kills"], -1);
        // Without content the map name falls back to the path's last part.
        assert_eq!(h[0]["map_name"], "Ascent");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn key_hint_never_splits_a_character() {
        assert_eq!(key_hint("HDEV-1234-5678-abcd"), "HDEV…abcd");
        // A pasted key with a typographic dash: byte slicing panicked here.
        assert_eq!(key_hint("HDEV–1234-5678–ab—d"), "HDEV…ab—d");
        assert_eq!(key_hint("short"), "set");
        assert_eq!(key_hint(""), "");
    }

    #[test]
    fn lookup_errors_read_as_sentences() {
        let nf = lookup_error_text(&HenrikError::NotFound, "Corvus", "9558");
        assert!(nf.contains("Corvus#9558") && nf.contains("renamed"), "{nf}");
        assert!(lookup_error_text(&HenrikError::RateLimited, "a", "b").contains("rate limit"));
        let key = lookup_error_text(&HenrikError::Status(403, "{}".into()), "a", "b");
        assert!(key.contains("API key"), "{key}");
        // Anything else keeps its own description.
        let other = lookup_error_text(&HenrikError::Status(500, "boom".into()), "a", "b");
        assert!(other.contains("500"), "{other}");
    }
}
