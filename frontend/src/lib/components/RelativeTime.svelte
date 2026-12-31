<script lang="ts">
  import { clock } from "$lib/clock.svelte";
  import { exactTime } from "$lib/format";
  import { activityText } from "$lib/inbox";

  interface Props {
    iso: string | null | undefined;
    now?: number;
    text?: (iso: string, now: number) => string;
  }

  let { iso, now, text = activityText }: Props = $props();
</script>

{#if iso && Number.isFinite(Date.parse(iso))}
  <time datetime={iso} title={exactTime(iso)}>{text(iso, now ?? clock.current)}</time>
{:else}
  —
{/if}
