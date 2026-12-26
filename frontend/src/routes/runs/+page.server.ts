import {
  isValidActorFilter,
  isValidBranchFilter,
  isValidShaFilter,
  normalizeActorFilter,
  normalizeBranchFilter,
  normalizeShaFilter,
  parseRunStateFilter,
  parseRunTriggerFilter,
  parseRunsShow,
  runFilterRef,
  runsPaging,
  type RunStateFilter,
  type RunTriggerFilter,
  type RunsFilters,
  type RunsPaging,
} from "$lib/runs";
import { requireAuthenticatedSession } from "$lib/server/auth";
import {
  collectRunsPages,
  grpcProblem,
  listProjects,
  mapProjectSummaries,
  parseId,
  releaseHeldRun,
  runView,
  type ProjectSummary,
} from "$lib/server/ci";
import { authMetadata, control, invariant, unary } from "$lib/server/grpc";
import type { ListRunsRequest } from "$lib/proto/garimpo/v1/control";
import { RunState, RunTriggerEvent, type Project } from "$lib/proto/garimpo/v1/types";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export type { RunsFilters };

export type ProjectOption = {
  id: string;
  slug: string;
};

function protoRunState(state: RunStateFilter): RunState {
  switch (state) {
    case "held":
      return RunState.HELD;
    case "pending":
      return RunState.PENDING;
    case "waiting":
      return RunState.WAITING;
    case "running":
      return RunState.RUNNING;
    case "succeeded":
      return RunState.SUCCEEDED;
    case "failed":
      return RunState.FAILED;
    case "cancelled":
      return RunState.CANCELLED;
  }
}

function protoRunTrigger(trigger: RunTriggerFilter): RunTriggerEvent {
  switch (trigger) {
    case "push":
      return RunTriggerEvent.PUSH;
    case "pull_request":
      return RunTriggerEvent.PULL_REQUEST;
    case "manual":
      return RunTriggerEvent.MANUAL;
    case "schedule":
      return RunTriggerEvent.SCHEDULE;
    case "idle":
      return RunTriggerEvent.IDLE;
  }
}

function projectMetadata(listed: readonly Project[]): {
  projects: ProjectOption[];
  projectSummaries: Record<string, ProjectSummary>;
} {
  const projects: ProjectOption[] = listed
    .map((project) => ({ id: project.id.toString(), slug: project.slug }))
    .sort((a, b) => a.slug.localeCompare(b.slug));
  const projectSummaries = mapProjectSummaries(listed);
  return { projects, projectSummaries };
}

