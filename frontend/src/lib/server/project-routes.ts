import { isValidProjectSlug } from "$lib/fuzz";
import { getProjectIdBySlug, grpcCode, grpcProblem } from "$lib/server/ci";
import { status as GrpcStatus } from "@grpc/grpc-js";

export type ProjectIdResolution =
  { ok: true; projectId: bigint } | { ok: false; status: number; problem: string };

export async function resolveProjectIdBySlug(
  token: string,
  slug: string,
  expectedId: string,
): Promise<ProjectIdResolution> {
  if (!isValidProjectSlug(slug)) {
    return { ok: false, status: 404, problem: "Project not found." };
  }
  try {
    const projectId = await getProjectIdBySlug(token, slug);
    if (projectId.toString() !== expectedId) {
      return { ok: false, status: 409, problem: "Project changed. Reload before continuing." };
    }
    return { ok: true, projectId };
  } catch (caught) {
    if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
      return { ok: false, status: 404, problem: "Project not found." };
    }
    return { ok: false, status: 502, problem: grpcProblem(caught) };
  }
}
