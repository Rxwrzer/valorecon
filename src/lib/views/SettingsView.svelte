<svelte:options runes={true} />
<script lang="ts">
  import { api, type AppSettings, type CacheInfo } from "$lib/api";
  import { check } from "@tauri-apps/plugin-updater";

  let settings = $state<AppSettings | null>(null);
  let keyInput = $state("");
  let regionValue = $state("");
  let pollSeconds = $state(7);
  let henrikRateLimit = $state(30);
  let liveUseHenrik = $state(false);
  let cacheCapMb = $state(25);
  let cache = $state<CacheInfo | null>(null);
  let freeMbInput = $state(10);
  let cacheBusy = $state(false);
  let saved = $state(false);
  let saving = $state(false);
  let updateStatus = $state<"idle" | "checking" | "available" | "uptodate" | "installing" | "error">("idle");
  let updateVersion = $state("");

  async function load() {
    try {
      settings = await api.getSettings();
      regionValue = settings.region_override || "";
      pollSeconds = settings.poll_seconds || 7;
      henrikRateLimit = settings.henrik_rate_limit ?? 30;
      liveUseHenrik = settings.live_use_henrik ?? false;
      cacheCapMb = settings.cache_cap_mb ?? 25;
    } catch {}
    loadCache();
  }
  load();

  async function loadCache() {
    try { cache = await api.cacheInfo(); } catch {}
  }
  function fmtMB(bytes: number): string {
    return (bytes / (1024 * 1024)).toFixed(bytes < 1024 * 1024 ? 2 : 1) + " MB";
  }
  async function freeCache() {
    if (cacheBusy || freeMbInput <= 0) return;
    cacheBusy = true;
    try { await api.cacheFree(freeMbInput); await loadCache(); } catch {}
    cacheBusy = false;
  }
  async function clearCache() {
    cacheBusy = true;
    try { await api.cacheClear(); await loadCache(); } catch {}
    cacheBusy = false;
  }

  async function save() {
    saving = true;
    try {
      // The key field is never prefilled (it shows only a hint), so an empty
      // field means "unchanged". Sending it anyway wiped the stored key
      // whenever any other setting was saved.
      const key = keyInput.trim();
      await api.saveSettings({
        ...(key ? { henrik_key: key } : {}),
        region_override: regionValue,
        poll_seconds: pollSeconds,
        henrik_rate_limit: henrikRateLimit,
        live_use_henrik: liveUseHenrik,
        cache_cap_mb: cacheCapMb,
      });
      keyInput = "";
      saved = true;
      setTimeout(() => { saved = false; }, 2000);
      await load();
    } catch {}
    saving = false;
  }

  async function checkUpdate() {
    updateStatus = "checking";
    try {
      const update = await check();
      if (update?.available) {
        updateVersion = update.version;
        updateStatus = "available";
      } else {
        updateStatus = "uptodate";
      }
    } catch (e) {
      updateStatus = "error";
      updateVersion = String(e);
    }
  }

  async function installUpdate() {
    updateStatus = "installing";
    try {
      const update = await check();
      if (!update) {
        // Nothing to install any more (already updated meanwhile); without
        // this the page stayed on "installing" for good.
        updateStatus = "uptodate";
        return;
      }
      await update.downloadAndInstall();
    } catch (e) {
      updateStatus = "error";
      updateVersion = String(e);
    }
  }
</script>

<div class="mhead"><h2>Settings</h2></div>

