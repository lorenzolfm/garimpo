<script lang="ts">
  import { enhance } from "$app/forms";
  import Button from "$lib/components/ui/Button.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import type { RerunSubmit, RerunTarget } from "$lib/run-rerun";
  import type { JobView } from "$lib/runs";

  interface Props {
    job: JobView;
    hasDownstream: boolean;
    rerunning: RerunTarget | null;
    submitRerun: (getTarget: () => RerunTarget) => RerunSubmit;
  }

  let { job, hasDownstream, rerunning, submitRerun }: Props = $props();

  const rerunningJob = $derived(
    rerunning?.kind === "job" && rerunning.id === job.id ? rerunning : null,
  );
</script>

{#snippet rerunForm(includeDownstream: boolean)}
  <form
    method="POST"
    action="?/rerun"
    use:enhance={submitRerun(() => ({
      kind: "job",
      id: job.id,
      name: job.name,
      includeDownstream,
    }))}
  >
    <HiddenInput name="jobId" value={job.id} />
    <HiddenInput name="includeDownstream" value={includeDownstream ? "true" : "false"} />
    <Button
      type="submit"
      variant={includeDownstream ? "warning" : "secondary"}
      size="sm"
      disabled={rerunning !== null}
      aria-label={includeDownstream ? `Rerun ${job.name} with downstream` : `Rerun job ${job.name}`}
      class="min-h-9 whitespace-nowrap"
    >
      {#if rerunningJob?.includeDownstream === includeDownstream}
        Rerunning…
      {:else}
        {includeDownstream ? "Rerun with downstream" : "Rerun job"}
      {/if}
    </Button>
  </form>
{/snippet}

{@render rerunForm(false)}
{#if hasDownstream}
  {@render rerunForm(true)}
{/if}
