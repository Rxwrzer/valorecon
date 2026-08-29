<svelte:options runes={true} />
<script lang="ts">
  import type { RankInfo } from "$lib/api";
  import Skeleton from "./Skeleton.svelte";

  let { rank, pending = false, size = "normal" } = $props<{
    rank: RankInfo;
    pending?: boolean;
    size?: "normal" | "small";
  }>();
</script>

{#if pending}
  <div class="rank rank-{size}">
    <Skeleton width="32px" height="32px" radius="8px" />
    <div>
      <Skeleton width="64px" height="12px" radius="4px" />
      <Skeleton width="40px" height="10px" radius="4px" style="margin-top:4px" />
    </div>
  </div>
{:else}
  <div class="rank rank-{size}" style="--tier:{rank.tier_color}">
    {#if rank.tier_icon}
      <img src={rank.tier_icon} alt={rank.tier_name}
           style="width:{size==='small'?'22px':'32px'};height:{size==='small'?'22px':'32px'}"
           onerror={(e) => (e.currentTarget as HTMLElement).style.display='none'} />
    {/if}
    <div>
      <div class="t" style="color:{rank.tier_color}">{rank.tier_name}</div>
      {#if size === "normal" && rank.tier > 0}
        <div class="rr">{rank.rr} RR</div>
      {/if}
    </div>
  </div>
{/if}

<style>
.rank {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 2px 4px;
}
.rank-small { gap: 7px; }
.t {
  font-family: var(--disp);
  font-weight: 700;
  font-size: 12.5px;
  line-height: 1.15;
  text-transform: uppercase;
  letter-spacing: .2px;
}
.rr { color: var(--dim); font-size: 10px; font-weight: 600; letter-spacing: .2px; }
</style>
