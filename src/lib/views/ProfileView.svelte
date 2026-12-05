<svelte:options runes={true} />
<script lang="ts">
  import { api, type Profile, type ProfileDeep, type PlayerStats, type RRHistoryPoint } from "$lib/api";
  import MatchModal from "$lib/components/MatchModal.svelte";
  import { agentColor, monogram } from "$lib/agents";

  let openMatchId = $state<string | null>(null);

  let loading = $state(true);
  let profile = $state<Profile | null>(null);
  let error = $state("");

  // Deep pull state
  let pullRunning = $state(false);
  let pullMsg = $state("");
  let pullMsgClass = $state("pullmsg muted");
  let pullPct = $state<number | null>(null);
  let pullCountInput = $state(50);
  let pullSource = $state<"riot" | "henrik">("riot");
  let hasKey = $state(false);
  let filling = $state(false);
  let pollTimer: ReturnType<typeof setTimeout> | null = null;

  async function load() {
    loading = true; error = "";
    try {
      const s = await api.getSettings();
      pullSource = s.pull_source; hasKey = s.has_key;
      pullCountInput = s.profile_pull_target ?? 50;
    } catch {}
    try {
      const p = await api.refreshProfile();
      if ("error" in p && p.error) { error = p.error; }
      else { profile = p as Profile; }
    } catch (e) { error = String(e); }
    loading = false;
    fillRecent();
  }
  load();
  // A pull keeps running in the backend while this view is closed. Ask once
  // on open, so coming back shows its progress instead of a fresh Pull button
  // that only answers "Pull already running".
  let alive = true;
  pollPull(true);
  $effect(() => () => {
    // Leaving the view stops the progress polling; the pull itself goes on.
    alive = false;
    if (pollTimer) clearTimeout(pollTimer);
    pollTimer = null;
  });

  // Auto-fill recent history rows that have no stats yet (showing "—").
  async function fillRecent() {
    if (filling || !profile?.history?.some((h) => h.kills < 0)) return;
    filling = true;
    try {
      const r = await api.profileFillRecent();
      if (r.filled > 0 && profile) {
        profile = { ...profile, history: r.history };
        // The new games also count towards the act and lifetime numbers.
        const d = await api.profileStats();
        if (profile && !d.error) profile = { ...profile, deep: d as ProfileDeep };
      }
    } catch {}
    filling = false;
  }

  function hideImg(e: Event) { (e.currentTarget as HTMLElement).style.display = "none"; }

  function statVal(v: number | null, suffix = "") { return v != null ? v + suffix : "—"; }
  function statCls(v: number | null, good: number, bad: number) {
    if (v == null) return "";
    return v >= good ? "g" : v < bad ? "b" : "";
  }

  // Form pips + RR area chart from history (oldest → newest).
  const chrono = $derived.by(() => (profile?.history ? [...profile.history].reverse() : []));
  // One outcome per game, used by the form strip and the match rows alike:
  // the stored result when there is one, else the RR sign. 0 RR without a
  // stored result is unknown (a draw, or a loss the rank shield absorbed) —
  // it used to show a green pip while being counted as a loss.
  type Outcome = "win" | "loss" | "draw" | "";
  const outcomeOf = (h: { result?: string; rr_change: number }): Outcome =>
    (h.result as Outcome) || (h.rr_change > 0 ? "win" : h.rr_change < 0 ? "loss" : "");
  const form = $derived.by(() => {
    const c = chrono.slice(-12);
    const pips = c.map(outcomeOf);
    const wins = pips.filter((o) => o === "win").length;
    const losses = pips.filter((o) => o === "loss").length;
    return { pips, wins, losses, n: c.length };
  });
  // Chart is drawn in real pixels (width bound to its container) so nothing is
  // stretched, and the Y scale keeps a minimum span so small RR swings stay small.
  let chartW = $state(600);
  const chart = $derived.by(() => {
    const h = chrono;
    if (h.length < 2) return null;
    const W = Math.max(chartW, 200), H = 96, padX = 3, padY = 12;
    const ys = h.map((x) => x.elo);
    const dmin = Math.min(...ys), dmax = Math.max(...ys);
    const span = Math.max(dmax - dmin, 100); // floor so a calm act doesn't fill the height
    const mid = (dmax + dmin) / 2, lo = mid - span / 2, hi = mid + span / 2;
    const X = (i: number) => padX + (i / (h.length - 1)) * (W - 2 * padX);
    const Y = (v: number) => padY + (1 - (v - lo) / (hi - lo)) * (H - 2 * padY);
    const pts = h.map((x, i) => [X(i), Y(x.elo)] as const);
    const line = pts.map((p) => `${p[0].toFixed(1)},${p[1].toFixed(1)}`).join(" ");
    const area = `${padX},${H - padY} ${line} ${(W - padX).toFixed(1)},${(H - padY).toFixed(1)}`;
    const dots = pts.map((p, i) => ({ x: p[0], y: p[1], up: h[i].rr_change >= 0 }));
    return { W, H, line, area, dots, end: pts[pts.length - 1] };
  });

  async function startPull(max: boolean) {
    const n = max ? 0 : Math.max(1, pullCountInput);
    pullRunning = true; pullMsg = ""; pullMsgClass = "pullmsg";
    try {
      const r = await api.profilePullStart(n, max);
      if (r.error) {
        // One is already under way: follow it instead of giving up.
        if (/already running/i.test(r.error)) { schedulePollPull(); return; }
        pullMsgClass = "pullmsg b"; pullMsg = r.error; pullRunning = false; return;
      }
    } catch { pullRunning = false; return; }
    schedulePollPull();
  }
  async function stopPull() { try { await api.profilePullCancel(); } catch {} }
  function schedulePollPull() {
    if (!alive) return;
    if (pollTimer) clearTimeout(pollTimer);
    pollTimer = setTimeout(() => pollPull(), 800);
  }
  /** `onOpen`: only pick up a pull that is still running; a finished one's
   * "Done" message from earlier is not news. */
  async function pollPull(onOpen = false) {
    let st;
    try { st = await api.profilePullStatus(); } catch { if (!onOpen) schedulePollPull(); return; }
    if (onOpen && !st.running) return;
    pullRunning = st.running;
    if (st.running) {
      const of = st.want_max ? "" : ` / ${st.target}`;
      pullMsgClass = "pullmsg";
      pullMsg = st.bucket_full_in > 0
        ? `Pulled ${st.added}${of} · rate limit — resuming in ${st.bucket_full_in}s`
        : `Pulled ${st.added}${of} · fetching…`;
      pullPct = st.want_max ? null : Math.min(100, Math.round(100 * st.added / Math.max(1, st.target)));
    } else {
      pullPct = null;
      if (st.error) { pullMsgClass = "pullmsg b"; pullMsg = st.error; }
      else if (st.done) {
        pullMsgClass = "pullmsg g";
        pullMsg = `Done — ${st.total_games} stored.`;
        if (st.history_end && st.history_seen) pullMsg += ` Riot exposes ~${st.history_seen} recent comp games.`;
      }
    }
    try { const d = await api.profileStats(); if (profile && !d.error) profile = { ...profile, deep: d as ProfileDeep }; } catch {}
    if (st.running) schedulePollPull();
  }
  async function setSrc(src: "riot" | "henrik") { pullSource = src; try { await api.saveSettings({ pull_source: src }); } catch {} }

  function rankColor(c?: string) { return c && c !== "" ? c : "#8b90a0"; }
