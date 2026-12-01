/// Pure parsers for Riot API responses.
/// Ported from backend/riot_api.py — these are unit-testable with no network.
use serde_json::Value;

use crate::models::PlayerStats;

// ── Rank reconstruction from competitiveupdates ───────────────────────────
// Riot's /mmr/v1/players/{puuid} is dead (404). We reconstruct rank from
// the competitiveupdates endpoint.

#[derive(Debug, Clone, Default)]
pub struct ParsedRank {
    pub tier: i32,
    pub rr: i32,
    pub wins: i32,
    pub peak_tier: i32,
}

pub fn parse_rank_from_updates(payload: &Value, current_season: &str) -> ParsedRank {
    let matches = match payload.get("Matches").and_then(|m| m.as_array()) {
        Some(m) => m,
        None => return ParsedRank::default(),
    };

    let mut tier = 0i32;
    let mut rr = 0i32;
    let mut wins = 0i32;
    let mut peak_tier = 0i32;
    let mut got_current = false;

    for m in matches.iter() {
        let season = m.get("SeasonID").and_then(|s| s.as_str()).unwrap_or("");
        let cur_t = m.get("TierAfterUpdate").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let cur_rr = m.get("RankedRatingAfterUpdate").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let rr_before = m.get("RankedRatingBeforeUpdate").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        // A win is a positive RR delta. Prefer Riot's RankedRatingEarned (signed,
        // correct across tier promotions/demotions); fall back to after-before.
        // CompetitiveMovement is unreliable (MOVEMENT_UNKNOWN at Immortal+).
        let earned = m.get("RankedRatingEarned").and_then(|v| v.as_i64())
            .map(|v| v as i32)
            .unwrap_or(cur_rr - rr_before);
        let won = earned > 0;

        // Most recent match overall = current standing. Take it unconditionally;
        // the season guard was dropping valid current rank when SeasonID format
        // didn't match the content service's season id.
        if !got_current {
            tier = cur_t;
            rr = cur_rr;
            got_current = true;
        }
        if cur_t > peak_tier {
            peak_tier = cur_t;
        }
        if season == current_season || current_season.is_empty() {
            if won { wins += 1; }
        }
    }

    ParsedRank { tier, rr, wins, peak_tier }
}

// ── competitiveupdates rows ───────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct CompUpdateRow {
    pub match_id: String,
    pub tier: i32,
    pub rr_after: i32,
    pub rr_change: i32,
    pub elo: i32,
    pub map: String,
    pub date_ms: u64,
    /// The Act the game was played in (lowercase UUID, as valorant-api uses).
    pub season_id: String,
}

pub fn parse_competitive_updates(payload: &Value) -> Vec<CompUpdateRow> {
    let matches = match payload.get("Matches").and_then(|m| m.as_array()) {
        Some(m) => m,
        None => return vec![],
    };
    matches.iter().filter_map(|m| {
        let match_id = m.get("MatchID")?.as_str()?.to_string();
        if match_id.is_empty() { return None; }
        let tier = m.get("TierAfterUpdate").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let rr_after = m.get("RankedRatingAfterUpdate").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let rr_before = m.get("RankedRatingBeforeUpdate").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let rr_change = m.get("RankedRatingEarned").and_then(|v| v.as_i64())
            .map(|v| v as i32)
            .unwrap_or(rr_after - rr_before);
        let elo = tier * 100 + rr_after;
        let map = m.get("MapID").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let date_ms = m.get("MatchStartTime").and_then(|v| v.as_u64()).unwrap_or(0);
        let season_id = m.get("SeasonID").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
        Some(CompUpdateRow { match_id, tier, rr_after, rr_change, elo, map, date_ms, season_id })
    }).collect()
}

// ── Name service ──────────────────────────────────────────────────────────

pub fn parse_name_service(data: &[Value]) -> Vec<(String, String)> {
    data.iter().filter_map(|p| {
        let puuid = p.get("Subject")?.as_str()?.to_string();
        let name = p.get("GameName").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let tag = p.get("TagLine").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let display = if tag.is_empty() { name.clone() } else { format!("{}#{}", name, tag) };
        Some((puuid, display))
    }).collect()
}

