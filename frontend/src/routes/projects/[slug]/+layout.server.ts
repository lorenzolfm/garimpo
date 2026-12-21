import { isValidProjectSlug } from "$lib/fuzz";
import { grpcCode, grpcProblem } from "$lib/server/ci";
import { getProjectFuzzSummaryBySlug } from "$lib/server/fuzz";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error } from "@sveltejs/kit";
import type { LayoutServerLoad } from "./$types";

export const load: LayoutServerLoad = async ({ params }) => {
  const slug = params.slug;
  if (!isValidProjectSlug(slug)) {
    error(404, "No such project.");
  }
  try {
    const summary = await getProjectFuzzSummaryBySlug(slug);
    return {
      project: summary.project,
      fuzzTargetCount: summary.fuzzTargetCount,
      unacknowledgedCrashCount: summary.unacknowledgedCrashCount,
    };
  } catch (caught) {
    if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
      error(404, "No such project.");
    }
    if (grpcCode(caught) === null) {
      throw caught;
    }
    console.error("GetProjectFuzzSummary failed:", caught);
    error(502, grpcProblem(caught));
  }
};
