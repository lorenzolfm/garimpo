import {
  isInsightMetricName,
  isInsightTarget,
  parseCheckName,
  parseInsightScope,
  parseWindowDays,
  resolveServerSelectedCheck,
  type NonEmptyPerformanceProjects,
  type PerformancePageState,
  type PerformanceProjectOption,
} from "$lib/performance";
import { requireAuthenticatedSession } from "$lib/server/auth";
import {
  createInsight,
  getProjectPerformance,
  grpcCode,
  grpcProblem,
  listProjects,
} from "$lib/server/ci";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export type CreateInsightFailure = {
  fieldErrors: CreateInsightFieldErrors;
  problem: string;
};

type CreateInsightFieldErrors = Partial<Record<keyof CreateInsightFormValues, string>>;

type CreateInsightFormValues = {
  metric: string;
  scope: string;
  title: string;
  action: string;
  githubIssueNumber: string;
  baselineDays: string;
  thresholdPercent: string;
  reflectWindowDays: string;
  reflectMinRuns: string;
};

function fieldText(form: FormData, name: string): string {
  const value = form.get(name);
  return typeof value === "string" ? value : "";
}

function parseIntInRange(raw: string, min: number, max: number): number | null {
  if (!/^[0-9]+$/.test(raw)) {
    return null;
  }
  const parsed = Number.parseInt(raw, 10);
  return Number.isSafeInteger(parsed) && parsed >= min && parsed <= max ? parsed : null;
}

function nonEmptyProblem(caught: unknown): string {
  const message = grpcProblem(caught).trim();
  return message.length > 0 ? message : "unexpected error";
}

export const load: PageServerLoad = async ({ locals, url, depends }) => {
  const session = requireAuthenticatedSession(locals);
  depends("garimpo:performance");
  const windowDays = parseWindowDays(url.searchParams.get("days"));
  const requestedSlug = url.searchParams.get("project")?.trim() || null;
  const requestedCheck = parseCheckName(url.searchParams.get("check"));

  let rawProjects;
  try {
    rawProjects = await listProjects(session.token);
  } catch (caught) {
    console.error("ListProjects failed:", caught);
    const state: PerformancePageState = {
      kind: "projects_error",
      problem: nonEmptyProblem(caught),
    };
    return {
      windowDays,
      state,
    };
  }

  const mapped: PerformanceProjectOption[] = rawProjects.map((project) => ({
    id: project.id.toString(),
    slug: project.slug,
    repository: `${project.githubOwner}/${project.githubRepo}`,
  }));
  const [firstRaw] = rawProjects;
  const [firstProject, ...restProjects] = mapped;
  if (firstRaw === undefined || firstProject === undefined) {
    const state: PerformancePageState = { kind: "empty" };
    return {
      windowDays,
      state,
    };
  }
  const projects: NonEmptyPerformanceProjects = [firstProject, ...restProjects];

  const matched =
    requestedSlug !== null
      ? rawProjects.find((project) => project.slug === requestedSlug)
      : undefined;
  const unknownRequestedSlug =
    requestedSlug !== null && matched === undefined ? requestedSlug : null;
  const chosen = matched ?? rawProjects.find((project) => project.slug === "garimpo") ?? firstRaw;

  try {
    const performance = await getProjectPerformance(session.token, chosen.id, windowDays);
    const state: PerformancePageState = {
      kind: "ready",
      projects,
      selectedSlug: chosen.slug,
      unknownRequestedSlug,
      selectedCheck: resolveServerSelectedCheck(performance.checkDurationSeries, requestedCheck),
      performance,
    };
    return {
      windowDays,
      state,
    };
  } catch (caught) {
    console.error("GetProjectPerformance failed:", caught);
    const state: PerformancePageState = {
      kind: "performance_error",
      projects,
      selectedSlug: chosen.slug,
      unknownRequestedSlug,
      selectedCheck: requestedCheck,
      problem: nonEmptyProblem(caught),
    };
    return {
      windowDays,
      state,
    };
  }
};

