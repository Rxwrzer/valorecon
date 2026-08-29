/// Persistent match-statline cache. Keyed by match_id, each entry holds the
/// per-puuid statlines parsed from that match's details, plus a `ts` (last used,
/// unix ms) that drives oldest-first eviction. Persisting this means repeat
/// lobbies and app restarts reuse already-fetched matches instead of re-hitting
/// the rate-limited Riot API.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    ts: u64,
    lines: Map<String, Value>,
}

fn entry_bytes(mid: &str, e: &Entry) -> u64 {
    // Approximate on-disk footprint of one entry (key + serialized lines + framing).
    let body = serde_json::to_string(&e.lines).map(|s| s.len()).unwrap_or(0);
    (mid.len() + body + 48) as u64
}

pub struct MatchCache {
    path: PathBuf,
    entries: HashMap<String, Entry>,
    approx_bytes: u64,
    cap_bytes: u64,
    dirty: bool,
    last_save_ms: u64,
}

impl MatchCache {
    pub fn open(dir: &Path, cap_mb: u64) -> Self {
        let path = dir.join("match_cache.json");
        let entries: HashMap<String, Entry> = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let approx_bytes = entries.iter().map(|(k, e)| entry_bytes(k, e)).sum();
        let mut c = Self {
            path,
            entries,
            approx_bytes,
            cap_bytes: cap_mb.max(1) * 1024 * 1024,
            dirty: false,
            last_save_ms: 0,
        };
        c.evict(); // honor cap if it shrank since last run
        c
    }

    pub fn set_cap_mb(&mut self, mb: u64) {
        self.cap_bytes = mb.max(1) * 1024 * 1024;
        self.evict();
    }

    /// Fetch a match's statlines (marks it recently used).
    pub fn get_lines(&mut self, mid: &str) -> Option<Map<String, Value>> {
        if let Some(e) = self.entries.get_mut(mid) {
            e.ts = now_ms();
            self.dirty = true;
            Some(e.lines.clone())
        } else {
            None
        }
    }

    pub fn insert(&mut self, mid: String, lines: Map<String, Value>) {
        let e = Entry { ts: now_ms(), lines };
        let sz = entry_bytes(&mid, &e);
        if let Some(old) = self.entries.get(&mid) {
            self.approx_bytes = self.approx_bytes.saturating_sub(entry_bytes(&mid, old));
        }
        self.approx_bytes += sz;
        self.entries.insert(mid, e);
        self.dirty = true;
        self.evict();
    }

    /// Iterate statlines for party detection (no clone).
    pub fn values_lines(&self) -> impl Iterator<Item = &Map<String, Value>> {
        self.entries.values().map(|e| &e.lines)
    }

    pub fn used_bytes(&self) -> u64 { self.approx_bytes }
    pub fn cap_bytes(&self) -> u64 { self.cap_bytes }
    pub fn matches(&self) -> usize { self.entries.len() }

    fn remove(&mut self, mid: &str) {
        if let Some(e) = self.entries.remove(mid) {
            self.approx_bytes = self.approx_bytes.saturating_sub(entry_bytes(mid, &e));
            self.dirty = true;
        }
    }

    /// Evict oldest entries until under the cap.
    fn evict(&mut self) {
        while self.approx_bytes > self.cap_bytes && self.entries.len() > 1 {
            if let Some(oldest) = self.entries.iter().min_by_key(|(_, e)| e.ts).map(|(k, _)| k.clone()) {
                self.remove(&oldest);
            } else {
                break;
            }
        }
    }

    /// Free at least `target` bytes by deleting the oldest cached matches.
    /// Returns bytes actually freed. Saves immediately.
    pub fn free_bytes(&mut self, target: u64) -> u64 {
        let mut ids: Vec<(u64, String)> =
            self.entries.iter().map(|(k, e)| (e.ts, k.clone())).collect();
        ids.sort_by_key(|(ts, _)| *ts); // oldest first
        let start = self.approx_bytes;
        for (_, id) in ids {
            if start.saturating_sub(self.approx_bytes) >= target { break; }
            self.remove(&id);
        }
        self.save();
        start.saturating_sub(self.approx_bytes)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.approx_bytes = 0;
        self.save();
    }

    /// Save if there are unsaved changes and it's been a while (debounced so a
    /// burst of inserts during a lobby resolve writes the file at most ~once/15s).
    pub fn maybe_save(&mut self) {
        if self.dirty && now_ms().saturating_sub(self.last_save_ms) > 15_000 {
            self.save();
        }
    }

    pub fn save(&mut self) {
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string(&self.entries) {
            let _ = std::fs::write(&self.path, text);
        }
        self.dirty = false;
        self.last_save_ms = now_ms();
    }
}

pub fn cache_dir() -> PathBuf {
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    base.join("ValoRecon").join("cache")
}
