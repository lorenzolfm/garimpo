import { canManageWorker, type WorkerView } from "$lib/machines";

export interface WorkerRowFailure {
  readonly action: "togglePause" | "drain" | "undrain" | "update" | "clearBudget" | "revoke";
  readonly workerId: string;
}

export function rowFailureFocusTargetId(
  failure: WorkerRowFailure,
  workers: readonly Pick<WorkerView, "id" | "status">[],
): string {
  const worker = workers.find((item) => item.id === failure.workerId);
  if (!worker) {
    return "toggle-pairing-btn";
  }
  if (!canManageWorker(worker)) {
    return `details-btn-${worker.id}`;
  }
  switch (failure.action) {
    case "togglePause":
      return `pause-btn-${worker.id}`;
    case "drain":
    case "undrain":
      return worker.status === "draining" ? `undrain-btn-${worker.id}` : `drain-btn-${worker.id}`;
    case "revoke":
      return `revoke-btn-${worker.id}`;
    case "update":
    case "clearBudget":
      return `edit-btn-${worker.id}`;
  }
}