{#if settings}
  <div class="form">
    <div>
      <label for="henrik-key">HenrikDev API key <span class="muted">(only needed for player Lookup)</span></label>
      <input
        id="henrik-key"
        bind:value={keyInput}
        placeholder={settings.has_key
          ? `key set (${settings.key_hint}) — leave blank to keep`
          : "paste key to enable lookup"}
      />
      <div class="muted" style="font-size:12px;margin-top:6px">
        Free key from the HenrikDev Discord. Leave blank to keep the current one.
      </div>
    </div>

    <div>
      <label for="region-select">Region</label>
      <select id="region-select" bind:value={regionValue}>
        <option value="">Auto-detect</option>
        <option value="na">NA</option>
        <option value="eu">EU</option>
        <option value="ap">AP</option>
        <option value="kr">KR</option>
        <option value="latam">LATAM</option>
        <option value="br">BR</option>
      </select>
    </div>

    <div>
      <label for="poll-seconds">Refresh interval (seconds)</label>
      <input id="poll-seconds" type="number" min="3" max="60" bind:value={pollSeconds} />
    </div>

    <div>
      <label for="henrik-rate-limit">HenrikDev requests per minute <span class="muted">(10–300, default 30)</span></label>
      <input id="henrik-rate-limit" type="number" min="10" max="300" bind:value={henrikRateLimit} />
    </div>

    <div class="toggle-row">
      <input id="live-use-henrik" type="checkbox" bind:checked={liveUseHenrik} />
      <label for="live-use-henrik">Use HenrikDev for deeper live stats <span class="muted">(requires API key)</span></label>
    </div>

    <div>
      <button class="primary" onclick={save} disabled={saving}>
        {saving ? "Saving…" : "Save"}
      </button>
      {#if saved}<span class="ok" style="margin-left:12px">Saved.</span>{/if}
    </div>

    {#if cache}
      {@const cap = cache.cap_bytes}
      {@const used = cache.cache_bytes + cache.profile_bytes}
      {@const denom = Math.max(cap, used, 1)}
      <div class="storage">
        <div class="st-h">Local storage <span class="muted">— stored on this PC only, never uploaded</span></div>
        <div class="bar">
          <div class="seg profile" style="width:{(cache.profile_bytes / denom) * 100}%"></div>
          <div class="seg cache" style="width:{(cache.cache_bytes / denom) * 100}%"></div>
        </div>
        <div class="legend">
          <span><i class="dot profile"></i> Your profile data <b>{fmtMB(cache.profile_bytes)}</b></span>
          <span><i class="dot cache"></i> Cached lobbies <b>{fmtMB(cache.cache_bytes)}</b> <span class="muted">({cache.cache_matches} matches)</span></span>
          <span class="muted">of {fmtMB(cap)} cap</span>
        </div>
        <div class="st-controls">
          <label class="inl">Cache cap
            <input type="number" min="5" max="500" bind:value={cacheCapMb} style="width:70px" /> MB
          </label>
          <span class="muted" style="font-size:11px">applied on Save</span>
          <span class="grow"></span>
          <label class="inl">Free
            <input type="number" min="1" bind:value={freeMbInput} style="width:62px" /> MB
          </label>
          <button class="ghost sm" onclick={freeCache} disabled={cacheBusy}>Free up</button>
          <button class="ghost sm danger" onclick={clearCache} disabled={cacheBusy}>Clear all</button>
        </div>
        <div class="muted" style="font-size:11px;margin-top:9px;line-height:1.5">
          Cached lobby stats make repeat lobbies load instantly. When the cap is reached the
          <b>oldest</b> cached matches are removed first. These controls never touch your profile data.
        </div>
      </div>
    {/if}

    <div class="privacy">
      <div class="privacy-h">Privacy &amp; Safety</div>
      <p>
        ValoRecon is <b>read-only</b> — it never injects into VALORANT, reads no game
        memory, and automates nothing. Live data comes from the same local client API
        the game's own UI uses.
      </p>
      <p>
        Nothing leaves your PC unless you use <b>Lookup</b> or opt into deeper stats —
        then the searched Riot ID and your HenrikDev key are sent to the HenrikDev API.
        No account, no telemetry. Key &amp; cache live in <code>%APPDATA%\ValoRecon</code>.
      </p>
    </div>

    <div class="update-row">
      <div class="version">ValoRecon {settings.version} · Not affiliated with Riot Games</div>
      {#if updateStatus === "idle"}
        <button class="ghost sm" onclick={checkUpdate}>Check for updates</button>
      {:else if updateStatus === "checking"}
        <span class="muted" style="font-size:12px">Checking…</span>
      {:else if updateStatus === "uptodate"}
        <span class="ok" style="font-size:12px">Up to date</span>
      {:else if updateStatus === "available"}
        <button class="primary sm" onclick={installUpdate}>Update to v{updateVersion}</button>
      {:else if updateStatus === "installing"}
        <span class="muted" style="font-size:12px">Downloading…</span>
      {:else if updateStatus === "error"}
        <span class="bad" style="font-size:11px" title={updateVersion}>Check failed</span>
      {/if}
    </div>
  </div>
{:else}
  <div class="hint">Loading settings…</div>
{/if}

<style>
.mhead { display: flex; align-items: center; gap: 12px; margin: 0 0 16px; }
.mhead h2 { font-family: var(--disp); font-size: 13px; margin: 0; font-weight: 800; letter-spacing: .4px; text-transform: uppercase; color: var(--muted); }
.form { max-width: 460px; display: flex; flex-direction: column; gap: 15px; }
.form label { font-size: 11px; color: var(--muted); display: block; margin-bottom: 7px; font-weight: 700; text-transform: uppercase; letter-spacing: .3px; }
.storage { max-width: 520px; margin-top: 20px; background: var(--surface); border: 1px solid var(--border); border-radius: 11px; padding: 14px 16px; }
.st-h { font-size: 11px; font-weight: 800; color: var(--muted); text-transform: uppercase; letter-spacing: .5px; margin-bottom: 11px; }
.bar { display: flex; height: 11px; border-radius: 6px; overflow: hidden; background: var(--surface2); border: 1px solid var(--border); }
.bar .seg { height: 100%; transition: width .3s; }
.bar .seg.profile { background: var(--accent); }
.bar .seg.cache { background: var(--blue); }
.legend { display: flex; flex-wrap: wrap; gap: 6px 16px; margin-top: 9px; font-size: 11.5px; font-weight: 700; color: var(--muted); }
.legend b { color: var(--text); font-variant-numeric: tabular-nums; }
.legend .dot { display: inline-block; width: 9px; height: 9px; border-radius: 3px; margin-right: 5px; vertical-align: middle; }
.legend .dot.profile { background: var(--accent); }
.legend .dot.cache { background: var(--blue); }
.st-controls { display: flex; align-items: center; gap: 9px; margin-top: 13px; flex-wrap: wrap; }
.st-controls .inl { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; font-weight: 700; color: var(--muted); text-transform: none; letter-spacing: 0; margin: 0; }
.st-controls .inl input { width: auto; }
.st-controls .grow { flex: 1; }
.privacy { max-width: 520px; margin-top: 20px; background: var(--panel2); border: 1px solid var(--line); border-radius: 11px; padding: 14px 16px; }
.privacy-h { font-size: 11px; font-weight: 800; color: var(--muted); text-transform: uppercase; letter-spacing: .6px; margin-bottom: 9px; }
.privacy p { margin: 0 0 9px; font-size: 12px; line-height: 1.5; color: var(--dim); }
.privacy p:last-child { margin-bottom: 0; }
.privacy b { color: var(--text); font-weight: 800; }
.privacy code { background: var(--panel3); padding: 1px 5px; border-radius: 4px; font-size: 11px; color: var(--muted); }
.update-row { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-top: 16px; }
.version { color: var(--dim); font-size: 11px; }
.toggle-row { display: flex; align-items: center; gap: 10px; }
.toggle-row input[type="checkbox"] { width: 16px; height: 16px; accent-color: var(--accent); }
.toggle-row label { font-size: 12px; color: var(--muted); font-weight: 800; text-transform: uppercase; letter-spacing: .3px; margin: 0; }
</style>
