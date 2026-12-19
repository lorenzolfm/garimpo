import { isValidUuid, sanitizeDownloadFilename } from "$lib/fuzz";
import { grpcCode, grpcProblem, jobView, listRunStepArtifacts, parseId } from "$lib/server/ci";
import { fetchArtifactPayload } from "$lib/server/fuzz";
import { authMetadata, control, unary } from "$lib/server/grpc";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const GET: RequestHandler = async ({ locals, params }) => {
  if (locals.session?.status !== "authenticated") {
    error(401, "Authentication required.");
  }
  const sessionToken = locals.session.token;
  const runId = parseId(params.id);
  const { artifactId } = params;
  if (runId === null || !isValidUuid(artifactId)) {
    error(404, "No such artifact.");
  }
  try {
    const client = control();
    const runResponse = await unary(
      client,
      client.getRun,
      { runId },
      { metadata: authMetadata(sessionToken) },
    );
    const runPublicId = runResponse.run?.publicId ?? null;
    if (runResponse.run === undefined || runPublicId === null || runPublicId.length === 0) {
      error(404, "No such artifact.");
    }
    const jobs = runResponse.jobs.map(jobView);
    const artifacts = await listRunStepArtifacts(runPublicId, jobs, sessionToken);
    const match = artifacts.find((candidate) => candidate.publicId === artifactId);
    if (match === undefined) {
      error(404, "No such artifact.");
    }
    const { filename, content } = await fetchArtifactPayload(artifactId, sessionToken);
    const preferredName = match.displayPath.split("/").pop() || filename;
    const safeName = sanitizeDownloadFilename(preferredName);
    return new Response(content, {
      status: 200,
      headers: {
        "content-type": "application/octet-stream",
        "content-disposition": `attachment; filename="${safeName}"`,
        "content-length": String(content.byteLength),
        "x-content-type-options": "nosniff",
        "cache-control": "no-store",
      },
    });
  } catch (caught) {
    if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
      error(404, "Artifact not found.");
    }
    if (grpcCode(caught) === null) {
      throw caught;
    }
    console.error("Step artifact download failed:", caught);
    error(502, grpcProblem(caught));
  }
};
