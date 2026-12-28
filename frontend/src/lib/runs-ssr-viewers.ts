type FuzzJobSummaryCardComponent =
  typeof import("$lib/components/FuzzJobSummaryCard.svelte").default;
type MarkdownSummaryComponent = typeof import("$lib/components/MarkdownSummary.svelte").default;
type MutationReportComponent = typeof import("$lib/components/MutationReport.svelte").default;

export const ssrOptionalViewers: {
  fuzzJobSummary: FuzzJobSummaryCardComponent | null;
  markdownSummary: MarkdownSummaryComponent | null;
  mutationReport: MutationReportComponent | null;
} = import.meta.env.SSR
  ? {
      fuzzJobSummary: (await import("$lib/components/FuzzJobSummaryCard.svelte")).default,
      markdownSummary: (await import("$lib/components/MarkdownSummary.svelte")).default,
      mutationReport: (await import("$lib/components/MutationReport.svelte")).default,
    }
  : {
      fuzzJobSummary: null,
      markdownSummary: null,
      mutationReport: null,
    };
