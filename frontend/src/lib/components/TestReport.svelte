<script module lang="ts">
  export function formatFailureTraceAriaLabel(displayName: string): string {
    return displayName.length > 0 ? `Failure trace for ${displayName}` : "Failure trace";
  }

  export function handleFailureFilterKeydown(
    event: Pick<KeyboardEvent, "key" | "stopPropagation">,
    currentQuery: string,
    inputElement: Pick<HTMLInputElement, "blur"> | undefined,
  ): string {
    if (event.key !== "Escape") {
      return currentQuery;
    }
    if (currentQuery !== "") {
      event.stopPropagation();
      return "";
    }
    inputElement?.blur();
    return currentQuery;
  }
</script>

<script lang="ts">
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import DiagnosticSection from "$lib/components/ui/DiagnosticSection.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import {
    formatDurationMs,
    MISSING_DURATION_LABEL,
    MISSING_DURATION_SYMBOL,
  } from "$lib/diagnostic-duration";
  import type { JunitTestReport } from "$lib/proto/garimpo/v1/control";
  import { assertInvariant } from "$lib/invariant";
  import {
    failureKindLabel,
    filterJunitFailures,
    formatFailureCountSummary,
    formatFailureDisplayName,
    totalTestCount,
  } from "$lib/junit-report";

  interface Props {
    report: JunitTestReport;
  }

  const panelPrefix = $props.id();

  let { report }: Props = $props();

  let expandedIndices = $state<Set<number>>(new Set());
  let failureQuery = $state("");
  let filterInputElement = $state<HTMLInputElement | undefined>(undefined);

  const totalTests = $derived(totalTestCount(report));
  const totalDuration = $derived(formatDurationMs(report.durationMs));
  const reportSummaryMeta = $derived.by(() => {
    if (totalTests <= 0) {
      return undefined;
    }
    const unit = totalTests === 1 ? "test" : "tests";
    return totalDuration !== null
      ? `${totalTests} ${unit} · ${totalDuration}`
      : `${totalTests} ${unit}`;
  });
  const totalBroken = $derived(report.failed + report.errored);
  const filteredFailures = $derived(filterJunitFailures(report.failures, failureQuery));
  const trimmedFailureQuery = $derived(failureQuery.trim());
  const hasFailureQuery = $derived(trimmedFailureQuery.length > 0);
  const emptyFilterPrefix = $derived(
    report.truncatedFailures > 0 ? "No shown failing tests" : "No failing tests",
  );
  const failureCountSummary = $derived(
    formatFailureCountSummary(
      filteredFailures.length,
      report.failures.length,
      report.truncatedFailures,
      hasFailureQuery,
    ),
  );
  const allExpanded = $derived(
    filteredFailures.length > 0 &&
      filteredFailures.every(({ index }) => expandedIndices.has(index)),
  );
  const truncatedLabel = $derived(report.truncatedFailures === 1 ? "test" : "tests");

  const suiteColumns: DataTableColumns = [
    { label: "Suite" },
    { label: "Pass", align: "right" },
    { label: "Fail", align: "right" },
    { label: "Err", align: "right" },
    { label: "Skip", align: "right" },
    { label: "Duration", align: "right" },
  ];

  function toggleFailure(index: number) {
    assertInvariant(
      Number.isInteger(index) && index >= 0 && index < report.failures.length,
      `failure index ${index} out of bounds for ${report.failures.length} failures`,
    );
    const next = new Set(expandedIndices);
    if (next.has(index)) {
      next.delete(index);
    } else {
      next.add(index);
    }
    expandedIndices = next;
  }

  function toggleAllFailures() {
    const next = new Set(expandedIndices);
    if (allExpanded) {
      for (const { index } of filteredFailures) {
        next.delete(index);
      }
    } else {
      for (const { index } of filteredFailures) {
        next.add(index);
      }
    }
    expandedIndices = next;
  }

  function onFilterKeydown(event: KeyboardEvent) {
    failureQuery = handleFailureFilterKeydown(event, failureQuery, filterInputElement);
  }
</script>

