/// Persistent per-account lifetime stats store.
/// Mirrors backend/profile_store.py — stores one JSON record per match.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::models::PlayerStats;

#[derive(Debug, Serialize, Deserialize, Default)]
struct StoreData {
    #[serde(default)]
    matches: HashMap<String, Value>,   // match_id -> statline
    #[serde(default)]
    skipped: HashSet<String>,
    #[serde(default)]
    scanned: i32,
}

pub struct ProfileStore {
    pub puuid: String,
    path: PathBuf,
    data: StoreData,
}

impl ProfileStore {
    pub fn open(dir: &Path, puuid: &str) -> Self {
        let path = dir.join(format!("{puuid}.json"));
        let data = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(d) => d,
                Err(e) => {
                    // An unreadable store must not be silently replaced by an
                    // empty one: the next save would erase the whole history,
                    // much of which Riot no longer serves. Set it aside first.
                    let backup = path.with_extension(format!("corrupt-{}.json", unix_secs()));
                    tracing::warn!("profile store unreadable ({e}); kept as {}", backup.display());
                    let _ = std::fs::rename(&path, &backup);
                    StoreData::default()
                }
            },
            Err(_) => StoreData::default(),
        };
        Self { puuid: puuid.to_string(), path, data }
    }

    /// Writes to a temporary file and renames it over the store, so a crash
    /// or kill mid-write leaves the previous version intact.
    pub fn save(&self) {
        if let Ok(text) = serde_json::to_string(&self.data) {
            let _ = crate::fsutil::write_atomic(&self.path, text.as_bytes());
        }
    }

    pub fn add(&mut self, match_id: &str, rec: Value) {
        self.data.matches.insert(match_id.to_string(), rec);
    }

    /// Fills in `won`/`draw` for a stored game that predates the draw flag,
    /// from a freshly parsed row that knows both teams' rounds. Only records
    /// without a `draw` field are touched, so a settled result never changes.
    /// Returns whether the record was updated.
    pub fn heal_result(&mut self, match_id: &str, fresh: &serde_json::Map<String, Value>) -> bool {
        let Some(rec) = self.data.matches.get_mut(match_id).and_then(|v| v.as_object_mut()) else {
            return false;
        };
        if rec.contains_key("draw") {
            return false;
        }
        let (Some(won), Some(draw)) = (fresh.get("won").cloned(), fresh.get("draw").cloned()) else {
            return false;
        };
        rec.insert("won".into(), won);
        rec.insert("draw".into(), draw);
        true
    }

    pub fn known_ids(&self) -> HashSet<String> {
        self.data.matches.keys().cloned().collect()
    }

    pub fn record(&self, match_id: &str) -> Option<&Value> {
        self.data.matches.get(match_id)
    }

    pub fn skipped_ids(&self) -> HashSet<String> {
        self.data.skipped.clone()
    }

    pub fn mark_skipped(&mut self, match_id: &str) {
        self.data.skipped.insert(match_id.to_string());
    }

    pub fn count(&self) -> i32 {
        self.data.matches.len() as i32
    }

    pub fn scanned(&self) -> i32 { self.data.scanned }
    pub fn set_scanned(&mut self, n: i32) { self.data.scanned = n; }

    pub fn delete_oldest(&mut self, n: usize) -> i32 {
        // Sort by start time and remove the oldest n
        let mut entries: Vec<(u64, String)> = self.data.matches.iter()
            .map(|(id, v)| (start_ms_of(v), id.clone()))
            .collect();
        entries.sort_by_key(|(ms, _)| *ms);
        let to_delete: Vec<String> = entries.into_iter().take(n).map(|(_, id)| id).collect();
        let removed = to_delete.len() as i32;
        for id in to_delete { self.data.matches.remove(&id); }
        removed
    }

    pub fn oldest_ms(&self) -> u64 {
        self.data.matches.values()
            .map(start_ms_of)
            .filter(|&ms| ms > 0)
            .min()
            .unwrap_or(0)
    }

    pub fn newest_ms(&self) -> u64 {
        self.data.matches.values()
            .map(start_ms_of)
            .max()
            .unwrap_or(0)
    }

    /// Aggregate stats over all stored games (season="" = lifetime).
    ///
    /// With the Act's time window, a game belongs to the Act it was *played*
    /// in, judged by its start time. Older Riot pulls tagged every game with
    /// the Act current at pull time, so the stored tag is only trusted when the
    /// start time or the window is unknown.
    pub fn aggregate(&self, season: &str, window: Option<(u64, u64)>) -> AggResult {
        let rows: Vec<&Value> = self.data.matches.values()
            .filter(|v| in_act(v, season, window))
            .collect();

        let n = rows.len();
        if n == 0 {
            return AggResult { agg: None, games: 0 };
        }

        let agg_vals: Vec<Option<Value>> = rows.iter().map(|r| Some((*r).clone())).collect();
        let refs: Vec<Option<Value>> = agg_vals;
        let ref_refs: Vec<Option<serde_json::Value>> = refs;

        // Use the same aggregation logic as parse.rs
        use crate::riot::parse::aggregate_stats;
        let agg = aggregate_stats(&ref_refs);

        AggResult { agg, games: n as i32 }
    }
}

