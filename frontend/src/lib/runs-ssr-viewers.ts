export type FuzzJobSummaryCardComponent =
  typeof import("$lib/components/FuzzJobSummaryCard.svelte").default;
export type MarkdownSummaryComponent =
  typeof import("$lib/components/MarkdownSummary.svelte").default;
export type MutationReportComponent =
  typeof import("$lib/components/MutationReport.svelte").default;

export interface OptionalRunViewerMap {
  readonly fuzzJobSummary: FuzzJobSummaryCardComponent | null;
  readonly markdownSummary: MarkdownSummaryComponent | null;
  readonly mutationReport: MutationReportComponent | null;
}

export const ssrOptionalViewers: OptionalRunViewerMap = import.meta.env.SSR
  ? await Promise.all([
      import("$lib/components/FuzzJobSummaryCard.svelte"),
      import("$lib/components/MarkdownSummary.svelte"),
      import("$lib/components/MutationReport.svelte"),
    ]).then(([fuzzJobSummary, markdownSummary, mutationReport]) =>
      Object.freeze({
        fuzzJobSummary: fuzzJobSummary.default,
        markdownSummary: markdownSummary.default,
        mutationReport: mutationReport.default,
      }),
    )
  : Object.freeze({
      fuzzJobSummary: null,
      markdownSummary: null,
      mutationReport: null,
    });
