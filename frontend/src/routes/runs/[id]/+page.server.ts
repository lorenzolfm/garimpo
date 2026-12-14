import { grpcCode, grpcProblem, jobView, listProjects, parseId, runView } from "$lib/server/ci";
import { control, unary } from "$lib/server/grpc";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error, fail, isHttpError } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ params }) => {
  const runId = parseId(params.id);
  if (runId === null) {
    error(404, "No such run.");
  }
  try {
    const client = control();
    const [response, projects] = await Promise.all([
      unary(client, client.getRun, { runId }),
      listProjects(),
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
    return {
      pageTitle: `Run #${response.run.id}`,
      run: runView(response.run),
      jobs: response.jobs.map(jobView),
      project:
        project === undefined
          ? null
          : { slug: project.slug, repository: `${project.githubOwner}/${project.githubRepo}` },
    };
  } catch (caught) {
    if (isHttpError(caught)) {
      throw caught;
    }
    if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
      error(404, "No such run.");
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
};