</script>

<div class="mhead">
  <h2>Your Rank</h2>
  <span class="spacer"></span>
  <button class="primary" onclick={load} disabled={loading}>{loading ? "Loading…" : "Refresh"}</button>
</div>

{#if loading}
  <div class="hint"><div class="big">Loading profile…</div></div>
{:else if error}
  <div class="hint"><div class="big">Can't load profile</div>{error}</div>
{:else if profile}
  {@const tc = rankColor(profile.current.tier_color)}
  {@const pc = rankColor(profile.peak.tier_color)}

  <!-- HERO -->
  <div class="hero" style="--tier:{tc};--peak:{pc}">
    <div class="hero-badge">
      {#if profile.current.tier_icon}
        <img src={profile.current.tier_icon} alt="" onerror={hideImg} />
      {:else}<div class="card-fallback"></div>{/if}
    </div>
    <div class="hid">
      <div class="name">{profile.name || "You"}</div>
      <div class="sub">Competitive <span class="d"></span> {profile.current.tier > 0 ? "Ranked" : "Unranked"}</div>
      <div class="rankline">
        <div class="rankchip">
          {#if profile.current.tier_icon}<img class="ti" src={profile.current.tier_icon} alt="" />{/if}
          <div>
            <div class="t">{profile.current.tier_name}</div>
            {#if profile.current.tier > 0}<div class="rr">{profile.current.rr} RR</div>{/if}
          </div>
        </div>
        {#if profile.peak.tier > 0}
          <div class="peakchip">
            {#if profile.peak.tier_icon}<img class="ti sm" src={profile.peak.tier_icon} alt="" />{/if}
            <span>Peak <span class="pk">{profile.peak.tier_name}</span></span>
          </div>
        {/if}
      </div>
      {#if profile.current.tier > 0}
        <div class="rrbar-wrap">
          <div class="rrbar"><i style="width:{Math.max(4, Math.min(100, profile.current.rr))}%"></i></div>
          <div class="rrbar-lbl"><span>{profile.current.tier_name}</span><span>{profile.current.rr} / 100 RR</span></div>
        </div>
      {/if}
    </div>
    {#if form.n > 0}
      <div class="hero-form">
        <div class="lbl">Last {form.n} · Form</div>
        <div class="pips">
          {#each form.pips as o}<span class="pip {o === 'win' ? 'w' : o === 'loss' ? 'l' : 'd'}">{o === "win" ? "W" : o === "loss" ? "L" : o === "draw" ? "D" : "–"}</span>{/each}
        </div>
        <div class="rec"><b>{form.wins}</b>W · <b>{form.losses}</b>L</div>
      </div>
    {/if}
  </div>

  <!-- DEEP STATS -->
  <div class="panel">
    <div class="ph">Deep Stats — competitive averages<span class="cnt">{profile.deep?.games_total ?? 0} games stored</span></div>
    <div class="deepwrap">
      {#snippet deepBlock(title: string, agg: PlayerStats | null, games: number)}
        <div class="deepcol">
          <div class="dch"><span>{title}</span><span class="g2">{games} games</span></div>
          {#if !agg}
            <div class="dempty">No games {title === "This Act" ? "this act" : "pulled"} yet.</div>
          {:else}
            <div class="dgrid">
              <div class="dstat"><div class="dv {statCls(agg.winrate,55,45)}">{statVal(agg.winrate,"%")}</div><div class="dl">Win rate</div></div>
              <div class="dstat"><div class="dv {statCls(agg.kda,1.3,1.0)}">{agg.kda?.toFixed(2) ?? "—"}</div><div class="dl">KDA</div></div>
              <div class="dstat"><div class="dv {statCls(agg.acs,250,150)}">{statVal(agg.acs)}</div><div class="dl">ACS</div></div>
              <div class="dstat"><div class="dv {statCls(agg.adr,140,100)}">{statVal(agg.adr)}</div><div class="dl">ADR</div></div>
              <div class="dstat"><div class="dv warm">{statVal(agg.hs,"%")}</div><div class="dl">HS%</div></div>
              <div class="dstat"><div class="dv">{agg.avg_k} / {agg.avg_d} / {agg.avg_a}</div><div class="dl">Avg K/D/A</div></div>
            </div>
          {/if}
        </div>
      {/snippet}
      {@render deepBlock("Lifetime", profile.deep?.lifetime ?? null, profile.deep?.games_total ?? 0)}
      {@render deepBlock("This Act", profile.deep?.act ?? null, profile.deep?.games_act ?? 0)}
    </div>

    <div class="srcrow">
      <span class="plbl">Source</span>
      <div class="srctoggle">
        <button class={pullSource === "riot" ? "active" : ""} onclick={() => setSrc("riot")}>Riot API</button>
        <button class={pullSource === "henrik" ? "active" : ""} onclick={() => setSrc("henrik")}>HenrikDev</button>
      </div>
      <span class="srchint {pullSource === 'henrik' && !hasKey ? 'warn2' : ''}">
        {pullSource === "henrik" && !hasKey ? "Needs a HenrikDev key (Settings)."
         : pullSource === "henrik" ? "Deeper history from HenrikDev's archive."
         : "Riot client API (recent games)."}
      </span>
    </div>

    <div class="pullbar">
      <div class="pullgrp">
        <span class="plbl">Pull</span>
        <input type="number" min="1" max="5000" bind:value={pullCountInput} style="width:84px;padding:8px 10px"/>
        <span class="plbl">games</span>
        <button class="primary" onclick={() => startPull(false)} disabled={pullRunning}>Pull</button>
        <button class="ghost" onclick={() => startPull(true)} disabled={pullRunning}>Max</button>
        {#if pullRunning}<button class="ghost warn2" onclick={stopPull}>Stop</button>{/if}
      </div>
      <span class={pullMsgClass}>{pullMsg}</span>
      <span class="spacer"></span>
      <div class="pullgrp">
        <input type="number" min="1" value="20" style="width:70px;padding:8px 10px" id="delN" />
        <!-- Disabled during a pull: the pull saves its own copy of the store
             and would put deleted games back. Errors and the result show in
             the pull message instead of vanishing. -->
        <button class="ghost danger" disabled={pullRunning} onclick={async () => {
          const n = parseInt((document.getElementById('delN') as HTMLInputElement)?.value || '0');
          if (n <= 0) return;
          try {
            const removed = await api.profileDeleteOldest(n);
            pullMsgClass = "pullmsg"; pullMsg = `Deleted the ${removed} oldest stored games.`;
          } catch (e) {
            pullMsgClass = "pullmsg b"; pullMsg = String(e);
          }
          load();
        }}>Delete oldest</button>
      </div>
    </div>

    {#if pullRunning}
      <div class="pullprog"><div class="pullbar-fill {pullPct == null ? 'indet' : ''}" style="width:{pullPct == null ? 40 : pullPct}%"></div></div>
    {/if}
    <div class="pullnote">
      Riot's API only serves recent competitive games, so a one-time pull can't reach your whole history.
      Every game you play is archived permanently, so your Lifetime sample keeps growing.
    </div>
  </div>

  <!-- RR TREND -->
  {#if chrono.length >= 2}
    <div class="panel">
      <div class="ph">RR Trend <span class="cnt">last {chrono.length} games</span></div>
      <div class="chartwrap" bind:clientWidth={chartW}>
        {#if chart}
          <svg viewBox="0 0 {chart.W} {chart.H}" width="100%" height={chart.H} role="img" aria-label="RR trend">
            <defs><linearGradient id="rg" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stop-color="var(--accent)" stop-opacity=".16"/>
              <stop offset="1" stop-color="var(--accent)" stop-opacity="0"/></linearGradient></defs>
            <polygon points={chart.area} fill="url(#rg)"/>
            <polyline points={chart.line} fill="none" stroke="var(--accent)" stroke-width="1.75"
                      stroke-linejoin="round" stroke-linecap="round"/>
            {#each chart.dots as dt}
              <circle cx={dt.x} cy={dt.y} r="1.8" fill={dt.up ? "var(--good)" : "var(--bad)"}/>
            {/each}
            <circle cx={chart.end[0]} cy={chart.end[1]} r="3.4" fill="var(--accent)"
                    stroke="var(--surface)" stroke-width="1.5"/>
          </svg>
        {/if}
      </div>
    </div>
  {/if}

  <!-- RECENT GAMES -->
  <div class="listhead"><h3>Recent Competitive</h3>{#if filling}<span class="filling">filling…</span>{/if}<span class="rule"></span></div>
  {#if !profile.history.length}
    <div class="dempty">No competitive games found this act.</div>
  {:else}
    <div class="matches">
      {#each profile.history as h}
        {@const hasStats = h.kills >= 0}
        {@const up = h.rr_change >= 0}
        {@const outcome = outcomeOf(h) || "draw"}
        {@const label = outcomeOf(h) === "" ? "±0" : outcome === "win" ? "Won" : outcome === "draw" ? "Draw" : "Lost"}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="m {outcome} clickable" onclick={() => (openMatchId = h.match_id)} title="View scoreboard">
          <span class="stripe"></span>
          <span class="face" style="background:{agentColor(h.agent)}">
            {monogram(h.agent)}
            {#if h.agent_icon}<img src={h.agent_icon} alt="" onerror={hideImg} />{/if}
          </span>
          <div class="who"><div class="agn">{h.agent || h.map_name}</div><div class="mp">{h.agent ? h.map_name : h.tier_name}</div></div>
          <div class="result"><div class="rr2 mono">{label}</div><div class="wl">{h.rr_after} RR</div></div>
          <div class="kda">
            {#if hasStats}
              <div class="nums mono"><b>{h.kills}</b> / {h.deaths} / {h.assists}</div>
              <div class="kdr mono">{h.deaths > 0 ? (h.kills / h.deaths).toFixed(2) : h.kills.toFixed(2)} KD</div>
            {:else}<div class="nums muted">—</div>{/if}
          </div>
          <div class="acs"><div class="v2 {up ? 'g' : 'b'} mono">{up ? "+" : ""}{h.rr_change}</div><div class="l2">RR Δ</div></div>
          <div class="hs"><div class="v2 mono">{hasStats ? h.hs + "%" : "—"}</div><div class="l2">HS</div></div>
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
  .spacer { flex: 1; }
  .mono { font-variant-numeric: tabular-nums; font-feature-settings: "tnum" 1; }

  /* hero */
  .hero { display: grid; grid-template-columns: auto 1fr auto; gap: 22px; align-items: center;
    background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 22px 24px; margin-bottom: 14px; }
  .hero-badge { position: relative; width: 84px; height: 84px; border-radius: 12px; overflow: hidden; display: grid; place-items: center;
    background: var(--surface2); border: 1px solid var(--border2); box-shadow: var(--sh); }
  .hero-badge img { width: 58px; height: 58px; }
  .card-fallback { width: 100%; height: 100%; }
  .hid .name { font-family: var(--disp); font-size: 25px; font-weight: 900; letter-spacing: -.2px; line-height: 1.1; }
  .hid .sub { color: var(--muted); font-weight: 600; font-size: 12px; margin-top: 5px; display: flex; align-items: center; gap: 8px; }
  .hid .sub .d { width: 3px; height: 3px; border-radius: 50%; background: var(--border2); }
  .rankline { display: flex; align-items: center; gap: 16px; margin-top: 14px; flex-wrap: wrap; }
  .rankchip { display: flex; align-items: center; gap: 9px; }
  .rankchip .ti { width: 26px; height: 26px; }
  .rankchip .t { font-family: var(--disp); font-weight: 700; font-size: 13px; color: var(--tier); text-transform: uppercase; letter-spacing: .2px; line-height: 1.15; }
  .rankchip .rr { color: var(--dim); font-size: 10.5px; font-weight: 600; }
  .peakchip { display: flex; align-items: center; gap: 8px; color: var(--muted); font-size: 12px; font-weight: 600; }
  .peakchip .ti.sm { width: 20px; height: 20px; }
  .peakchip .pk { color: var(--peak); font-family: var(--disp); font-weight: 800; text-transform: uppercase; letter-spacing: .2px; }
  .rrbar-wrap { margin-top: 14px; max-width: 320px; }
  .rrbar { height: 5px; border-radius: 3px; background: var(--surface2); overflow: hidden; border: 1px solid var(--border); }
  .rrbar > i { display: block; height: 100%; border-radius: 3px; background: var(--tier); }
  .rrbar-lbl { display: flex; justify-content: space-between; margin-top: 6px; font-size: 10px; font-weight: 700; color: var(--dim); text-transform: uppercase; letter-spacing: .4px; }
  .hero-form { text-align: right; align-self: flex-start; }
  .hero-form .lbl { font-size: 10px; font-weight: 700; color: var(--dim); text-transform: uppercase; letter-spacing: .5px; margin-bottom: 8px; }
  .pips { display: flex; gap: 4px; justify-content: flex-end; flex-wrap: wrap; }
  .pip { width: 15px; height: 15px; border-radius: 4px; display: grid; place-items: center; font-family: var(--disp); font-size: 9px; font-weight: 800; color: #0b0c10; }
  .pip.w { background: var(--good); } .pip.l { background: var(--bad); } .pip.d { background: var(--warn); }
  .hero-form .rec { margin-top: 9px; font-size: 12px; font-weight: 600; color: var(--muted); }
  .hero-form .rec b { color: var(--text); font-family: var(--disp); font-weight: 800; }

  /* panels */
  .panel { background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 16px 18px; margin-bottom: 14px; }
  .chartwrap { width: 100%; }
  .chartwrap svg { display: block; width: 100%; }
  .panel .ph { font-size: 11px; font-weight: 800; color: var(--muted); text-transform: uppercase; letter-spacing: .5px; margin-bottom: 12px; display: flex; align-items: center; gap: 10px; }
  .panel .ph .cnt { margin-left: auto; color: var(--dim); font-size: 10px; font-weight: 600; letter-spacing: .3px; }
  .deepwrap { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .deepcol { background: var(--surface2); border: 1px solid var(--border); border-radius: 10px; padding: 14px 15px; }
  .dch { display: flex; justify-content: space-between; margin-bottom: 12px; font-family: var(--disp); font-weight: 800; text-transform: uppercase; letter-spacing: .3px; font-size: 12.5px; }
  .dch .g2 { color: var(--dim); font-size: 10px; font-weight: 600; }
  .dgrid { display: grid; grid-template-columns: repeat(3,1fr); gap: 12px; }
  .dstat { text-align: center; }
  .dv { font-family: var(--disp); font-weight: 800; font-size: 17px; } .dv.g { color: var(--good); } .dv.b { color: var(--bad); } .dv.warm { color: var(--warn); }
  .dl { font-size: 9px; color: var(--dim); text-transform: uppercase; letter-spacing: .4px; margin-top: 3px; font-weight: 700; }
  .dempty { color: var(--muted); text-align: center; padding: 22px 0; font-size: 13px; }

  .srcrow { display: flex; align-items: center; gap: 12px; margin-top: 15px; flex-wrap: wrap; }
  .plbl { color: var(--muted); font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: .3px; }
  .srctoggle { display: inline-flex; background: var(--surface2); border: 1px solid var(--border2); border-radius: 8px; padding: 3px; gap: 3px; }
  .srctoggle button { background: none; border: 0; color: var(--muted); font: inherit; font-weight: 600; font-size: 12px; letter-spacing: .2px; padding: 6px 14px; border-radius: 6px; cursor: pointer; transition: .15s; }
  .srctoggle button:hover { color: var(--text); }
  .srctoggle button.active { background: var(--accent); color: #fff; }
  .srchint { font-size: 11px; font-weight: 500; color: var(--dim); }
  .warn2 { color: var(--warn); }
  .pullbar { display: flex; align-items: center; gap: 12px; margin-top: 15px; flex-wrap: wrap; }
  .pullgrp { display: flex; align-items: center; gap: 8px; }
  .pullmsg { font-size: 12.5px; font-weight: 600; } .pullmsg.g { color: var(--good); } .pullmsg.b { color: var(--bad); }
  .pullprog { display: block; height: 5px; background: var(--surface2); border-radius: 4px; margin-top: 12px; overflow: hidden; }
  .pullbar-fill { height: 100%; background: var(--accent); border-radius: 4px; transition: width .3s; }
  .pullbar-fill.indet { width: 40% !important; animation: indet 1.1s ease-in-out infinite; }
  @keyframes indet { 0%{margin-left:-40%} 100%{margin-left:100%} }
  .pullnote { color: var(--dim); font-size: 11px; margin-top: 11px; line-height: 1.5; max-width: 640px; }

  /* match list */
  .listhead { display: flex; align-items: center; gap: 12px; margin: 20px 0 10px; }
  .listhead h3 { font-family: var(--disp); font-size: 12px; margin: 0; font-weight: 800; letter-spacing: .4px; text-transform: uppercase; color: var(--muted); }
  .listhead .filling { font-size: 11px; color: var(--dim); font-weight: 600; animation: pulse 1.2s ease-in-out infinite; }
  @keyframes pulse { 0%,100% { opacity: .4; } 50% { opacity: 1; } }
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
  .m .who .mp { font-size: 11px; color: var(--dim); font-weight: 500; margin-top: 1px; }
  .m .result { text-align: center; }
  .m .result .rr2 { font-family: var(--disp); font-weight: 800; font-size: 12px; letter-spacing: .4px; text-transform: uppercase; }
  .m.win .result .rr2 { color: var(--good); } .m.loss .result .rr2 { color: var(--bad); } .m.draw .result .rr2 { color: var(--warn); }
  .m .result .wl { font-size: 11px; font-weight: 600; color: var(--dim); margin-top: 2px; }
  .m .kda .nums { font-family: var(--disp); font-size: 14px; font-weight: 600; } .m .kda .nums b { font-weight: 800; }
  .m .kda .kdr { font-size: 11px; color: var(--dim); font-weight: 600; margin-top: 1px; }
  .m .acs, .m .hs { text-align: center; }
  .m .acs .v2 { font-family: var(--disp); font-weight: 800; font-size: 14px; } .m .acs .v2.g { color: var(--good); } .m .acs .v2.b { color: var(--bad); }
  .m .hs .v2 { font-family: var(--disp); font-weight: 700; font-size: 13px; color: var(--muted); }
  .m .acs .l2, .m .hs .l2 { font-size: 9px; font-weight: 700; color: var(--dim); text-transform: uppercase; letter-spacing: .4px; margin-top: 2px; }
</style>
