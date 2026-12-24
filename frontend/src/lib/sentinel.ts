export const SNOOZE_LENGTHS = [
  [24, "1 day"],
  [24 * 7, "1 week"],
  [24 * 30, "30 days"],
] as const;

export function percent(ratio: number | null): string {
  return ratio === null ? "—" : `${Math.round(ratio * 100)}%`;
}

export interface OpinionCounts {
  readonly useful: number;
  readonly notWorthIt: number;
  readonly expected: number;
  readonly wrong: number;
}

export function opinionsText(counts: OpinionCounts): string {
  const said = [
    [counts.useful, "useful"],
    [counts.notWorthIt, "not worth it"],
    [counts.expected, "expected"],
    [counts.wrong, "wrong"],
  ] as const;
  const told = said.filter(([count]) => count > 0).map(([count, view]) => `${count} ${view}`);
  return told.join(", ") || "—";
}

export function timeToAction(minutes: number | null): string {
  if (minutes === null) return "—";
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.round(minutes / 60);
  return hours < 48 ? `${hours} h` : `${Math.round(hours / 24)} days`;
}

export type FilingOutcome =
  | { readonly kind: "redirect"; readonly location: string }
  | { readonly kind: "failed"; readonly problem: string };

// The filing action answers success with a redirect. A response that the action did not write,
// such as an error thrown by the auth hook, is a bare `App.Error` with no `type`.
export function readFilingOutcome(result: unknown): FilingOutcome {
  const { type, location, data, error, message } = Object(result);
  if (type === "redirect" && typeof location === "string") {
    return { kind: "redirect", location };
  }
  const problem = data?.problem ?? error?.message ?? message;
  return {
    kind: "failed",
    problem: typeof problem === "string" && problem ? problem : "Could not file GitHub issue.",
  };
}
