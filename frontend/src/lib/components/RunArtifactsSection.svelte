<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { formatBytes } from "$lib/fuzz";
  import {
    findArtifactGroupForJob,
    formatArtifactDownloadAriaLabel,
    shouldCollapseArtifactsByDefault,
    stepArtifactGroupId,
  } from "$lib/run-artifacts";
  import { groupStepArtifactsByJob, type JobView, type StepArtifactView } from "$lib/runs";
  import { NO_SCROLL_FADES, verticalScrollFades } from "$lib/scroll-fades";

  let {
    runId,
    artifacts,
    jobs = [],
    selectedJobId = null,
    hasFailingJobs = false,
    isLive = false,
    onSelectJob,
  }: {
    runId: string;
    artifacts: readonly StepArtifactView[];
    jobs?: readonly JobView[];
    selectedJobId?: string | null;
    hasFailingJobs?: boolean;
    isLive?: boolean;
    onSelectJob?: (job: JobView) => void;
  } = $props();

  type DisclosureOverride = "auto" | "expanded" | "collapsed";

  const groups = $derived(groupStepArtifactsByJob(artifacts));
  const jobsById = $derived(new Map(jobs.map((job) => [job.id, job])));
  let disclosureOverride = $state<DisclosureOverride>("auto");
  let bodyElement = $state<HTMLDivElement | null>(null);
  let verticalFades = $state.raw(NO_SCROLL_FADES);
  let destroyed = false;

  onDestroy(() => {
    destroyed = true;
  });

  $effect(() => {
    void runId;
    return () => {
      disclosureOverride = "auto";
      verticalFades = NO_SCROLL_FADES;
    };
  });

  const isExpanded = $derived(
    disclosureOverride === "auto"
      ? !shouldCollapseArtifactsByDefault(hasFailingJobs, groups.length)
      : disclosureOverride === "expanded",
  );

  function updateScrollFades() {
    if (!isExpanded || bodyElement === null || !bodyElement.isConnected) {
      verticalFades = NO_SCROLL_FADES;
      return;
    }
    verticalFades = verticalScrollFades(bodyElement);
  }

  $effect(() => {
    const element = bodyElement;
    if (!isExpanded || element === null) {
      verticalFades = NO_SCROLL_FADES;
      return;
    }
    void tick().then(() => {
      updateScrollFades();
    });
    if (typeof ResizeObserver === "undefined") {
      return;
    }
    const observer = new ResizeObserver(() => {
      updateScrollFades();
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
      verticalFades = NO_SCROLL_FADES;
    };
  });

  $effect(() => {
    void runId;
    void groups;
    if (!isExpanded || bodyElement === null) {
      verticalFades = NO_SCROLL_FADES;
      return;
    }
    void tick().then(() => {
      updateScrollFades();
    });
  });

  function toggleExpanded() {
    disclosureOverride = isExpanded ? "collapsed" : "expanded";
  }

  export async function revealJobGroup(jobId: string): Promise<boolean> {
    const targetGroup = findArtifactGroupForJob(groups, jobId);
    if (targetGroup === null) {
      return false;
    }
    const startedRunId = runId;
    disclosureOverride = "expanded";
    await tick();
    if (destroyed || runId !== startedRunId) {
      return false;
    }
    if (typeof document === "undefined") {
      return true;
    }
    const groupEl = document.getElementById(stepArtifactGroupId(targetGroup));
    if (groupEl === null) {
      return false;
    }
    const prefersReduced =
      typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    groupEl.scrollIntoView({
      behavior: prefersReduced ? "auto" : "smooth",
      block: "start",
    });
    const focusTarget =
      groupEl.querySelector<HTMLElement>("[data-artifact-job-trigger]") ??
      groupEl.querySelector<HTMLElement>("h3");
    focusTarget?.focus({ preventScroll: true });
    return true;
  }
</script>

{#if groups.length > 0}
  <section aria-labelledby="run-artifacts-heading">
    <SurfaceCard padding="none" class="overflow-hidden">
      <header
        class={[
          "flex flex-wrap items-center justify-between gap-2 bg-surface-header/60 px-5 py-3",
          isExpanded && "border-b border-border-subtle",
        ]}
      >
        <div class="flex flex-wrap items-center gap-2.5">
          <SectionHeading id="run-artifacts-heading" title="Artifacts" />
          <span
            class="rounded-sm border border-border-subtle bg-surface-elevated px-1.5 py-0.5
                   font-mono text-xs text-fg-secondary tabular-nums"
          >
            {`${artifacts.length} ${artifacts.length === 1 ? "file" : "files"}`}
          </span>
          {#if isLive}
            <span class="font-mono text-xs text-fg-muted">Updated live</span>
          {/if}
        </div>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          aria-expanded={isExpanded}
          aria-controls="run-artifacts-body"
          onclick={toggleExpanded}
          class="gap-1.5 font-mono"
        >
          <span>{isExpanded ? "Collapse" : "Expand"}</span>
          <span aria-hidden="true">{isExpanded ? "▴" : "▾"}</span>
        </Button>
      </header>

      <div class="relative">
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div
          bind:this={bodyElement}
          id="run-artifacts-body"
          tabindex="0"
          role="region"
          aria-label="Run artifacts"
          hidden={!isExpanded}
          onscroll={updateScrollFades}
          class={[
            !isExpanded && "hidden",
            "max-h-80 divide-y divide-border-subtle overflow-y-auto focus-visible:outline-2 " +
              "focus-visible:-outline-offset-2 focus-visible:outline-fg-primary",
          ]}
        >
          {#each groups as group (group.jobPublicId || group.jobName)}
            {@const countLabel =
              group.artifacts.length === 1 ? "1 artifact" : `${group.artifacts.length} artifacts`}
            {@const matchedJob = group.jobId !== null ? (jobsById.get(group.jobId) ?? null) : null}
            {@const isSelected = group.jobId !== null && selectedJobId === group.jobId}
            <div
              id={stepArtifactGroupId(group)}
              data-selected-group={isSelected ? "true" : undefined}
              class={[
                "scroll-mt-20 border-l-2 px-5 py-3.5 transition-colors",
                isSelected ? "border-l-fg-primary bg-surface-subtle/60" : "border-l-transparent",
              ]}
            >
              <div class="mb-2 flex items-center justify-between gap-2">
                {#if matchedJob !== null && onSelectJob !== undefined}
                  <h3 class="min-w-0 flex-1 font-mono text-xs font-semibold text-fg-primary">
                    <Button
                      type="button"
                      variant="plain"
                      data-artifact-job-trigger
                      aria-current={isSelected ? "true" : undefined}
                      onclick={() => onSelectJob(matchedJob)}
                      class="-ml-1.5 inline-flex min-h-11 sm:min-h-9 max-w-full items-center gap-2
                           rounded-control px-1.5 text-left font-mono text-xs font-semibold
                           text-fg-primary hover:bg-surface-elevated"
                    >
                      <span class="truncate" title={group.jobName}>{group.jobName}</span>
                      <span
                        class={[
                          "shrink-0 font-medium",
                          isSelected ? "text-fg-primary" : "text-fg-secondary",
                        ]}
                      >
                        View job <span aria-hidden="true">→</span>
                      </span>
                    </Button>
                  </h3>
                {:else}
                  <h3 tabindex="-1" class="font-mono text-xs font-semibold text-fg-primary">
                    {group.jobName}
                  </h3>
                {/if}
                <span class="shrink-0 font-mono text-xs text-fg-muted tabular-nums">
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
                          <span class="font-mono text-[11px] text-fg-muted tabular-nums">
                            {`attempt ${artifact.attempt}`}
                          </span>
                        {/if}
                      </div>
                    </div>
                    <div class="flex shrink-0 items-center gap-3">
                      <span class="font-mono text-xs text-fg-muted tabular-nums">
                        {formatBytes(artifact.sizeBytes)}
                      </span>
                      <Button
                        variant="secondary"
                        size="sm"
                        href={`/runs/${runId}/artifacts/${artifact.publicId}/download`}
                        download
                        aria-label={formatArtifactDownloadAriaLabel(
                          artifact.displayPath,
                          group.jobName,
                        )}
                        class="font-mono"
                      >
                        Download
                      </Button>
                    </div>
                  </li>
                {/each}
              </ul>
            </div>
          {/each}
        </div>
        {#if isExpanded && verticalFades.showStartFade}
          <div
            aria-hidden="true"
            data-run-artifacts-overflow-top="true"
            class="pointer-events-none absolute inset-x-0 top-0 z-10 h-6 bg-linear-to-b
                   from-surface to-transparent"
          ></div>
        {/if}
        {#if isExpanded && verticalFades.showEndFade}
          <div
            aria-hidden="true"
            data-run-artifacts-overflow-bottom="true"
            class="pointer-events-none absolute inset-x-0 bottom-0 z-10 h-6 bg-linear-to-t
                   from-surface to-transparent"
          ></div>
        {/if}
      </div>
    </SurfaceCard>
  </section>
{/if}