export const load: PageServerLoad = async ({ depends, locals, url }) => {
  const session = requireAuthenticatedSession(locals);
  depends("garimpo:runs");
  const show = parseRunsShow(url.searchParams.get("show"));
  const rawProject = url.searchParams.get("project")?.trim() ?? "";
  const numericProjectId = parseId(rawProject);
  const requestedProjectSlug =
    rawProject.length > 0 && numericProjectId === null ? rawProject : null;
  const rawState = url.searchParams.get("state")?.trim() ?? "";
  const state = parseRunStateFilter(rawState);
  const rawTrigger = url.searchParams.get("trigger")?.trim() ?? "";
  const trigger = parseRunTriggerFilter(rawTrigger);
  const branch = normalizeBranchFilter(url.searchParams.get("branch"));
  const actor = normalizeActorFilter(url.searchParams.get("actor"));
  const sha = normalizeShaFilter(url.searchParams.get("sha"));

  const filters: RunsFilters = {
    projectId: numericProjectId?.toString() ?? null,
    state,
    branch,
    trigger,
    actor,
    sha,
  };

  let validationProblem: string | null = null;
  if (rawState.length > 0 && state === null) {
    validationProblem = `Invalid state filter '${rawState}'.`;
  } else if (rawTrigger.length > 0 && trigger === null) {
    validationProblem = `Invalid trigger filter '${rawTrigger}'.`;
  } else if (branch !== null && !isValidBranchFilter(branch)) {
    validationProblem = `Invalid branch or ref filter '${branch}'.`;
  } else if (actor !== null && !isValidActorFilter(actor)) {
    validationProblem = `Invalid actor filter '${actor}'.`;
  } else if (sha !== null && !isValidShaFilter(sha)) {
    validationProblem =
      `Invalid commit SHA filter '${sha}': ` + "must be 4 to 40 hexadecimal characters.";
  }

  try {
    const client = control();
    const metadata = authMetadata(session.token);
    const listing = listProjects(session.token);
    let projectId = numericProjectId;
    if (requestedProjectSlug !== null || validationProblem !== null) {
      const listed = await listing;
      if (requestedProjectSlug !== null) {
        const matched = listed.find((project) => project.slug === requestedProjectSlug);
        if (matched === undefined) {
          return {
            runs: [],
            ...projectMetadata(listed),
            filters,
            show,
            paging: runsPaging(show, false),
            unknownProjectSlug: requestedProjectSlug,
            problem: validationProblem,
          };
        }
        projectId = matched.id;
        filters.projectId = projectId.toString();
      }
      if (validationProblem !== null) {
        return {
          runs: [],
          ...projectMetadata(listed),
          filters,
          show,
          paging: null as null,
          unknownProjectSlug: null as string | null,
          problem: validationProblem,
        };
      }
    }
    const baseFilter: Omit<ListRunsRequest, "limit" | "beforeId"> = {};
    if (projectId !== null) {
      baseFilter.projectId = projectId;
    }
    if (state !== null) {
      baseFilter.state = protoRunState(state);
    }
    if (branch !== null) {
      baseFilter.refName = branch;
    }
    if (trigger !== null) {
      baseFilter.triggerEvent = protoRunTrigger(trigger);
    }
    if (actor !== null) {
      baseFilter.actor = actor;
    }
    if (sha !== null) {
      baseFilter.headSha = sha;
    }
    const [{ runs, hasOlder }, listed] = await Promise.all([
      collectRunsPages(show, (request, timeoutMs) =>
        unary(client, client.listRuns, { ...request, ...baseFilter }, { metadata, timeoutMs }),
      ),
      listing,
    ]);
    const expectedRef = branch === null ? null : runFilterRef(branch);
    for (const run of runs) {
      invariant(projectId === null || run.projectId === projectId, "ListRuns project mismatch");
      invariant(state === null || run.state === baseFilter.state, "ListRuns state mismatch");
      invariant(expectedRef === null || run.refName === expectedRef, "ListRuns ref mismatch");
      invariant(
        trigger === null || run.triggerEvent === baseFilter.triggerEvent,
        "ListRuns trigger mismatch",
      );
      invariant(actor === null || run.actor === actor, "ListRuns actor mismatch");
      invariant(sha === null || run.headSha.startsWith(sha), "ListRuns SHA mismatch");
    }
    const { projects, projectSummaries } = projectMetadata(listed);
    const paging: RunsPaging = runsPaging(show, hasOlder);
    return {
      runs: runs.map(runView),
      projectSummaries,
      projects,
      filters,
      show,
      paging,
      unknownProjectSlug: null as string | null,
      problem: null as null,
    };
  } catch (caught) {
    console.error("ListRuns failed:", caught);
    const projectSummaries: Record<string, ProjectSummary> = {};
    const projects: ProjectOption[] = [];
    return {
      runs: [],
      projectSummaries,
      projects,
      filters,
      show,
      paging: null as null,
      unknownProjectSlug: null as string | null,
      problem: validationProblem ?? grpcProblem(caught),
    };
  }
};

export const actions: Actions = {
  release: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const formData = await request.formData();
    const rawRunId = formData.get("runId");
    const runId = typeof rawRunId === "string" ? parseId(rawRunId) : null;
    if (runId === null) {
      return fail(400, { problem: "Invalid run ID." });
    }
    try {
      const outcome = await releaseHeldRun(session.token, runId);
      switch (outcome.kind) {
        case "released":
          return { release: { kind: "released" as const, runId: runId.toString() } };
        case "started_another":
          return {
            release: {
              kind: "started_another" as const,
              runId: runId.toString(),
              startedRunId: outcome.startedRunId.toString(),
            },
          };
        case "not_held":
          return fail(409, { problem: `Run #${runId} is no longer held.` });
        case "project_missing":
          return fail(404, { problem: `Project not found for run #${runId}.` });
      }
    } catch (caught) {
      console.error("Releasing a held run failed:", caught);
      return fail(502, { problem: grpcProblem(caught) });
    }
  },
};
