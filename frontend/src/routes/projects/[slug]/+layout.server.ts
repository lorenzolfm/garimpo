import { isValidProjectSlug } from "$lib/fuzz";
import { grpcCode, grpcProblem } from "$lib/server/ci";
import { getProjectFuzzingBySlug } from "$lib/server/fuzz";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error } from "@sveltejs/kit";
import type { LayoutServerLoad } from "./$types";

export const load: LayoutServerLoad = async ({ params }) => {
  const slug = params.slug;
  if (!isValidProjectSlug(slug)) {
    error(404, "No such project.");
  }
  try {
    const fuzzing = await getProjectFuzzingBySlug(slug);
    return {
      project: fuzzing.project,
      fuzzing,
    };
  } catch (caught) {
    if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
      error(404, "No such project.");
    }
    if (grpcCode(caught) === null) {
      throw caught;
    }
    console.error("GetProjectFuzzing failed:", caught);
    error(502, grpcProblem(caught));
  }
};
