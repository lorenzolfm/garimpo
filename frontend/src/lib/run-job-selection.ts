import { parseJobLineHash } from "$lib/log-line-links";
import { parseLineFragment, type LogLineFragment } from "$lib/run-log";
import type { JobView } from "$lib/runs";

export type JobListFilter = "all" | "failed";

export interface SelectedJob {
  readonly job: JobView;
  readonly index: number;
}

export type PopStateJobResolution =
  | ({ readonly kind: "line"; readonly endLine?: number } & LogLineFragment)
  | { readonly kind: "keep" }
  | { readonly kind: "none" }
  | { readonly kind: "select"; readonly jobId: string };

const FAILING_JOB_STATES = new Set(["failed", "crashed", "timed_out", "worker_lost", "incomplete"]);

const RUNNING_JOB_STATES = new Set(["running", "leased", "stopping"]);

const JOB_HASH_PREFIX = "#job-";

const JOB_ID_MAX_CHARS = 256;

function assertNeverFilter(filter: never): never {
  throw new Error(`Invariant violation: unexpected JobListFilter ${String(filter)}`);
}

function assertValidJobId(jobId: string, context: string): string {
  const normalized = normalizeJobId(jobId);
  if (normalized === null || normalized !== jobId) {
    throw new Error(`Invariant violation: ${context} has invalid jobId`);
  }
  return jobId;
}

export function isFailingJobState(state: string): boolean {
  return FAILING_JOB_STATES.has(state);
}

export function isRunningJobState(state: string): boolean {
  return RUNNING_JOB_STATES.has(state);
}

export function normalizeJobId(raw: string | null | undefined): string | null {
  if (raw === null || raw === undefined) {
    return null;
  }
  const trimmed = raw.trim();
  if (trimmed.length === 0 || trimmed.length > JOB_ID_MAX_CHARS) {
    return null;
  }
  return trimmed;
}

export function parseJobQueryParam(search: string): string | null {
  const params = new URLSearchParams(search);
  return normalizeJobId(params.get("job"));
}

export function parseJobHash(hash: string): string | null {
  if (!hash.startsWith(JOB_HASH_PREFIX)) {
    return null;
  }
  const lineHash = parseJobLineHash(hash);
  if (lineHash !== null) {
    try {
      return normalizeJobId(decodeURIComponent(lineHash.jobId));
    } catch {
      return null;
    }
  }
  const raw = hash.slice(JOB_HASH_PREFIX.length);
  try {
    return normalizeJobId(decodeURIComponent(raw));
  } catch {
    return null;
  }
}

export function selectInitialJobId(
  jobs: readonly JobView[],
  requestedQueryJobId: string | null | undefined,
  requestedHashJobId: string | null | undefined = null,
): string | null {
  if (jobs.length === 0) {
    return null;
  }
  const queryId = normalizeJobId(requestedQueryJobId);
  if (queryId !== null && jobs.some((job) => job.id === queryId)) {
    return assertValidJobId(queryId, "query-selected job");
  }
  const hashId = normalizeJobId(requestedHashJobId);
  if (hashId !== null && jobs.some((job) => job.id === hashId)) {
    return assertValidJobId(hashId, "hash-selected job");
  }
  const firstFailing = jobs.find((job) => isFailingJobState(job.state));
  if (firstFailing !== undefined) {
    return assertValidJobId(firstFailing.id, "failing job");
  }
  const firstRunning = jobs.find((job) => isRunningJobState(job.state));
  if (firstRunning !== undefined) {
    return assertValidJobId(firstRunning.id, "active job");
  }
  return assertValidJobId(jobs[0].id, "fallback job");
}

export function resolveSelectedJob(
  jobs: readonly JobView[],
  selectedJobId: string | null,
): SelectedJob | null {
  if (selectedJobId === null || jobs.length === 0) {
    return null;
  }
  const index = jobs.findIndex((job) => job.id === selectedJobId);
  if (index < 0) {
    return null;
  }
  const job = jobs[index];
  if (job === undefined || job.id !== selectedJobId) {
    throw new Error("Invariant violation: resolved job index out of sync");
  }
  return { job, index };
}

export function tokenizeJobQuery(query: string): string[] {
  const trimmed = query.trim().toLowerCase();
  if (trimmed.length === 0) {
    return [];
  }
  return trimmed.split(/\s+/);
}

export function matchesJobQuery(job: JobView, query: string): boolean {
  const tokens = tokenizeJobQuery(query);
  if (tokens.length === 0) {
    return true;
  }
  const haystack = job.name.toLowerCase();
  return tokens.every((token) => haystack.includes(token));
}

export function filterJobs(jobs: readonly JobView[], filter: JobListFilter, query = ""): JobView[] {
  let stateFiltered: JobView[];
  switch (filter) {
    case "all":
      stateFiltered = [...jobs];
      break;
    case "failed":
      stateFiltered = jobs.filter((job) => isFailingJobState(job.state));
      break;
    default:
      return assertNeverFilter(filter);
  }
  const tokens = tokenizeJobQuery(query);
  if (tokens.length === 0) {
    return stateFiltered;
  }
  return stateFiltered.filter((job) => {
    const haystack = job.name.toLowerCase();
    return tokens.every((token) => haystack.includes(token));
  });
}

