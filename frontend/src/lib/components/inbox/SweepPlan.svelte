<script lang="ts">
  import { checkName } from "$lib/inbox";
  import type { SweepReportView } from "$lib/server/sentinel";

  let { report }: { report: SweepReportView } = $props();

  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";
</script>

<div class="space-y-4 text-sm">
  <p>
    It saw {report.observed}
    {report.observed === 1 ? "finding" : "findings"}, and {report.failures}
    {report.failures === 1 ? "check" : "checks"} failed.
  </p>
  {#if report.failedProbes.length > 0}
    <ul aria-label="Failed checks" class="list-disc space-y-1 pl-5 text-fg-secondary">
      {#each report.failedProbes as { probe, error }}
        <li class="wrap-anywhere">
          <span title={probe} class="font-medium">{checkName(probe)}</span>: {error}
        </li>
      {/each}
    </ul>
  {/if}
  <dl class="flex flex-wrap gap-x-5 gap-y-2">
    {#each report.tally as { name, count } (name)}
      <div class="flex gap-2">
        <dt class="text-fg-secondary">{name}</dt>
        <dd class="font-mono">{count}</dd>
      </div>
    {/each}
  </dl>
  {#if report.steps.length > 0}
    <ul aria-label="What it decided" class="divide-y divide-border-subtle">
      {#each report.steps as step}
        <li class="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2">
          <span class="w-20 shrink-0 font-medium capitalize">{step.decided}</span>
          <a href={`/inbox/finding/${step.fingerprint}`} class={[link, "wrap-anywhere"]}>
            {step.title || step.fingerprint}
          </a>
          {#if step.issueUrl}
            <a href={step.issueUrl} rel="noopener noreferrer" class={link}>
              Issue<span class="sr-only"> of {step.title || step.fingerprint}</span>
            </a>
          {/if}
          {#if step.reason}
            <span class="wrap-anywhere text-fg-secondary">{step.reason}</span>
          {/if}
        </li>
      {/each}
    </ul>
    {#if report.stepsTotal > report.steps.length}
      <p class="text-fg-secondary">
        Only the first {report.steps.length} of {report.stepsTotal} are here.
      </p>
    {/if}
  {:else}
    <p class="text-fg-secondary">It had nothing to decide.</p>
  {/if}
</div>
