<svelte:options runes={true} />
<script lang="ts">
  import { api, type AppState, type MatchPlayer } from "$lib/api";
  import RankBadge from "$lib/components/RankBadge.svelte";
  import StatCell from "$lib/components/StatCell.svelte";
  const PARTY_COLORS = ['#5b8cff','#ff9f43','#a66bff','#2dd4bf','#f472b6'];

  const selfPartyGroup = $derived.by(() => {
    const self = appState.players.find((p: MatchPlayer) => p.is_self);
    return self?.party_group ?? 0;
  });

  function partyColor(group: number): string {
    if (group <= 0) return '';
    if (selfPartyGroup > 0 && group === selfPartyGroup) return 'var(--accent)';
    return PARTY_COLORS[(group - 1) % PARTY_COLORS.length];
  }

  const AGENT_COLORS: Record<string, string> = {
    Jett:"#4d7cff", Reyna:"#b56ad0", Raze:"#f0883e", Phoenix:"#ff7a3d", Yoru:"#3f6fd6",
    Neon:"#3fa9ff", Iso:"#5aa9d6", Breach:"#c8623a", Sova:"#4a7fb5", Fade:"#5b5f8c",
    Skye:"#5fb37a", KAYO:"#4a5568", Gekko:"#8fbf4d", Killjoy:"#e9c65a", Cypher:"#c9d1dc",
    Chamber:"#d4af6a", Sage:"#3fb6a8", Viper:"#3fae6a", Omen:"#5a5f9c", Brimstone:"#c1502e",
    Astra:"#8b5c9e", Harbor:"#3f9b7c", Clove:"#d98fd0", Deadlock:"#6a8caf", Vyse:"#7a5fc0",
  };
  function agentColor(name: string): string {
    if (!name) return "#4b5160";
    const key = name.replace(/[^a-zA-Z]/g, "");
    if (AGENT_COLORS[key]) return AGENT_COLORS[key];
    let h = 0; for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) & 0xffff;
    return `hsl(${h % 360} 42% 52%)`;
  }
  const monogram = (n: string) => (n || "").replace(/[^a-zA-Z]/g, "").slice(0, 2).toUpperCase() || "—";
  // Clear/set the overlay image on load; hide on error so the monogram shows.
  // onload is essential: a row created in pregame (empty icon → error → hidden)
  // must un-hide once a valid in-game icon finally loads.
  function showImg(e: Event) { (e.currentTarget as HTMLElement).style.display = "block"; }
  function hideImg(e: Event) { (e.currentTarget as HTMLElement).style.display = "none"; }
  import Toast from "$lib/components/Toast.svelte";

  let { appState, onLookup } = $props<{ appState: AppState; onLookup?: (riotId: string) => void }>();

  let refreshing = $state(false);
  let toast: Toast | null = $state(null);

  const teams = $derived.by(() => {
    const map: Record<string, MatchPlayer[]> = {};
    for (const p of appState.players) {
      (map[p.team] ??= []).push(p);
    }
    return map;
  });

  const teamOrder = $derived.by(() => {
    return Object.keys(teams).sort((a, b) => {
      const sa = teams[a].some((p) => p.is_self);
      const sb = teams[b].some((p) => p.is_self);
      return sa ? -1 : sb ? 1 : 0;
    });
  });

  const teamColors: Record<string, string> = { Blue: "var(--blue)", Red: "var(--red)" };

  async function refreshNow() {
    if (refreshing) return;
    refreshing = true;
    try { await api.refreshNow(); } catch {}
    await new Promise(r => setTimeout(r, 600));
    refreshing = false;
  }

  function copyName(name: string, el: HTMLElement) {
    if (!name) return;
    navigator.clipboard?.writeText(name).catch(() => {
      const ta = document.createElement("textarea");
      ta.value = name;
      ta.style.cssText = "position:fixed;top:-1000px;opacity:0";
      document.body.appendChild(ta);
      ta.select();
      document.execCommand("copy");
      document.body.removeChild(ta);
    });
    el.classList.add("copied");
    setTimeout(() => el.classList.remove("copied"), 900);
    toast?.show("Copied " + name);
  }

  const GRID = "42px 188px 150px 112px repeat(5,minmax(0,1fr))";

  const statsLabel = $derived.by(() => {
    const counts = appState.players
      .filter((p: MatchPlayer) => p.stats && !p.stats_pending)
      .map((p: MatchPlayer) => p.stats!.games);
    if (!counts.length) return "stats loading…";
    const max = Math.max(...counts);
    return `stats = up to ${max} games`;
  });
</script>

<Toast bind:this={toast} />

