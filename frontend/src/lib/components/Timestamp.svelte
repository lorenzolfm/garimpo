<script lang="ts">
  import { viewerZone } from "$lib/viewer-zone.svelte";
  import { formatTimestamp, utcTitle } from "$lib/format";

  let { iso }: { iso: string | null | undefined } = $props();
</script>

{#if iso && Number.isFinite(Date.parse(iso))}
  <time datetime={iso} title={utcTitle(iso)}>{formatTimestamp(iso, viewerZone.current)}</time>
{:else}
  —
{/if}
