import * as env from "$app/env/private";
import {
  PAIRING_TTL_DEFAULT,
  WORKER_BUDGET_MAX_JOBS_DEFAULT,
  WORKER_BUDGET_MEMORY_FLOOR_MIB_DEFAULT,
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
  type WorkerView,
} from "$lib/machines";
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

async function loadWorkers(): Promise<{ workers: WorkerView[]; problem: string | null }> {
  try {
    const workers = await listWorkers();
    return { workers: workers.map(workerView), problem: null };
  } catch (caught) {
    console.error("ListWorkers failed:", caught);
    return { workers: [], problem: grpcProblem(caught) };
  }
}

async function loadCacheMachines(): Promise<CacheMachinesLoadState> {
  try {
    return { kind: "loaded", inventory: cacheMachineInventoryView(await listCacheMachines()) };
  } catch (caught) {
    console.error("ListCacheMachines failed:", caught);
    return { kind: "error", problem: grpcProblem(caught) };
  }
}

export const load: PageServerLoad = async ({ depends, url }) => {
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
    loadWorkers(),
    loadCacheMachines(),
  ]);
  return { controls, workerServerUrl, ...workersState, cacheMachinesState };
};

function text(form: FormData, name: string): string {
  const value = form.get(name);
  return typeof value === "string" ? value : "";
}

function errorStatus(caught: unknown): number {
  const code = grpcCode(caught);
  return code === null ? 502 : grpcStatusToHttp(code);
}

