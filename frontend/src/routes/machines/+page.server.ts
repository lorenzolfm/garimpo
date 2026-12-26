import * as env from "$app/env/private";
import {
  PAIRING_TTL_DEFAULT,
  hasDeployLabel,
  parseBudgetCoresMillicores,
  parseBudgetMaxJobs,
  parseBudgetMemoryFloorMib,
  parseBudgetMemoryMib,
  parseCodeRule,
  parseLabelsInput,
  parseMachineName,
  parseMaxConcurrency,
  parsePairingTtlSeconds,
  parseSchedulingMode,
  resolveWorkerServerUrlWithStatus,
  type CacheMachinesLoadState,
  type WorkerBudgetView,
  type WorkerView,
} from "$lib/machines";
import { requireAuthenticatedSession } from "$lib/server/auth";
import {
  cacheMachineInventoryView,
  createPairingToken,
  grpcCode,
  grpcProblem,
  listCacheMachines,
  listWorkers,
  parseId,
  revokeWorker,
  updateWorker,
  workerView,
} from "$lib/server/ci";
import { grpcStatusToHttp } from "$lib/server/grpc";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

async function loadWorkers(
  sessionToken: string,
): Promise<{ workers: WorkerView[]; problem: string | null }> {
  try {
    const workers = await listWorkers(sessionToken);
    return { workers: workers.map(workerView), problem: null };
  } catch (caught) {
    console.error("ListWorkers failed:", caught);
    return { workers: [], problem: grpcProblem(caught) };
  }
}

async function loadCacheMachines(sessionToken: string): Promise<CacheMachinesLoadState> {
  try {
    return {
      kind: "loaded",
      inventory: cacheMachineInventoryView(await listCacheMachines(sessionToken)),
    };
  } catch (caught) {
    console.error("ListCacheMachines failed:", caught);
    return { kind: "error", problem: grpcProblem(caught) };
  }
}

export const load: PageServerLoad = async ({ depends, locals, url }) => {
  const session = requireAuthenticatedSession(locals);
  depends("garimpo:machines");
  const preset =
    url.searchParams.get("preset") === "deploy" ? ("deploy" as const) : ("standard" as const);
  const controls = {
    pair: url.searchParams.has("pair") || url.searchParams.has("dismiss") || preset === "deploy",
    preset,
    edit: url.searchParams.get("edit"),
    drain: url.searchParams.get("drain"),
    revoke: url.searchParams.get("revoke"),
  };
  const workerServerResolution = resolveWorkerServerUrlWithStatus(
    env.GARIMPO_WORKER_SERVER_URL,
    url,
  );
  if (
    workerServerResolution.source === "fallback" &&
    workerServerResolution.rejectedReason !== null
  ) {
    console.warn(
      `Ignoring invalid GARIMPO_WORKER_SERVER_URL (${workerServerResolution.rejectedReason}); ` +
        `falling back to ${workerServerResolution.url}.`,
    );
  }
  const workerServerUrl = workerServerResolution.url;
  const [workersState, cacheMachinesState] = await Promise.all([
    loadWorkers(session.token),
    loadCacheMachines(session.token),
  ]);
  return { controls, workerServerUrl, ...workersState, cacheMachinesState };
};

function text(form: FormData, name: string): string {
  const value = form.get(name);
  return typeof value === "string" ? value : "";
}

function textOr(form: FormData, name: string, absent: string): string {
  return form.has(name) ? text(form, name) : absent;
}

type UpdateFieldErrors = {
  maxConcurrency?: string;
  labels?: string;
  codeRule?: string;
  schedulingMode?: string;
  budgetCoresMillicores?: string;
  budgetMemoryMib?: string;
  budgetMaxJobs?: string;
  budgetMemoryFloorMib?: string;
};

function errorStatus(caught: unknown): number {
  const code = grpcCode(caught);
  return code === null ? 502 : grpcStatusToHttp(code);
}