// ── Pregame / coregame ────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct RawPlayer {
    pub puuid: String,
    pub team: String,
    pub agent: String,
    pub incognito: bool,
    pub level: i32,
    pub hide_level: bool,
    pub tier: i32,
}

#[derive(Debug, Clone)]
pub struct ParsedMatch {
    pub map: String,
    pub players: Vec<RawPlayer>,
}

pub fn parse_pregame_match(data: &Value) -> ParsedMatch {
    let map = data.get("MapID").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let ally_team = data.get("AllyTeam");
    let allies = ally_team
        .and_then(|t| t.get("Players"))
        .and_then(|p| p.as_array());
    // Agent select shows only our own side; its real colour is in TeamID.
    let side = ally_team
        .and_then(|t| t.get("TeamID"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Blue")
        .to_string();
    let mut players = vec![];
    if let Some(arr) = allies {
        for p in arr {
            let puuid = p.get("Subject").and_then(|v| v.as_str()).unwrap_or("");
            if puuid.is_empty() {
                continue; // an empty slot, not a player
            }
            players.push(RawPlayer {
                puuid: puuid.to_string(),
                team: side.clone(),
                agent: p.get("CharacterID").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                incognito: p.get("Incognito").and_then(|v| v.as_bool()).unwrap_or(false),
                level: p.get("PlayerIdentity").and_then(|id| id.get("AccountLevel"))
                    .and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                hide_level: p.get("PlayerIdentity").and_then(|id| id.get("HideAccountLevel"))
                    .and_then(|v| v.as_bool()).unwrap_or(false),
                tier: p.get("SeasonalBadgeInfo").and_then(|b| b.get("Rank"))
                    .and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            });
        }
    }
    ParsedMatch { map, players }
}

pub fn parse_coregame_match(data: &Value) -> ParsedMatch {
    let map = data.get("MapID").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let players_arr = data.get("Players").and_then(|p| p.as_array());
    let mut players = vec![];
    if let Some(arr) = players_arr {
        for p in arr {
            let puuid = p.get("Subject").and_then(|v| v.as_str()).unwrap_or("");
            if puuid.is_empty() {
                continue;
            }
            let team = p.get("TeamID").and_then(|v| v.as_str()).unwrap_or("").to_string();
            players.push(RawPlayer {
                puuid: puuid.to_string(),
                team,
                agent: p.get("CharacterID").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                incognito: p.get("Incognito").and_then(|v| v.as_bool()).unwrap_or(false),
                level: p.get("PlayerIdentity").and_then(|id| id.get("AccountLevel"))
                    .and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                hide_level: p.get("PlayerIdentity").and_then(|id| id.get("HideAccountLevel"))
                    .and_then(|v| v.as_bool()).unwrap_or(false),
                tier: 0, // not available in coregame
            });
        }
    }
    ParsedMatch { map, players }
}

// ── Match details stats ───────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct PlayerStatLine {
    pub kills: f64,
    pub deaths: f64,
    pub assists: f64,
    pub score: f64,
    pub damage: f64,
    pub headshots: i32,
    pub bodyshots: i32,
    pub legshots: i32,
    pub won: bool,
    pub party_id: String,
}

pub fn extract_all_match_stats(data: &Value) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    let players = match data.get("players").and_then(|p| p.as_array()) {
        Some(p) => p,
        None => return out,
    };
    let teams = data.get("teams").and_then(|t| t.as_array());
    // Draw = no team flagged won and both teams have equal (non-zero) rounds.
    let is_draw = teams.map(|t| {
        let no_winner = !t.iter().any(|tm| tm.get("won").and_then(|v| v.as_bool()).unwrap_or(false));
        let r: Vec<i64> = t.iter().map(|tm| tm.get("roundsWon").and_then(|v| v.as_i64()).unwrap_or(0)).collect();
        no_winner && r.len() == 2 && r[0] == r[1] && r[0] > 0
    }).unwrap_or(false);
    let winning_team = teams.and_then(|t| {
        // Primary: explicit won=true flag
        let by_flag = t.iter().find_map(|team| {
            if team.get("won").and_then(|v| v.as_bool()).unwrap_or(false) {
                team.get("teamId").and_then(|v| v.as_str()).map(|s| s.to_string())
            } else { None }
        });
        if by_flag.is_some() { return by_flag; }
        // Fallback: the team with strictly the most roundsWon. A tie (a draw,
        // or both counts missing) has no winner; `max_by_key` would otherwise
        // pick one of the tied teams and count the draw as its win.
        let rounds = |team: &Value| team.get("roundsWon").and_then(|v| v.as_i64()).unwrap_or(0);
        let best = t.iter().map(rounds).max()?;
        let mut leaders = t.iter().filter(|team| rounds(team) == best);
        let leader = leaders.next()?;
        if leaders.next().is_some() || best == 0 {
            return None;
        }
        leader.get("teamId").and_then(|v| v.as_str()).map(|s| s.to_string())
    }).unwrap_or_default();

    // ACS source: roundResults[i].playerStats[j].score summed across all rounds.
    // This is the per-round combat score (~50-500 per round) and is the correct
    // source for ACS. players[i].stats.score is a different larger metric.
    // ACS divisor: roundResults.len() = total rounds in the match, NOT
    // stats.roundsPlayed which only counts rounds the player was alive (~half).
    // Tuple: (damage, headshots, bodyshots, legshots, combat_score)
    let mut shot_agg: std::collections::HashMap<String, (f64, i64, i64, i64, f64)> = std::collections::HashMap::new();
    // total_match_rounds = number of rounds actually played, from the length of
    // roundResults. This is reliable for COMPLETED matches (which is all this
    // function ever parses: recent match-details + deep-pull games). Guard against
    // a truncated/partial payload with a small floor — a real comp game is never
    // under ~5 rounds; anything smaller stores 0 and is skipped by aggregate_stats.
    let round_count = data.get("roundResults").and_then(|r| r.as_array())
        .map(|r| r.len()).unwrap_or(0);
    let total_match_rounds = if round_count >= 5 { round_count as f64 } else { 0.0 };
    if let Some(rounds) = data.get("roundResults").and_then(|r| r.as_array()) {
        for round in rounds {
            let pstats = match round.get("playerStats").and_then(|p| p.as_array()) {
                Some(p) => p,
                None => continue,
            };
            for ps in pstats {
                let subject = match ps.get("subject").and_then(|v| v.as_str()) {
                    Some(s) if !s.is_empty() => s.to_string(),
                    _ => continue,
                };
                let e = shot_agg.entry(subject).or_insert((0.0, 0, 0, 0, 0.0));
                e.4 += ps.get("score").and_then(|v| v.as_f64()).unwrap_or(0.0);
                if let Some(dmgs) = ps.get("damage").and_then(|d| d.as_array()) {
                    for d in dmgs {
                        e.0 += d.get("damage").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        e.1 += d.get("headshots").and_then(|v| v.as_i64()).unwrap_or(0);
                        e.2 += d.get("bodyshots").and_then(|v| v.as_i64()).unwrap_or(0);
                        e.3 += d.get("legshots").and_then(|v| v.as_i64()).unwrap_or(0);
                    }
                }
            }
        }
    }

    for p in players {
        let puuid = match p.get("subject").and_then(|v| v.as_str()) {
            Some(s) => s.to_string(),
            None => continue,
        };
        let team_id = p.get("teamId").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let won = !winning_team.is_empty() && team_id == winning_team;
        let stats = p.get("stats");
        let kills = stats.and_then(|s| s.get("kills")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let deaths = stats.and_then(|s| s.get("deaths")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let assists = stats.and_then(|s| s.get("assists")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        // Score, damage, and shots all come from roundResults aggregation above —
        // players[i].stats.score is a different (smaller) metric, not combat score.
        let agg = shot_agg.get(&puuid).copied().unwrap_or((0.0, 0, 0, 0, 0.0));
        let stats_score = stats.and_then(|s| s.get("score")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        // roundResults combat score is the correct ACS source; fall back to stats.score only
        // if roundResults had no data for this player.
        let score = if agg.4 > 0.0 { agg.4 } else { stats_score };
        let damage = if agg.0 > 0.0 {
            agg.0
        } else {
            p.get("roundDamage").and_then(|d| d.as_array())
                .map(|arr| arr.iter()
                    .map(|r| r.get("damage").and_then(|v| v.as_f64()).unwrap_or(0.0))
                    .sum::<f64>())
                .unwrap_or(0.0)
        };
        let hs = agg.1 as i32;
        let bs = agg.2 as i32;
        let ls = agg.3 as i32;
        let party_id = p.get("partyId").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let agent = p.get("characterId").and_then(|v| v.as_str()).unwrap_or("").to_string();
            // Use total match rounds (roundResults.len()) not stats.roundsPlayed —
        // roundsPlayed counts rounds the player was alive, not total rounds in the match.
        out.insert(puuid, serde_json::json!({
            "kills": kills, "deaths": deaths, "assists": assists,
            "score": score, "damage": damage, "rounds": total_match_rounds,
            "headshots": hs, "bodyshots": bs, "legshots": ls,
            "won": won, "draw": is_draw, "party": party_id, "agent": agent,
            "team": team_id,
        }));
    }
    out
}

pub fn aggregate_stats(rows: &[Option<serde_json::Value>]) -> Option<PlayerStats> {
    let valid: Vec<&serde_json::Value> = rows.iter().filter_map(|r| r.as_ref()).collect();
    if valid.is_empty() { return None; }
    let n = valid.len() as f64;

    let kills: f64 = valid.iter().map(|r| r["kills"].as_f64().unwrap_or(0.0)).sum();
    let deaths: f64 = valid.iter().map(|r| r["deaths"].as_f64().unwrap_or(0.0)).sum();
    let assists: f64 = valid.iter().map(|r| r["assists"].as_f64().unwrap_or(0.0)).sum();
    let hs: f64 = valid.iter().map(|r| r["headshots"].as_f64().unwrap_or(0.0)).sum();
    let bs: f64 = valid.iter().map(|r| r["bodyshots"].as_f64().unwrap_or(0.0)).sum();
    let ls: f64 = valid.iter().map(|r| r["legshots"].as_f64().unwrap_or(0.0)).sum();
    // A draw is never a win. Games stored before the draw fix can carry both
    // won=true and draw=true; counting only won && !draw heals them in place.
    let wins: f64 = valid.iter().map(|r| {
        let won = r["won"].as_bool().unwrap_or(false);
        let draw = r["draw"].as_bool().unwrap_or(false);
        if won && !draw { 1.0 } else { 0.0 }
    }).sum();

    // ACS/ADR are per-round rates, so they may ONLY sum score/damage over games
    // whose round count is known. A game stored with rounds==0 (unreliable source)
    // contributes score but no rounds — including it inflates the rate. Sum score,
    // damage and rounds together over the SAME rounds>0 subset so they stay matched.
    let mut rr_score = 0.0;
    let mut rr_damage = 0.0;
    let mut rr_rounds = 0.0;
    for r in &valid {
        let rd = r["rounds"].as_f64().unwrap_or(0.0);
        if rd > 0.0 {
            rr_rounds += rd;
            rr_score += r["score"].as_f64().unwrap_or(0.0);
            rr_damage += r["damage"].as_f64().unwrap_or(0.0);
        }
    }
    // Fallback only when NO game has a round count: approximate ~24 rounds/game
    // over all games (keeps a sensible number rather than dividing by zero).
    let (acs, adr) = if rr_rounds > 0.0 {
        (rr_score / rr_rounds, rr_damage / rr_rounds)
    } else {
        let score: f64 = valid.iter().map(|r| r["score"].as_f64().unwrap_or(0.0)).sum();
        let damage: f64 = valid.iter().map(|r| r["damage"].as_f64().unwrap_or(0.0)).sum();
        let tr = n * 24.0;
        (score / tr, damage / tr)
    };

    let kda = if deaths > 0.0 { (kills + assists) / deaths } else { kills + assists };
    let total_shots = hs + bs + ls;
    let hs_pct = if total_shots > 0.0 { (hs / total_shots * 100.0).round() as i32 } else { 0 };
    let winrate = ((wins / n) * 100.0).round() as i32;

    Some(PlayerStats {
        kda: Some((kda * 100.0).round() / 100.0),
        acs: Some(acs.round() as i32),
        adr: Some(adr.round() as i32),
        hs: Some(hs_pct),
        winrate: Some(winrate),
        games: valid.len() as i32,
        avg_k: (kills / n * 10.0).round() / 10.0,
        avg_d: (deaths / n * 10.0).round() / 10.0,
        avg_a: (assists / n * 10.0).round() / 10.0,
    })
}

pub fn extract_own_game(data: &Value, puuid: &str) -> Option<serde_json::Value> {
    let stats = extract_all_match_stats(data);
    stats.get(puuid).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_rank_empty_payload() {
        let r = parse_rank_from_updates(&json!({}), "act1");
        assert_eq!(r.tier, 0);
    }

    #[test]
    fn parse_rank_extracts_tier() {
        let payload = json!({
            "Matches": [{
                "MatchID": "abc", "SeasonID": "act1",
                "TierAfterUpdate": 21, "RankedRatingAfterUpdate": 65,
                "RankedRatingBeforeUpdate": 45,
                "CompetitiveMovement": "MOVEMENT_UP"
            }]
        });
        let r = parse_rank_from_updates(&payload, "act1");
        assert_eq!(r.tier, 21);
        assert_eq!(r.rr, 65);
    }

    #[test]
    fn wins_counted_from_ranked_rating_earned() {
        // Two games in the current act: one win (+18), one loss (-15); plus a win
        // in another season that must NOT be counted.
        let payload = json!({
            "Matches": [
                { "MatchID": "m1", "SeasonID": "act-now",
                  "TierAfterUpdate": 12, "RankedRatingAfterUpdate": 30,
                  "RankedRatingEarned": 18 },
                { "MatchID": "m2", "SeasonID": "act-now",
                  "TierAfterUpdate": 12, "RankedRatingAfterUpdate": 12,
                  "RankedRatingEarned": -15 },
                { "MatchID": "m3", "SeasonID": "act-old",
                  "TierAfterUpdate": 11, "RankedRatingAfterUpdate": 80,
                  "RankedRatingEarned": 20 },
            ]
        });
        let r = parse_rank_from_updates(&payload, "act-now");
        assert_eq!(r.wins, 1, "only the current-act win should count");
        // Current standing = most-recent match (m1).
        assert_eq!(r.tier, 12);
        assert_eq!(r.rr, 30);
    }

    #[test]
    fn wins_win_on_tier_promotion_boundary() {
        // A promotion win: RR drops (98 -> 12 in next tier) but RankedRatingEarned
        // is positive. after-before would wrongly read as a loss.
        let payload = json!({
            "Matches": [{ "MatchID": "m1", "SeasonID": "s",
                "TierAfterUpdate": 13, "RankedRatingBeforeUpdate": 98,
                "RankedRatingAfterUpdate": 12, "RankedRatingEarned": 14 }]
        });
        let r = parse_rank_from_updates(&payload, "s");
        assert_eq!(r.wins, 1);
    }

    #[test]
    fn parse_competitive_updates_extracts_rows() {
        let payload = json!({
            "Matches": [{
                "MatchID": "abc123",
                "TierAfterUpdate": 18,
                "RankedRatingAfterUpdate": 40,
                "RankedRatingBeforeUpdate": 15,
                "MapID": "/Game/Maps/Ascent",
                "MatchStartTime": 1700000000000u64,
                "SeasonID": "4F0864E2-40AF-28A4-DE2C-0E9E64E75F23"
            }]
        });
        let rows = parse_competitive_updates(&payload);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].match_id, "abc123");
        assert_eq!(rows[0].rr_change, 25);
        // The game's own act, lowercased to match valorant-api's UUIDs.
        assert_eq!(rows[0].season_id, "4f0864e2-40af-28a4-de2c-0e9e64e75f23");
    }

    #[test]
    fn parse_name_service_extracts_names() {
        let data = vec![json!({
            "Subject": "puuid-1",
            "GameName": "TenZ",
            "TagLine": "0505"
        })];
        let names = parse_name_service(&data);
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].0, "puuid-1");
        assert_eq!(names[0].1, "TenZ#0505");
    }

    #[test]
    fn aggregate_stats_basic() {
        let rows = vec![
            Some(json!({ "kills": 20.0, "deaths": 15.0, "assists": 5.0,
                         "score": 5000.0, "damage": 3000.0,
                         "headshots": 10, "bodyshots": 30, "legshots": 5, "won": true })),
            Some(json!({ "kills": 15.0, "deaths": 18.0, "assists": 8.0,
                         "score": 4200.0, "damage": 2800.0,
                         "headshots": 8, "bodyshots": 25, "legshots": 4, "won": false })),
        ];
        let s = aggregate_stats(&rows).expect("should have stats");
        assert!(s.kda.unwrap() > 0.0);
        assert!(s.acs.unwrap() > 0);
        assert_eq!(s.winrate, Some(50));
    }

    #[test]
    fn aggregate_stats_excludes_zero_round_games_from_acs() {
        let rows = vec![
            // Real game: 3000 combat score over 20 rounds = 150 ACS.
            Some(json!({ "kills": 15.0, "deaths": 15.0, "assists": 5.0,
                         "score": 3000.0, "damage": 2800.0, "rounds": 20.0,
                         "headshots": 5, "bodyshots": 20, "legshots": 2, "won": true })),
            // Garbage game: rounds==0 with a big score — must NOT inflate ACS/ADR.
            Some(json!({ "kills": 17.0, "deaths": 10.0, "assists": 4.0,
                         "score": 4298.0, "damage": 3500.0, "rounds": 0.0,
                         "headshots": 6, "bodyshots": 18, "legshots": 0, "won": false })),
        ];
        let s = aggregate_stats(&rows).expect("stats");
        // ACS = 3000/20 = 150 (only the rounds>0 game), NOT (3000+4298)/20 = 364.9.
        assert_eq!(s.acs, Some(150));
        assert_eq!(s.adr, Some(140)); // 2800/20
        // KDA / winrate still use both games.
        assert_eq!(s.winrate, Some(50));
    }
}

