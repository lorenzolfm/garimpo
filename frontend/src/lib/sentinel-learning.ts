import { assertNever } from "./invariant.ts";
import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import type { SentinelDecision } from "$lib/server/sentinel";

export interface DecisionTarget {
  readonly changeId: string;
  readonly action: SentinelDecision;
}

export type DecisionFlow =
  | { readonly phase: "idle" }
  | { readonly phase: "confirming"; readonly target: DecisionTarget }
  | { readonly phase: "submitting"; readonly target: DecisionTarget };

export type DecisionEvent =
  | { readonly kind: "request"; readonly target: DecisionTarget }
  | { readonly kind: "dismiss" }
  | { readonly kind: "submit" }
  | { readonly kind: "settled" };

export interface DecisionOption {
  readonly action: SentinelDecision;
  readonly text: string;
}

export interface OpenDecision {
  readonly action: SentinelDecision;
  readonly isSubmitting: boolean;
}

export const PROBE_SORT_OPTIONS = [
  { value: "precision", label: "Lowest precision" },
  { value: "dismissed", label: "Most dismissed" },
  { value: "raised", label: "Most raised" },
] as const;

export type ProbeSortKey = (typeof PROBE_SORT_OPTIONS)[number]["value"];

export interface ProbeSortable {
  readonly precision: number | null;
  readonly dismissed: number;
  readonly raised: number;
}

const ASK_AGAIN_AFTER_DAYS = 90;

export function decisionTriggerId({ changeId, action }: DecisionTarget): string {
  return `learning-trigger-${action}-${changeId}`;
}

export function decisionCancelId({ changeId, action }: DecisionTarget): string {
  return `learning-cancel-${action}-${changeId}`;
}

export function transitionDecision(flow: DecisionFlow, event: DecisionEvent): DecisionFlow {
  switch (event.kind) {
    case "request":
      return flow.phase === "submitting" ? flow : { phase: "confirming", target: event.target };
    case "dismiss":
      return flow.phase === "confirming" ? { phase: "idle" } : flow;
    case "submit":
      return flow.phase === "confirming" ? { phase: "submitting", target: flow.target } : flow;
    case "settled":
      return flow.phase === "submitting" ? { phase: "idle" } : flow;
    default:
      return assertNever(event, "DecisionEvent");
  }
}

// An accepted change moves to another list, with other actions, before its submission settles.
export function openDecision(
  flow: DecisionFlow,
  changeId: string,
  offered: readonly DecisionOption[],
): OpenDecision | null {
  if (flow.phase === "idle" || flow.target.changeId !== changeId) {
    return null;
  }
  const { action } = flow.target;
  if (!offered.some((option) => option.action === action)) {
    return null;
  }
  return { action, isSubmitting: flow.phase === "submitting" };
}

export function decisionConfirmPrompt(action: SentinelDecision): string {
  switch (action) {
    case "accept":
      return "Accepting applies this change from the next sweep. You can revert it later.";
    case "reject":
      return (
        "Rejecting can't be undone, and Sentinel won't suggest this change again for " +
        `${ASK_AGAIN_AFTER_DAYS} days.`
      );
    case "revert":
      return (
        "Reverting stops this change and ends any snooze it made. It can't be undone, and " +
        `Sentinel won't suggest it again for ${ASK_AGAIN_AFTER_DAYS} days.`
      );
    default:
      return assertNever(action, "SentinelDecision");
  }
}

export function decisionSubmitLabel({ action, isSubmitting }: OpenDecision): string {
  switch (action) {
    case "accept":
      return isSubmitting ? "Accepting…" : "Confirm accept";
    case "reject":
      return isSubmitting ? "Rejecting…" : "Confirm reject";
    case "revert":
      return isSubmitting ? "Reverting…" : "Confirm revert";
    default:
      return assertNever(action, "SentinelDecision");
  }
}

export function precisionTone(precision: number | null): StatusTone {
  if (precision === null) {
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

const PROBE_ORDERS: Record<ProbeSortKey, (a: ProbeSortable, b: ProbeSortable) => number> = {
  precision: (a, b) => {
    if (a.precision === null || b.precision === null) {
      return Number(a.precision === null) - Number(b.precision === null);
    }
    return a.precision - b.precision;
  },
  dismissed: (a, b) => b.dismissed - a.dismissed,
  raised: (a, b) => b.raised - a.raised,
};

const TIE_BREAKERS: readonly ProbeSortKey[] = ["dismissed", "precision", "raised"];

export function sortProbes<T extends ProbeSortable>(
  probes: readonly T[],
  sortBy: ProbeSortKey,
): T[] {
  const keys = [sortBy, ...TIE_BREAKERS];
  return [...probes].sort((a, b) => {
    for (const key of keys) {
      const order = PROBE_ORDERS[key](a, b);
      if (order !== 0) {
        return order;
      }
    }
    return 0;
  });
}
