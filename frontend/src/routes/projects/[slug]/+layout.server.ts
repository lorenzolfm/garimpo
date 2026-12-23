import { isValidProjectSlug } from "$lib/fuzz";
import { normalizeDefaultBranch } from "$lib/projects";
import type { DispatchInputSpecView } from "$lib/runs";
import { getDispatchInputs, grpcCode, grpcProblem, parseId } from "$lib/server/ci";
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
    let dispatchInputs: DispatchInputSpecView[] | null = null;
    if (summary.project.enabled && summary.project.appVisible) {
      const parsedId = parseId(summary.project.id);
      if (parsedId !== null) {
        try {
          dispatchInputs = await getDispatchInputs(
            parsedId,
            normalizeDefaultBranch(summary.project.defaultBranch),
          );
        } catch (caught) {
          console.warn(`GetDispatchInputs failed for project #${summary.project.id}:`, caught);
        }
      }
    }
    return {
      project: summary.project,
      fuzzTargetCount: summary.fuzzTargetCount,
      unacknowledgedCrashCount: summary.unacknowledgedCrashCount,
      dispatchInputs,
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