#[cfg(test)]
mod match_stats_tests {
    use super::*;
    use serde_json::{json, Value};

    /// A match-details payload: player "a" on Blue, "b" on Red, `rounds`
    /// rounds where each player scores 200 and deals one 100-damage hit
    /// (a: 1 headshot, b: 1 bodyshot).
    fn details(rounds: usize, teams: Value) -> Value {
        let round = json!({ "playerStats": [
            { "subject": "a", "score": 200,
              "damage": [{ "damage": 100, "headshots": 1, "bodyshots": 0, "legshots": 0 }] },
            { "subject": "b", "score": 200,
              "damage": [{ "damage": 100, "headshots": 0, "bodyshots": 1, "legshots": 0 }] },
        ]});
        json!({
            "players": [
                { "subject": "a", "teamId": "Blue", "partyId": "p-a", "characterId": "agent-a",
                  "stats": { "kills": 20, "deaths": 10, "assists": 5, "score": 9999 } },
                { "subject": "b", "teamId": "Red", "partyId": "p-b", "characterId": "agent-b",
                  "stats": { "kills": 10, "deaths": 20, "assists": 2, "score": 9999 } },
            ],
            "teams": teams,
            "roundResults": vec![round; rounds],
        })
    }

    fn flagged_blue_win() -> Value {
        json!([{ "teamId": "Blue", "won": true, "roundsWon": 13 },
               { "teamId": "Red", "won": false, "roundsWon": 7 }])
    }

