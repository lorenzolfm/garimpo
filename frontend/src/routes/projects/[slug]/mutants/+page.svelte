<script lang="ts">
  import MutationReport from "$lib/components/MutationReport.svelte";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();
</script>

<div class="space-y-4">
  <h2 class="text-lg font-semibold">Latest mutation results by target</h2>
  {#each data.reports as report (report.jobId)}
    <MutationReport {report} projectPage />
  {:else}
    <p class="text-sm text-fg-secondary">
      No mutation results yet. <a href="/schedule" class="text-accent">Book a mutation slot</a>
    </p>
  {/each}
</div>
