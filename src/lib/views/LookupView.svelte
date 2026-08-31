<svelte:options runes={true} />
<script lang="ts">
  import { api, type LookupResult } from "$lib/api";
  import MatchModal from "$lib/components/MatchModal.svelte";

  let openMatchId = $state<string | null>(null);

  let { initialQuery = "", nonce = 0 } = $props<{ initialQuery?: string; nonce?: number }>();

  let riotId = $state("");
  let loading = $state(false);
  let result = $state<LookupResult | null>(null);

  // Auto-run when navigated here from a live player's name. Keyed on the nonce so
  // every click re-triggers (even the same name) but manual tab visits / typing don't.
  let lastNonce = -1;
  $effect(() => {
    if (nonce !== lastNonce && initialQuery.trim()) {
      lastNonce = nonce;
      riotId = initialQuery.trim();
      doLookup();
    }
  });

  async function doLookup(force = false) {
    const id = riotId.trim();
    if (!id) return;
    loading = true; result = null;
    try { result = await api.lookup(id, force); } catch { result = { error: "Bridge error." }; }
    loading = false;
  }

  // ── Agent visuals (colored monogram faces) ────────────────────────────────
  const AGENT_COLORS: Record<string, string> = {
    Jett:"#4d7cff", Reyna:"#b56ad0", Raze:"#f0883e", Phoenix:"#ff7a3d", Yoru:"#3f6fd6",
    Neon:"#3fa9ff", Iso:"#5aa9d6", Breach:"#c8623a", Sova:"#4a7fb5", Fade:"#5b5f8c",
    Skye:"#5fb37a", KAYO:"#4a5568", Gekko:"#8fbf4d", Killjoy:"#e9c65a", Cypher:"#c9d1dc",
    Chamber:"#d4af6a", Sage:"#3fb6a8", Viper:"#3fae6a", Omen:"#5a5f9c", Brimstone:"#c1502e",
    Astra:"#8b5c9e", Harbor:"#3f9b7c", Clove:"#d98fd0", Deadlock:"#6a8caf", Vyse:"#7a5fc0",
    Tejo:"#c25a4a", Waylay:"#e0a44a",
  };
  function agentColor(name: string): string {
    if (!name) return "#4b5160";
    const key = name.replace(/[^a-zA-Z]/g, "");
    if (AGENT_COLORS[key]) return AGENT_COLORS[key];
    let h = 0;
    for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) & 0xffff;
    return `hsl(${h % 360} 42% 52%)`;
  }
  function monogram(name: string): string {
    const letters = (name || "").replace(/[^a-zA-Z]/g, "");
    return letters.slice(0, 2).toUpperCase() || "—";
  }

  function cls(v: number | null, good: number, bad: number) {
    if (v == null) return "n";
    return v >= good ? "g" : v < bad ? "b" : "n";
  }

  // ── Aggregate over the returned matches ───────────────────────────────────
  const summary = $derived.by(() => {
    const gs = result?.matches;
    if (!gs?.length) return null;
    let k = 0, d = 0, a = 0, score = 0, rounds = 0, dmg = 0, hsW = 0, wW = 0, wins = 0, decided = 0;
    const agentCount: Record<string, number> = {};
    const agentIcon: Record<string, string> = {};
    const isDraw = (g: typeof gs[number]) => g.my_rounds > 0 && g.my_rounds === g.enemy_rounds;
    for (const g of gs) {
      k += g.kills; d += g.deaths; a += g.assists;
      score += g.score || 0; rounds += g.rounds || 0; dmg += g.damage || 0;
      const w = g.rounds || 1;
      hsW += (g.hs || 0) * w; wW += w;
      // Draws count as neither a win nor a loss.
      if (!isDraw(g)) {
        if (g.my_rounds > g.enemy_rounds) { wins++; decided++; }
        else { decided++; }
      }
      if (g.agent) {
        agentCount[g.agent] = (agentCount[g.agent] ?? 0) + 1;
        if (g.agent_icon) agentIcon[g.agent] = g.agent_icon;
      }
    }
    const n = gs.length;
    const topAgent = Object.entries(agentCount).sort((x, y) => y[1] - x[1])[0]?.[0] ?? "—";
    const topAgentGames = topAgent === "—" ? 0 : agentCount[topAgent];
    // oldest → newest for the form strip; cap to the last 10 so the strip stays tidy.
    // Draws render as a neutral pip (null).
    const form = [...gs].reverse().map((g) => isDraw(g) ? null : g.my_rounds > g.enemy_rounds).slice(-10);
    return {
      games: n,
      kda: d > 0 ? ((k + a) / d).toFixed(2) : (k + a).toFixed(2),
      avgK: (k / n).toFixed(1), avgD: (d / n).toFixed(1), avgA: (a / n).toFixed(1),
      acs: rounds > 0 ? Math.round(score / rounds) : null,
      adr: rounds > 0 ? Math.round(dmg / rounds) : null,
      hs: wW > 0 ? Math.round(hsW / wW) : Math.round(gs.reduce((s, g) => s + g.hs, 0) / n),
      wr: decided > 0 ? Math.round((wins / decided) * 100) : null,
      wins, losses: decided - wins, decided,
      topAgent, topAgentGames, topAgentIcon: agentIcon[topAgent] ?? "", form,
    };
  });

  function rankFallbackColor(c?: string) { return c && c !== "" ? c : "#8b90a0"; }
  function hideImg(e: Event) { (e.currentTarget as HTMLElement).style.display = "none"; }
