import {
  SESSION_COOKIE,
  adminSignIn,
  adminSignOut,
  createPairingToken,
  dispatchRun,
  getOverview,
  getPublicGrpcTarget,
  grpcErrorInfo,
  ping,
  registerProject,
} from "$lib/server/grpc";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async () => {
  const grpcTarget = getPublicGrpcTarget();
  const data = await loadOverviewData();
  return {
    pageTitle: "Overview",
    grpcTarget,
    ...data,
  };
};

async function loadOverviewData() {
  try {
    const [message, overview] = await Promise.all([ping(), getOverview()]);
    return {
      backend: { ok: true as const, message },
      overview,
    };
  } catch (error) {
    console.error("gRPC overview load failed:", error);
    return {
      backend: { ok: false as const },
      overview: {
        serverTimeMs: Date.now(),
        machines: [],
        projects: [],
        runs: [],
      },
    };
  }
}

export const actions: Actions = {
  signIn: async ({ request, cookies }) => {
    const form = await request.formData();
    const email = String(form.get("email") ?? "").trim();
    const password = String(form.get("password") ?? "");
    const totpCode = String(form.get("totpCode") ?? "").trim();

    if (!email || !password) {
      return fail(400, {
        action: "signIn" as const,
        error: "Email and password are required.",
      });
    }

    try {
      const result = await adminSignIn({
        email,
        password,
        totpCode: totpCode || undefined,
      });
      cookies.set(SESSION_COOKIE, result.sessionToken, {
        path: "/",
        httpOnly: true,
        sameSite: "lax",
        secure: false,
        maxAge: 60 * 60 * 8,
      });
      return {
        action: "signIn" as const,
        ok: true,
        passwordMustChange: result.passwordMustChange,
      };
    } catch (error) {
      const info = grpcErrorInfo(error);
      return fail(401, {
        action: "signIn" as const,
        error: info.message,
      });
    }
  },

  signOut: async ({ cookies }) => {
    const token = cookies.get(SESSION_COOKIE);
    await adminSignOut(token);
    cookies.delete(SESSION_COOKIE, { path: "/" });
    return { action: "signOut" as const, ok: true };
  },

  pair: async ({ request, cookies }) => {
    const form = await request.formData();
    const label = String(form.get("label") ?? "").trim();
    const sessionToken = cookies.get(SESSION_COOKIE);

    try {
      const created = await createPairingToken(sessionToken, label);
      const target = getPublicGrpcTarget();
      const nameArg = label.length > 0 ? ` --name ${label}` : "";
      const command = `garimpo-worker pair --server ${target} --token ${created.token}${nameArg}`;
      return {
        action: "pair" as const,
        ok: true,
        token: created.token,
        expiresAtMs: created.expiresAtMs,
        command,
      };
    } catch (error) {
      const info = grpcErrorInfo(error);
      return fail(info.unauthenticated ? 401 : 400, {
        action: "pair" as const,
        unauthenticated: info.unauthenticated,
        error: info.message,
      });
    }
  },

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
