import { DISPATCH_INPUT_FIELD_PREFIX } from "$lib/runs";
import {
  grpcProblem,
  listProjects,
  manualRunJobs,
  parseBranch,
  parseCommit,
  parseId,
  resolveCommit,
  runActor,
} from "$lib/server/ci";
import {
  authMetadata,
  control,
  describeGrpcError,
  grpcStatusToHttp,
  unary,
} from "$lib/server/grpc";
import { fail, redirect } from "@sveltejs/kit";

export type RunValues = {
  branch: string;
  sha: string;
  inputs?: Record<string, string>;
};

export type RunSubmission = {
  projectId: string;
  values: RunValues;
};

export function collectDispatchInputs(form: FormData): Record<string, string> {
  const inputs: Record<string, string> = {};
  for (const [key, value] of form.entries()) {
    if (!key.startsWith(DISPATCH_INPUT_FIELD_PREFIX) || typeof value !== "string") {
      continue;
    }
    const name = key.slice(DISPATCH_INPUT_FIELD_PREFIX.length);
    if (name.length > 0) {
      inputs[name] = value;
    }
  }
  return inputs;
}

function fieldText(form: FormData, name: string): string {
  const value = form.get(name);
  return typeof value === "string" ? value : "";
}

function runFail(status: number, submission: RunSubmission | null, problem: string) {
  return fail(status, {
    action: "run" as const,
    ...(submission ?? { projectId: null, values: null }),
    advancedNeeded: false,
    problem,
  });
}

export async function handleManualRunAction(sessionToken: string, request: Request) {
  const form = await request.formData();
  const projectId = parseId(fieldText(form, "projectId"));
  if (projectId === null) {
    return runFail(400, null, "Choose a project before starting a run.");
  }
  const inputs = collectDispatchInputs(form);
  const values: RunValues =
    Object.keys(inputs).length > 0
      ? { branch: fieldText(form, "branch"), sha: fieldText(form, "sha"), inputs }
      : { branch: fieldText(form, "branch"), sha: fieldText(form, "sha") };
  const submission: RunSubmission = {
    projectId: projectId.toString(),
    values,
  };
  const branch = parseBranch(submission.values.branch);
  if (branch === null) {
    return runFail(
      400,
      submission,
      "Enter a valid branch name (letters, numbers, dots, underscores, hyphens, " +
        "or slashes, without '..' or leading/trailing slashes).",
    );
  }
  const pasted = submission.values.sha.trim();
  let projects;
  try {
    projects = await listProjects(sessionToken);
  } catch (caught) {
    console.error("ListProjects before TriggerRun failed:", caught);
    return runFail(502, submission, grpcProblem(caught));
  }
  const project = projects.find((candidate) => candidate.id === projectId);
  if (project === undefined) {
    return runFail(404, null, "That project could not be found. Refresh the page and try again.");
  }
  if (project.installationId === undefined || project.githubRepoId === undefined) {
    return runFail(
      400,
      submission,
      `GitHub App cannot see ${project.githubOwner}/${project.githubRepo}; ` +
        "grant App access to run builds.",
    );
  }
  let headSha: string;
  if (pasted.length > 0) {
    const parsed = parseCommit(pasted);
    if (parsed === null) {
      return runFail(
        400,
        submission,
        "Enter a full 40-character hexadecimal commit SHA, " +
          "or leave the commit field blank to use the latest commit on the branch.",
      );
    }
    headSha = parsed;
  } else {
    const resolved = await resolveCommit(project, branch);
    if (!resolved.ok) {
      return runFail(502, submission, resolved.problem);
    }
    headSha = resolved.sha;
  }
  let runId: string;
  try {
    const client = control();
    const response = await unary(
      client,
      client.triggerRun,
      {
        projectId,
        trigger: { oneofKind: "manual", manual: { inputs } },
        refName: `refs/heads/${branch}`,
        headSha,
        actor: runActor(),
        jobs: manualRunJobs(project),
      },
      { metadata: authMetadata(sessionToken) },
    );
    if (response.run === undefined) {
      console.error("TriggerRun returned no run in response");
      return runFail(
        502,
        submission,
        "The run could not be started because the control plane returned " +
          "an incomplete response. Please try again.",
      );
    }
    runId = response.run.id.toString();
  } catch (caught) {
    console.error("TriggerRun failed:", caught);
    const error = describeGrpcError(caught, { service: "control" });
    return runFail(grpcStatusToHttp(error.code), submission, error.message);
  }
  redirect(303, `/runs/${runId}`);
}
