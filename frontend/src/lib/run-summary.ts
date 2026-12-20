import type { AnnotationStyle, JobView, RunAnnotationView } from "$lib/runs";
import { isFailingJobState } from "$lib/run-job-selection";

export type RunSummaryLayout = "banner" | "card";

export type RunSummaryItem = {
  id: string;
  job: JobView | null;
  jobId: string;
  jobName: string;
  context: string;
  title: string;
  style: AnnotationStyle;
  markdown: string;
  layout: RunSummaryLayout;
};

export type PartitionedRunSummary = {
  banners: RunSummaryItem[];
  cards: RunSummaryItem[];
  total: number;
};

const STYLE_PRIORITY: Record<AnnotationStyle, number> = {
  error: 0,
  warning: 1,
  success: 2,
  info: 3,
};

export function formatContextTitle(context: string): string {
  const cleaned = context.trim();
  if (cleaned.length === 0 || cleaned === "step-summary") {
    return "Step Summary";
  }
  return cleaned
    .split(/[-_/:]+/)
    .filter((segment) => segment.length > 0)
    .map((segment) => segment[0].toUpperCase() + segment.slice(1))
    .join(" ");
}

export function isRichJobSummary(summary: string | null | undefined): boolean {
  if (summary === null || summary === undefined) {
    return false;
  }
  const trimmed = summary.trim();
  if (trimmed.length === 0) {
    return false;
  }
  return (
    trimmed.includes("\n") ||
    /^#{1,6}\s+/.test(trimmed) ||
    trimmed.includes("**") ||
    trimmed.includes("](http") ||
    trimmed.includes("|")
  );
}

export function buildRunSummaryItems(
  jobs: readonly JobView[],
  annotations: readonly RunAnnotationView[],
): RunSummaryItem[] {
  const jobsById = new Map<string, JobView>();
  const jobOrder = new Map<string, number>();
  jobs.forEach((job, index) => {
    jobsById.set(job.id, job);
    jobOrder.set(job.id, index);
  });

  const items: RunSummaryItem[] = [];
  const jobsWithStepSummaryAnnotation = new Set<string>();

  for (const annotation of annotations) {
    if (annotation.markdown.trim().length === 0) {
      continue;
    }
    if (annotation.context === "step-summary") {
      jobsWithStepSummaryAnnotation.add(annotation.jobId);
    }
    const job = jobsById.get(annotation.jobId) ?? null;
    const layout: RunSummaryLayout =
      annotation.style === "error" || annotation.style === "warning" ? "banner" : "card";
    items.push({
      id: `annotation-${annotation.id}`,
      job,
      jobId: annotation.jobId,
      jobName: job?.name ?? `job #${annotation.jobId}`,
      context: annotation.context,
      title: formatContextTitle(annotation.context),
      style: annotation.style,
      markdown: annotation.markdown,
      layout,
    });
  }

  for (const job of jobs) {
    if (jobsWithStepSummaryAnnotation.has(job.id)) {
      continue;
    }
    if (!isRichJobSummary(job.summary)) {
      continue;
    }
    const style: AnnotationStyle = isFailingJobState(job.state) ? "error" : "info";
    items.push({
      id: `job-summary-${job.id}`,
      job,
      jobId: job.id,
      jobName: job.name,
      context: "step-summary",
      title: `${job.name} Summary`,
      style,
      markdown: job.summary!.trim(),
      layout: style === "error" ? "banner" : "card",
    });
  }

  items.sort((left, right) => {
    const styleDiff = STYLE_PRIORITY[left.style] - STYLE_PRIORITY[right.style];
    if (styleDiff !== 0) {
      return styleDiff;
    }
    const leftOrder = jobOrder.get(left.jobId) ?? Number.MAX_SAFE_INTEGER;
    const rightOrder = jobOrder.get(right.jobId) ?? Number.MAX_SAFE_INTEGER;
    if (leftOrder !== rightOrder) {
      return leftOrder - rightOrder;
    }
    return left.context.localeCompare(right.context);
  });

  return items;
}

export function partitionRunSummaryItems(items: readonly RunSummaryItem[]): PartitionedRunSummary {
  const banners: RunSummaryItem[] = [];
  const cards: RunSummaryItem[] = [];
  for (const item of items) {
    if (item.layout === "banner") {
      banners.push(item);
    } else {
      cards.push(item);
    }
  }
  return { banners, cards, total: items.length };
}
