import type { StatusTone } from "./components/ui/StatusBadge.svelte";
import type { InsightLifecycleView } from "./performance.ts";

export type InsightSignalKindName = "fuzz" | "mutation" | "logs" | "metrics" | "traces" | "ci";

export type ListedInsightView = {
  id: string;
  projectId: string;
  signalKind: InsightSignalKindName;
  title: string;
  confidence: number;
  rankScore: number;
  state: InsightLifecycleView["state"];
};

function compareInsightIdsDesc(left: string, right: string): number {
  if (/^[0-9]+$/.test(left) && /^[0-9]+$/.test(right)) {
    const leftId = BigInt(left);
    const rightId = BigInt(right);
    if (rightId > leftId) return 1;
    if (rightId < leftId) return -1;
    return 0;
  }
  return right.localeCompare(left);
}

export function rankInsights(insights: readonly ListedInsightView[]): ListedInsightView[] {
  return [...insights].sort((left, right) => {
    if (right.rankScore !== left.rankScore) {
      return right.rankScore - left.rankScore;
    }
    if (right.confidence !== left.confidence) {
      return right.confidence - left.confidence;
    }
    return compareInsightIdsDesc(left.id, right.id);
  });
}

export function signalKindLabel(kind: InsightSignalKindName): string {
  switch (kind) {
    case "fuzz":
      return "Fuzzing";
    case "mutation":
      return "Mutation";
    case "logs":
      return "Logs";
    case "metrics":
      return "Metrics";
    case "traces":
      return "Traces";
    case "ci":
      return "CI";
  }
}

export function signalKindTone(kind: InsightSignalKindName): StatusTone {
  switch (kind) {
    case "fuzz":
      return "error";
    case "mutation":
      return "warning";
    case "logs":
      return "info";
    case "metrics":
      return "ok";
    case "traces":
      return "info";
    case "ci":
      return "neutral";
  }
}
