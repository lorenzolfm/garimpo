import {
  isInsightMetricName,
  isInsightTarget,
  parseInsightScope,
  type CreateInsightFieldErrors,
  type CreateInsightFormValues,
  type InsightTarget,
} from "$lib/performance";
import { createInsight, grpcCode, grpcProblem } from "$lib/server/ci";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { fail } from "@sveltejs/kit";

export type ParsedCreateInsightInput = {
  projectSlug: string;
  target: InsightTarget;
  title: string;
  action: string;
  githubIssueNumber: number | undefined;
  baselineDays: number;
  thresholdRatio: number;
  reflectWindowDays: number;
  reflectMinRuns: number;
};

export type ParseCreateInsightResult =
  | { ok: true; input: ParsedCreateInsightInput }
  | { ok: false; fieldErrors: CreateInsightFieldErrors; problem: string };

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

const TITLE_DISALLOWED_CONTROL = /[\u0000-\u001f\u007f]/;
const ACTION_DISALLOWED_CONTROL = /[\u0000-\u0008\u000b-\u001f\u007f]/;

export type ParseCreateInsightOptions = {
  pinnedProjectSlug?: string;
};

export function parseCreateInsightForm(
  form: FormData,
  options?: ParseCreateInsightOptions,
): ParseCreateInsightResult {
  const formProjectSlug = fieldText(form, "projectSlug").trim();
  const pinnedProjectSlug = options?.pinnedProjectSlug?.trim() ?? "";
  const projectSlugMismatch =
    pinnedProjectSlug.length > 0 &&
    formProjectSlug.length > 0 &&
    formProjectSlug !== pinnedProjectSlug;
  const projectSlug = pinnedProjectSlug.length > 0 ? pinnedProjectSlug : formProjectSlug;
  const values: CreateInsightFormValues = {
    metric: fieldText(form, "metric").trim(),
    scope: fieldText(form, "scope").trim(),
    title: fieldText(form, "title").trim(),
    action: fieldText(form, "action").replace(/\r\n?/g, "\n").trim(),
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
  } else if (TITLE_DISALLOWED_CONTROL.test(values.title)) {
    fieldErrors.title = "Title must not contain control characters.";
  }

  const actionBytes = Buffer.byteLength(values.action, "utf8");
  if (actionBytes === 0 || actionBytes > 1024) {
    fieldErrors.action = "Planned action must be 1 to 1024 bytes.";
  } else if (ACTION_DISALLOWED_CONTROL.test(values.action)) {
    fieldErrors.action = "Planned action contains disallowed control characters.";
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
    projectSlugMismatch ||
    projectSlug.length === 0 ||
    Object.keys(fieldErrors).length > 0 ||
    target === null ||
    baselineDays === null ||
    thresholdRatio === null ||
    reflectWindowDays === null ||
    reflectMinRuns === null
  ) {
    return {
      ok: false,
      fieldErrors,
      problem: projectSlugMismatch
        ? "Submitted project does not match this page."
        : projectSlug.length === 0
          ? "Select a project before creating an insight."
          : "Please fix the highlighted fields.",
    };
  }

  return {
    ok: true,
    input: {
      projectSlug,
      target,
      title: values.title,
      action: values.action,
      githubIssueNumber,
      baselineDays,
      thresholdRatio,
      reflectWindowDays,
      reflectMinRuns,
    },
  };
}

export async function handleCreateInsightAction(
  sessionToken: string,
  request: Request,
  options?: ParseCreateInsightOptions,
) {
  const form = await request.formData();
  const parsed = parseCreateInsightForm(form, options);
  if (!parsed.ok) {
    return fail(400, {
      action: "createInsight" as const,
      fieldErrors: parsed.fieldErrors,
      problem: parsed.problem,
    });
  }

  try {
    const created = await createInsight(sessionToken, {
      projectSlug: parsed.input.projectSlug,
      ...parsed.input.target,
      title: parsed.input.title,
      action: parsed.input.action,
      githubIssueNumber: parsed.input.githubIssueNumber,
      baselineDays: parsed.input.baselineDays,
      thresholdRatio: parsed.input.thresholdRatio,
      reflectWindowDays: parsed.input.reflectWindowDays,
      reflectMinRuns: parsed.input.reflectMinRuns,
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
}