<div class="liverow">
  <span class="livehint">
    {#if !appState.connected}Waiting for VALORANT — updates automatically
    {:else if appState.phase === "ingame"}In game — updates automatically
    {:else if appState.phase === "pregame"}Agent select — updates automatically
    {:else}In menus — updates automatically{/if}
  </span>
  <button class="ghost sm" onclick={refreshNow} disabled={refreshing}>
    {refreshing ? "↻ Checking…" : "↻ Refresh now"}
  </button>
</div>

{#if !appState.connected}
  <div class="hint">
    <div class="ico">⊹</div>
    <div class="big">Waiting for VALORANT</div>
    Launch the game — this updates automatically.
  </div>
{:else if appState.phase === "menus" || !appState.players.length}
  <div class="hint">
    <div class="ico">🎯</div>
    <div class="big">You're in the menus</div>
    Ranks and stats appear the moment you enter agent select or a match.
  </div>
{:else}
  <!-- Map hero banner -->
  {#if appState.map_image}
    <div class="hero">
      <div class="hero-bg" style="background-image:url('{appState.map_image}')"></div>
      <div class="hero-ov"></div>
      <div class="hero-in">
        <div>
          <div class="hero-map">{appState.map}</div>
          <h2>{appState.phase === "pregame" ? "Agent Select" : "Live Match"}</h2>
        </div>
        <span class="hero-note">{statsLabel}</span>
      </div>
      <span class="live-badge">{appState.phase === "pregame" ? "Picking" : "Live"}</span>
    </div>
  {:else}
    <div class="mhead">
      <h2>{appState.phase === "pregame" ? "Agent Select" : "Live Match"}</h2>
      <span class="sub">{appState.map}</span>
    </div>
  {/if}

  <!-- Column headers -->
  <div class="cols" style="--grid:{GRID}">
    <span></span><span>Player</span><span>Current</span><span>Peak</span>
    <span class="r">KDA</span><span class="r">ACS</span>
    <span class="r">ADR</span><span class="r">HS%</span><span class="r">WR</span>
  </div>

  <!-- Teams -->
  {#each teamOrder as tid}
    {@const teamPlayers = teams[tid]}
    {@const isSelfTeam = teamPlayers.some(p => p.is_self)}
    {@const color = teamColors[tid] ?? "var(--muted)"}
    <div class="team">
      <div class="team-h">
        <span style="color:{color}">
          {isSelfTeam ? "Your Team" : tid === "Red" || tid === "Blue" ? "Enemy Team" : "Team"}
        </span>
        <span class="bar" style="background:{color}"></span>
      </div>
      <div class="rows">
        {#each teamPlayers as p}
          <div
            class="row {p.is_self ? 'self' : ''} {p.party_group > 0 ? 'in-party' : ''}"
            style="--tier:{p.current.tier_color};--agent:{p.agent_color || p.current.tier_color};--grid:{GRID};--party:{partyColor(p.party_group)}"
          >
            <!-- Agent icon (monogram fallback behind the portrait) -->
            <span class="agent" style="background:{agentColor(p.agent_name)}">
              <span class="agent-mono">{monogram(p.agent_name)}</span>
              {#if p.agent_icon}
                <img src={p.agent_icon} alt={p.agent_name} onload={showImg} onerror={hideImg} />
              {/if}
            </span>

            <!-- Name + meta -->
            <div class="pl">
              <div class="pname">
                {#if p.incognito && !p.is_self}
                  <span class="hidden">{p.agent_name || "—"}</span>
                {:else if p.name}
                  <!-- svelte-ignore a11y_click_events_have_key_events -->
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <span class="lookupname" title="Look up {p.name}"
                        onclick={() => onLookup?.(p.name)}>
                    {p.name}
                  </span>
                  <button class="copybtn" title="Copy name"
                          onclick={(e) => copyName(p.name, e.currentTarget as HTMLElement)}
                          aria-label="Copy name">⧉</button>
                {:else}
                  <span class="hidden">{p.agent_name || "—"}</span>
                {/if}
                {#if p.is_self}<span class="tag">YOU</span>{/if}
              </div>
              <div class="pmeta">
                {p.agent_name || ""}
                {#if !p.hide_level && p.account_level} · Lv {p.account_level}{/if}
              </div>
            </div>

            <!-- Current rank -->
            <RankBadge rank={p.current} pending={p.pending} />

            <!-- Peak rank -->
            {#if p.pending}
              <span class="peak muted">…</span>
            {:else if p.peak.tier > 0}
              <RankBadge rank={p.peak} size="small" />
            {:else}
              <span class="peak muted">—</span>
            {/if}

            <!-- Stats -->
            <StatCell stats={p.stats} pending={p.stats_pending} />
          </div>
        {/each}
      </div>
    </div>
  {/each}
{/if}

<style>
.liverow {
  display: flex;
  align-items: center;
  gap: 10px;
  margin: 0 0 14px;
}
.livehint {
  color: var(--dim);
  font-size: 11px;
  font-weight: 600;
  letter-spacing: .2px;
  flex: 1;
}

/* Map hero */
.hero {
  position: relative;
  min-height: 100px;
  border-radius: 12px;
  overflow: hidden;
  margin: 0 0 14px;
  border: 1px solid var(--border);
}
.hero-bg { position: absolute; inset: 0; background-size: cover; background-position: center 40%; }
.hero-ov {
  position: absolute; inset: 0;
  background:
    linear-gradient(90deg, rgba(14,15,19,.94), rgba(14,15,19,.55) 55%, rgba(14,15,19,.2)),
    linear-gradient(0deg, rgba(14,15,19,.9), transparent 72%);
}
.hero-in {
  position: relative;
  min-height: 100px;
  display: flex;
  align-items: flex-end;
  gap: 12px;
  padding: 16px 20px;
}
.hero-in h2 {
  font-family: var(--disp);
  font-size: 24px;
  margin: 2px 0 0;
  font-weight: 900;
  letter-spacing: -.3px;
  text-shadow: 0 2px 14px rgba(0,0,0,.7);
}
.hero-map {
  color: var(--muted);
  font-weight: 700;
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: 1.5px;
}
.hero-note {
  margin-left: auto;
  color: #cdd2dd;
  font-size: 10.5px;
  font-weight: 600;
  letter-spacing: .2px;
  background: rgba(0,0,0,.35);
  padding: 3px 9px;
  border-radius: 6px;
}
.live-badge {
  position: absolute;
  top: 14px;
  right: 16px;
  color: var(--accent);
  font-weight: 800;
  font-size: 10px;
  letter-spacing: .6px;
  padding: 4px 9px;
  border-radius: 6px;
  text-transform: uppercase;
  background: color-mix(in srgb, var(--accent) 12%, transparent);
  border: 1px solid color-mix(in srgb, var(--accent) 40%, transparent);
  display: flex;
  align-items: center;
  gap: 6px;
}
.live-badge::before {
  content: "";
  width: 6px; height: 6px;
  border-radius: 50%;
  background: var(--accent);
}

.mhead { display: flex; align-items: center; gap: 12px; margin: 0 0 16px; }
.mhead h2 {
  font-family: var(--disp); font-size: 24px; margin: 0; font-weight: 900; letter-spacing: -.3px;
}
.mhead .sub { color: var(--muted); font-size: 12.5px; font-weight: 600; }

/* Column headers */
.cols {
  display: grid;
  grid-template-columns: var(--grid);
  gap: 12px;
  padding: 0 15px 8px;
  color: var(--dim);
  font-size: 10px;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: .5px;
}
.cols .r { text-align: center; }

/* Team */
.team { margin-bottom: 14px; }
.team-h {
  display: flex;
  align-items: center;
  gap: 10px;
  margin: 0 0 8px;
  font-family: var(--disp);
  font-size: 12px;
  text-transform: uppercase;
  letter-spacing: .4px;
  font-weight: 800;
}
.team-h .bar { height: 1px; flex: 1; }
.rows { display: flex; flex-direction: column; gap: 6px; }

/* Player row */
.row {
  display: grid;
  grid-template-columns: var(--grid);
  gap: 12px;
  align-items: center;
  position: relative;
  background: var(--surface);
  border: 1px solid var(--border);
  border-left: 3px solid var(--border2);
  border-radius: 10px;
  padding: 8px 15px;
  transition: border-color .12s, background .12s;
}
.row.in-party {
  border-left-color: var(--party);
}
.row:hover {
  border-color: var(--border2);
  border-left-color: var(--party, var(--border2));
  background: var(--surface2);
}
.row.self {
  background: color-mix(in srgb, var(--accent) 7%, var(--surface));
  border-left-color: var(--accent);
}

.agent {
  position: relative;
  width: 42px; height: 42px;
  border-radius: 8px;
  overflow: hidden;
  display: grid;
  place-items: center;
}
.agent-mono {
  font-family: var(--disp);
  font-weight: 800;
  font-size: 13px;
  color: #0b0c10;
}
.agent img {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.pl { min-width: 0; }
.pname {
  font-family: var(--disp);
  font-weight: 700;
  font-size: 14px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pname .hidden { color: var(--dim); font-style: italic; font-weight: 600; }
.pmeta {
  color: var(--dim);
  font-size: 11px;
  margin-top: 1px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 500;
}
.tag {
  display: inline-block;
  font-size: 9px;
  color: #fff;
  background: var(--accent);
  border-radius: 3px;
  padding: 1px 5px;
  margin-left: 6px;
  vertical-align: middle;
  font-weight: 800;
  letter-spacing: .3px;
}
.peak {
  display: flex;
  align-items: center;
  gap: 7px;
  color: var(--muted);
  font-size: 12px;
  font-weight: 600;
}

.lookupname {
  cursor: pointer;
  border-bottom: 1px dashed transparent;
  border-radius: 3px;
  transition: color .12s, border-color .12s;
}
.lookupname:hover { color: #fff; border-bottom-color: var(--accent); }
.lookupname:active { color: var(--accent); }
.copybtn {
  background: none;
  border: 0;
  color: var(--dim);
  font-size: 12px;
  line-height: 1;
  padding: 2px 4px;
  margin-left: 5px;
  border-radius: 4px;
  cursor: pointer;
  vertical-align: middle;
  opacity: 0;
  transition: opacity .12s, color .12s, background .12s;
}
.row:hover .copybtn { opacity: 1; }
.copybtn:hover { color: var(--text); background: var(--panel3); }
:global(.copybtn.copied) { color: var(--good); opacity: 1; }
</style>
