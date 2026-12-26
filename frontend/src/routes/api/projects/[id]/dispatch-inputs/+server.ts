import { requireAuthenticatedSession } from "$lib/server/auth";
import { getDispatchInputs, parseBranch, parseId } from "$lib/server/ci";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { json } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const GET: RequestHandler = async ({ locals, params, url }) => {
  const session = requireAuthenticatedSession(locals);
  const projectId = parseId(params.id);
  if (projectId === null) {
    return json({ problem: "Invalid project ID." }, { status: 400 });
  }
  const rawBranch = url.searchParams.get("branch")?.trim() ?? "";
  let branch = "";
  if (rawBranch.length > 0) {
    const parsed = parseBranch(rawBranch);
    if (parsed === null) {
      return json({ problem: "Invalid branch name." }, { status: 400 });
    }
    branch = parsed;
  }
  try {
    const inputs = await getDispatchInputs(session.token, projectId, branch);
    return json({ inputs });
  } catch (caught) {
    const error = describeGrpcError(caught, { service: "control" });
    return json({ problem: error.message }, { status: grpcStatusToHttp(error.code) });
  }
};
