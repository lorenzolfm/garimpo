export type LearningDecisionAction = "accept" | "reject" | "revert";

export interface LearningDecisionTarget {
  readonly changeId: string;
  readonly action: LearningDecisionAction;
}

export type PrecisionTone = "ok" | "warning" | "error" | "neutral";

export type ProbeSortKey = "precision" | "dismissed" | "raised";

export interface ProbeSortable {
  readonly probe: string;
  readonly project: string | null;
  readonly precision: number | null;
  readonly dismissed: number;
  readonly raised: number;
}

export const PROBE_SORT_OPTIONS = [
  { value: "precision", label: "Lowest precision" },
  { value: "dismissed", label: "Most dismissed" },
  { value: "raised", label: "Most raised" },
] as const;

export function decisionTriggerId(changeId: string, action: LearningDecisionAction): string {
  return `learning-trigger-${action}-${changeId}`;
}

export function decisionCancelId(changeId: string, action: LearningDecisionAction): string {
  return `learning-cancel-${action}-${changeId}`;
}

export function openDecisionConfirm(
  current: LearningDecisionTarget | null,
  pending: LearningDecisionTarget | null,
  target: LearningDecisionTarget,
): LearningDecisionTarget | null {
  if (pending !== null) {
    return current;
  }
  return target;
}

export function cancelDecisionConfirm(
  current: LearningDecisionTarget | null,
  pending: LearningDecisionTarget | null,
): LearningDecisionTarget | null {
  if (pending !== null) {
    return current;
  }
  return null;
}

export function isConfirmingChange(
  confirming: LearningDecisionTarget | null,
  changeId: string,
): boolean {
  return confirming !== null && confirming.changeId === changeId;
}

export function isConfirmingAction(
  confirming: LearningDecisionTarget | null,
  changeId: string,
  action: LearningDecisionAction,
): boolean {
  return confirming !== null && confirming.changeId === changeId && confirming.action === action;
}

export function isPendingAction(
  pending: LearningDecisionTarget | null,
  changeId: string,
  action: LearningDecisionAction,
): boolean {
  return pending !== null && pending.changeId === changeId && pending.action === action;
}

export function decisionConfirmPrompt(action: LearningDecisionAction): string {
  switch (action) {
    case "accept":
      return "Accepting applies this rule on the next sweep and snoozes matching waiting findings.";
    case "reject":
      return "Rejecting permanently discards this suggestion.";
    case "revert":
      return "Reverting permanently marks this change reverted and ends active snoozes.";
  }
}

export function decisionSubmitLabel(action: LearningDecisionAction, isPending: boolean): string {
  switch (action) {
    case "accept":
      return isPending ? "Accepting..." : "Confirm accept";
    case "reject":
      return isPending ? "Rejecting..." : "Confirm reject";
    case "revert":
      return isPending ? "Reverting..." : "Confirm revert";
  }
}

export function precisionTone(precision: number | null): PrecisionTone {
  if (precision === null || !Number.isFinite(precision)) {
    return "neutral";
  }
  if (precision < 0.5) {
    return "error";
  }
  if (precision < 0.8) {
    return "warning";
  }
  return "ok";
}

function comparePrecisionAscNullLast(a: number | null, b: number | null): number {
  const aValid = a !== null && Number.isFinite(a);
  const bValid = b !== null && Number.isFinite(b);
  if (!aValid && !bValid) return 0;
  if (!aValid) return 1;
  if (!bValid) return -1;
  return a - b;
}

function compareProbeIdentity(a: ProbeSortable, b: ProbeSortable): number {
  const probeOrder = a.probe.localeCompare(b.probe);
  if (probeOrder !== 0) return probeOrder;
  return (a.project ?? "").localeCompare(b.project ?? "");
}

export function sortProbes<T extends ProbeSortable>(
  probes: readonly T[],
  sortBy: ProbeSortKey = "precision",
): T[] {
  return [...probes].sort((a, b) => {
    switch (sortBy) {
      case "precision": {
        const byPrecision = comparePrecisionAscNullLast(a.precision, b.precision);
        if (byPrecision !== 0) return byPrecision;
        const byDismissed = b.dismissed - a.dismissed;
        if (byDismissed !== 0) return byDismissed;
        const byRaised = b.raised - a.raised;
        if (byRaised !== 0) return byRaised;
        return compareProbeIdentity(a, b);
      }
      case "dismissed": {
        const byDismissed = b.dismissed - a.dismissed;
        if (byDismissed !== 0) return byDismissed;
        const byPrecision = comparePrecisionAscNullLast(a.precision, b.precision);
        if (byPrecision !== 0) return byPrecision;
        const byRaised = b.raised - a.raised;
        if (byRaised !== 0) return byRaised;
        return compareProbeIdentity(a, b);
      }
      case "raised": {
        const byRaised = b.raised - a.raised;
        if (byRaised !== 0) return byRaised;
        const byDismissed = b.dismissed - a.dismissed;
        if (byDismissed !== 0) return byDismissed;
        const byPrecision = comparePrecisionAscNullLast(a.precision, b.precision);
        if (byPrecision !== 0) return byPrecision;
        return compareProbeIdentity(a, b);
      }
    }
  });
}
