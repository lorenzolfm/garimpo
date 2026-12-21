import * as env from "$app/env/private";
import {
  PAIRING_TTL_DEFAULT,
  parseCodeRule,
  parseLabelsInput,
  parseMachineName,
  parseMaxConcurrency,
  parsePairingTtlSeconds,
  resolveWorkerServerUrlWithStatus,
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
  const [workersResult, cacheMachinesResult] = await Promise.allSettled([
    listWorkers(),
    listCacheMachines(),
  ]);

  let workers: ReturnType<typeof workerView>[] = [];
  let problem: string | null = null;
  if (workersResult.status === "fulfilled") {
    workers = workersResult.value.map(workerView);
  } else {
    console.error("ListWorkers failed:", workersResult.reason);
    problem = grpcProblem(workersResult.reason);
  }

  let cacheMachines: ReturnType<typeof cacheMachineInventoryView> | null = null;
  let cacheMachinesProblem: string | null = null;
  if (cacheMachinesResult.status === "fulfilled") {
    cacheMachines = cacheMachineInventoryView(cacheMachinesResult.value);
  } else {
    console.error("ListCacheMachines failed:", cacheMachinesResult.reason);
    cacheMachinesProblem = grpcProblem(cacheMachinesResult.reason);
  }

  return {
    controls,
    workerServerUrl,
    workers,
    problem,
    cacheMachines,
    cacheMachinesProblem,
  };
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
    const parsedRule = parseCodeRule(values.codeRule, values.codeProjects);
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
    const values = {
      maxConcurrency: rawMaxConcurrency,
      originalSlots: text(form, "originalSlots"),
      originalLabels: text(form, "originalLabels"),
      labels: text(form, "labels"),
      codeRule: text(form, "codeRule"),
      codeProjects: text(form, "codeProjects"),
      originalCodeRule: text(form, "originalCodeRule"),
      originalCodeProjects: text(form, "originalCodeProjects"),
    };

    const workerId = parseId(rawWorkerId);
    if (workerId === null) {
      return fail(400, {
        action: "update" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: "Invalid worker id.",
        fieldErrors: {} as { maxConcurrency?: string; labels?: string; codeRule?: string },
        values,
      });
    }

    const parsedSlots = parseMaxConcurrency(rawMaxConcurrency);
    const parsedLabels = parseLabelsInput(rawLabels);
    const parsedRule = parseCodeRule(values.codeRule, values.codeProjects);
    if (!parsedSlots.ok || !parsedLabels.ok || !parsedRule.ok) {
      const fieldErrors = {
        maxConcurrency: parsedSlots.ok ? undefined : parsedSlots.problem,
        labels: parsedLabels.ok ? undefined : parsedLabels.problem,
        codeRule: parsedRule.ok ? undefined : parsedRule.problem,
      };
      const problem = "Check the worker settings below.";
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
      const updated = await updateWorker({ workerId, maxConcurrency, labels, codeRule });
      return { action: "update" as const, ok: true as const, worker: workerView(updated) };
    } catch (caught) {
      console.error("UpdateWorker (update) failed:", caught);
      return fail(errorStatus(caught), {
        action: "update" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: grpcProblem(caught),
        fieldErrors: {} as { maxConcurrency?: string; labels?: string; codeRule?: string },
        values,
      });
    }
  },

  fixedSlots: async ({ request }) => {
    const form = await request.formData();
    const rawWorkerId = text(form, "workerId");
    const workerId = parseId(rawWorkerId);
    if (workerId === null) {
      return fail(400, {
        action: "fixedSlots" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: "Invalid worker id.",
      });
    }
    try {
      const updated = await updateWorker({ workerId, budgetLeasing: false });
      return {
        action: "fixedSlots" as const,
        ok: true as const,
        worker: workerView(updated),
      };
    } catch (caught) {
      console.error("UpdateWorker (fixedSlots) failed:", caught);
      return fail(errorStatus(caught), {
        action: "fixedSlots" as const,
        ok: false as const,
        workerId: rawWorkerId,
        problem: grpcProblem(caught),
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