    #[test]
    fn combat_score_damage_and_shots_come_from_round_results() {
        let m = extract_all_match_stats(&details(20, flagged_blue_win()));
        let a = &m["a"];
        // Per-round combat score summed, not players[].stats.score.
        assert_eq!(a["score"], 4000.0);
        assert_eq!(a["damage"], 2000.0);
        assert_eq!(a["headshots"], 20);
        // Rounds are the match's rounds, so ACS = 4000 / 20 = 200.
        assert_eq!(a["rounds"], 20.0);
        // What the scoreboard and party detection read.
        assert_eq!(a["team"], "Blue");
        assert_eq!(a["party"], "p-a");
        assert_eq!(a["agent"], "agent-a");
        assert_eq!(a["won"], true);
        assert_eq!(m["b"]["won"], false);
    }

    #[test]
    fn a_truncated_payload_stores_no_round_count() {
        // Fewer than five rounds is not a real competitive game; storing the
        // count would inflate ACS later (the old profile bug).
        let m = extract_all_match_stats(&details(3, flagged_blue_win()));
        assert_eq!(m["a"]["rounds"], 0.0);
    }

    #[test]
    fn without_a_flag_the_team_with_more_rounds_wins() {
        let teams = json!([{ "teamId": "Blue", "roundsWon": 13 },
                           { "teamId": "Red", "roundsWon": 9 }]);
        let m = extract_all_match_stats(&details(22, teams));
        assert_eq!(m["a"]["won"], true);
        assert_eq!(m["b"]["won"], false);
        assert_eq!(m["a"]["draw"], false);
    }

