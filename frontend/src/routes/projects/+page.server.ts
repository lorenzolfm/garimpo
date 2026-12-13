import {
  SESSION_COOKIE,
  dispatchRun,
  getPublicGrpcTarget,
  grpcErrorInfo,
  listProjects,
  registerProject,
} from "$lib/server/grpc";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async () => {
  const grpcTarget = getPublicGrpcTarget();
  const data = await loadProjectsData();
  return {
    pageTitle: "Projects",
    grpcTarget,
    ...data,
  };
};

async function loadProjectsData() {
  try {
    const projects = await listProjects();
    return {
      backendOk: true,
      projects,
    };
  } catch (error) {
    console.error("Failed to load projects:", error);
    return {
      backendOk: false,
      projects: [],
    };
  }
}

export const actions: Actions = {
  registerProject: async ({ request, cookies }) => {
    const form = await request.formData();
    const name = String(form.get("name") ?? "").trim();
    const repoUrl = String(form.get("repoUrl") ?? "").trim();
    const defaultBranch = String(form.get("defaultBranch") ?? "main").trim() || "main";
    const targetNixSystem = String(form.get("targetNixSystem") ?? "x86_64-linux").trim();
    const sessionToken = cookies.get(SESSION_COOKIE);

    try {
      const project = await registerProject(sessionToken, {
        name,
        repoUrl,
        defaultBranch,
        targetNixSystem,
      });
      return {
        action: "registerProject" as const,
        ok: true,
        project,
      };
    } catch (error) {
      const info = grpcErrorInfo(error);
      return fail(info.unauthenticated ? 401 : 400, {
        action: "registerProject" as const,
        unauthenticated: info.unauthenticated,
        error: info.message,
      });
    }
  },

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
        action: "dispatchRun" as const,
        ok: true,
        run,
      };
    } catch (error) {
      const info = grpcErrorInfo(error);
      return fail(info.unauthenticated ? 401 : 400, {
        action: "dispatchRun" as const,
        unauthenticated: info.unauthenticated,
        error: info.message,
      });
    }
  },
};
