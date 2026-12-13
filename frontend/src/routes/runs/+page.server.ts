import {
  SESSION_COOKIE,
  dispatchRun,
  getPublicGrpcTarget,
  grpcErrorInfo,
  listProjects,
  listRuns,
} from "$lib/server/grpc";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ url }) => {
  const grpcTarget = getPublicGrpcTarget();
  const statusFilter = url.searchParams.get("status")?.trim() || undefined;
  const projectFilter = url.searchParams.get("projectId")?.trim() || undefined;
  const data = await loadRunsData(statusFilter, projectFilter);
  return {
    pageTitle: "Runs",
    grpcTarget,
    serverTimeMs: Date.now(),
    statusFilter: statusFilter ?? "all",
    ...data,
  };
};

async function loadRunsData(statusFilter: string | undefined, projectFilter: string | undefined) {
  try {
    const [runs, projects] = await Promise.all([
      listRuns({ status: statusFilter, projectId: projectFilter }),
      listProjects(),
    ]);
    return {
      backendOk: true,
      runs,
      projects,
    };
  } catch (error) {
    console.error("Failed to load runs:", error);
    return {
      backendOk: false,
      runs: [],
      projects: [],
    };
  }
}

export const actions: Actions = {
  dispatchRun: async ({ request, cookies }) => {
    const form = await request.formData();
    const projectId = String(form.get("projectId") ?? "").trim();
    const gitRef = String(form.get("gitRef") ?? "main").trim();
    const jobType = String(form.get("jobType") ?? "nix_build").trim();
    const sessionToken = cookies.get(SESSION_COOKIE);

    try {
      const run = await dispatchRun(sessionToken, {
        projectId,
        gitRef,
        jobType,
      });
      return {
        ok: true,
        run,
      };
    } catch (error) {
      const info = grpcErrorInfo(error);
      return fail(info.unauthenticated ? 401 : 400, {
        unauthenticated: info.unauthenticated,
        error: info.message,
      });
    }
  },
};
