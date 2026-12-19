<script lang="ts">
  import { AlertBanner, Button, StatusBadge } from "$lib/components/ui";
  import type { JunitTestReport } from "$lib/proto/garimpo/v1/control";
  import {
    failureKindLabel,
    formatFailureDisplayName,
    formatTestDuration,
    totalTestCount,
  } from "$lib/junit-report";

  interface Props {
    report: JunitTestReport;
  }

  let { report }: Props = $props();

  let expandedIndices = $state<Set<number>>(new Set());

  const totalTests = $derived(totalTestCount(report));
  const totalDuration = $derived(formatTestDuration(report.durationMs));
  const totalBroken = $derived(report.failed + report.errored);
  const allExpanded = $derived(
    report.failures.length > 0 && expandedIndices.size >= report.failures.length,
  );
  const truncatedLabel = $derived(report.truncatedFailures === 1 ? "test" : "tests");

  function toggleFailure(index: number) {
    const next = new Set(expandedIndices);
    if (next.has(index)) {
      next.delete(index);
    } else {
      next.add(index);
    }
    expandedIndices = next;
  }

  function toggleAllFailures() {
    if (allExpanded) {
      expandedIndices = new Set();
    } else {
      expandedIndices = new Set(report.failures.map((_, idx) => idx));
    }
  }
</script>

<section
  aria-label="Test report"
  class="space-y-4 border-b border-border-subtle bg-surface-header/30 px-5 py-4 text-sm"