export const actions = {
  pair: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const rawMachineName = text(form, "machineName");
    const rawLabels = form.get("labels");
    const rawTtl = form.has("ttl") ? text(form, "ttl") : PAIRING_TTL_DEFAULT;
    const values = {
      machineName: rawMachineName,
      labels: text(form, "labels"),
      ttl: rawTtl,
      codeRule: text(form, "codeRule"),
      codeProjects: text(form, "codeProjects"),
    };

    const parsedName = parseMachineName(rawMachineName);
    if (!parsedName.ok) {
      return fail(400, {
        action: "pair" as const,
        ok: false as const,
        problem: parsedName.problem,
        values,
      });
    }
    const parsedLabels = parseLabelsInput(rawLabels ?? "");
    if (!parsedLabels.ok) {
      return fail(400, {
        action: "pair" as const,
        ok: false as const,
        problem: parsedLabels.problem,
        values,
      });
    }
    const parsedTtl = parsePairingTtlSeconds(rawTtl);
    if (!parsedTtl.ok) {
      return fail(400, {
        action: "pair" as const,
        ok: false as const,
        problem: parsedTtl.problem,
        values,
      });
    }
    const parsedRule = parseCodeRule(values.codeRule, form.get("codeProjects"));
    if (!parsedRule.ok) {
      return fail(400, {
        action: "pair" as const,
        ok: false as const,
        problem: parsedRule.problem,
        values,
      });
    }

    try {
      const pairing = await createPairingToken(session.token, {
        machineName: parsedName.value,
        labels: parsedLabels.value,
        codeRule: parsedRule.value,
        ttlSeconds: parsedTtl.value,
      });
      return {
        action: "pair" as const,
        ok: true as const,
        pairing,
      };
    } catch (caught) {
      console.error("CreatePairingToken failed:", caught);
      return fail(errorStatus(caught), {
        action: "pair" as const,
        ok: false as const,
        problem: grpcProblem(caught),
        values,
      });
    }
  },

  togglePause: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const rawWorkerId = text(form, "workerId");
    const workerId = parseId(rawWorkerId);
    if (workerId === null) {
      return fail(400, {
        action: "togglePause" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: "Invalid worker id.",
      });
    }
    const rawPaused = text(form, "paused");
    if (rawPaused !== "true" && rawPaused !== "false") {
      return fail(400, {
        action: "togglePause" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: "Invalid pause target state.",
      });
    }
    try {
      const updated = await updateWorker(session.token, {
        workerId,
        paused: rawPaused === "true",
      });
      return {
        action: "togglePause" as const,
        ok: true as const,
        worker: workerView(updated),
      };
    } catch (caught) {
      console.error("UpdateWorker (togglePause) failed:", caught);
      return fail(errorStatus(caught), {
        action: "togglePause" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: grpcProblem(caught),
      });
    }
  },

  drain: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const rawWorkerId = text(form, "workerId");
    const workerId = parseId(rawWorkerId);
    if (workerId === null) {
      return fail(400, {
        action: "drain" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: "Invalid worker id.",
      });
    }
    try {
      const updated = await updateWorker(session.token, { workerId, drain: true });
      return {
        action: "drain" as const,
        ok: true as const,
        worker: workerView(updated),
      };
    } catch (caught) {
      console.error("UpdateWorker (drain) failed:", caught);
      return fail(errorStatus(caught), {
        action: "drain" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: grpcProblem(caught),
      });
    }
  },

  undrain: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const rawWorkerId = text(form, "workerId");
    const workerId = parseId(rawWorkerId);
    if (workerId === null) {
      return fail(400, {
        action: "undrain" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: "Invalid worker id.",
      });
    }
    try {
      const updated = await updateWorker(session.token, { workerId, drain: false });
      return {
        action: "undrain" as const,
        ok: true as const,
        worker: workerView(updated),
      };
    } catch (caught) {
      console.error("UpdateWorker (undrain) failed:", caught);
      return fail(errorStatus(caught), {
        action: "undrain" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: grpcProblem(caught),
      });
    }
  },

  update: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const rawWorkerId = text(form, "workerId");
    const rawMaxConcurrency = text(form, "maxConcurrency");
    const rawLabels = form.get("labels");
    const originalSchedulingMode = text(form, "originalSchedulingMode") || "fixed";
    const originalBudgetCoresMillicores = text(form, "originalBudgetCoresMillicores");
    const originalBudgetMemoryMib = text(form, "originalBudgetMemoryMib");
    const originalBudgetMaxJobs = text(form, "originalBudgetMaxJobs");
    const originalBudgetMemoryFloorMib = text(form, "originalBudgetMemoryFloorMib");
    const fallbackChecked = form.get("fallback") === "true";
    const originalFallback = text(form, "originalFallback") === "true";
    const values = {
      maxConcurrency: rawMaxConcurrency,
      originalSlots: text(form, "originalSlots"),
      labels: text(form, "labels"),
      originalLabels: text(form, "originalLabels"),
      codeRule: text(form, "codeRule"),
      codeProjects: text(form, "codeProjects"),
      originalCodeRule: text(form, "originalCodeRule"),
      originalCodeProjects: text(form, "originalCodeProjects"),
      schedulingMode: textOr(form, "schedulingMode", originalSchedulingMode),
      originalSchedulingMode,
      budgetCoresMillicores: textOr(form, "budgetCoresMillicores", originalBudgetCoresMillicores),
      budgetMemoryMib: textOr(form, "budgetMemoryMib", originalBudgetMemoryMib),
      budgetMaxJobs: textOr(form, "budgetMaxJobs", originalBudgetMaxJobs),
      budgetMemoryFloorMib: textOr(form, "budgetMemoryFloorMib", originalBudgetMemoryFloorMib),
      originalBudgetCoresMillicores,
      originalBudgetMemoryMib,
      originalBudgetMaxJobs,
      originalBudgetMemoryFloorMib,
      fallback: fallbackChecked,
      originalFallback,
    };

    const workerId = parseId(rawWorkerId);
    if (workerId === null) {
      return fail(400, {
        action: "update" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: "Invalid worker id.",
        fieldErrors: {} as UpdateFieldErrors,
        values,
      });
    }

    const parsedSlots = parseMaxConcurrency(rawMaxConcurrency);
    const parsedLabels = parseLabelsInput(rawLabels);
    const parsedRule = parseCodeRule(values.codeRule, form.get("codeProjects"));
    const parsedMode = parseSchedulingMode(values.schedulingMode);
    const fieldErrors: UpdateFieldErrors = {
      maxConcurrency: parsedSlots.ok ? undefined : parsedSlots.problem,
      labels: parsedLabels.ok ? undefined : parsedLabels.problem,
      codeRule: parsedRule.ok ? undefined : parsedRule.problem,
      schedulingMode: parsedMode.ok ? undefined : parsedMode.problem,
    };

    const wantsBudget = parsedMode.ok && parsedMode.value === "budget";
    const hadBudget = originalBudgetCoresMillicores.trim().length > 0;
    const hasBudget =
      values.budgetCoresMillicores.trim().length > 0 ||
      values.budgetMemoryMib.trim().length > 0 ||
      values.budgetMaxJobs.trim().length > 0 ||
      values.budgetMemoryFloorMib.trim().length > 0;
    const budgetChanged =
      values.budgetCoresMillicores.trim() !== originalBudgetCoresMillicores.trim() ||
      values.budgetMemoryMib.trim() !== originalBudgetMemoryMib.trim() ||
      values.budgetMaxJobs.trim() !== originalBudgetMaxJobs.trim() ||
      values.budgetMemoryFloorMib.trim() !== originalBudgetMemoryFloorMib.trim();

    let budget: WorkerBudgetView | undefined;
    if (parsedLabels.ok && hasDeployLabel(parsedLabels.value)) {
      if (wantsBudget) {
        fieldErrors.schedulingMode = "Deploy workers cannot use budget leasing.";
      } else if (hasBudget) {
        fieldErrors.schedulingMode = "Deploy workers cannot keep a saved budget. Clear it first.";
      }
    } else if (budgetChanged || (wantsBudget && !hadBudget)) {
      const cores = parseBudgetCoresMillicores(values.budgetCoresMillicores);
      const memory = parseBudgetMemoryMib(values.budgetMemoryMib);
      const maxJobs = parseBudgetMaxJobs(values.budgetMaxJobs);
      const memoryFloor = parseBudgetMemoryFloorMib(values.budgetMemoryFloorMib);
      if (cores.ok && memory.ok && maxJobs.ok && memoryFloor.ok) {
        budget = {
          coresMillicores: cores.value,
          memoryMib: memory.value,
          maxJobs: maxJobs.value,
          memoryFloorMib: memoryFloor.value,
        };
      } else {
        fieldErrors.budgetCoresMillicores = cores.ok ? undefined : cores.problem;
        fieldErrors.budgetMemoryMib = memory.ok ? undefined : memory.problem;
        fieldErrors.budgetMaxJobs = maxJobs.ok ? undefined : maxJobs.problem;
        fieldErrors.budgetMemoryFloorMib = memoryFloor.ok ? undefined : memoryFloor.problem;
      }
    }

    const hasFieldErrors = Object.values(fieldErrors).some((problem) => problem !== undefined);
    if (!parsedSlots.ok || !parsedLabels.ok || !parsedRule.ok || !parsedMode.ok || hasFieldErrors) {
      const problem = fieldErrors.schedulingMode ?? "Check the worker settings below.";
      return fail(400, {
        action: "update" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem,
        fieldErrors,
        values,
      });
    }

    try {
      const maxConcurrency =
        form.get("originalSlots") === String(parsedSlots.value) ? undefined : parsedSlots.value;
      const labels =
        form.get("originalLabels") === parsedLabels.value.join(", ")
          ? undefined
          : parsedLabels.value;
      const keepsRule =
        values.originalCodeRule === parsedRule.value.kind &&
        values.originalCodeProjects === parsedRule.value.projects.join(", ");
      const codeRule = keepsRule ? undefined : parsedRule.value;
      const modeChanged = parsedMode.value !== originalSchedulingMode;
      const fallback = fallbackChecked === originalFallback ? undefined : fallbackChecked;
      const updated = await updateWorker(session.token, {
        workerId,
        maxConcurrency,
        labels,
        codeRule,
        budgetLeasing: modeChanged ? wantsBudget : undefined,
        budget,
        fallback,
      });
      return { action: "update" as const, ok: true as const, worker: workerView(updated) };
    } catch (caught) {
      console.error("UpdateWorker (update) failed:", caught);
      return fail(errorStatus(caught), {
        action: "update" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: grpcProblem(caught),
        fieldErrors: {} as UpdateFieldErrors,
        values,
      });
    }
  },

  clearBudget: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const rawWorkerId = text(form, "workerId");
    const workerId = parseId(rawWorkerId);
    if (workerId === null) {
      return fail(400, {
        action: "clearBudget" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: "Invalid worker id.",
      });
    }
    try {
      const updated = await updateWorker(session.token, { workerId, clearBudget: true });
      return {
        action: "clearBudget" as const,
        ok: true as const,
        worker: workerView(updated),
      };
    } catch (caught) {
      console.error("UpdateWorker (clearBudget) failed:", caught);
      return fail(errorStatus(caught), {
        action: "clearBudget" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: grpcProblem(caught),
      });
    }
  },

  revoke: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const rawWorkerId = text(form, "workerId");
    const workerId = parseId(rawWorkerId);
    if (workerId === null) {
      return fail(400, {
        action: "revoke" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: "Invalid worker id.",
      });
    }
    try {
      const revoked = await revokeWorker(session.token, workerId);
      return {
        action: "revoke" as const,
        ok: true as const,
        worker: workerView(revoked),
      };
    } catch (caught) {
      console.error("RevokeWorker failed:", caught);
      return fail(errorStatus(caught), {
        action: "revoke" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: grpcProblem(caught),
      });
    }
  },
} satisfies Actions;