    #[test]
    fn a_draw_is_nobodys_win() {
        // Equal rounds and no flag: both sides drew. Previously the fallback
        // still picked one tied team as the winner, so the draw was stored as
        // won=true AND draw=true and counted as a win in the win rate.
        let teams = json!([{ "teamId": "Blue", "roundsWon": 12 },
                           { "teamId": "Red", "roundsWon": 12 }]);
        let m = extract_all_match_stats(&details(24, teams));
        for p in ["a", "b"] {
            assert_eq!(m[p]["draw"], true, "{p}");
            assert_eq!(m[p]["won"], false, "{p} was credited with a win");
        }
    }

    #[test]
    fn a_stored_draw_marked_as_won_does_not_count_as_a_win() {
        // The shape older stores hold for a draw.
        let rows = vec![
            Some(json!({ "kills": 10, "deaths": 10, "won": true, "draw": true, "rounds": 24, "score": 4800 })),
            Some(json!({ "kills": 10, "deaths": 10, "won": true, "draw": false, "rounds": 24, "score": 4800 })),
        ];
        assert_eq!(aggregate_stats(&rows).unwrap().winrate, Some(50));
    }

    #[test]
    fn missing_round_counts_crown_no_winner() {
        let teams = json!([{ "teamId": "Blue" }, { "teamId": "Red" }]);
        let m = extract_all_match_stats(&details(20, teams));
        assert_eq!(m["a"]["won"], false);
        assert_eq!(m["b"]["won"], false);
    }

