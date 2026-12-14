import {
  grpcCode,
  grpcProblem,
  jobView,
  listProjects,
  listWorkers,
  parseId,
  runView,
} from "$lib/server/ci";
import { control, unary } from "$lib/server/grpc";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ params }) => {
  const runId = parseId(params.id);
  if (runId === null) {
    error(404, "No such run.");
  }
  try {
    const client = control();
    const [response, projects, workers] = await Promise.all([
      unary(client, client.getRun, { runId }),
      listProjects(),
      listWorkers().catch((caught) => {
        console.error("ListWorkers failed:", caught);
        return [];
      }),
    ]);
    if (response.run === undefined) {
      error(502, "GetRun returned no run.");
    }
    const project = projects.find((candidate) => candidate.id === response.run?.projectId);
    const workerNames: Record<string, string> = {};
    for (const worker of workers) {
      workerNames[worker.id.toString()] = worker.name;
    }
    return {
      pageTitle: `Run #${response.run.id}`,
      run: runView(response.run),
      jobs: response.jobs.map(jobView),
      workerNames,
      project:
        project === undefined
          ? null
          : { slug: project.slug, repository: `${project.githubOwner}/${project.githubRepo}` },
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
  cancel: async ({ params }) => {
    const runId = parseId(params.id);
    if (runId === null) {
      return fail(404, { problem: "No such run." });
    }
    try {
      const client = control();
      await unary(client, client.cancelRun, {
        runId,
        reason: { oneofKind: "userRequested", userRequested: {} },
      });
    } catch (caught) {
      console.error("CancelRun failed:", caught);
      return fail(502, { problem: grpcProblem(caught) });
    }
    return { cancelled: true };
  },
  rerun: async ({ request }) => {
    const formData = await request.formData();
    const rawJobId = formData.get("jobId");
    const jobId = typeof rawJobId === "string" ? parseId(rawJobId) : null;
    if (jobId === null) {
      return fail(400, { problem: "Invalid job ID." });
    }
    try {
      const client = control();
      const response = await unary(client, client.rerunJob, { jobId });
      return {
        rerun: true,
        rerunJobId: jobId.toString(),
        run: response.run === undefined ? null : runView(response.run),
        job: response.job === undefined ? null : jobView(response.job),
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
};