export const actions: Actions = {
  createInsight: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const projectSlug = fieldText(form, "projectSlug").trim();
    const values: CreateInsightFormValues = {
      metric: fieldText(form, "metric").trim(),
      scope: fieldText(form, "scope").trim(),
      title: fieldText(form, "title").trim(),
      action: fieldText(form, "action").replace(/\r\n/g, "\n").trim(),
      githubIssueNumber: fieldText(form, "githubIssueNumber").trim(),
      baselineDays: fieldText(form, "baselineDays").trim() || "30",
      thresholdPercent: fieldText(form, "thresholdPercent").trim() || "10",
      reflectWindowDays: fieldText(form, "reflectWindowDays").trim() || "7",
      reflectMinRuns: fieldText(form, "reflectMinRuns").trim() || "50",
    };

    const fieldErrors: CreateInsightFieldErrors = {};

    const metric = isInsightMetricName(values.metric) ? values.metric : null;
    if (metric === null) {
      fieldErrors.metric = "Select a valid metric.";
    }
    const parsedScope = parseInsightScope(values.scope);
    const candidate = metric && parsedScope ? { metric, scope: parsedScope } : null;
    const target = candidate && isInsightTarget(candidate) ? candidate : null;
    if (parsedScope === null) {
      fieldErrors.scope = "Select a valid scope.";
    } else if (metric !== null && target === null) {
      fieldErrors.scope = "Selected scope is not compatible with this metric.";
    }

    const titleBytes = Buffer.byteLength(values.title, "utf8");
    if (titleBytes === 0 || titleBytes > 200) {
      fieldErrors.title = "Title must be 1 to 200 bytes.";
    }

    const actionBytes = Buffer.byteLength(values.action, "utf8");
    if (actionBytes === 0 || actionBytes > 1024) {
      fieldErrors.action = "Planned action must be 1 to 1024 bytes.";
    }

    let githubIssueNumber: number | undefined;
    if (values.githubIssueNumber.length > 0) {
      const stripped = values.githubIssueNumber.startsWith("#")
        ? values.githubIssueNumber.slice(1)
        : values.githubIssueNumber;
      const parsedIssue = parseIntInRange(stripped, 1, 2_147_483_647);
      if (parsedIssue === null) {
        fieldErrors.githubIssueNumber = "Enter a positive GitHub issue number (e.g. #142).";
      } else {
        githubIssueNumber = parsedIssue;
      }
    }

    const baselineDays = parseIntInRange(values.baselineDays, 1, 365);
    if (baselineDays === null) {
      fieldErrors.baselineDays = "Baseline days must be an integer from 1 to 365.";
    }

    const parsedThresholdPct = Number(values.thresholdPercent);
    const thresholdRatio =
      /^(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$/.test(values.thresholdPercent) &&
      parsedThresholdPct >= 0.1 &&
      parsedThresholdPct <= 100
        ? parsedThresholdPct / 100
        : null;
    if (thresholdRatio === null) {
      fieldErrors.thresholdPercent = "Threshold must be between 0.1% and 100%.";
    }

    const reflectWindowDays = parseIntInRange(values.reflectWindowDays, 1, 365);
    if (reflectWindowDays === null) {
      fieldErrors.reflectWindowDays = "Reflect window must be an integer from 1 to 365 days.";
    }

    const reflectMinRuns = parseIntInRange(values.reflectMinRuns, 1, 100_000);
    if (reflectMinRuns === null) {
      fieldErrors.reflectMinRuns = "Minimum runs must be an integer from 1 to 100000.";
    }

    if (
      projectSlug.length === 0 ||
      Object.keys(fieldErrors).length > 0 ||
      target === null ||
      baselineDays === null ||
      thresholdRatio === null ||
      reflectWindowDays === null ||
      reflectMinRuns === null
    ) {
      return fail(400, {
        action: "createInsight" as const,
        fieldErrors,
        problem:
          projectSlug.length === 0
            ? "Select a project before creating an insight."
            : "Please fix the highlighted fields.",
      });
    }

    try {
      const created = await createInsight(session.token, {
        projectSlug,
        ...target,
        title: values.title,
        action: values.action,
        githubIssueNumber,
        baselineDays,
        thresholdRatio,
        reflectWindowDays,
        reflectMinRuns,
      });
      return { action: "createInsight" as const, created };
    } catch (caught) {
      console.error("CreateInsight failed:", caught);
      const code = grpcCode(caught);
      const status =
        code === GrpcStatus.INVALID_ARGUMENT ? 400 : code === GrpcStatus.NOT_FOUND ? 404 : 502;
      return fail(status, {
        action: "createInsight" as const,
        fieldErrors: {} as CreateInsightFieldErrors,
        problem: grpcProblem(caught),
      });
    }
  },
};
