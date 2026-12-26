import { isValidProjectSlug, isValidUuid, parseCrashFilterTab } from "$lib/fuzz";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { grpcCode, grpcProblem } from "$lib/server/ci";
import { acknowledgeCrashGroup, getCrashReport, getProjectFuzzingBySlug } from "$lib/server/fuzz";
import { listProjectSchedulesByKind } from "$lib/server/schedule";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, parent, url }) => {
  const session = requireAuthenticatedSession(locals);
  const { project } = await parent();
  const crashesTab = parseCrashFilterTab(url.searchParams.get("crashes"));
  try {
    const [fuzzing, schedules] = await Promise.all([
      getProjectFuzzingBySlug(project.slug, session.token),
      listProjectSchedulesByKind(project.publicId, "fuzz").catch((caught) => {
        console.error("ListSchedules failed on project fuzzing page:", caught);
        return [];
      }),
    ]);
    return {
      pageTitle: `${project.slug} · Fuzzing`,
      fuzzing,
      schedules,
      crashesTab,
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

export const actions: Actions = {
  acknowledge: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const slug = params.slug;
    if (!isValidProjectSlug(slug)) {
      return fail(404, { problem: "Project not found." });
    }
    const form = await request.formData();
    const rawId = form.get("artifactPublicId");
    const artifactPublicId = typeof rawId === "string" ? rawId.trim() : "";
    if (!isValidUuid(artifactPublicId)) {
      return fail(400, { problem: "Invalid crash artifact ID." });
    }
    try {
      const report = await getCrashReport(artifactPublicId, session.token);
      if (report.project.slug !== slug) {
        return fail(404, { problem: "Crash not found in this project." });
      }
      await acknowledgeCrashGroup(artifactPublicId, session.token);
      return { acknowledged: true, artifactPublicId };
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
