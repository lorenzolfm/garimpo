import { isValidProjectSlug, isValidUuid, sanitizeDownloadFilename } from "$lib/fuzz";
import { grpcCode, grpcProblem } from "$lib/server/ci";
import { fetchArtifactPayload, getCrashReport } from "$lib/server/fuzz";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const GET: RequestHandler = async ({ locals, params }) => {
  if (locals.session?.status !== "authenticated") {
    error(401, "Authentication required.");
  }
  const sessionToken = locals.session.token;
  const { slug, artifactId } = params;
  if (!isValidProjectSlug(slug) || !isValidUuid(artifactId)) {
    error(404, "No such crash artifact.");
  }
  try {
    const report = await getCrashReport(artifactId, sessionToken);
    if (report.project.slug !== slug) {
      error(404, "No such crash artifact.");
    }
    if (report.payloadPreview === null) {
      error(404, "Crash artifact payload not found.");
    }
    const { filename, content } = await fetchArtifactPayload(artifactId, sessionToken);
    const safeName = sanitizeDownloadFilename(report.filename || filename);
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
      error(404, "Crash artifact payload not found.");
    }
    if (grpcCode(caught) === null) {
      throw caught;
    }
    console.error("GetArtifactPayload download failed:", caught);
    error(502, grpcProblem(caught));
  }
};