export function reconcileSelectedJobId(
  jobs: readonly JobView[],
  currentSelectedJobId: string | null,
  filter: JobListFilter,
  query = "",
): string | null {
  const visible = filterJobs(jobs, filter, query);
  if (jobs.length === 0) {
    return null;
  }
  const currentId = normalizeJobId(currentSelectedJobId);
  if (visible.length > 0) {
    if (currentId !== null && visible.some((job) => job.id === currentId)) {
      return assertValidJobId(currentId, "reconciled visible job");
    }
    return selectInitialJobId(visible, null, null);
  }
  if (currentId !== null && jobs.some((job) => job.id === currentId)) {
    return assertValidJobId(currentId, "reconciled fallback job");
  }
  return selectInitialJobId(jobs, null, null);
}

export function resolveHashChangeJobId(jobs: readonly JobView[], hash: string): string | null {
  const hashId = parseJobHash(hash);
  if (hashId === null) {
    return null;
  }
  const matched = jobs.find((job) => job.id === hashId);
  return matched === undefined ? null : assertValidJobId(matched.id, "hash-change job");
}

export function resolvePopStateJobId(
  jobs: readonly JobView[],
  search: string,
  hash: string,
  hashOnly = false,
): PopStateJobResolution {
  if (jobs.length === 0) {
    return { kind: "none" };
  }
  const target = parseLineFragment(hash);
  if (target !== null && jobs.some((job) => job.id === target.jobId)) {
    return { kind: "line", ...target };
  }
  const rangeTarget = parseJobLineHash(hash);
  if (rangeTarget !== null && jobs.some((job) => job.id === rangeTarget.jobId)) {
    return rangeTarget.endLine === rangeTarget.startLine
      ? { kind: "line", jobId: rangeTarget.jobId, line: rangeTarget.startLine }
      : {
          kind: "line",
          jobId: rangeTarget.jobId,
          line: rangeTarget.startLine,
          endLine: rangeTarget.endLine,
        };
  }
  if (hashOnly) {
    const jobId = resolveHashChangeJobId(jobs, hash);
    return jobId === null ? { kind: "keep" } : { kind: "select", jobId };
  }
  const queryId = parseJobQueryParam(search);
  const hashId = parseJobHash(hash);
  if (queryId === null && hashId === null && hash.length > 0) {
    return { kind: "keep" };
  }
  const nextId = selectInitialJobId(jobs, queryId, hashId);
  if (nextId === null) {
    return { kind: "none" };
  }
  return { kind: "select", jobId: nextId };
}

export function stepVisibleJob(
  visible: readonly JobView[],
  selectedId: string | null,
  direction: "next_job" | "prev_job",
): JobView | null {
  if (visible.length === 0) {
    return null;
  }
  const selected = resolveSelectedJob(visible, selectedId);
  const forward = direction === "next_job";
  if (selected === null) {
    return visible[forward ? 0 : visible.length - 1];
  }
  const index = nextJobListIndex(selected.index, visible.length, forward ? "ArrowDown" : "ArrowUp");
  if (index === null) {
    throw new Error("Invariant violation: arrow keys must select a job");
  }
  return visible[index];
}

export function nextJobListIndex(
  currentIndex: number,
  itemCount: number,
  key: string,
): number | null {
  if (!Number.isInteger(itemCount) || itemCount <= 0) {
    throw new Error(`Invariant violation: itemCount must be a positive integer, got ${itemCount}`);
  }
  if (!Number.isInteger(currentIndex) || currentIndex < 0 || currentIndex >= itemCount) {
    throw new Error(
      `Invariant violation: currentIndex ${currentIndex} out of bounds for count ${itemCount}`,
    );
  }
  let nextIndex: number | null;
  switch (key) {
    case "ArrowDown":
      nextIndex = (currentIndex + 1) % itemCount;
      break;
    case "ArrowUp":
      nextIndex = (currentIndex - 1 + itemCount) % itemCount;
      break;
    case "Home":
      nextIndex = 0;
      break;
    case "End":
      nextIndex = itemCount - 1;
      break;
    default:
      return null;
  }
  if (nextIndex < 0 || nextIndex >= itemCount) {
    throw new Error(`Invariant violation: computed nextIndex ${nextIndex} out of bounds`);
  }
  return nextIndex;
}

export function buildJobSelectionUrl(currentHref: string, jobId: string): string {
  const normalized = normalizeJobId(jobId);
  if (normalized === null) {
    throw new Error("Invariant violation: jobId must be non-empty");
  }
  const nextUrl = new URL(currentHref);
  if (nextUrl.protocol !== "http:" && nextUrl.protocol !== "https:") {
    throw new Error(`Invariant violation: unsupported URL protocol ${nextUrl.protocol}`);
  }
  nextUrl.searchParams.set("job", normalized);
  if (nextUrl.hash.startsWith(JOB_HASH_PREFIX)) {
    nextUrl.hash = "";
  }
  const relativeHref = `${nextUrl.pathname}${nextUrl.search}${nextUrl.hash}`;
  if (!relativeHref.startsWith("/") || relativeHref.startsWith("//")) {
    throw new Error("Invariant violation: job selection URL must be a same-origin path");
  }
  return relativeHref;
}