{#snippet warningsAlert()}
  <AlertBanner tone="warning" title="Test report warnings">
    <ul class="list-disc space-y-1 pl-4 font-mono text-xs">
      {#each report.warnings as warning}
        <li class="wrap-anywhere">{warning}</li>
      {/each}
    </ul>
  </AlertBanner>
{/snippet}

{#snippet suiteBreakdown()}
  <DataTable
    variant="embedded"
    density="compact"
    caption="Test suite breakdown"
    columns={suiteColumns}
  >
    {#each report.suites as suite}
      {@const suiteDur = formatDurationMs(suite.durationMs)}
      <tr class="transition-colors hover:bg-surface-subtle">
        <td class="px-4 py-2 font-mono text-xs wrap-anywhere text-fg-primary">{suite.name}</td>
        <td class="px-4 py-2 text-right font-mono text-xs text-status-ok-text tabular-nums">
          {suite.passed}
        </td>
        <td
          class={[
            "px-4 py-2 text-right font-mono text-xs tabular-nums",
            suite.failed > 0 ? "font-semibold text-status-error-text" : "text-fg-muted",
          ]}
        >
          {suite.failed}
        </td>
        <td
          class={[
            "px-4 py-2 text-right font-mono text-xs tabular-nums",
            suite.errored > 0 ? "font-semibold text-status-warning-text" : "text-fg-muted",
          ]}
        >
          {suite.errored}
        </td>
        <td class="px-4 py-2 text-right font-mono text-xs text-fg-secondary tabular-nums">
          {suite.skipped}
        </td>
        <td
          class="px-4 py-2 text-right font-mono text-xs whitespace-nowrap text-fg-muted
                 tabular-nums"
        >
          {#if suiteDur !== null}
            {suiteDur}
          {:else}
            <span aria-label={MISSING_DURATION_LABEL}>{MISSING_DURATION_SYMBOL}</span>
          {/if}
        </td>
      </tr>
    {/each}
  </DataTable>
{/snippet}

<DiagnosticSection
  title="Test Report"
  ariaLabel="Test report"
  meta={reportSummaryMeta}
  alert={report.warnings.length > 0 ? warningsAlert : undefined}
  disclosure={report.suites.length > 1
    ? {
        label: `Suites (${report.suites.length})`,
        meta: totalDuration !== null ? `${totalDuration} total` : undefined,
        content: suiteBreakdown,
      }
    : undefined}
  spacing="relaxed"
>
  {#snippet badges()}
    <StatusBadge tone="ok" label={`${report.passed} passed`} size="sm" live={false} />
    <StatusBadge
      tone={report.failed > 0 ? "error" : "neutral"}
      label={`${report.failed} failed`}
      size="sm"
      live={false}
    />
    {#if report.errored > 0}
      <StatusBadge tone="warning" label={`${report.errored} errored`} size="sm" live={false} />
    {/if}
    {#if report.skipped > 0}
      <StatusBadge tone="neutral" label={`${report.skipped} skipped`} size="sm" live={false} />
    {/if}
  {/snippet}

  {#if report.failures.length > 0}
    <div class="space-y-2.5">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h4
          role="status"
          class="font-mono text-xs font-semibold text-status-error-text tabular-nums"
        >
          Failing tests ({failureCountSummary})
        </h4>
        <div class="flex flex-wrap items-center gap-2">
          <TextInput
            type="search"
            size="sm"
            mono
            bind:value={failureQuery}
            bind:element={filterInputElement}
            onkeydown={onFilterKeydown}
            placeholder="Filter failing tests..."
            aria-label="Filter failing tests"
            wrapperClass="w-full sm:w-56"
          />
          {#if report.failures.length > 1}
            <Button
              variant="secondary"
              size="sm"
              class="font-mono"
              disabled={filteredFailures.length === 0}
              onclick={toggleAllFailures}
            >
              {allExpanded ? "Collapse all" : "Expand all"}
            </Button>
          {/if}
        </div>
      </div>

      {#if filteredFailures.length === 0}
        <div
          class="flex flex-wrap items-center justify-between gap-2 rounded-control border
                 border-border-subtle bg-surface-elevated/30 px-3.5 py-2.5"
        >
          <p role="status" class="font-mono text-xs text-fg-secondary">
            {emptyFilterPrefix} match "{trimmedFailureQuery}".
          </p>
          <Button
            variant="secondary"
            size="sm"
            class="font-mono"
            onclick={() => {
              failureQuery = "";
            }}
          >
            Clear filter
          </Button>
        </div>
      {:else}
        <ul class="space-y-2">
          {#each filteredFailures as { failure, index } (index)}
            {@const isExpanded = expandedIndices.has(index)}
            {@const duration = formatDurationMs(failure.durationMs)}
            {@const displayName = formatFailureDisplayName(failure)}
            {@const panelId = `${panelPrefix}-failure-${index}`}
            <li>
              <div
                class="overflow-hidden rounded-control border border-border-subtle
                       bg-surface-elevated/40"
              >
                <div
                  class="flex items-start justify-between gap-2 px-3.5 py-2.5 transition-colors
                         hover:bg-surface-elevated/80"
                >
                  <Button
                    variant="plain"
                    aria-expanded={isExpanded}
                    aria-controls={isExpanded ? panelId : undefined}
                    onclick={() => toggleFailure(index)}
                    class="flex min-h-11 min-w-0 flex-1 cursor-pointer items-start justify-between
                           gap-3 text-left sm:min-h-9"
                  >
                    <span class="flex min-w-0 flex-1 items-start gap-2.5">
                      <svg
                        aria-hidden="true"
                        viewBox="0 0 16 16"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.75"
                        class={`mt-0.5 h-3.5 w-3.5 shrink-0 text-fg-muted transition-transform ${
                          isExpanded ? "rotate-90" : ""
                        }`}
                      >
                        <path
                          d="M6 3.5L10.5 8L6 12.5"
                          stroke-linecap="round"
                          stroke-linejoin="round"
                        />
                      </svg>
                      <span class="block min-w-0 flex-1 space-y-1">
                        <span class="flex flex-wrap items-center gap-2">
                          <StatusBadge
                            tone="error"
                            label={failureKindLabel(failure.kind)}
                            size="sm"
                            live={false}
                          />
                          <span class="font-mono text-xs font-medium wrap-anywhere text-fg-primary">
                            {displayName}
                          </span>
                        </span>
                        {#if failure.suite}
                          <span class="block font-mono text-[11px] text-fg-muted">
                            suite: {failure.suite}
                          </span>
                        {/if}
                        {#if !isExpanded && failure.message}
                          <span class="block truncate font-mono text-xs text-fg-secondary">
                            {failure.message}
                          </span>
                        {/if}
                      </span>
                    </span>
                    {#if duration !== null}
                      <span class="shrink-0 font-mono text-xs text-fg-muted tabular-nums">
                        {duration}
                      </span>
                    {/if}
                  </Button>
                  {#if displayName.length > 0}
                    <div class="flex shrink-0 items-center">
                      <CopyButton
                        value={displayName}
                        label="Copy name"
                        copiedLabel="Copied"
                        ariaLabels={{
                          idle: `Copy test name ${displayName}`,
                          copied: `Copied test name ${displayName}`,
                          failed: `Copy failed for test name ${displayName}`,
                        }}
                        class="font-mono"
                      />
                    </div>
                  {/if}
                </div>

                {#if isExpanded}
                  <div
                    id={panelId}
                    class="space-y-2.5 border-t border-border-subtle bg-canvas/70 px-4 py-3"
                  >
                    {#if failure.message || failure.trace}
                      <div class="flex flex-wrap items-start justify-between gap-2">
                        {#if failure.message}
                          <p
                            class="min-w-0 flex-1 font-mono text-xs font-medium wrap-anywhere
                                   text-status-error-text"
                          >
                            {failure.message}
                          </p>
                        {:else}
                          <span class="font-mono text-xs text-fg-muted">Failure trace</span>
                        {/if}
                        {#if failure.trace}
                          {@const traceAriaLabels =
                            displayName.length > 0
                              ? {
                                  idle: `Copy failure trace for ${displayName}`,
                                  copied: `Copied failure trace for ${displayName}`,
                                  failed: `Copy failed for ${displayName} trace`,
                                }
                              : {
                                  idle: "Copy failure trace",
                                  copied: "Copied failure trace",
                                  failed: "Copy failed for failure trace",
                                }}
                          <CopyButton
                            value={failure.trace}
                            label="Copy trace"
                            copiedLabel="Copied"
                            ariaLabels={traceAriaLabels}
                            class="shrink-0 font-mono"
                          />
                        {/if}
                      </div>
                    {/if}
                    {#if failure.trace}
                      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                      <pre
                        role="region"
                        aria-label={formatFailureTraceAriaLabel(displayName)}
                        tabindex="0"
                        class="max-h-96 overflow-auto rounded border border-border-subtle bg-canvas
                               p-3 font-mono text-xs leading-relaxed break-words whitespace-pre-wrap
                               text-fg-primary">{failure.trace}</pre>
                    {:else if !failure.message}
                      <p class="font-mono text-xs text-fg-muted">
                        No failure message or stack trace recorded in JUnit XML.
                      </p>
                    {/if}
                    {#if failure.traceTruncated}
                      <p
                        class="rounded border border-status-warning-border bg-status-warning-bg px-3
                               py-1.5 font-mono text-xs text-status-warning-text"
                      >
                        Trace truncated to stay within report limits. Inspect the raw job log below
                        {#if failure.artifactPublicId}
                          or JUnit artifact <code>{failure.artifactPublicId}</code>
                        {/if}
                        for complete output.
                      </p>
                    {/if}
                  </div>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      {/if}

      {#if report.truncatedFailures > 0}
        <p class="font-mono text-xs text-fg-muted tabular-nums">
          +{report.truncatedFailures} more failing {truncatedLabel} omitted; see raw job log below.
        </p>
      {/if}
    </div>
  {:else if totalBroken === 0 && totalTests > 0}
    <p class="font-mono text-xs text-status-ok-text tabular-nums">
      All {report.passed}
      {report.passed === 1 ? "test" : "tests"} passed{report.skipped > 0
        ? ` (${report.skipped} skipped)`
        : ""}.
    </p>
  {/if}
</DiagnosticSection>
