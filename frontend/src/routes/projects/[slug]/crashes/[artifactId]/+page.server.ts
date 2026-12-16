import { isValidProjectSlug, isValidUuid } from "$lib/fuzz";
import { grpcCode, grpcProblem } from "$lib/server/ci";
import { acknowledgeCrashGroup, getCrashReport } from "$lib/server/fuzz";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ params, parent }) => {
  const { project } = await parent();
  const artifactId = params.artifactId;
  if (!isValidUuid(artifactId)) {
    error(404, "No such crash.");
  }
  try {
    const report = await getCrashReport(artifactId);
    if (report.project.slug !== project.slug) {
      error(404, "No such crash.");
    }
    return {
      pageTitle: `${report.targetName} (${report.kind}) · ${project.slug}`,
      report,
    };
  } catch (caught) {
    if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
      error(404, "No such crash.");
    }
    if (grpcCode(caught) === null) {
      throw caught;
    }
    console.error("GetCrashReport failed:", caught);
    error(502, grpcProblem(caught));
  }
};

export const actions: Actions = {
  acknowledge: async ({ params }) => {
    const slug = params.slug;
    if (!isValidProjectSlug(slug)) {
      return fail(404, { problem: "Project not found." });
    }
    const artifactId = params.artifactId;
    if (!isValidUuid(artifactId)) {
      return fail(400, { problem: "Invalid crash artifact ID." });
    }
    try {
      const report = await getCrashReport(artifactId);
      if (report.project.slug !== slug) {
        return fail(404, { problem: "Crash not found in this project." });
      }
      await acknowledgeCrashGroup(artifactId);
      return { acknowledged: true };
    } catch (caught) {
      const code = grpcCode(caught);
      if (code === GrpcStatus.NOT_FOUND) {
        return fail(404, { problem: "Crash artifact not found." });
      }
      console.error("AcknowledgeCrash failed:", caught);
      return fail(502, { problem: grpcProblem(caught) });
    }
  },
};