</script>

<div class="mhead"><h2>Look Up a Player</h2></div>

<div class="searchbar">
  <input
    bind:value={riotId}
    placeholder="Name#TAG"
    autocomplete="off"
    onkeydown={(e) => e.key === "Enter" && doLookup()}
  />
  <button class="primary" onclick={() => doLookup()} disabled={loading}>Search</button>
  {#if result?.cached}
    <button class="ghost sm" onclick={() => doLookup(true)} disabled={loading} title="Cached — click to refresh from HenrikDev">↻ Cached</button>
  {/if}
</div>

{#if !result && !loading}
  <div class="hint muted">Enter a Riot ID like <b>TenZ#0505</b>.</div>
{:else if loading}
  <div class="hint">Searching…</div>
{:else if result?.error}
  <div class="hint"><div class="big">{result.error}</div></div>
{:else if result?.account}
  {@const a = result.account!}
  {@const m = result.mmr!}
  {@const tc = rankFallbackColor(m?.current_tier_color)}
  {@const pc = rankFallbackColor(m?.peak_tier_color)}

  <!-- HERO -->
  <div class="hero" style="--tier:{tc};--peak-tier:{pc}">
    <div class="hero-badge">
      {#if a.card}
        <img src={a.card} alt="Player card"
             onerror={(e) => (e.currentTarget as HTMLElement).style.display='none'} />
      {:else}
        <div class="card-fallback"></div>
      {/if}
      <span class="lvl">{a.level}</span>
    </div>

    <div class="hero-id">
      <div class="name">{a.name}<span class="tag">#{a.tag}</span></div>
      <div class="sub">
        {a.region?.toUpperCase()} <span class="d"></span> Level {a.level} <span class="d"></span> Competitive
      </div>
      <div class="rankline">
        <div class="rankchip">
          {#if m?.current_tier_icon}
            <img class="ti" src={m.current_tier_icon} alt="" />
          {/if}
          <div>
            <div class="t">{m?.current_tier_name || "Unranked"}</div>
            {#if m?.current_rr != null && (m?.current_tier ?? 0) > 0}
              <div class="rr">{m.current_rr} RR</div>
            {/if}
          </div>
        </div>
        {#if m?.peak_tier_name}
          <div class="peakchip">
            {#if m?.peak_tier_icon}<img class="ti sm" src={m.peak_tier_icon} alt="" />{/if}
            <span>Peak <span class="pk">{m.peak_tier_name}</span></span>
          </div>
        {/if}
      </div>
      {#if m?.current_rr != null && (m?.current_tier ?? 0) > 0}
        <div class="rrbar-wrap">
          <div class="rrbar"><i style="width:{Math.max(4, Math.min(100, m.current_rr))}%"></i></div>
          <div class="rrbar-lbl"><span>{m.current_tier_name}</span><span>{m.current_rr} / 100 RR</span></div>
        </div>
      {/if}
    </div>

    {#if summary}
      <div class="hero-form">
        <div class="lbl">Last {Math.min(summary.games, 10)} · Form</div>
        <div class="pips">
          {#each summary.form as w}
            <span class="pip {w === true ? 'w' : w === false ? 'l' : 'u'}">{w === true ? "W" : w === false ? "L" : "·"}</span>
          {/each}
        </div>
        {#if summary.wr != null}
          <div class="rec"><b>{summary.wins}</b>W · <b>{summary.losses}</b>L <span class="dim">· {summary.wr}%</span></div>
        {/if}
      </div>
    {/if}
  </div>

  <!-- STAT TILES -->
  {#if summary}
    <div class="stats">
      <div class="tile">
        <div class="v n mono">{summary.kda}</div>
        <div class="k">KDA Ratio</div>
        <div class="sub mono">{summary.avgK} / {summary.avgD} / {summary.avgA}</div>
      </div>
      <div class="tile">
        <div class="v {cls(summary.acs, 250, 150)} mono">{summary.acs ?? "—"}</div>
        <div class="k">Avg ACS</div>
        <div class="sub">combat score / round</div>
      </div>
      <div class="tile">
        <div class="v n mono">{summary.adr ?? "—"}</div>
        <div class="k">Avg ADR</div>
        <div class="sub">damage / round</div>
      </div>
      <div class="tile">
        <div class="v warm mono">{summary.hs}%</div>
        <div class="k">Headshot %</div>
        <div class="sub">across {summary.games} games</div>
      </div>
      <div class="tile">
        <div class="v n mono">{summary.wr != null ? summary.wr + "%" : "—"}</div>
        <div class="k">Win Rate</div>
        {#if summary.wr != null}<div class="sub mono">{summary.wins}W · {summary.losses}L</div>{/if}
      </div>
      <div class="tile">
        <div class="k" style="margin-top:0;margin-bottom:9px">Most Played</div>
        <div class="agentchip">
          <span class="mono-face" style="background:{agentColor(summary.topAgent)}">
            {monogram(summary.topAgent)}
            {#if summary.topAgentIcon}<img src={summary.topAgentIcon} alt="" onerror={hideImg} />{/if}
          </span>
          <div>
            <div class="ag-name">{summary.topAgent}</div>
            <div class="sub" style="margin-top:2px">{summary.topAgentGames} games</div>
          </div>
        </div>
      </div>
    </div>
  {/if}

  <!-- MATCH LIST -->
  <div class="listhead"><h2>Recent Competitive</h2><span class="rule"></span></div>
  {#if !result.matches?.length}
    <div class="hint muted">No recent competitive matches.</div>
  {:else}
    <div class="matches">
      {#each result.matches! as g}
        {@const draw = g.my_rounds > 0 && g.my_rounds === g.enemy_rounds}
        {@const won = !draw && g.my_rounds > g.enemy_rounds}
        {@const macs = g.rounds > 0 ? Math.round(g.score / g.rounds) : null}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="m {draw ? 'draw' : won ? 'win' : 'loss'} clickable"
             onclick={() => g.match_id && (openMatchId = g.match_id)} title="View scoreboard">
          <span class="stripe"></span>
          <span class="face" style="background:{agentColor(g.agent)}">
            {monogram(g.agent)}
            {#if g.agent_icon}<img src={g.agent_icon} alt="" onerror={hideImg} />{/if}
          </span>
          <div class="who">
            <div class="agn">{g.agent || "—"}{#if g.mvp}<span class="mvp {g.mvp}" title={g.mvp === "match" ? "Match MVP" : "Team MVP"}>MVP</span>{/if}</div>
            <div class="mp">{g.map}</div>
          </div>
          <div class="result">
            <div class="rr2 mono">{g.my_rounds}–{g.enemy_rounds}</div>
            <div class="wl">{draw ? "Draw" : won ? "Victory" : "Defeat"}</div>
          </div>
          <div class="kda">
            <div class="nums mono"><b>{g.kills}</b> / {g.deaths} / {g.assists}</div>
            <div class="kdr mono">{g.kd} KD</div>
          </div>
          <div class="acs"><div class="v2 {cls(macs, 250, 150)} mono">{macs ?? "—"}</div><div class="l2">ACS</div></div>
          <div class="hs"><div class="v2 mono">{g.hs}%</div><div class="l2">HS</div></div>
        </div>
      {/each}
    </div>
  {/if}
{/if}

{#if openMatchId}
  <MatchModal matchId={openMatchId} onClose={() => (openMatchId = null)} />
{/if}

<style>
  .m.clickable { cursor: pointer; }
  .mhead { display: flex; align-items: center; gap: 12px; margin: 0 0 16px; }
  .mhead h2 { font-family: var(--disp); font-size: 13px; margin: 0; font-weight: 800; letter-spacing: .4px; text-transform: uppercase; color: var(--muted); }
  .searchbar { display: flex; gap: 9px; margin-bottom: 16px; max-width: 440px; }
  .mono { font-variant-numeric: tabular-nums; font-feature-settings: "tnum" 1; }
  .dim { color: var(--dim); }

  /* ── HERO ── */
  .hero { display: grid; grid-template-columns: auto 1fr auto; gap: 22px; align-items: center;
    background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 22px 24px; margin-bottom: 14px; }
  .hero-badge { position: relative; width: 84px; height: 84px; border-radius: 12px; overflow: hidden;
    border: 1px solid var(--border2); box-shadow: var(--sh); }
  .hero-badge img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .card-fallback { width: 100%; height: 100%; background: linear-gradient(150deg, color-mix(in srgb, var(--tier) 30%, var(--surface2)), var(--surface2)); }
  .hero-badge .lvl { position: absolute; left: 50%; bottom: 5px; transform: translateX(-50%);
    background: rgba(6,7,10,.82); color: #fff; font-family: var(--disp); font-weight: 800; font-size: 11px; padding: 1px 8px; border-radius: 6px; }

  .hero-id { min-width: 0; }
  .hero-id .name { font-family: var(--disp); font-size: 25px; font-weight: 900; letter-spacing: -.2px; line-height: 1.1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hero-id .name .tag { color: var(--dim); font-weight: 700; font-size: 17px; }
  .hero-id .sub { color: var(--muted); font-weight: 600; font-size: 12px; margin-top: 5px; display: flex; align-items: center; gap: 8px; }
  .hero-id .sub .d { width: 3px; height: 3px; border-radius: 50%; background: var(--border2); }
  .rankline { display: flex; align-items: center; gap: 16px; margin-top: 14px; flex-wrap: wrap; }
  .rankchip { display: flex; align-items: center; gap: 9px; }
  .rankchip .ti { width: 26px; height: 26px; }
  .rankchip .t { font-family: var(--disp); font-weight: 700; font-size: 13px; color: var(--tier); text-transform: uppercase; letter-spacing: .2px; line-height: 1.15; }
  .rankchip .rr { color: var(--dim); font-size: 10.5px; font-weight: 600; }
  .peakchip { display: flex; align-items: center; gap: 8px; color: var(--muted); font-size: 12px; font-weight: 600; }
  .peakchip .ti.sm { width: 20px; height: 20px; }
  .peakchip .pk { color: var(--peak-tier); font-family: var(--disp); font-weight: 800; text-transform: uppercase; letter-spacing: .2px; }
  .rrbar-wrap { margin-top: 14px; max-width: 320px; }
  .rrbar { height: 5px; border-radius: 3px; background: var(--surface2); overflow: hidden; border: 1px solid var(--border); }
  .rrbar > i { display: block; height: 100%; border-radius: 3px; background: var(--tier); }
  .rrbar-lbl { display: flex; justify-content: space-between; margin-top: 6px; font-size: 10px; font-weight: 700; color: var(--dim); text-transform: uppercase; letter-spacing: .4px; }

  .hero-form { text-align: right; align-self: flex-start; }
  .hero-form .lbl { font-size: 10px; font-weight: 700; color: var(--dim); text-transform: uppercase; letter-spacing: .5px; margin-bottom: 8px; }
  .pips { display: flex; gap: 4px; justify-content: flex-end; flex-wrap: wrap; }
  .pip { width: 15px; height: 15px; border-radius: 4px; display: grid; place-items: center; font-family: var(--disp); font-size: 9px; font-weight: 800; color: #0b0c10; }
  .pip.w { background: var(--good); } .pip.l { background: var(--bad); } .pip.u { background: var(--border2); color: var(--dim); }
  .hero-form .rec { margin-top: 9px; font-size: 12px; font-weight: 600; color: var(--muted); }
  .hero-form .rec b { color: var(--text); font-family: var(--disp); font-weight: 800; }

  /* ── STAT TILES ── */
  .stats { display: grid; grid-template-columns: repeat(6, 1fr); gap: 10px; margin-bottom: 14px; }
  .tile { background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 14px 15px; overflow: hidden; }
  .tile .v { font-family: var(--disp); font-size: 23px; font-weight: 800; letter-spacing: -.4px; line-height: 1; }
  .tile .k { font-size: 10px; font-weight: 700; color: var(--dim); text-transform: uppercase; letter-spacing: .5px; margin-top: 8px; }
  .tile .sub { font-size: 11px; font-weight: 500; color: var(--muted); margin-top: 4px; }
  .v.g { color: var(--good); } .v.b { color: var(--bad); } .v.n { color: var(--text); } .v.warm { color: var(--warn); }
  .agentchip { display: flex; align-items: center; gap: 9px; }
  .agentchip .mono-face { position: relative; width: 30px; height: 30px; border-radius: 8px; display: grid; place-items: center; font-family: var(--disp); font-weight: 800; font-size: 11px; color: #0b0c10; overflow: hidden; }
  .agentchip .mono-face img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .agentchip .ag-name { font-family: var(--disp); font-weight: 800; font-size: 15px; }

  /* ── MATCH LIST ── */
  .listhead { display: flex; align-items: center; gap: 12px; margin: 20px 0 10px; }
  .listhead h2 { font-family: var(--disp); font-size: 12px; margin: 0; font-weight: 800; letter-spacing: .4px; text-transform: uppercase; color: var(--muted); }
  .listhead .rule { flex: 1; height: 1px; background: var(--border); }
  .matches { display: flex; flex-direction: column; gap: 6px; }
  .m { display: grid; grid-template-columns: 3px 42px 1.5fr 92px 1.1fr 66px 60px; gap: 14px; align-items: center;
    background: var(--surface); border: 1px solid var(--border); border-radius: 10px; padding: 9px 15px 9px 0; transition: border-color .12s, background .12s; }
  .m.win { --rc: var(--good); } .m.loss { --rc: var(--bad); } .m.draw { --rc: var(--warn); }
  .m:hover { border-color: var(--border2); background: var(--surface2); }
  .m .stripe { align-self: stretch; border-radius: 10px 0 0 10px; background: var(--rc); margin: -9px 0; }
  .m .face { position: relative; width: 42px; height: 42px; border-radius: 8px; display: grid; place-items: center; font-family: var(--disp); font-weight: 800; font-size: 14px; color: #0b0c10; overflow: hidden; }
  .m .face img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .m .who { min-width: 0; }
  .m .who .agn { font-family: var(--disp); font-weight: 700; font-size: 14px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .m .who .mvp { display: inline-block; font-size: 8px; font-weight: 800; letter-spacing: .4px; padding: 1px 4px; border-radius: 3px; margin-left: 6px; vertical-align: middle; color: #0b0c10; }
  .m .who .mvp.match { background: var(--warn); }
  .m .who .mvp.team { background: color-mix(in srgb, var(--warn) 45%, var(--border2)); color: var(--text); }
  .m .who .mp { font-size: 11px; color: var(--dim); font-weight: 500; margin-top: 1px; }
  .m .result { text-align: center; }
  .m .result .rr2 { font-family: var(--disp); font-weight: 800; font-size: 15px; letter-spacing: .3px; }
  .m.win .result .rr2 { color: var(--good); } .m.loss .result .rr2 { color: var(--bad); } .m.draw .result .rr2 { color: var(--warn); }
  .m .result .wl { font-size: 10px; font-weight: 700; letter-spacing: .3px; color: var(--dim); margin-top: 2px; }
  .m .kda .nums { font-family: var(--disp); font-size: 14px; font-weight: 600; } .m .kda .nums b { font-weight: 800; }
  .m .kda .kdr { font-size: 11px; color: var(--dim); font-weight: 600; margin-top: 1px; }
  .m .acs, .m .hs { text-align: center; }
  .m .acs .v2 { font-family: var(--disp); font-weight: 800; font-size: 14px; }
  .m .hs .v2 { font-family: var(--disp); font-weight: 700; font-size: 13px; color: var(--muted); }
  .m .acs .l2, .m .hs .l2 { font-size: 9px; font-weight: 700; color: var(--dim); text-transform: uppercase; letter-spacing: .4px; margin-top: 2px; }
  .acs .v2.g { color: var(--good); } .acs .v2.b { color: var(--bad); } .acs .v2.n { color: var(--text); }
</style>