>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-wrap items-baseline gap-x-3 gap-y-1">
      <h3 class="font-mono text-xs font-semibold tracking-wide text-fg-primary uppercase">
        Test Report
      </h3>
      {#if totalTests > 0}
        <span class="font-mono text-xs text-fg-secondary">
          {totalTests}
          {totalTests === 1 ? "test" : "tests"}
          {#if totalDuration !== null}· {totalDuration}{/if}
        </span>
      {/if}
    </div>

    <div class="flex flex-wrap items-center gap-2 font-mono text-xs">
      <span
        class="inline-flex items-center gap-1.5 rounded-full border border-status-ok-border
               bg-status-ok-bg px-2.5 py-0.5 text-status-ok-text"
      >
        <span class="font-semibold">{report.passed}</span>
        <span>passed</span>
      </span>
      <span
        class={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 ${
          report.failed > 0
            ? "border-status-error-border bg-status-error-bg text-status-error-text"
            : "border-status-neutral-border bg-status-neutral-bg text-fg-muted"
        }`}
      >
        <span class="font-semibold">{report.failed}</span>
        <span>failed</span>
      </span>
      {#if report.errored > 0}
        <span
          class="inline-flex items-center gap-1.5 rounded-full border border-status-warning-border
                 bg-status-warning-bg px-2.5 py-0.5 text-status-warning-text"
        >
          <span class="font-semibold">{report.errored}</span>
          <span>errored</span>
        </span>
      {/if}
      {#if report.skipped > 0}
        <span
          class="inline-flex items-center gap-1.5 rounded-full border border-status-neutral-border
                 bg-status-neutral-bg px-2.5 py-0.5 text-status-neutral-text"
        >
          <span class="font-semibold">{report.skipped}</span>
          <span>skipped</span>
        </span>
      {/if}
    </div>
  </div>

  {#if report.warnings.length > 0}
    <AlertBanner tone="warning" title="Test report warnings">
      <ul class="list-disc space-y-1 pl-4 font-mono text-xs">
        {#each report.warnings as warning}
          <li class="wrap-anywhere">{warning}</li>
        {/each}
      </ul>
    </AlertBanner>
  {/if}

  {#if report.suites.length > 1}
    <details class="rounded-control border border-border-subtle bg-surface-elevated/30">
      <summary
        class="cursor-pointer px-3 py-2 font-mono text-xs font-medium text-fg-secondary
               select-none hover:text-fg-primary"
      >
        Suites ({report.suites.length})
      </summary>
      <div class="overflow-x-auto border-t border-border-subtle px-3 py-2">
        <table class="w-full text-left font-mono text-xs">
          <thead class="text-fg-muted">
            <tr>
              <th scope="col" class="py-1 pr-3 font-medium">Suite</th>
              <th scope="col" class="px-2 py-1 text-right font-medium">Pass</th>
              <th scope="col" class="px-2 py-1 text-right font-medium">Fail</th>
              <th scope="col" class="px-2 py-1 text-right font-medium">Err</th>
              <th scope="col" class="px-2 py-1 text-right font-medium">Skip</th>
              <th scope="col" class="py-1 pl-2 text-right font-medium">Duration</th>
            </tr>
          </thead>
          <tbody>
            {#each report.suites as suite}
              {@const suiteDur = formatTestDuration(suite.durationMs)}
              <tr class="border-t border-border-subtle/60">
                <td class="py-1.5 pr-3 wrap-anywhere text-fg-primary">{suite.name}</td>
                <td class="px-2 py-1.5 text-right text-status-ok-text">{suite.passed}</td>
                <td
                  class={`px-2 py-1.5 text-right ${
                    suite.failed > 0 ? "font-semibold text-status-error-text" : "text-fg-muted"
                  }`}
                >
                  {suite.failed}
                </td>
                <td
                  class={`px-2 py-1.5 text-right ${
                    suite.errored > 0 ? "font-semibold text-status-warning-text" : "text-fg-muted"
                  }`}
                >
                  {suite.errored}
                </td>
                <td class="px-2 py-1.5 text-right text-fg-secondary">{suite.skipped}</td>
                <td class="py-1.5 pl-2 text-right text-fg-muted">{suiteDur ?? "—"}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </details>
  {/if}

  {#if report.failures.length > 0}
    <div class="space-y-2.5">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h4 class="font-mono text-xs font-semibold text-status-error-text">
          Failing tests ({report.failures.length}{report.truncatedFailures > 0
            ? ` of ${report.failures.length + report.truncatedFailures}`
            : ""})
        </h4>
        {#if report.failures.length > 1}
          <Button variant="secondary" size="sm" class="font-mono" onclick={toggleAllFailures}>
            {allExpanded ? "Collapse all" : "Expand all"}
          </Button>
        {/if}
      </div>

      <ul class="space-y-2">
        {#each report.failures as failure, index}
          {@const isExpanded = expandedIndices.has(index)}
          {@const duration = formatTestDuration(failure.durationMs)}
          {@const displayName = formatFailureDisplayName(failure)}
          <li>
            <details
              open={isExpanded}
              class="overflow-hidden rounded-control border border-border-subtle
                     bg-surface-elevated/40"
            >
              <summary
                onclick={(event) => {
                  event.preventDefault();
                  toggleFailure(index);
                }}
                class="flex cursor-pointer list-none items-start justify-between gap-3 px-3.5
                       py-2.5 text-left transition-colors select-none hover:bg-surface-elevated/80
                       [&::-webkit-details-marker]:hidden"
              >
                <div class="flex min-w-0 flex-1 items-start gap-2.5">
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
                    <path d="M6 3.5L10.5 8L6 12.5" stroke-linecap="round" stroke-linejoin="round" />
                  </svg>
                  <div class="min-w-0 flex-1 space-y-1">
                    <div class="flex flex-wrap items-center gap-2">
                      <StatusBadge
                        tone="error"
                        label={failureKindLabel(failure.kind)}
                        size="sm"
                        live={false}
                      />
                      <span class="font-mono text-xs font-medium wrap-anywhere text-fg-primary">
                        {displayName}
                      </span>
                    </div>
                    {#if failure.suite}
                      <div class="font-mono text-[11px] text-fg-muted">suite: {failure.suite}</div>
                    {/if}
                    {#if !isExpanded && failure.message}
                      <p class="truncate font-mono text-xs text-fg-secondary">{failure.message}</p>
                    {/if}
                  </div>
                </div>
                {#if duration !== null}
                  <span class="shrink-0 font-mono text-xs text-fg-muted">{duration}</span>
                {/if}
              </summary>

              {#if isExpanded}
                <div class="space-y-2.5 border-t border-border-subtle bg-canvas/70 px-4 py-3">
                  {#if failure.message}
                    <p class="font-mono text-xs font-medium wrap-anywhere text-status-error-text">
                      {failure.message}
                    </p>
                  {/if}
                  {#if failure.trace}
                    <pre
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
            </details>
          </li>
        {/each}
      </ul>

      {#if report.truncatedFailures > 0}
        <p class="font-mono text-xs text-fg-muted">
          +{report.truncatedFailures} more failing {truncatedLabel} omitted; see raw job log below.
        </p>
      {/if}
    </div>
  {:else if totalBroken === 0 && totalTests > 0}
    <p class="font-mono text-xs text-status-ok-text">
      All {report.passed}
      {report.passed === 1 ? "test" : "tests"} passed{report.skipped > 0
        ? ` (${report.skipped} skipped)`
        : ""}.
    </p>
  {/if}
</section>
