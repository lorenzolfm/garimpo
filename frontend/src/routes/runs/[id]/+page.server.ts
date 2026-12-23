import type { FuzzJobSummaryView } from "$lib/fuzz";
import type { CreateInsightFieldErrors } from "$lib/performance";
import type { StepArtifactView } from "$lib/runs";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { RerunRunMode } from "$lib/proto/garimpo/v1/control";
import { RunState } from "$lib/proto/garimpo/v1/types";
import {
  grpcCode,
  grpcProblem,
  iso,
  jobView,
  listProjects,
  listRunStepArtifacts,
  listWorkers,
  manualRunJobs,
  parseId,
  projectMode,
  runActor,
  runAnnotationView,
  runJobViews,
  runView,
} from "$lib/server/ci";
import { normalizeDefaultBranch } from "$lib/projects";
import { handleManualRunAction } from "$lib/server/dispatch";
import { handleCreateInsightAction } from "$lib/server/insights";
import { mutationReports } from "$lib/server/mutants";
import { getRunFuzzSummary } from "$lib/server/fuzz";
import { authMetadata, control, invariant, unary } from "$lib/server/grpc";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error, fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, params, url }) => {
  const session = requireAuthenticatedSession(locals);
  const runId = parseId(params.id);
  if (runId === null) {
    error(404, "No such run.");
  }
  try {
    const client = control();
    const [response, projects, workers, fuzzSummaryList] = await Promise.all([
      unary(client, client.getRun, { runId }, { metadata: authMetadata(session.token) }),
      listProjects(session.token),
      listWorkers(session.token).catch((caught) => {
        console.error("ListWorkers failed:", caught);
        return [];
      }),
      getRunFuzzSummary(runId, session.token).catch((caught) => {
        console.error("GetRunFuzzSummary failed:", caught);
        return [] as FuzzJobSummaryView[];
      }),
    ]);
    if (response.run === undefined) {
      console.error("GetRun returned no run in response");
      error(
        502,
        "Could not load this run because the control plane returned " +
          "an incomplete response. Please try again.",
      );
    }
    const project = projects.find((candidate) => candidate.id === response.run?.projectId);
    const workerNames: Record<string, string> = {};
    for (const worker of workers) {
      workerNames[worker.id.toString()] = worker.name;
    }
    const fuzzSummaries: Record<string, FuzzJobSummaryView> = {};
    for (const summary of fuzzSummaryList) {
      fuzzSummaries[summary.jobId] = summary;
    }
    const jobs = runJobViews(response);
    const requestedJobId = parseId(url.searchParams.get("job")?.trim());
    const initialJobId =
      requestedJobId !== null && jobs.some((job) => job.id === requestedJobId.toString())
        ? requestedJobId.toString()
        : null;
    const runPublicId = response.run.publicId ?? null;
    const [mutations, stepArtifacts] = await Promise.all([
      jobs.some((job) => job.kind === "mutation")
        ? mutationReports({ oneofKind: "runId", runId }, url, session.token).catch((caught) => {
            console.error("ListMutationJobs failed", caught);
            return [];
          })
        : [],
      runPublicId !== null && runPublicId.length > 0
        ? listRunStepArtifacts(runPublicId, jobs, session.token).catch((caught) => {
            console.error("ListArtifacts(step_artifact) failed:", caught);
            return [] as StepArtifactView[];
          })
        : ([] as StepArtifactView[]),
    ]);
    return {
      initialJobId,
      mutations,
      stepArtifacts,
      mcpActions: response.mcpActions.map((action) => ({
        tool: action.tool,
        name: action.tokenName,
        at: iso(action.at),
      })),
      pageTitle: `Run #${response.run.id}`,
      run: runView(response.run),
      jobs,
      annotations: (response.annotations ?? []).map(runAnnotationView),
      workerNames,
      fuzzSummaries,
      project:
        project === undefined
          ? null
          : {
              id: project.id.toString(),
              slug: project.slug,
              repository: `${project.githubOwner}/${project.githubRepo}`,
              defaultBranch: normalizeDefaultBranch(project.defaultBranch),
              enabled: project.enabled,
              mode: projectMode(project.mode),
            },
    };
  } catch (caught) {
    if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
      error(404, "No such run.");
    }
    if (grpcCode(caught) === null) {
      throw caught;
    }
    console.error("GetRun failed:", caught);
    error(502, grpcProblem(caught));
  }
};

