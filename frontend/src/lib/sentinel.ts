import type { StatusTone } from "$lib/components/ui";

export const SENTINEL_STATES = [
  ["held", "Held"],
  ["open", "Open"],
  ["quiet", "Quiet"],
  ["closedCompleted", "Closed as completed"],
  ["closedNotPlanned", "Closed as not planned"],
  ["muted", "Muted"],
] as const;

export const SENTINEL_SEVERITIES = [
  ["info", "Info"],
  ["warning", "Warning"],
  ["critical", "Critical"],
] as const;

export const MUTE_REASON_MAX_LENGTH = 256;

export interface SentinelBadge {
  readonly tone: StatusTone;
  readonly label: string;
}

export interface SentinelQueryParams {
  state?: string | null;
  severity?: string | null;
  after?: string | null;
}

function capitalize(value: string): string {
  const trimmed = value.trim();
  if (!trimmed) return "Unknown";
  return trimmed.charAt(0).toUpperCase() + trimmed.slice(1);
}

export function severityBadge(severity: string): SentinelBadge {
  switch (severity) {
    case "critical":
      return { tone: "error", label: "Critical" };
    case "warning":
      return { tone: "warning", label: "Warning" };
    case "info":
      return { tone: "info", label: "Info" };
    default:
      return { tone: "neutral", label: capitalize(severity) };
  }
}

export function stateBadge(state: string): SentinelBadge {
  switch (state) {
    case "held":
      return { tone: "warning", label: "Held" };
    case "open":
      return { tone: "info", label: "Open" };
    case "quiet":
      return { tone: "neutral", label: "Quiet" };
    case "closed completed":
      return { tone: "ok", label: "Closed as completed" };
    case "closed not planned":
      return { tone: "neutral", label: "Closed as not planned" };
    case "muted":
      return { tone: "neutral", label: "Muted" };
    default:
      return { tone: "neutral", label: capitalize(state) };
  }
}

export function buildSentinelQuery({ state, severity, after }: SentinelQueryParams): string {
  const params = new URLSearchParams();
  if (state) params.set("state", state);
  if (severity) params.set("severity", severity);
  if (after) params.set("after", after);
  return params.toString();
}

export function buildSentinelUrl(params: SentinelQueryParams): string {
  const query = buildSentinelQuery(params);
  return query ? `/sentinel?${query}` : "/sentinel";
}

export function countCodePoints(value: string): number {
  return [...value].length;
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
