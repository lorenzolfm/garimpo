<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import ScheduledRunsSection from "$lib/components/schedule/ScheduledRunsSection.svelte";
  import type { InternalPath } from "$lib/components/schedule/scheduled-runs-section";
  import { enhance } from "$app/forms";
  import { afterNavigate, goto, refreshAll, replaceState } from "$app/navigation";
  import { page } from "$app/state";
  import { onDestroy, tick, untrack } from "svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SegmentedToggle, {
    type SegmentedToggleOption,
  } from "$lib/components/ui/SegmentedToggle.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import {
    acknowledgeConfirmPrompt,
    applyCrashAcknowledgement,
    buildFuzzingFilterUrl,
    buildFuzzingHref,
    collectCrashKinds,
    collectCrashTargets,
    crashKindStatusTone,
    deltaToneClass,
    filterCrashGroups,
    formatBytes,
    formatCompactCount,
    formatCorpusSummary,
    formatCount,
    formatMetricDelta,
    formatTargetResources,
    parseCrashListFilters,
    shortCommit,
    shortSignature,
    shouldDismissAcknowledgeConfirmOnEscape,
    type CrashFilterTab,
  } from "$lib/fuzz";
  import { hasExternalOpenDialog } from "$lib/keyboard-shortcuts";
  import { captureDeleteFocusNeighbors, deleteFocusCandidateIds } from "$lib/list-focus";
  import { stateTone } from "$lib/runs";
  import type { ActionData, PageData } from "./$types";

  type AcknowledgeListState =
    | { readonly kind: "idle" }
    | { readonly kind: "confirming"; readonly artifactPublicId: string }
    | { readonly kind: "submitting"; readonly artifactPublicId: string };

  let { data, form }: { data: PageData; form: ActionData } = $props();

  const filterUrl = $derived(page.shallow?.url ?? page.url);
  const { target: selectedTarget, kind: selectedKind } = $derived(
    parseCrashListFilters(filterUrl.searchParams),
  );

  let ackState = $state<AcknowledgeListState>({ kind: "idle" });
  let activeMutationToken = 0;
  let crashTabContainer = $state<HTMLDivElement | null>(null);

  const slug = $derived(data.project.slug);
  const targets = $derived(data.fuzzing.targets);
  const unacked = $derived(data.fuzzing.unacknowledgedCrashes);
  const acked = $derived(data.fuzzing.acknowledgedCrashes);
  const showingAcked = $derived(data.crashesTab === "acknowledged");
  const tabCrashes = $derived(showingAcked ? acked : unacked);
  const allCrashes = $derived([...unacked, ...acked]);
  const targetOptions = $derived(collectCrashTargets(allCrashes, targets));
  const kindOptions = $derived(collectCrashKinds(allCrashes));
  const hasStaleTarget = $derived(selectedTarget !== "" && !targetOptions.includes(selectedTarget));
  const hasStaleKind = $derived(
    selectedKind !== "" && !kindOptions.some((kind) => kind === selectedKind),
  );
  const hasActiveFilters = $derived(selectedTarget !== "" || selectedKind !== "");
  const visibleCrashes = $derived(filterCrashGroups(tabCrashes, selectedTarget, selectedKind));
  const unackedTabHref = $derived(
    buildFuzzingHref(slug, {
      crashes: "unacknowledged",
      target: selectedTarget,
      kind: selectedKind,
    }),
  );
  const ackedTabHref = $derived(
    buildFuzzingHref(slug, {
      crashes: "acknowledged",
      target: selectedTarget,
      kind: selectedKind,
    }),
  );
  const crashTabOptions = $derived<readonly SegmentedToggleOption<CrashFilterTab>[]>([
    { value: "unacknowledged", label: `Unacknowledged (${unacked.length})` },
    { value: "acknowledged", label: `Acknowledged (${acked.length})` },
  ]);
  const bookFuzzSlotHref = $derived(`/schedule?project=${encodeURIComponent(slug)}&kind=fuzz`);
  const manageFuzzScheduleHref = $derived<InternalPath>(
    `/schedule?project=${encodeURIComponent(slug)}&kind=fuzz&book=0`,
  );

  const targetColumns: DataTableColumns = [
    { label: "Target" },
    { label: "Last run" },
    { label: "Crashes", align: "right" },
    { label: "Executions", align: "right" },
    { label: "Coverage", align: "right" },
    { label: "Corpus", align: "right" },
    { label: "Finished", align: "right" },
  ];

  afterNavigate(() => {
    activeMutationToken += 1;
    ackState = { kind: "idle" };
    if (crashTabContainer?.contains(document.activeElement)) {
      focusSelectedCrashTab();
    }
  });

  onDestroy(() => {
    activeMutationToken += 1;
  });

  $effect(() => {
    void showingAcked;
    void selectedTarget;
    void selectedKind;
    if (untrack(() => ackState.kind) === "confirming") {
      ackState = { kind: "idle" };
    }
  });

  function ackTriggerId(artifactPublicId: string): string {
    return `acknowledge-${artifactPublicId}`;
  }

  function ackConfirmId(artifactPublicId: string): string {
    return `acknowledge-confirm-${artifactPublicId}`;
  }

  function ackPromptId(artifactPublicId: string): string {
    return `acknowledge-prompt-${artifactPublicId}`;
  }

  function ackCancelId(artifactPublicId: string): string {
    return `cancel-acknowledge-${artifactPublicId}`;
  }

  async function syncFilterUrl(target: string, kind: string): Promise<void> {
    const nextUrl = buildFuzzingFilterUrl(filterUrl, { target, kind });
    if (nextUrl.href === filterUrl.href) {
      return;
    }
    try {
      await replaceState(nextUrl, page.state);
    } catch (caught) {
      console.error("Failed to sync fuzzing filters to URL:", caught);
    }
  }

  async function openConfirm(artifactPublicId: string) {
    if (ackState.kind === "submitting") {
      return;
    }
    const token = activeMutationToken;
    const currentSlug = slug;
    ackState = { kind: "confirming", artifactPublicId };
    await tick();
    if (
      typeof document === "undefined" ||
      token !== activeMutationToken ||
      slug !== currentSlug ||
      ackState.kind !== "confirming" ||
      ackState.artifactPublicId !== artifactPublicId
    ) {
      return;
    }
    document.getElementById(ackCancelId(artifactPublicId))?.focus();
  }

  async function cancelConfirm(artifactPublicId: string) {
    if (ackState.kind !== "confirming" || ackState.artifactPublicId !== artifactPublicId) {
      return;
    }
    const token = activeMutationToken;
    const currentSlug = slug;
    ackState = { kind: "idle" };
    await tick();
    if (
      typeof document === "undefined" ||
      token !== activeMutationToken ||
      slug !== currentSlug ||
      ackState.kind !== "idle"
    ) {
      return;
    }
    document.getElementById(ackTriggerId(artifactPublicId))?.focus();
  }

  function resetFilters() {
    void syncFilterUrl("", "");
  }

  function handleCrashTabChange(nextTab: CrashFilterTab): void {
    const targetHref = nextTab === "acknowledged" ? ackedTabHref : unackedTabHref;
    void goto(targetHref, { reset: false }).catch((caught) => {
      console.error("Failed to change crash acknowledgement filter:", caught);
    });
  }

  function focusSelectedCrashTab(): void {
    crashTabContainer?.querySelector<HTMLButtonElement>('button[aria-pressed="true"]')?.focus();
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (typeof document === "undefined" || ackState.kind !== "confirming") {
      return;
    }
    if (
      !shouldDismissAcknowledgeConfirmOnEscape({
        ackState: ackState.kind,
        key: event.key,
        isComposing: event.isComposing,
        defaultPrevented: event.defaultPrevented,
        externalDialogOpen: hasExternalOpenDialog(document, null),
      })
    ) {
      return;
    }
    event.preventDefault();
    void cancelConfirm(ackState.artifactPublicId);
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-8">
  {#if form?.problem}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {:else if form?.acknowledged}
    <AlertBanner tone="ok">
      Crash acknowledged and moved to
      <a href={ackedTabHref} class="ml-1 font-mono font-semibold underline underline-offset-2">
        Acknowledged
      </a>.
    </AlertBanner>
  {/if}

  <ScheduledRunsSection
    schedules={data.schedules}
    heading="Scheduled fuzz runs"
    headingId="fuzz-schedules-heading"
    manageHref={manageFuzzScheduleHref}
  />

  <section aria-labelledby="fuzz-targets-heading" class="space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <SectionHeading id="fuzz-targets-heading" title="Fuzz targets" />
      <div class="flex flex-wrap items-center gap-3">
        <span class="font-mono text-xs tabular-nums text-fg-muted">
          {targets.length}
          {targets.length === 1 ? "target" : "targets"}
        </span>
        <Button href={bookFuzzSlotHref} variant="primary" size="sm" class="gap-1.5">
          <span aria-hidden="true">+</span>
          <span>Book fuzz slot</span>
        </Button>
      </div>
    </div>

    {#if targets.length === 0}
      <p
        class="rounded-card border border-border-subtle bg-surface px-4 py-4 text-sm
               text-fg-secondary"
      >
        No fuzz targets are configured for
        <code class="font-mono text-fg-primary">{slug}</code>
        yet.
      </p>
    {:else}
      <DataTable caption={`Fuzz targets for ${slug}`} columns={targetColumns}>
        {#each targets as target (target.publicId)}
          {@const last = target.lastRun}
          {@const covDelta = last
            ? formatMetricDelta(
                last.metrics.coverageEdges,
                last.previous?.metrics.coverageEdges ?? null,
                "count",
              )
            : null}
          {@const corpusFilesDelta = last
            ? formatMetricDelta(
                last.metrics.corpusFiles,
                last.previous?.metrics.corpusFiles ?? null,
                "files",
              )
            : null}
          <tr class="hover:bg-surface-elevated/60">
            <td class="px-4 py-3 align-top">
              <div class="flex flex-wrap items-center gap-2">
                <span class="font-mono text-sm font-semibold text-fg-primary">{target.name}</span>
                {#if !target.enabled}
                  <StatusBadge tone="neutral" label="disabled" size="sm" live={false} />
                {/if}
                {#if target.admissibility?.status === "inadmissible"}
                  <StatusBadge tone="warning" label="not admissible" size="sm" live={false} />
                {/if}
              </div>
              <p class="mt-0.5 font-mono text-[11px] tabular-nums text-fg-muted">
                {formatTargetResources(target)}
              </p>
              {#if target.admissibility?.status === "inadmissible"}
                <p class="mt-1 max-w-md text-xs text-status-warning-text">
                  {target.admissibility.reason}
                </p>
              {/if}
            </td>

            <td class="px-4 py-3 align-top">
              {#if last}
                <div class="flex flex-wrap items-center gap-2">
                  <StatusBadge
                    tone={stateTone(last.state)}
                    label={last.state}
                    size="sm"
                    live={false}
                  />
                  <a
                    href={`/runs/${last.runId}#job-${last.jobId}`}
                    class="font-mono text-xs font-medium text-fg-primary underline
                           underline-offset-2 hover:decoration-2"
                  >
                    Run #{last.runId}
                  </a>
                </div>
                <p class="mt-1 font-mono text-[11px] text-fg-muted">
                  <a
                    href={`https://github.com/${data.project.repository}/commit/${last.headSha}`}
                    rel="noreferrer"
                    target="_blank"
                    class="hover:text-fg-secondary hover:underline"
                  >
                    {shortCommit(last.headSha)}
                  </a>
                </p>
              {:else}
                <span class="font-mono text-xs text-fg-muted">No runs yet</span>
              {/if}
            </td>

            <td class="px-4 py-3 text-right align-top font-mono text-xs tabular-nums">
              {#if last}
                <span
                  class={last.metrics.crashesFound > 0
                    ? "font-semibold text-status-error-text"
                    : "text-status-ok-text"}
                >
                  {formatCount(last.metrics.crashesFound)}
                </span>
              {:else}
                <span class="text-fg-muted">—</span>
              {/if}
            </td>

            <td
              class="px-4 py-3 text-right align-top font-mono text-xs tabular-nums text-fg-primary"
            >
              {#if last}
                <div>{formatCompactCount(last.metrics.executions)}</div>
                {#if last.metrics.execsPerSec !== null}
                  <div class="text-[11px] text-fg-muted">
                    {formatCompactCount(last.metrics.execsPerSec)}/s
                  </div>
                {/if}
              {:else}
                <span class="text-fg-muted">—</span>
              {/if}
            </td>

            <td
              class="px-4 py-3 text-right align-top font-mono text-xs tabular-nums text-fg-primary"
            >
              {#if last}
                <div>
                  {formatCount(last.metrics.coverageEdges)}
                  {#if last.metrics.coverageEdges !== null}
                    <span class="text-fg-muted">edges</span>
                  {/if}
                </div>
                {#if covDelta}
                  <div class={`text-[11px] ${deltaToneClass(covDelta.tone)}`}>{covDelta.text}</div>
                {/if}
              {:else}
                <span class="text-fg-muted">—</span>
              {/if}
            </td>

            <td
              class="px-4 py-3 text-right align-top font-mono text-xs tabular-nums text-fg-primary"
            >
              {#if last}
                <div>
                  {formatCorpusSummary(last.metrics.corpusFiles, last.metrics.corpusTotalBytes)}
                </div>
                {#if corpusFilesDelta}
                  <div class={`text-[11px] ${deltaToneClass(corpusFilesDelta.tone)}`}>
                    {corpusFilesDelta.text}
                  </div>
                {/if}
              {:else}
                <span class="text-fg-muted">—</span>
              {/if}
            </td>

            <td class="px-4 py-3 text-right align-top font-mono text-xs tabular-nums text-fg-muted">
              {#if last}
                <Timestamp iso={last.finishedAt ?? last.startedAt ?? last.createdAt} />
              {:else}
                —
              {/if}
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </section>

  <section aria-labelledby="crashes-heading" class="space-y-4">
    <div class="flex flex-wrap items-end justify-between gap-3">
      <div>
        <SectionHeading id="crashes-heading" title="Crashes" />
        <p class="mt-0.5 text-xs text-fg-secondary">
          Grouped by signature so recurring crashes across nights appear once.
        </p>
      </div>

      <div class="flex min-w-0 flex-wrap items-center gap-2">
        <SelectInput
          name="target"
          aria-label="Filter by target"
          size="sm"
          class="w-auto! max-w-full"
          value={selectedTarget}
          onchange={(event) => syncFilterUrl(event.currentTarget.value, selectedKind)}
        >
          <option value="">Target: All targets</option>
          {#if hasStaleTarget}
            <option value={selectedTarget}>Target: {selectedTarget} (no matches)</option>
          {/if}
          {#each targetOptions as targetName (targetName)}
            <option value={targetName}>Target: {targetName}</option>
          {/each}
        </SelectInput>

        <SelectInput
          name="kind"
          aria-label="Filter by kind"
          size="sm"
          class="w-auto! max-w-full"
          value={selectedKind}
          onchange={(event) => syncFilterUrl(selectedTarget, event.currentTarget.value)}
        >
          <option value="">Kind: All kinds</option>
          {#if hasStaleKind}
            <option value={selectedKind}>Kind: {selectedKind} (no matches)</option>
          {/if}
          {#each kindOptions as kind (kind)}
            <option value={kind}>Kind: {kind}</option>
          {/each}
        </SelectInput>

        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={!hasActiveFilters}
          onclick={resetFilters}
        >
          Reset
        </Button>

        <div bind:this={crashTabContainer}>
          <SegmentedToggle
            id="crashes-tab-filter"
            label="Crash acknowledgement filter"
            hideLabel
            layout="wrap"
            class="tabular-nums [@media(scripting:none)]:hidden"
            options={crashTabOptions}
            bind:value={() => data.crashesTab, handleCrashTabChange}
          />
          <noscript>
            <nav aria-label="Crash acknowledgement filter" class="flex flex-wrap gap-2 text-xs">
              <a
                href={unackedTabHref}
                aria-current={!showingAcked ? "page" : undefined}
                class="text-fg-primary underline underline-offset-2"
              >
                Unacknowledged ({unacked.length})
              </a>
              <a
                href={ackedTabHref}
                aria-current={showingAcked ? "page" : undefined}
                class="text-fg-primary underline underline-offset-2"
              >
                Acknowledged ({acked.length})
              </a>
            </nav>
          </noscript>
        </div>
      </div>
    </div>

    {#if tabCrashes.length === 0}
      <div
        class="rounded-card border border-border-subtle bg-surface px-5 py-6 text-sm
               text-fg-secondary"
      >
        {#if showingAcked}
          No acknowledged crashes yet.
        {:else}
          No unacknowledged crashes for <code class="font-mono text-fg-primary">{slug}</code>.
          {#if acked.length > 0}
            <a
              href={ackedTabHref}
              class="ml-1 font-mono text-fg-primary underline underline-offset-2
                     hover:decoration-2"
            >
              View {acked.length} acknowledged
            </a>
          {/if}
        {/if}
      </div>
    {:else if visibleCrashes.length === 0}
      <div
        class="flex flex-wrap items-center justify-between gap-3 rounded-card border
               border-border-subtle bg-surface px-5 py-6 text-sm text-fg-secondary"
      >
        <p>No crashes match the active filters.</p>
        <Button type="button" variant="secondary" size="sm" onclick={resetFilters}>
          Reset filters
        </Button>
      </div>
    {:else}
      <ul class="divide-y divide-border-subtle rounded-card border border-border-subtle bg-surface">
        {#each visibleCrashes as crash (crash.signature)}
          {@const isConfirming =
            !showingAcked &&
            ackState.kind !== "idle" &&
            ackState.artifactPublicId === crash.latestArtifactPublicId}
          {@const isSubmittingAny = ackState.kind === "submitting"}
          {@const isSubmittingRow =
            ackState.kind === "submitting" &&
            ackState.artifactPublicId === crash.latestArtifactPublicId}
          <li class="group">
            <div class="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
              <div class="min-w-0 grow basis-64 space-y-1.5 wrap-anywhere">
                <div class="flex flex-wrap items-center gap-2">
                  <StatusBadge
                    tone={crashKindStatusTone(crash.kind)}
                    label={crash.kind}
                    size="sm"
                    live={false}
                  />
                  <a
                    href={`/projects/${slug}/crashes/${crash.latestArtifactPublicId}`}
                    class="font-mono text-sm font-semibold text-fg-primary underline-offset-2
                           hover:underline"
                  >
                    {crash.targetName}
                  </a>
                  <span class="font-mono text-xs tabular-nums text-fg-muted">
                    {shortSignature(crash.signature)}
                  </span>
                  {#if crash.occurrenceCount > 1}
                    <StatusBadge
                      tone="warning"
                      label={`Seen ${crash.occurrenceCount}×`}
                      size="sm"
                      live={false}
                    />
                  {/if}
                </div>

                {#if crash.errorSummary}
                  <p class="font-mono text-xs text-fg-primary break-words">{crash.errorSummary}</p>
                {/if}

                <div
                  class="flex flex-wrap items-center gap-x-2 gap-y-1 font-mono text-xs tabular-nums
                         text-fg-muted"
                >
                  <span>
                    commit
                    <a
                      href={`https://github.com/${data.project.repository}` +
                        `/commit/${crash.latestCommitSha}`}
                      rel="noreferrer"
                      target="_blank"
                      class="text-fg-secondary hover:text-fg-primary hover:underline"
                    >
                      {shortCommit(crash.latestCommitSha)}
                    </a>
                  </span>
                  <span aria-hidden="true">·</span>
                  <a
                    href={`/runs/${crash.latestRunId}#job-${crash.latestJobId}`}
                    class="text-fg-secondary hover:text-fg-primary hover:underline"
                  >
                    Run #{crash.latestRunId}
                  </a>
                  <span aria-hidden="true">·</span>
                  <span>{formatBytes(crash.sizeBytes)}</span>
                  <span aria-hidden="true">·</span>
                  <span>last seen <Timestamp iso={crash.lastSeenAt} /></span>
                  {#if crash.occurrenceCount > 1 && crash.firstSeenAt}
                    <span aria-hidden="true">·</span>
                    <span>first seen <Timestamp iso={crash.firstSeenAt} /></span>
                  {/if}
                  {#if crash.acknowledgedAt}
                    <span aria-hidden="true">·</span>
                    <span class="text-status-ok-text">
                      acknowledged <Timestamp iso={crash.acknowledgedAt} />
                    </span>
                  {/if}
                </div>
              </div>

              <div class="flex max-w-full flex-wrap items-center gap-2">
                <Button
                  href={`/projects/${slug}/crashes/${crash.latestArtifactPublicId}`}
                  variant="secondary"
                  size="sm"
                  aria-label={`Inspect and reproduce ${crash.targetName} ${crash.kind} crash`}
                >
                  Inspect &amp; reproduce
                </Button>
                {#if !showingAcked}
                  <Button
                    id={ackTriggerId(crash.latestArtifactPublicId)}
                    type="button"
                    variant="secondary"
                    size="sm"
                    aria-expanded={isConfirming}
                    aria-controls={ackConfirmId(crash.latestArtifactPublicId)}
                    disabled={isSubmittingAny || isConfirming}
                    aria-label={`Acknowledge ${crash.targetName} ${crash.kind} crash`}
                    onclick={() => openConfirm(crash.latestArtifactPublicId)}
                  >
                    Acknowledge
                  </Button>
                {/if}
              </div>
            </div>

            {#if isConfirming}
              <div
                id={ackConfirmId(crash.latestArtifactPublicId)}
                role="group"
                aria-labelledby={ackPromptId(crash.latestArtifactPublicId)}
                class="flex flex-wrap items-center justify-between gap-3 border-t
                       border-border-subtle bg-surface-subtle px-5 py-3
                       group-last:rounded-b-card"
              >
                <span
                  id={ackPromptId(crash.latestArtifactPublicId)}
                  class="text-xs font-medium text-fg-primary"
                >
                  {acknowledgeConfirmPrompt(crash.occurrenceCount)}
                </span>
                <div class="flex flex-wrap items-center gap-2">
                  <form
                    method="POST"
                    action="?/acknowledge"
                    use:enhance={({ cancel }) => {
                      if (ackState.kind === "submitting") {
                        cancel();
                        return;
                      }
                      const deletingId = crash.latestArtifactPublicId;
                      const token = ++activeMutationToken;
                      const submittedSlug = slug;
                      const neighbors = captureDeleteFocusNeighbors(
                        visibleCrashes.map((item) => item.latestArtifactPublicId),
                        deletingId,
                      );
                      ackState = { kind: "submitting", artifactPublicId: deletingId };
                      const isCurrent = () =>
                        token === activeMutationToken && slug === submittedSlug;
                      return async ({ result, update }) => {
                        await applyCrashAcknowledgement({
                          result,
                          isCurrent,
                          refreshAll,
                          update,
                          finish: () => {
                            ackState = { kind: "idle" };
                          },
                        });
                        if (result.type === "redirect" || !isCurrent()) {
                          return;
                        }
                        await tick();
                        if (!isCurrent()) {
                          return;
                        }
                        const candidateIds = deleteFocusCandidateIds(
                          neighbors,
                          result.type === "success" ? "deleted" : "retained",
                          visibleCrashes[0]?.latestArtifactPublicId ?? null,
                        );
                        for (const candidateId of candidateIds) {
                          const trigger = document.getElementById(ackTriggerId(candidateId));
                          if (trigger instanceof HTMLButtonElement && !trigger.disabled) {
                            trigger.focus();
                            return;
                          }
                        }
                        focusSelectedCrashTab();
                      };
                    }}
                  >
                    <HiddenInput name="artifactPublicId" value={crash.latestArtifactPublicId} />
                    <Button
                      type="submit"
                      variant="primary"
                      size="sm"
                      disabled={isSubmittingAny}
                      aria-label={`Confirm acknowledge ${crash.targetName} ${crash.kind} crash`}
                    >
                      {isSubmittingRow ? "Acknowledging…" : "Confirm acknowledge"}
                    </Button>
                  </form>
                  <Button
                    id={ackCancelId(crash.latestArtifactPublicId)}
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={isSubmittingAny}
                    onclick={() => cancelConfirm(crash.latestArtifactPublicId)}
                  >
                    Cancel
                  </Button>
                </div>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>
