import { selectInitialJobId } from "$lib/run-job-selection";
import { buildRunSummaryItems } from "$lib/run-summary";
import type { OptionalRunViewerMap } from "$lib/runs-ssr-viewers";
import type { PageLoad } from "./$types";

function loadOptionalViewer<T>(
  label: string,
  loader: () => Promise<{ readonly default: T }>,
): Promise<T | null> {
  return loader()
    .then((mod) => mod.default)
    .catch((caught: unknown) => {
      console.error(`Preloading optional run viewer "${label}" failed:`, caught);
      return null;
    });
}

export const load: PageLoad = async ({ data }) => {
  const initialJobId = selectInitialJobId(data.jobs, data.initialJobId ?? null, null);
  const selectedJob =
    initialJobId !== null ? (data.jobs.find((job) => job.id === initialJobId) ?? null) : null;

  const needsMarkdownSummary =
    buildRunSummaryItems(data.jobs, data.annotations ?? []).length > 0 ||
    Boolean(
      selectedJob &&
      !selectedJob.replacedByRunId &&
      !selectedJob.reusedFromRunId &&
      selectedJob.summary,
    );
  const needsMutationReport = Boolean(
    selectedJob && data.mutations?.some((item) => item.jobId === selectedJob.id),
  );
  const needsFuzzSummary = Boolean(selectedJob && data.fuzzSummaries?.[selectedJob.id]);

  const [fuzzJobSummary, markdownSummary, mutationReport] = await Promise.all([
    needsFuzzSummary
      ? loadOptionalViewer(
          "fuzz summary",
          () => import("$lib/components/FuzzJobSummaryCard.svelte"),
        )
      : Promise.resolve(null),
    needsMarkdownSummary
      ? loadOptionalViewer(
          "markdown summary",
          () => import("$lib/components/MarkdownSummary.svelte"),
        )
      : Promise.resolve(null),
    needsMutationReport
      ? loadOptionalViewer("mutation report", () => import("$lib/components/MutationReport.svelte"))
      : Promise.resolve(null),
  ]);

  const preloadedViewers: OptionalRunViewerMap = {
    fuzzJobSummary,
    markdownSummary,
    mutationReport,
  };

  return {
    ...data,
    preloadedViewers,
  };
};
