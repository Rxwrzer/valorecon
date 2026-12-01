/// Valorant-api.com content service: tiers, agents, maps, seasons.
/// Fetches at startup and caches to disk, so an offline start still has rank
/// names, agents and maps. Mirrors backend/content.py.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;

const VALORANT_API: &str = "https://valorant-api.com/v1";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TierInfo {
    pub name: String,
    pub color: String,
    pub icon: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentInfo {
    pub name: String,
    pub icon: String,
    pub color: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MapInfo {
    pub name: String,
    pub icon: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Content {
    pub tiers: HashMap<i32, TierInfo>,
    pub agents: HashMap<String, AgentInfo>,  // uuid lowercase -> info
    pub maps: HashMap<String, MapInfo>,      // path lowercase -> info
    pub current_season: String,
    pub client_version: String,
    /// Every Act's time window, so a stored game can be placed in its Act by
    /// when it was played.
    #[serde(default)]
    pub acts: Vec<ActWindow>,
}

/// One Act: its UUID and `[start_ms, end_ms)`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ActWindow {
    pub uuid: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

impl Content {
    /// The time window of an Act, if valorant-api listed it.
    pub fn act_window(&self, uuid: &str) -> Option<(u64, u64)> {
        self.acts
            .iter()
            .find(|a| a.uuid.eq_ignore_ascii_case(uuid))
            .map(|a| (a.start_ms, a.end_ms))
    }

    pub fn tier(&self, tier: i32) -> TierInfo {
        self.tiers.get(&tier).cloned().unwrap_or_else(|| TierInfo {
            name: "Unranked".into(), color: "#8b90a0".into(), icon: String::new(),
        })
    }

    pub fn agent(&self, id: &str) -> AgentInfo {
        self.agents.get(&id.to_lowercase()).cloned().unwrap_or_default()
    }

    pub fn map(&self, path: &str) -> MapInfo {
        // path may be full e.g. "/Game/Maps/Ascent/Ascent" — match by last segment
        let key = path.to_lowercase();
        if let Some(v) = self.maps.get(&key) { return v.clone(); }
        let short = path.split('/').last().unwrap_or("").to_lowercase();
        self.maps.values().find(|m| m.name.to_lowercase() == short).cloned().unwrap_or_default()
    }
}

pub type SharedContent = Arc<RwLock<Option<Content>>>;

pub fn cache_path() -> PathBuf {
    let base = std::env::var("APPDATA").map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("ValoRecon").join("content_cache.json")
}

/// Loads content from valorant-api, falling back to the disk cache when the
/// network fails. The flag is `true` for fresh data and `false` for the cache,
/// so the caller knows to try again later.
pub async fn load_content(http: &reqwest::Client) -> anyhow::Result<(Content, bool)> {
    match fetch_content(http).await {
        Ok((content, seasons_json)) => {
            save_to_disk(&content, &seasons_json);
            Ok((content, true))
        }
        Err(e) => match load_from_disk() {
            Some(cached) => {
                tracing::warn!("Content fetch failed ({e}); using the disk cache");
                Ok((cached, false))
            }
            None => Err(e),
        },
    }
}

async fn get_json(http: &reqwest::Client, path: &str) -> anyhow::Result<Value> {
    Ok(http
        .get(format!("{VALORANT_API}{path}"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

/// Fetches and parses everything; also returns the raw seasons list so the
/// cache can recompute the active Act when it is read back later.
async fn fetch_content(http: &reqwest::Client) -> anyhow::Result<(Content, Value)> {
    // Fetch in parallel
    let (tiers_json, agents_json, maps_json, version_json, seasons_json) = tokio::try_join!(
        get_json(http, "/competitivetiers"),
        get_json(http, "/agents?isPlayableCharacter=true"),
        get_json(http, "/maps"),
        get_json(http, "/version"),
        get_json(http, "/seasons"),
    )?;

    let client_version = version_json["data"]["riotClientVersion"]
        .as_str().unwrap_or("").to_string();

    // Parse competitive tiers (latest episode)
    let mut tiers = HashMap::new();
    if let Some(episodes) = tiers_json["data"].as_array() {
        if let Some(latest) = episodes.last() {
            if let Some(tier_arr) = latest["tiers"].as_array() {
                for t in tier_arr {
                    let id = t["tier"].as_i64().unwrap_or(0) as i32;
                    let name = t["tierName"].as_str().unwrap_or("Unranked").to_string();
                    let color_raw = t["color"].as_str().unwrap_or("ff8b90a0").to_string();
                    // Format: AARRGGBB -> #RRGGBB
                    let color = if color_raw.len() == 8 {
                        format!("#{}", &color_raw[2..])
                    } else {
                        "#8b90a0".into()
                    };
                    let icon = t["largeIcon"].as_str()
                        .or_else(|| t["smallIcon"].as_str())
                        .unwrap_or("").to_string();
                    tiers.insert(id, TierInfo { name, color, icon });
                }
            }
        }
    }

    // Parse agents
    let mut agents = HashMap::new();
    if let Some(arr) = agents_json["data"].as_array() {
        for a in arr {
            let id = a["uuid"].as_str().unwrap_or("").to_lowercase();
            let name = a["displayName"].as_str().unwrap_or("").to_string();
            let icon = a["displayIcon"].as_str().unwrap_or("").to_string();
            // Agent background color from role accent
            let color = a["role"]["displayIcon"].as_str()
                .map(|_| "#4b5160".to_string())
                .unwrap_or_else(|| "#4b5160".into());
            agents.insert(id, AgentInfo { name, icon, color });
        }
    }

    // Parse maps
    let mut maps = HashMap::new();
    if let Some(arr) = maps_json["data"].as_array() {
        for m in arr {
            let path = m["mapUrl"].as_str().unwrap_or("").to_lowercase();
            let name = m["displayName"].as_str().unwrap_or("").to_string();
            let icon = m["splash"].as_str()
                .or_else(|| m["displayIcon"].as_str())
                .unwrap_or("").to_string();
            maps.insert(path, MapInfo { name, icon });
        }
    }

    // Determine the active competitive Act UUID (matches SeasonID in
    // competitiveupdates). Acts have a parentUuid (episode) and a time window;
    // pick the one whose [startTime, endTime) contains now.
    let current_season = active_act_uuid(&seasons_json);

    // A 200 with an unexpected shape would otherwise "succeed" with no ranks
    // or agents and overwrite a good cache.
    if tiers.is_empty() || agents.is_empty() {
        anyhow::bail!("valorant-api returned no tiers or agents");
    }

    let acts = act_windows(&seasons_json);
    let content = Content { tiers, agents, maps, current_season, client_version, acts };
    Ok((content, seasons_json))
}

/// Find the currently-active Act's UUID from valorant-api /seasons.
/// Acts carry a `parentUuid` (their episode) and an ISO8601 start/end window.
fn active_act_uuid(seasons_json: &Value) -> String {
    let arr = match seasons_json["data"].as_array() {
        Some(a) => a,
        None => return String::new(),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut fallback = String::new();
    let mut fallback_end = i64::MIN;
    for s in arr {
        // Acts have a non-null parentUuid; episodes don't.
        if s["parentUuid"].is_null() { continue; }
        let uuid = s["uuid"].as_str().unwrap_or("");
        if uuid.is_empty() { continue; }
        let start = s["startTime"].as_str().and_then(iso8601_to_epoch);
        let end = s["endTime"].as_str().and_then(iso8601_to_epoch);
        if let (Some(st), Some(en)) = (start, end) {
            if now >= st && now < en {
                return uuid.to_string();
            }
            // Track the latest-ending act as a fallback (in case clocks/windows drift).
            if en > fallback_end {
                fallback_end = en;
                fallback = uuid.to_string();
            }
        }
    }
    fallback
}

/// Minimal parser for `YYYY-MM-DDTHH:MM:SS(.fff)?(Z|+HH:MM)?` → Unix epoch seconds (UTC).
/// valorant-api emits UTC "Z" timestamps; timezone offsets are ignored (treated as UTC).
pub(crate) fn iso8601_to_epoch(s: &str) -> Option<i64> {
    let bytes = s.as_bytes();
    if bytes.len() < 19 { return None; }
    let num = |a: usize, b: usize| -> Option<i64> { s.get(a..b)?.parse::<i64>().ok() };
    let year = num(0, 4)?;
    let month = num(5, 7)?;
    let day = num(8, 10)?;
    let hour = num(11, 13)?;
    let min = num(14, 16)?;
    let sec = num(17, 19)?;
    // Days-from-civil (Howard Hinnant's algorithm), valid for the proleptic Gregorian calendar.
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hour * 3600 + min * 60 + sec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn iso8601_known_epochs() {
        assert_eq!(iso8601_to_epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(iso8601_to_epoch("2000-01-01T00:00:00Z"), Some(946684800));
        // With fractional seconds + offset suffix (ignored, treated as UTC).
        assert_eq!(iso8601_to_epoch("2000-01-01T00:00:00.000Z"), Some(946684800));
        assert_eq!(iso8601_to_epoch("bad"), None);
    }

    #[test]
    fn active_act_picks_current_window() {
        // Two acts; "now" (SystemTime) falls in the far-future one.
        let seasons = json!({ "data": [
            { "uuid": "episode", "parentUuid": Value::Null,
              "startTime": "2000-01-01T00:00:00Z", "endTime": "2999-01-01T00:00:00Z" },
            { "uuid": "old-act", "parentUuid": "episode",
              "startTime": "2000-01-01T00:00:00Z", "endTime": "2001-01-01T00:00:00Z" },
            { "uuid": "current-act", "parentUuid": "episode",
              "startTime": "2020-01-01T00:00:00Z", "endTime": "2999-01-01T00:00:00Z" },
        ]});
        assert_eq!(active_act_uuid(&seasons), "current-act");
    }

    #[test]
    fn the_disk_cache_round_trips_and_recomputes_the_active_act() {
        let mut content = Content::default();
        content.tiers.insert(24, TierInfo { name: "IMMORTAL 1".into(), ..Default::default() });
        content.agents.insert("abc".into(), AgentInfo { name: "Jett".into(), ..Default::default() });
        // Saved while an old act was active...
        content.current_season = "old-act".into();
        let seasons = json!({ "data": [
            { "uuid": "episode", "parentUuid": Value::Null,
              "startTime": "2000-01-01T00:00:00Z", "endTime": "2999-01-01T00:00:00Z" },
            { "uuid": "current-act", "parentUuid": "episode",
              "startTime": "2020-01-01T00:00:00Z", "endTime": "2999-01-01T00:00:00Z" },
        ]});
        let bytes = serde_json::to_vec(&DiskCacheRef { content: &content, seasons: &seasons }).unwrap();

        // ...and read back later: the act comes from the seasons list, not
        // from the stale value, and the integer tier keys survive JSON.
        let back = decode_cache(&bytes).expect("cache should decode");
        assert_eq!(back.current_season, "current-act");
        assert_eq!(back.tier(24).name, "IMMORTAL 1");
        assert_eq!(back.agent("ABC").name, "Jett");
    }

    /// Hits the real valorant-api; run with `cargo test -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn live_fetch_finds_ranks_agents_and_an_active_act() {
        let http = reqwest::Client::new();
        let (content, seasons) = fetch_content(&http).await.expect("fetch");
        assert!(content.tiers.len() >= 20, "tiers: {}", content.tiers.len());
        assert!(content.agents.len() >= 20, "agents: {}", content.agents.len());
        assert!(!content.maps.is_empty());
        assert!(!content.current_season.is_empty(), "no active act");
        assert_eq!(active_act_uuid(&seasons), content.current_season);
        // The active act's window must be known for act stats by play time.
        let (from, to) = content.act_window(&content.current_season).expect("no window for the active act");
        assert!(from < to);
        assert!(content.acts.len() >= 20, "acts: {}", content.acts.len());
        println!("act {} · {} agents · {} tiers", content.current_season, content.agents.len(), content.tiers.len());
    }

    #[test]
    fn act_windows_cover_acts_only_in_epoch_ms() {
        let seasons = json!({ "data": [
            { "uuid": "EP", "parentUuid": Value::Null,
              "startTime": "2026-06-24T00:00:00Z", "endTime": "2027-01-06T00:00:00Z" },
            { "uuid": "ACT-VI", "parentUuid": "EP",
              "startTime": "2026-10-14T00:00:00Z", "endTime": "2027-01-06T00:00:00Z" },
        ]});
        let acts = act_windows(&seasons);
        assert_eq!(acts.len(), 1, "the episode is not an act");
        assert_eq!(acts[0].uuid, "act-vi");
        assert_eq!(acts[0].start_ms, 1_791_936_000_000); // Date.parse("2026-10-14T00:00:00Z")
        let content = Content { acts, ..Default::default() };
        assert_eq!(content.act_window("ACT-VI"), Some((1_791_936_000_000, 1_799_193_600_000)));
    }

    #[test]
    fn an_empty_or_broken_cache_is_ignored() {
        assert!(decode_cache(b"not json").is_none());
        let empty = serde_json::to_vec(&DiskCacheRef {
            content: &Content::default(),
            seasons: &Value::Null,
        })
        .unwrap();
        assert!(decode_cache(&empty).is_none());
    }

    #[test]
    fn active_act_ignores_episodes() {
        // Episode window contains now but has no parentUuid, so it must be skipped.
        let seasons = json!({ "data": [
            { "uuid": "episode", "parentUuid": Value::Null,
              "startTime": "2020-01-01T00:00:00Z", "endTime": "2999-01-01T00:00:00Z" },
        ]});
        assert_eq!(active_act_uuid(&seasons), "");
    }
}

/// What the cache file holds: the parsed content plus the raw seasons list,
/// so the active Act is recomputed on read rather than frozen at save time.
#[derive(Serialize)]
struct DiskCacheRef<'a> {
    content: &'a Content,
    seasons: &'a Value,
}

#[derive(Deserialize)]
struct DiskCache {
    content: Content,
    #[serde(default)]
    seasons: Value,
}

fn decode_cache(bytes: &[u8]) -> Option<Content> {
    let cache: DiskCache = serde_json::from_slice(bytes).ok()?;
    let mut content = cache.content;
    if content.tiers.is_empty() {
        return None;
    }
    let act = active_act_uuid(&cache.seasons);
    if !act.is_empty() {
        content.current_season = act;
    }
    let acts = act_windows(&cache.seasons);
    if !acts.is_empty() {
        content.acts = acts;
    }
    Some(content)
}

/// Every Act in valorant-api's /seasons with a usable time window.
fn act_windows(seasons_json: &Value) -> Vec<ActWindow> {
    let Some(arr) = seasons_json["data"].as_array() else { return Vec::new() };
    arr.iter()
        .filter(|s| !s["parentUuid"].is_null())
        .filter_map(|s| {
            let uuid = s["uuid"].as_str()?.to_lowercase();
            let start = s["startTime"].as_str().and_then(iso8601_to_epoch)?;
            let end = s["endTime"].as_str().and_then(iso8601_to_epoch)?;
            (end > start && start >= 0).then(|| ActWindow {
                uuid,
                start_ms: start as u64 * 1000,
                end_ms: end as u64 * 1000,
            })
        })
        .collect()
}

fn load_from_disk() -> Option<Content> {
    decode_cache(&std::fs::read(cache_path()).ok()?)
}

fn save_to_disk(content: &Content, seasons: &Value) {
    let path = cache_path();
    let Ok(bytes) = serde_json::to_vec(&DiskCacheRef { content, seasons }) else {
        return;
    };
    let _ = crate::fsutil::write_atomic(&path, &bytes);
}