pub struct AggResult {
    pub agg: Option<PlayerStats>,
    pub games: i32,
}

pub fn profile_store_dir() -> PathBuf {
    let base = std::env::var("APPDATA").map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("ValoRecon").join("profile")
}

/// When a stored game started, in epoch ms. Games pulled from HenrikDev
/// before the fix carry `start_ms: 0` and only an ISO `started_at`; reading
/// that instead heals them without a re-pull. 0 when neither is known.
fn start_ms_of(v: &Value) -> u64 {
    match v.get("start_ms").and_then(|v| v.as_u64()) {
        Some(ms) if ms > 0 => ms,
        _ => v
            .get("started_at")
            .and_then(|s| s.as_str())
            .and_then(crate::riot::content::iso8601_to_epoch)
            .map(|s| (s.max(0) as u64) * 1000)
            .unwrap_or(0),
    }
}

/// Whether a stored game counts for `season` ("" = every game).
fn in_act(v: &Value, season: &str, window: Option<(u64, u64)>) -> bool {
    if season.is_empty() {
        return true;
    }
    let start = start_ms_of(v);
    match window {
        Some((from, to)) if start > 0 => start >= from && start < to,
        _ => v
            .get("season")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .eq_ignore_ascii_case(season),
    }
}

fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("valorecon-test-{name}-{}", unix_secs()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_saved_store_reopens_with_its_matches() {
        let dir = temp_dir("roundtrip");
        let mut s = ProfileStore::open(&dir, "p1");
        s.add("m1", json!({ "kills": 20, "start_ms": 1 }));
        s.save();
        let again = ProfileStore::open(&dir, "p1");
        assert_eq!(again.count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn henrik_games_without_start_ms_are_ordered_by_started_at() {
        let dir = temp_dir("order");
        let mut s = ProfileStore::open(&dir, "p1");
        // An older Riot game (mid-2025), and a newer Henrik game stored the
        // old way: start_ms 0 plus an ISO timestamp.
        s.add("riot", json!({ "start_ms": 1_754_000_000_000u64 }));
        s.add("henrik", json!({ "start_ms": 0, "started_at": "2026-08-06T15:53:21.843Z" }));

        // The oldest is the Riot game, not the Henrik one "from 1970".
        assert_eq!(s.oldest_ms(), 1_754_000_000_000);
        assert_eq!(s.delete_oldest(1), 1);
        assert!(s.record("henrik").is_some(), "the newer Henrik game was trimmed first");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn act_stats_follow_when_a_game_was_played_not_its_stored_tag() {
        let dir = temp_dir("acts");
        let mut s = ProfileStore::open(&dir, "p1");
        let act_v = (1_000_000u64, 2_000_000u64);
        // Played in act V but tagged with act VI by an old pull.
        s.add("old", json!({ "season": "act-vi", "start_ms": 1_500_000u64, "kills": 1, "deaths": 1 }));
        // Played in act VI and tagged so.
        s.add("new", json!({ "season": "act-vi", "start_ms": 2_500_000u64, "kills": 1, "deaths": 1 }));
        // No start time: only the tag can decide.
        s.add("bare", json!({ "season": "act-v", "kills": 1, "deaths": 1 }));

        assert_eq!(s.aggregate("act-v", Some(act_v)).games, 2, "old + bare belong to act V");
        assert_eq!(s.aggregate("act-vi", Some((2_000_000, 3_000_000))).games, 1);
        // Without a window the stored tags rule, as before.
        assert_eq!(s.aggregate("act-vi", None).games, 2);
        assert_eq!(s.aggregate("", None).games, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn heal_result_fixes_only_games_without_a_draw_flag() {
        let dir = temp_dir("heal");
        let mut s = ProfileStore::open(&dir, "p1");
        // A 14-14 draw stored before the flag existed: reads as a loss.
        s.add("old", json!({ "won": false, "rounds": 28 }));
        // A settled game must never be rewritten.
        s.add("settled", json!({ "won": true, "draw": false, "rounds": 24 }));

        let fresh = |won: bool, draw: bool| {
            let mut m = serde_json::Map::new();
            m.insert("won".into(), won.into());
            m.insert("draw".into(), draw.into());
            m
        };
        assert!(s.heal_result("old", &fresh(false, true)));
        assert_eq!(s.record("old").unwrap()["draw"], true);
        assert!(!s.heal_result("settled", &fresh(false, true)));
        assert_eq!(s.record("settled").unwrap()["won"], true);
        assert!(!s.heal_result("missing", &fresh(true, false)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_store_is_kept_aside_not_overwritten() {
        let dir = temp_dir("corrupt");
        // What a write cut off half-way looks like.
        let torn = r#"{"matches":{"m1":{"kills":20},"m2":{"ki"#;
        std::fs::write(dir.join("p1.json"), torn).unwrap();

        let mut s = ProfileStore::open(&dir, "p1");
        assert_eq!(s.count(), 0);
        s.add("m3", json!({ "kills": 5 }));
        s.save();

        // The torn original survives next to the new store, byte for byte.
        let backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("corrupt-"))
            .collect();
        assert_eq!(backups.len(), 1, "no backup of the unreadable store");
        assert_eq!(std::fs::read_to_string(backups[0].path()).unwrap(), torn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
