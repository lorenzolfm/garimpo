<script lang="ts">
  import { SurfaceCard } from "$lib/components/ui";
  import { formatBytes } from "$lib/fuzz";
  import { groupStepArtifactsByJob, type StepArtifactView } from "$lib/runs";

  let {
    runId,
    artifacts,
  }: {
    runId: string;
    artifacts: readonly StepArtifactView[];
  } = $props();

  const groups = $derived(groupStepArtifactsByJob(artifacts));
</script>

{#if groups.length > 0}
  <section aria-labelledby="run-artifacts-heading">
    <SurfaceCard padding="none" class="overflow-hidden">
      <header
        class="flex flex-wrap items-center justify-between gap-2 border-b border-border-subtle
               bg-surface-header/60 px-5 py-3"
      >
        <div class="flex items-center gap-2.5">
          <h2
            id="run-artifacts-heading"
            class="font-mono text-xs font-semibold tracking-wide text-fg-primary uppercase"
          >
            Artifacts
          </h2>
          <span class="font-mono text-xs text-fg-muted">
            {`${artifacts.length} ${artifacts.length === 1 ? "file" : "files"}`}
          </span>
        </div>
      </header>

      <div class="divide-y divide-border-subtle">
        {#each groups as group (group.jobPublicId || group.jobName)}
          {@const countLabel =
            group.artifacts.length === 1 ? "1 artifact" : `${group.artifacts.length} artifacts`}
          <div class="px-5 py-3.5">
            <div class="mb-2 flex items-center justify-between gap-2">
              <h3 class="font-mono text-xs font-semibold text-fg-primary">
                {group.jobName}
              </h3>
              <span class="font-mono text-xs text-fg-muted">
                {countLabel}
              </span>
            </div>

            <ul class="divide-y divide-border-subtle rounded-control border border-border-subtle">
              {#each group.artifacts as artifact (artifact.publicId)}
                <li
                  class="flex flex-wrap items-center justify-between gap-3 bg-surface/50 px-3.5
                         py-2.5"
                >
                  <div class="min-w-0 flex-1">
                    <div class="flex flex-wrap items-center gap-2">
                      <span class="font-mono text-xs wrap-anywhere text-fg-primary">
                        {artifact.displayPath}
                      </span>
                      {#if artifact.artifactName}
                        <span
                          class="rounded-sm border border-border-subtle bg-surface-elevated px-1.5
                                 py-0.5 font-mono text-[11px] text-fg-secondary"
                        >
                          {artifact.artifactName}
                        </span>
                      {/if}
                      {#if artifact.attempt > 1}
                        <span class="font-mono text-[11px] text-fg-muted">
                          {`attempt ${artifact.attempt}`}
                        </span>
                      {/if}
                    </div>
                  </div>
                  <div class="flex shrink-0 items-center gap-3">
                    <span class="font-mono text-xs text-fg-muted">
                      {formatBytes(artifact.sizeBytes)}
                    </span>
                    <a
                      href={`/runs/${runId}/artifacts/${artifact.publicId}/download`}
                      download
                      class="inline-flex min-h-9 items-center rounded-control border
                             border-border-default bg-surface-elevated px-3 font-mono text-xs
                             font-medium text-fg-primary transition-colors
                             hover:border-border-strong hover:bg-surface"
                    >
                      Download
                    </a>
                  </div>
                </li>
              {/each}
            </ul>
          </div>
        {/each}
      </div>
    </SurfaceCard>
  </section>
{/if}
