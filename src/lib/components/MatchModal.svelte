<svelte:options runes={true} />
<script lang="ts">
  import { api, type Scoreboard, type ScoreboardPlayer, type CachedPlayer } from "$lib/api";

  let { matchId, onClose } = $props<{ matchId: string; onClose: () => void }>();

  let loading = $state(true);
  let error = $state("");
  let board = $state<Scoreboard | null>(null);
  let drill = $state<CachedPlayer | null>(null);
  let drillName = $state("");
  let drillLoading = $state(false);

  const PARTY_COLORS = ["#5b8df0", "#f0883e", "#b56ad0", "#35c79a", "#f472b6"];
  const AGENT_COLORS: Record<string, string> = {
    Jett:"#4d7cff", Reyna:"#b56ad0", Raze:"#f0883e", Phoenix:"#ff7a3d", Neon:"#3fa9ff",
    Iso:"#5aa9d6", Breach:"#c8623a", Sova:"#4a7fb5", Gekko:"#8fbf4d", Killjoy:"#e6bd53",
    Cypher:"#c9d1dc", Sage:"#3fb6a8", Viper:"#3fae6a", Omen:"#5a5f9c", Harbor:"#3f9b7c",
    KAYO:"#4a5568", Brimstone:"#c1502e", Chamber:"#d4af6a", Clove:"#d98fd0", Deadlock:"#6a8caf",
  };
  function agentColor(n: string): string {
    if (!n) return "#39404d";
    const k = n.replace(/[^a-zA-Z]/g, "");
    if (AGENT_COLORS[k]) return AGENT_COLORS[k];
    let h = 0; for (let i = 0; i < n.length; i++) h = (h * 31 + n.charCodeAt(i)) & 0xffff;
    return `hsl(${h % 360} 40% 50%)`;
  }
  const mono = (n: string) => (n || "").replace(/[^a-zA-Z]/g, "").slice(0, 2).toUpperCase() || "?";
  function hideImg(e: Event) { (e.currentTarget as HTMLElement).style.display = "none"; }
  const partyColor = (g: number) => g > 0 ? PARTY_COLORS[(g - 1) % PARTY_COLORS.length] : "";

  async function load() {
    loading = true; error = "";
    try {
      board = await api.matchScoreboard(matchId);
    } catch (e) { error = String(e).replace(/^.*Error:\s*/, ""); }
    loading = false;
  }
  load();

  // Teams ordered with the viewer's team first.
  const teams = $derived.by(() => {
    if (!board) return [] as { id: string; label: string; players: ScoreboardPlayer[] }[];
    const byTeam: Record<string, ScoreboardPlayer[]> = {};
    for (const p of board.players) (byTeam[p.team || "?"] ??= []).push(p);
    const selfTeam = board.players.find((p) => p.is_self)?.team;
    const ids = Object.keys(byTeam).sort((a, b) => (a === selfTeam ? -1 : b === selfTeam ? 1 : a.localeCompare(b)));
    return ids.map((id) => ({
      id,
      label: selfTeam ? (id === selfTeam ? "Your Team" : "Enemy Team") : (id || "Team"),
      players: byTeam[id].slice().sort((x, y) => y.acs - x.acs),
    }));
  });

  async function openPlayer(p: ScoreboardPlayer) {
    drillName = p.name || p.agent || "Player";
    drillLoading = true; drill = null;
    try { drill = await api.playerCachedStats(p.puuid); } catch { drill = null; }
    drillLoading = false;
  }
  function kda(k: number, d: number, a: number) { return d > 0 ? ((k + a) / d).toFixed(2) : (k + a).toFixed(2); }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={onClose}>
  <div class="modal" onclick={(e) => e.stopPropagation()}>
    <div class="mhead">
      <h3>Match Scoreboard</h3>
      {#if board?.not_cached}<span class="tag-fresh">fetched</span>{/if}
      <button class="x" onclick={onClose} aria-label="Close">✕</button>
    </div>

    {#if loading}
      <div class="state">Loading scoreboard…</div>
    {:else if error}
      <div class="state">{error}</div>
    {:else if board}
      <div class="board">
        <div class="cols"><span></span><span>Player</span><span class="r">KDA</span><span class="r">ACS</span><span class="r">ADR</span><span class="r">HS</span></div>
        {#each teams as tm}
          <div class="team-h {tm.label === 'Your Team' ? 'you' : ''}">{tm.label}</div>
          {#each tm.players as p}
            <button class="row {p.is_self ? 'self' : ''}" onclick={() => openPlayer(p)} title="View cached stats">
              {#if p.party_group > 0}<span class="pdot" style="background:{partyColor(p.party_group)}"></span>{:else}<span class="pdot none"></span>{/if}
              <span class="face" style="background:{agentColor(p.agent)}">
                {mono(p.agent)}
                {#if p.agent_icon}<img src={p.agent_icon} alt="" onerror={hideImg} />{/if}
              </span>
              <span class="who"><span class="nm">{p.name || (p.agent ? p.agent : "Hidden")}</span><span class="ag">{p.agent}</span></span>
              <span class="st mono">{p.kills}/{p.deaths}/{p.assists}<small>{kda(p.kills, p.deaths, p.assists)}</small></span>
              <span class="st mono acs {p.acs >= 250 ? 'g' : p.acs < 150 ? 'b' : ''}">{p.acs}</span>
              <span class="st mono">{p.adr}</span>
              <span class="st mono hs">{p.hs}%</span>
            </button>
          {/each}
        {/each}
      </div>
      <div class="foot">Click a player for their stats across your cached matches.</div>
    {/if}

    {#if drillName}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="drill-back" onclick={() => (drillName = "")}>
        <div class="drill" onclick={(e) => e.stopPropagation()}>
          <div class="dh">
            {#if drill?.top_agent_icon}<span class="face sm"><img src={drill.top_agent_icon} alt="" onerror={hideImg} /></span>{/if}
            <div><div class="dn">{drillName}</div><div class="dsub">{drill ? `${drill.games} cached games` : ""}</div></div>
            <button class="x" onclick={() => (drillName = "")} aria-label="Back">✕</button>
          </div>
          {#if drillLoading}
            <div class="state sm">Reading cache…</div>
          {:else if !drill || !drill.stats}
            <div class="state sm">No cached games for this player yet.</div>
          {:else}
            {@const s = drill.stats}
            <div class="dgrid">
              <div class="ds"><div class="dv">{s.kda?.toFixed(2) ?? "—"}</div><div class="dl">KDA</div></div>
              <div class="ds"><div class="dv">{s.acs ?? "—"}</div><div class="dl">ACS</div></div>
              <div class="ds"><div class="dv">{s.adr ?? "—"}</div><div class="dl">ADR</div></div>
              <div class="ds"><div class="dv">{s.hs != null ? s.hs + "%" : "—"}</div><div class="dl">HS%</div></div>
              <div class="ds"><div class="dv">{s.winrate != null ? s.winrate + "%" : "—"}</div><div class="dl">Win</div></div>
              <div class="ds"><div class="dv mono">{s.avg_k}/{s.avg_d}/{s.avg_a}</div><div class="dl">Avg K/D/A</div></div>
            </div>
            {#if drill.top_agent}<div class="dtop">Most played · <b>{drill.top_agent}</b></div>{/if}
          {/if}
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(6,7,10,.66); backdrop-filter: blur(2px); display: grid; place-items: center; z-index: 1000; animation: fade .12s ease; padding: 24px; }
  .modal { width: 100%; max-width: 740px; max-height: 86vh; overflow-y: auto; background: var(--surface); border: 1px solid var(--border2); border-radius: 14px; box-shadow: 0 30px 80px -30px rgba(0,0,0,.9); position: relative; }
  .mhead { position: sticky; top: 0; background: var(--surface); display: flex; align-items: center; gap: 10px; padding: 15px 16px; border-bottom: 1px solid var(--border); z-index: 2; }
  .mhead h3 { font-family: var(--disp); font-size: 14px; font-weight: 800; letter-spacing: .3px; text-transform: uppercase; }
  .tag-fresh { font-size: 9px; font-weight: 700; text-transform: uppercase; letter-spacing: .4px; color: var(--blue); background: color-mix(in srgb, var(--blue) 14%, transparent); border: 1px solid color-mix(in srgb, var(--blue) 34%, transparent); padding: 1px 6px; border-radius: 5px; }
  .x { margin-left: auto; background: none; border: 0; color: var(--dim); font-size: 14px; cursor: pointer; padding: 4px 6px; border-radius: 6px; }
  .x:hover { color: var(--text); background: var(--surface2); }
  .state { padding: 40px 20px; text-align: center; color: var(--muted); font-size: 13px; }
  .state.sm { padding: 26px 20px; }

  .board { padding: 6px 14px 4px; }
  .cols { display: grid; grid-template-columns: 9px 36px 1fr 84px 56px 56px 50px; gap: 12px; padding: 8px 10px; font-size: 9.5px; font-weight: 700; text-transform: uppercase; letter-spacing: .4px; color: var(--dim); }
  .cols .r { text-align: center; }
  .team-h { font-family: var(--disp); font-size: 12px; font-weight: 800; text-transform: uppercase; letter-spacing: .4px; color: var(--muted); padding: 12px 10px 6px; display: flex; align-items: center; gap: 9px; }
  .team-h::after { content: ""; flex: 1; height: 1px; background: var(--border); }
  .team-h.you { color: var(--accent); }
  .row { width: 100%; display: grid; grid-template-columns: 9px 36px 1fr 84px 56px 56px 50px; gap: 12px; align-items: center; background: none; border: 0; border-bottom: 1px solid color-mix(in srgb, var(--border) 55%, transparent); border-radius: 0; padding: 9px 10px; cursor: pointer; text-align: left; transition: background .1s; }
  .row:hover { background: var(--surface2); }
  .row.self { background: color-mix(in srgb, var(--accent) 9%, transparent); }
  .pdot { width: 9px; height: 9px; border-radius: 50%; }
  .pdot.none { background: transparent; }
  .face { position: relative; width: 36px; height: 36px; border-radius: 8px; overflow: hidden; display: grid; place-items: center; font-family: var(--disp); font-weight: 800; font-size: 11px; color: #0b0c10; }
  .face img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .face.sm { width: 34px; height: 34px; }
  .who { min-width: 0; display: flex; flex-direction: column; }
  .who .nm { font-weight: 700; font-size: 14px; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .who .ag { font-size: 11px; color: var(--dim); margin-top: 1px; }
  .st { text-align: center; font-size: 14px; font-weight: 600; }
  .st small { display: block; font-size: 10px; color: var(--dim); font-weight: 500; margin-top: 1px; }
  .st.acs { font-family: var(--disp); font-weight: 800; font-size: 15px; } .st.acs.g { color: var(--good); } .st.acs.b { color: var(--bad); }
  .st.hs { color: var(--muted); }
  .foot { color: var(--dim); font-size: 11px; text-align: center; padding: 12px 16px 16px; }

  .drill-back { position: absolute; inset: 0; background: rgba(6,7,10,.5); display: grid; place-items: center; padding: 20px; }
  .drill { width: 100%; max-width: 380px; background: var(--surface2); border: 1px solid var(--border2); border-radius: 12px; box-shadow: 0 20px 50px -20px rgba(0,0,0,.9); }
  .dh { display: flex; align-items: center; gap: 11px; padding: 14px 15px; border-bottom: 1px solid var(--border); }
  .dn { font-family: var(--disp); font-weight: 800; font-size: 15px; }
  .dsub { font-size: 11px; color: var(--dim); margin-top: 1px; }
  .dgrid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; padding: 15px; }
  .ds { text-align: center; }
  .dv { font-family: var(--disp); font-weight: 800; font-size: 16px; }
  .dl { font-size: 9px; color: var(--dim); text-transform: uppercase; letter-spacing: .4px; margin-top: 3px; font-weight: 700; }
  .dtop { text-align: center; color: var(--muted); font-size: 12px; padding: 0 15px 15px; }
  .dtop b { color: var(--text); font-family: var(--disp); font-weight: 700; }
  .mono { font-variant-numeric: tabular-nums; }
  @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
</style>
