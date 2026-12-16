import { isValidProjectSlug, isValidUuid, parseCrashFilterTab } from "$lib/fuzz";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { grpcCode, grpcProblem } from "$lib/server/ci";
import { acknowledgeCrashGroup, getCrashReport } from "$lib/server/fuzz";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ parent, url }) => {
  const { project, fuzzing } = await parent();
  const crashesTab = parseCrashFilterTab(url.searchParams.get("crashes"));
  return {
    pageTitle: `${project.slug} · Fuzzing`,
    fuzzing,
    crashesTab,
  };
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
