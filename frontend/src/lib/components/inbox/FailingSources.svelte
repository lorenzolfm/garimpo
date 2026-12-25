<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { AlertBanner } from "$lib/components/ui";
  import { CHECKED_SOURCES, labelIn, type SourceCheckView } from "$lib/inbox";

  let { checks }: { checks: SourceCheckView[] } = $props();
</script>

{#each checks as { source, failure } (source)}
  {#if failure}
    <AlertBanner tone="warning" title={`${labelIn(CHECKED_SOURCES, source)} can't be checked`}>
      <p class="wrap-anywhere">
        It fails since <Timestamp iso={failure.since} />: {failure.error}
      </p>
    </AlertBanner>
  {/if}
{/each}