    #[test]
    fn round_damage_is_the_fallback_when_round_results_have_none() {
        let mut d = details(0, flagged_blue_win());
        d["players"][0]["roundDamage"] = json!([{ "damage": 150 }, { "damage": 50 }]);
        let m = extract_all_match_stats(&d);
        assert_eq!(m["a"]["damage"], 200.0);
        // And the combat score falls back to stats.score.
        assert_eq!(m["a"]["score"], 9999.0);
    }
}

#[cfg(test)]
mod live_match_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pregame_reads_our_side_and_skips_empty_slots() {
        let data = json!({
            "MapID": "/Game/Maps/Ascent/Ascent",
            "AllyTeam": { "TeamID": "Red", "Players": [
                { "Subject": "p1", "CharacterID": "agent-1", "Incognito": true,
                  "PlayerIdentity": { "AccountLevel": 120, "HideAccountLevel": true },
                  "SeasonalBadgeInfo": { "Rank": 15 } },
                { "Subject": "", "CharacterID": "" }
            ]}
        });
        let m = parse_pregame_match(&data);
        assert_eq!(m.players.len(), 1, "an empty slot became a player");
        let p = &m.players[0];
        assert_eq!(p.team, "Red");
        assert_eq!(p.agent, "agent-1");
        assert!(p.incognito && p.hide_level);
        assert_eq!((p.level, p.tier), (120, 15));
    }

    #[test]
    fn pregame_without_a_team_id_falls_back_to_blue() {
        let data = json!({ "AllyTeam": { "Players": [{ "Subject": "p1" }] } });
        assert_eq!(parse_pregame_match(&data).players[0].team, "Blue");
    }

    #[test]
    fn coregame_keeps_both_teams_and_skips_empty_slots() {
        let data = json!({ "MapID": "m", "Players": [
            { "Subject": "a", "TeamID": "Blue", "CharacterID": "x" },
            { "Subject": "b", "TeamID": "Red", "CharacterID": "y" },
            { "Subject": "", "TeamID": "Red" }
        ]});
        let m = parse_coregame_match(&data);
        let teams: Vec<(&str, &str)> = m.players.iter().map(|p| (p.puuid.as_str(), p.team.as_str())).collect();
        assert_eq!(teams, vec![("a", "Blue"), ("b", "Red")]);
    }
}