export const actions: Actions = {
  run: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    return handleManualRunAction(session.token, request);
  },
  cancel: async ({ locals, params }) => {
    const session = requireAuthenticatedSession(locals);
    const runId = parseId(params.id);
    if (runId === null) {
      return fail(404, { problem: "No such run." });
    }
    try {
      const client = control();
      await unary(
        client,
        client.cancelRun,
        {
          runId,
          reason: { oneofKind: "userRequested", userRequested: {} },
        },
        { metadata: authMetadata(session.token) },
      );
    } catch (caught) {
      console.error("CancelRun failed:", caught);
      return fail(502, { problem: grpcProblem(caught) });
    }
    return { cancelled: true };
  },
  release: async ({ locals, params }) => {
    const session = requireAuthenticatedSession(locals);
    const runId = parseId(params.id);
    if (runId === null) {
      return fail(404, { problem: "No such run." });
    }
    let startedRunId: bigint;
    try {
      const client = control();
      const metadata = authMetadata(session.token);
      const [current, projects] = await Promise.all([
        unary(client, client.getRun, { runId }, { metadata }),
        listProjects(session.token),
      ]);
      const run = current.run;
      invariant(run !== undefined, `GetRun returned no run for #${runId}`);
      if (run.state !== RunState.HELD) {
        return fail(409, { problem: "This run is no longer held." });
      }
      const project = projects.find((candidate) => candidate.id === run.projectId);
      if (project === undefined) {
        return fail(404, { problem: "Project not found for this run." });
      }
      const response = await unary(
        client,
        client.triggerRun,
        {
          projectId: run.projectId,
          trigger: { oneofKind: "manual", manual: { inputs: {} } },
          refName: run.refName,
          headSha: run.headSha,
          actor: runActor(),
          jobs: manualRunJobs(project),
        },
        { metadata },
      );
      invariant(response.run !== undefined, `TriggerRun returned no run for #${runId}`);
      startedRunId = response.run.id;
    } catch (caught) {
      console.error("Releasing a held run failed:", caught);
      return fail(502, { problem: grpcProblem(caught) });
    }
    if (startedRunId !== runId) {
      redirect(303, `/runs/${startedRunId}`);
    }
    return { released: true };
  },
  rerunRun: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const runId = parseId(params.id);
    if (runId === null) {
      return fail(404, { problem: "No such run." });
    }
    const formData = await request.formData();
    const modes = formData.getAll("mode");
    const mode = modes[0];
    if (modes.length !== 1 || (mode !== "failed_only" && mode !== "all")) {
      return fail(400, { problem: "Invalid rerun mode." });
    }
    try {
      const client = control();
      const response = await unary(
        client,
        client.rerunRun,
        {
          runId,
          mode: mode === "failed_only" ? RerunRunMode.FAILED_ONLY : RerunRunMode.ALL,
        },
        { metadata: authMetadata(session.token) },
      );
      invariant(response.run?.id === runId, `RerunRun did not return run #${runId}`);
      return { rerunRun: true, rerunMode: mode };
    } catch (caught) {
      const code = grpcCode(caught);
      if (code === GrpcStatus.FAILED_PRECONDITION) {
        return fail(409, { problem: grpcProblem(caught) });
      }
      if (code === GrpcStatus.NOT_FOUND) {
        return fail(404, { problem: grpcProblem(caught) });
      }
      if (code === GrpcStatus.INVALID_ARGUMENT) {
        return fail(400, { problem: grpcProblem(caught) });
      }
      console.error("RerunRun failed:", caught);
      return fail(502, { problem: grpcProblem(caught) });
    }
  },
  rerun: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const runId = parseId(params.id);
    if (runId === null) {
      return fail(404, { problem: "No such run." });
    }
    const formData = await request.formData();
    const rawJobId = formData.get("jobId");
    const jobId = typeof rawJobId === "string" ? parseId(rawJobId) : null;
    if (jobId === null) {
      return fail(400, { problem: "Invalid job ID." });
    }
    const rawIncludeDownstreams = formData.getAll("includeDownstream");
    const rawIncludeDownstream = rawIncludeDownstreams[0];
    if (
      rawIncludeDownstreams.length !== 1 ||
      (rawIncludeDownstream !== "true" && rawIncludeDownstream !== "false")
    ) {
      return fail(400, { problem: "Invalid rerun scope." });
    }
    const includeDownstream = rawIncludeDownstream === "true";
    try {
      const client = control();
      const metadata = authMetadata(session.token);
      const current = await unary(client, client.getRun, { runId }, { metadata });
      if (current.run === undefined) {
        console.error("GetRun returned no run in response");
        return fail(502, {
          problem:
            "Could not load this run because the control plane returned " +
            "an incomplete response. Please try again.",
          rerunJobId: jobId.toString(),
        });
      }
      if (!current.jobs.some((job) => job.id === jobId)) {
        return fail(404, {
          problem: "Job not found in this run.",
          rerunJobId: jobId.toString(),
        });
      }
      const response = await unary(
        client,
        client.rerunJob,
        { jobId, includeDownstream },
        { metadata },
      );
      if (response.run !== undefined) {
        invariant(
          response.run.id === runId,
          `RerunJob returned run #${response.run.id}, expected #${runId}`,
        );
      }
      if (response.job !== undefined) {
        invariant(
          response.job.id === jobId,
          `RerunJob returned job #${response.job.id}, expected #${jobId}`,
        );
      }
      return {
        rerun: true,
        rerunJobId: jobId.toString(),
        includeDownstream,
        run: response.run === undefined ? null : runView(response.run),
        job: response.job === undefined ? null : jobView(response.job),
        requeuedDependents: response.requeuedDependents.map(jobView),
      };
    } catch (caught) {
      const code = grpcCode(caught);
      if (code === GrpcStatus.FAILED_PRECONDITION) {
        return fail(409, { problem: grpcProblem(caught), rerunJobId: jobId.toString() });
      }
      if (code === GrpcStatus.NOT_FOUND) {
        return fail(404, { problem: grpcProblem(caught), rerunJobId: jobId.toString() });
      }
      console.error("RerunJob failed:", caught);
      return fail(502, { problem: grpcProblem(caught), rerunJobId: jobId.toString() });
    }
  },
  createInsight: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const runId = parseId(params.id);
    if (runId === null) {
      return fail(404, {
        action: "createInsight" as const,
        fieldErrors: {} as CreateInsightFieldErrors,
        problem: "No such run.",
      });
    }
    let pinnedProjectSlug: string;
    try {
      const client = control();
      const [response, projects] = await Promise.all([
        unary(client, client.getRun, { runId }, { metadata: authMetadata(session.token) }),
        listProjects(session.token),
      ]);
      const run = response.run;
      if (run === undefined) {
        console.error("GetRun returned no run in response");
        return fail(502, {
          action: "createInsight" as const,
          fieldErrors: {} as CreateInsightFieldErrors,
          problem:
            "Could not load this run because the control plane returned " +
            "an incomplete response. Please try again.",
        });
      }
      invariant(run.id === runId, `GetRun returned run #${run.id}, expected #${runId}`);
      const project = projects.find((candidate) => candidate.id === run.projectId);
      if (project === undefined) {
        return fail(404, {
          action: "createInsight" as const,
          fieldErrors: {} as CreateInsightFieldErrors,
          problem: "Project not found for this run.",
        });
      }
      pinnedProjectSlug = project.slug.trim();
      if (pinnedProjectSlug.length === 0) {
        console.error(`ListProjects returned empty slug for project #${project.id}`);
        return fail(502, {
          action: "createInsight" as const,
          fieldErrors: {} as CreateInsightFieldErrors,
          problem:
            "Could not load this run's project because the control plane returned " +
            "an incomplete response. Please try again.",
        });
      }
    } catch (caught) {
      const code = grpcCode(caught);
      if (code === GrpcStatus.NOT_FOUND) {
        return fail(404, {
          action: "createInsight" as const,
          fieldErrors: {} as CreateInsightFieldErrors,
          problem: "No such run.",
        });
      }
      console.error("Loading run project failed during createInsight:", caught);
      return fail(502, {
        action: "createInsight" as const,
        fieldErrors: {} as CreateInsightFieldErrors,
        problem: grpcProblem(caught),
      });
    }
    return handleCreateInsightAction(session.token, request, { pinnedProjectSlug });
  },
};
