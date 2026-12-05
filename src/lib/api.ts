import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

// ── Types ──────────────────────────────────────────────────────────────────

export interface RankInfo {
  tier: number;
  tier_name: string;
  rr: number;
  tier_color: string;
  tier_icon: string;
}

export interface PlayerStats {
  kda: number | null;
  acs: number | null;
  adr: number | null;
  hs: number | null;
  winrate: number | null;
  games: number;
  avg_k: number;
  avg_d: number;
  avg_a: number;
}

export interface MatchPlayer {
  puuid: string;
  team: string;
  name: string;
  incognito: boolean;
  agent_id: string;
  agent_name: string;
  agent_icon: string;
  agent_color: string;
  account_level: number;
  hide_level: boolean;
  current: RankInfo;
  peak: RankInfo;
  wins: number;
  is_self: boolean;
  pending: boolean;
  stats: PlayerStats | null;
  stats_pending: boolean;
  party_group: number;
  party_confirmed: boolean;
}

export interface AppState {
  connected: boolean;
  phase: "offline" | "menus" | "pregame" | "ingame";
  map: string;
  map_image: string;
  players: MatchPlayer[];
  self_name: string;
  error: string;
  updated: number;
}

export interface RRHistoryPoint {
  match_id: string;
  map_name: string;
  tier: number;
  tier_name: string;
  rr_after: number;
  rr_change: number;
  elo: number;
  date_ms: number;
  agent: string;
  agent_icon: string;
  result: "" | "win" | "loss" | "draw";
  kills: number;
  deaths: number;
  assists: number;
  hs: number;
}

export interface ProfileDeep {
  games_total: number;
  games_act: number;
  lifetime: PlayerStats | null;
  act: PlayerStats | null;
  oldest_ms: number;
  newest_ms: number;
  scanned: number;
}

export interface Profile {
  puuid: string;
  name: string;
  current: RankInfo;
  peak: RankInfo;
  wins: number;
  history: RRHistoryPoint[];
  deep: ProfileDeep | null;
}

export interface AppSettings {
  region_override: string;
  poll_seconds: number;
  has_key: boolean;
  key_hint: string;
  profile_pull_target: number;
  pull_source: "riot" | "henrik";
  always_on_top: boolean;
  henrik_rate_limit: number;
  live_use_henrik: boolean;
  cache_cap_mb: number;
  version: string;
}

export interface ScoreboardPlayer {
  puuid: string;
  name: string;
  team: string;
  agent: string;
  agent_icon: string;
  kills: number;
  deaths: number;
  assists: number;
  acs: number;
  adr: number;
  hs: number;
  won: boolean | null;
  draw: boolean | null;
  party_group: number;
  is_self: boolean;
}
export interface Scoreboard {
  players: ScoreboardPlayer[];
  not_cached: boolean;
}
export interface CachedPlayer {
  name: string;
  games: number;
  stats: PlayerStats | null;
  top_agent: string;
  top_agent_icon: string;
}

export interface CacheInfo {
  cache_bytes: number;
  cache_matches: number;
  profile_bytes: number;
  cap_bytes: number;
}

export interface PullStatus {
  running: boolean;
  added: number;
  target: number;
  want_max: boolean;
  bucket_full_in: number;
  done: boolean;
  error: string;
  total_games: number;
  history_seen: number;
  history_end: boolean;
}

export interface LookupResult {
  account?: { name: string; tag: string; region: string; level: number; card?: string | null };
  cached?: boolean;
  mmr?: {
    current_tier_name: string;
    current_rr: number;
    current_tier?: number;
    current_tier_color?: string;
    current_tier_icon?: string;
    peak_tier_name: string;
    peak_tier?: number;
    peak_tier_color?: string;
    peak_tier_icon?: string;
    peak_season: string;
  };
  matches?: Array<{
    agent: string;
    agent_icon: string;
    map: string;
    kills: number;
    deaths: number;
    assists: number;
    kd: string;
    hs: number;
    score: number;
    rounds: number;
    my_rounds: number;
    enemy_rounds: number;
    damage: number;
    won: boolean | null;
    match_id?: string;
    mvp?: "match" | "team";
  }>;
  error?: string;
}

// ── Commands ───────────────────────────────────────────────────────────────

export const api = {
  getState: (): Promise<AppState> => invoke("get_state"),
  refreshNow: (): Promise<void> => invoke("refresh_now"),

  refreshProfile: (): Promise<Profile & { error?: string }> =>
    invoke("refresh_profile"),
  profileFillRecent: (): Promise<{ history: RRHistoryPoint[]; filled: number }> =>
    invoke("profile_fill_recent"),
  profilePullStart: (count: number, wantMax: boolean): Promise<{ ok: boolean; error?: string }> =>
    invoke("profile_pull_start", { count, wantMax }),
  profilePullStatus: (): Promise<PullStatus> => invoke("profile_pull_status"),
  profilePullCancel: (): Promise<void> => invoke("profile_pull_cancel"),
  profileStats: (): Promise<ProfileDeep & { error?: string }> =>
    invoke("profile_stats"),
  /** Resolves to the number of games removed. */
  profileDeleteOldest: (n: number): Promise<number> =>
    invoke("profile_delete_oldest", { n }),

  lookup: (riotId: string, force = false): Promise<LookupResult> => invoke("lookup", { riotId, force }),

  getSettings: (): Promise<AppSettings> => invoke("get_settings"),
  saveSettings: (data: Partial<AppSettings & { henrik_key?: string }>): Promise<AppSettings> =>
    invoke("save_settings", { data }),

  setAlwaysOnTop: (enabled: boolean): Promise<void> =>
    invoke("set_always_on_top", { enabled }),

  matchScoreboard: (matchId: string): Promise<Scoreboard> => invoke("match_scoreboard", { matchId }),
  playerCachedStats: (puuid: string): Promise<CachedPlayer> => invoke("player_cached_stats", { puuid }),

  cacheInfo: (): Promise<CacheInfo> => invoke("cache_info"),
  cacheFree: (mb: number): Promise<{ freed_bytes: number; cache_bytes: number; cache_matches: number }> =>
    invoke("cache_free", { mb }),
  cacheClear: (): Promise<{ cache_bytes: number; cache_matches: number }> =>
    invoke("cache_clear"),
};

// ── Event listener ─────────────────────────────────────────────────────────

export function onStateUpdate(cb: (state: AppState) => void) {
  return listen<AppState>("state-updated", (e) => cb(e.payload));
}