export const actions = {
  pair: async ({ request }) => {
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
      const pairing = await createPairingToken({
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

  togglePause: async ({ request }) => {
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
      const updated = await updateWorker({ workerId, paused: rawPaused === "true" });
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

  drain: async ({ request }) => {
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
      const updated = await updateWorker({ workerId, drain: true });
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

  undrain: async ({ request }) => {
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
      const updated = await updateWorker({ workerId, drain: false });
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

  update: async ({ request }) => {
    const form = await request.formData();
    const rawWorkerId = text(form, "workerId");
    const rawMaxConcurrency = text(form, "maxConcurrency");
    const rawLabels = form.get("labels");
    const originalSchedulingMode = text(form, "originalSchedulingMode") || "fixed";
    const rawSchedulingMode = form.has("schedulingMode")
      ? text(form, "schedulingMode")
      : originalSchedulingMode;
    const ownerManaged = text(form, "ownerManaged") === "true";
    const clearBudgetRequested = text(form, "clearBudget") === "true";
    const values = {
      maxConcurrency: rawMaxConcurrency,
      originalSlots: text(form, "originalSlots"),
      originalLabels: text(form, "originalLabels"),
      labels: text(form, "labels"),
      codeRule: text(form, "codeRule"),
      codeProjects: text(form, "codeProjects"),
      originalCodeRule: text(form, "originalCodeRule"),
      originalCodeProjects: text(form, "originalCodeProjects"),
      schedulingMode: rawSchedulingMode,
      originalSchedulingMode,
      ownerManaged,
      budgetCoresMillicores: text(form, "budgetCoresMillicores"),
      budgetMemoryMib: text(form, "budgetMemoryMib"),
      budgetMaxJobs: text(form, "budgetMaxJobs"),
      budgetMemoryFloorMib: text(form, "budgetMemoryFloorMib"),
      originalBudgetCoresMillicores: text(form, "originalBudgetCoresMillicores"),
      originalBudgetMemoryMib: text(form, "originalBudgetMemoryMib"),
      originalBudgetMaxJobs: text(form, "originalBudgetMaxJobs"),
      originalBudgetMemoryFloorMib: text(form, "originalBudgetMemoryFloorMib"),
    };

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

    if (clearBudgetRequested) {
      if (ownerManaged) {
        return fail(400, {
          action: "update" as const,
          ok: false as const,
          workerId: rawWorkerId,
          problem: "This machine's owner sets its budgets in the worker's own configuration.",
          fieldErrors: {} as UpdateFieldErrors,
          values,
        });
      }
      try {
        const updated = await updateWorker({ workerId, clearBudget: true });
        return { action: "update" as const, ok: true as const, worker: workerView(updated) };
      } catch (caught) {
        console.error("UpdateWorker (clearBudget) failed:", caught);
        return fail(errorStatus(caught), {
          action: "update" as const,
          ok: false as const,
          workerId: rawWorkerId,
          problem: grpcProblem(caught),
          fieldErrors: {} as UpdateFieldErrors,
          values,
        });
      }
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

    const isDeployWorker = parsedLabels.ok && hasDeployLabel(parsedLabels.value);
    const hasBudgetInput =
      values.budgetCoresMillicores.trim().length > 0 ||
      values.budgetMemoryMib.trim().length > 0 ||
      values.budgetMaxJobs.trim().length > 0 ||
      values.budgetMemoryFloorMib.trim().length > 0;
    const budgetChanged =
      values.budgetCoresMillicores.trim() !== values.originalBudgetCoresMillicores.trim() ||
      values.budgetMemoryMib.trim() !== values.originalBudgetMemoryMib.trim() ||
      values.budgetMaxJobs.trim() !== values.originalBudgetMaxJobs.trim() ||
      values.budgetMemoryFloorMib.trim() !== values.originalBudgetMemoryFloorMib.trim();

    if (
      isDeployWorker &&
      ((parsedMode.ok && parsedMode.value === "budget") ||
        (!ownerManaged && hasBudgetInput && budgetChanged))
    ) {
      fieldErrors.schedulingMode = "Deploy workers cannot use budget leasing.";
    }

    let parsedBudget:
      | {
          coresMillicores: number;
          memoryMib: number;
          maxJobs: number;
          memoryFloorMib: number;
        }
      | undefined;

    const needsBudget =
      !ownerManaged &&
      !isDeployWorker &&
      ((parsedMode.ok && parsedMode.value === "budget") || (hasBudgetInput && budgetChanged));

    if (needsBudget) {
      const parsedCores = parseBudgetCoresMillicores(values.budgetCoresMillicores);
      const parsedMemory = parseBudgetMemoryMib(values.budgetMemoryMib);
      const maxJobsInput =
        values.budgetMaxJobs.trim().length === 0
          ? String(WORKER_BUDGET_MAX_JOBS_DEFAULT)
          : values.budgetMaxJobs;
      const floorInput =
        values.budgetMemoryFloorMib.trim().length === 0
          ? String(WORKER_BUDGET_MEMORY_FLOOR_MIB_DEFAULT)
          : values.budgetMemoryFloorMib;
      const parsedMaxJobs = parseBudgetMaxJobs(maxJobsInput);
      const parsedFloor = parseBudgetMemoryFloorMib(floorInput);
      if (!parsedCores.ok) fieldErrors.budgetCoresMillicores = parsedCores.problem;
      if (!parsedMemory.ok) fieldErrors.budgetMemoryMib = parsedMemory.problem;
      if (!parsedMaxJobs.ok) fieldErrors.budgetMaxJobs = parsedMaxJobs.problem;
      if (!parsedFloor.ok) fieldErrors.budgetMemoryFloorMib = parsedFloor.problem;
      if (parsedCores.ok && parsedMemory.ok && parsedMaxJobs.ok && parsedFloor.ok) {
        parsedBudget = {
          coresMillicores: parsedCores.value,
          memoryMib: parsedMemory.value,
          maxJobs: parsedMaxJobs.value,
          memoryFloorMib: parsedFloor.value,
        };
      }
    }

    const hasFieldErrors = Object.values(fieldErrors).some((err) => err !== undefined);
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
      const modeChanged = parsedMode.value !== values.originalSchedulingMode;
      const budgetLeasing = modeChanged ? parsedMode.value === "budget" : undefined;
      const sendBudget =
        !ownerManaged &&
        parsedBudget !== undefined &&
        (budgetChanged ||
          (parsedMode.value === "budget" &&
            values.originalBudgetCoresMillicores.trim().length === 0))
          ? parsedBudget
          : undefined;
      const updated = await updateWorker({
        workerId,
        maxConcurrency,
        labels,
        codeRule,
        budgetLeasing,
        budget: sendBudget,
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

  revoke: async ({ request }) => {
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
      const revoked = await revokeWorker(workerId);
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
