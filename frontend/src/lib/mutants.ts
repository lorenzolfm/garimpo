import type {
  GetMutationReportResponse,
  SurvivingMutant,
  SurvivingMutantCluster,
} from "./proto/garimpo/v1/runs.ts";
import { MutationPriorityTier } from "./proto/garimpo/v1/runs.ts";
import type { StatusTone } from "./components/ui/StatusBadge.svelte";

export type PriorityTierName = "configured" | "security" | "core" | "standard";

export type MutantKindView = {
  kind: string;
  count: number;
};

export type ExclusionHelperView = {
  excludeRe: string;
  mutantsTomlSnippet: string;
  skipAttributeSnippet: string;
};

export type ClusteredMutantView = {
  file: string;
  line: number;
  column: number;
  functionName: string | null;
  replacement: string;
  diff: string | null;
  newlyMissed: boolean;
  packageName: string;
  kind: string;
  cosmeticReason: string | null;
  excludeRe: string;
  mutantsTomlSnippet: string;
};

export type MutantClusterView = {
  id: string;
  packageName: string;
  file: string;
  functionName: string | null;
  survivorCount: number;
  newlyMissedCount: number;
  priorityTier: PriorityTierName;
  priorityScore: number;
  cosmetic: boolean;
  cosmeticReasons: string[];
  mutantKinds: MutantKindView[];
  sampleDiffs: string[];
  exclusion: ExclusionHelperView;
  mutants: ClusteredMutantView[];
};

export type ResolvedMutationClusters = {
  actionable: MutantClusterView[];
  cosmetic: MutantClusterView[];
  actionableCount: number;
  cosmeticCount: number;
};

function escapeRegexLiteral(raw: string): string {
  return raw.replace(/[\\.+*?()|[\]{}^$]/g, "\\$&");
}

function formatTomlString(raw: string): string {
  const clean = raw.replace(/[\u0000-\u001f\u007f]/g, "");
  if (!clean.includes("'")) {
    return `'${clean}'`;
  }
  const escaped = clean.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
  return `"${escaped}"`;
}

export function buildClusterExclusionHelper(
  file: string,
  functionName: string | null,
): ExclusionHelperView {
  const escapedFile = escapeRegexLiteral(file);
  const trimmedFn = functionName?.trim() ?? "";
  const excludeRe =
    trimmedFn.length > 0
      ? `^${escapedFile}:.*${escapeRegexLiteral(trimmedFn)}`
      : `^${escapedFile}:`;
  return {
    excludeRe,
    mutantsTomlSnippet: `exclude_re = [\n  ${formatTomlString(excludeRe)},\n]`,
    skipAttributeSnippet: "#[mutants::skip]",
  };
}

export function buildMutantExclusionHelper(
  file: string,
  line: number,
  column: number,
): ExclusionHelperView {
  const excludeRe = `^${escapeRegexLiteral(file)}:${line}:${column}:`;
  return {
    excludeRe,
    mutantsTomlSnippet: `exclude_re = [\n  ${formatTomlString(excludeRe)},\n]`,
    skipAttributeSnippet: "#[mutants::skip]",
  };
}

function inferPackageFromFile(packageName: string | undefined, file: string): string {
  const trimmed = packageName?.trim() ?? "";
  if (trimmed.length > 0) {
    return trimmed;
  }
  const slash = file.indexOf("/");
  if (slash > 0) {
    const first = file.slice(0, slash);
    if (first !== "src" && first !== ".") {
      return first;
    }
  }
  return "root";
}

export function priorityTierName(tier: MutationPriorityTier | undefined): PriorityTierName {
  switch (tier) {
    case MutationPriorityTier.CONFIGURED:
      return "configured";
    case MutationPriorityTier.SECURITY:
      return "security";
    case MutationPriorityTier.CORE:
      return "core";
    case MutationPriorityTier.STANDARD:
    case MutationPriorityTier.UNSPECIFIED:
    case undefined:
      return "standard";
    default:
      return "standard";
  }
}

export function priorityTierLabel(tier: PriorityTierName): string {
  switch (tier) {
    case "configured":
      return "Configured priority";
    case "security":
      return "Security";
    case "core":
      return "Core";
    case "standard":
      return "Standard";
  }
}

export function priorityTierTone(tier: PriorityTierName): StatusTone {
  switch (tier) {
    case "configured":
      return "error";
    case "security":
      return "warning";
    case "core":
      return "info";
    case "standard":
      return "neutral";
  }
}

export function formatClusterHeading(file: string, functionName: string | null): string {
  const trimmed = functionName?.trim() ?? "";
  return trimmed.length > 0 ? `${file}::${trimmed}` : file;
}

function mapMutant(mutant: SurvivingMutant, fallbackPackage: string): ClusteredMutantView {
  const fallbackExclusion = buildMutantExclusionHelper(mutant.file, mutant.line, mutant.column);
  return {
    file: mutant.file,
    line: mutant.line,
    column: mutant.column,
    functionName: mutant.functionName ?? null,
    replacement: mutant.replacement,
    diff: mutant.diff ?? null,
    newlyMissed: mutant.newlyMissed,
    packageName:
      mutant.package?.trim() ||
      fallbackPackage.trim() ||
      inferPackageFromFile(undefined, mutant.file),
    kind: mutant.kind ?? "Other",
    cosmeticReason: mutant.cosmeticReason ?? null,
    excludeRe: mutant.excludeRe ?? fallbackExclusion.excludeRe,
    mutantsTomlSnippet: mutant.mutantsTomlSnippet ?? fallbackExclusion.mutantsTomlSnippet,
  };
}

function mapProtoCluster(cluster: SurvivingMutantCluster, index: number): MutantClusterView {
  const fnName = cluster.functionName?.trim() ? cluster.functionName.trim() : null;
  const fallbackExclusion = buildClusterExclusionHelper(cluster.file, fnName);
  const exclusion: ExclusionHelperView = cluster.exclusion
    ? {
        excludeRe: cluster.exclusion.excludeRe || fallbackExclusion.excludeRe,
        mutantsTomlSnippet:
          cluster.exclusion.mutantsTomlSnippet || fallbackExclusion.mutantsTomlSnippet,
        skipAttributeSnippet:
          cluster.exclusion.skipAttributeSnippet || fallbackExclusion.skipAttributeSnippet,
      }
    : fallbackExclusion;
  const bucket = cluster.cosmetic ? "cosmetic" : "actionable";
  const fnPart = fnName ?? "module";
  return {
    id: `${bucket}-${index}-${cluster.package}-${cluster.file}-${fnPart}`,
    packageName: cluster.package,
    file: cluster.file,
    functionName: fnName,
    survivorCount: cluster.survivorCount,
    newlyMissedCount: cluster.newlyMissedCount,
    priorityTier: priorityTierName(cluster.priorityTier),
    priorityScore: cluster.priorityScore,
    cosmetic: cluster.cosmetic,
    cosmeticReasons: [...cluster.cosmeticReasons],
    mutantKinds: cluster.mutantKinds.map((entry) => ({ kind: entry.kind, count: entry.count })),
    sampleDiffs: [...cluster.sampleDiffs],
    exclusion,
    mutants: cluster.mutants.map((item) => mapMutant(item, cluster.package)),
  };
}

export function resolveMutationClusters(
  details: GetMutationReportResponse,
): ResolvedMutationClusters {
  const protoActionable = details.actionableClusters ?? [];
  const protoCosmetic = details.cosmeticClusters ?? [];
  if (protoActionable.length > 0 || protoCosmetic.length > 0) {
    const actionable = protoActionable.map((cluster, index) => mapProtoCluster(cluster, index));
    const cosmetic = protoCosmetic.map((cluster, index) => mapProtoCluster(cluster, index));
    const actionableCount =
      details.actionableSurvivors !== undefined && details.actionableSurvivors > 0n
        ? Number(details.actionableSurvivors)
        : actionable.reduce((sum, item) => sum + item.survivorCount, 0);
    const cosmeticCount =
      details.cosmeticSurvivors !== undefined && details.cosmeticSurvivors > 0n
        ? Number(details.cosmeticSurvivors)
        : cosmetic.reduce((sum, item) => sum + item.survivorCount, 0);
    return { actionable, cosmetic, actionableCount, cosmeticCount };
  }

  const groups = new Map<
    string,
    {
      packageName: string;
      file: string;
      functionName: string | null;
      cosmetic: boolean;
      cosmeticReasons: Set<string>;
      kindCounts: Map<string, number>;
      newlyMissedCount: number;
      mutants: ClusteredMutantView[];
    }
  >();

  for (const raw of details.survivors ?? []) {
    const packageName = inferPackageFromFile(raw.package, raw.file);
    const fnName = raw.functionName?.trim() ? raw.functionName.trim() : null;
    const cosmeticReason = raw.cosmeticReason ?? null;
    const cosmetic = cosmeticReason !== null;
    const key = `${cosmetic ? "1" : "0"}\0${packageName}\0${raw.file}\0${fnName ?? ""}`;
    let group = groups.get(key);
    if (!group) {
      group = {
        packageName,
        file: raw.file,
        functionName: fnName,
        cosmetic,
        cosmeticReasons: new Set<string>(),
        kindCounts: new Map<string, number>(),
        newlyMissedCount: 0,
        mutants: [],
      };
      groups.set(key, group);
    }
    const mapped = mapMutant(raw, packageName);
    group.mutants.push(mapped);
    if (mapped.newlyMissed) {
      group.newlyMissedCount += 1;
    }
    if (cosmeticReason !== null) {
      group.cosmeticReasons.add(cosmeticReason);
    }
    group.kindCounts.set(mapped.kind, (group.kindCounts.get(mapped.kind) ?? 0) + 1);
  }

  const actionable: MutantClusterView[] = [];
  const cosmetic: MutantClusterView[] = [];
  let idx = 0;
  for (const group of groups.values()) {
    const mutantKinds = Array.from(group.kindCounts.entries())
      .map(([kind, count]) => ({ kind, count }))
      .sort((a, b) => b.count - a.count || a.kind.localeCompare(b.kind));
    const sampleDiffs = group.mutants
      .map((item) => item.diff)
      .filter((diff): diff is string => diff !== null && diff.trim().length > 0)
      .slice(0, 3);
    const bucket = group.cosmetic ? "cosmetic" : "actionable";
    const fnPart = group.functionName ?? "module";
    const view: MutantClusterView = {
      id: `${bucket}-${idx}-${group.packageName}-${group.file}-${fnPart}`,
      packageName: group.packageName,
      file: group.file,
      functionName: group.functionName,
      survivorCount: group.mutants.length,
      newlyMissedCount: group.newlyMissedCount,
      priorityTier: "standard",
      priorityScore: group.mutants.length * 3,
      cosmetic: group.cosmetic,
      cosmeticReasons: Array.from(group.cosmeticReasons),
      mutantKinds,
      sampleDiffs,
      exclusion: buildClusterExclusionHelper(group.file, group.functionName),
      mutants: group.mutants,
    };
    idx += 1;
    if (group.cosmetic) {
      cosmetic.push(view);
    } else {
      actionable.push(view);
    }
  }
  actionable.sort((a, b) => b.survivorCount - a.survivorCount || a.file.localeCompare(b.file));
  cosmetic.sort((a, b) => b.survivorCount - a.survivorCount || a.file.localeCompare(b.file));

  return {
    actionable,
    cosmetic,
    actionableCount: actionable.reduce((sum, item) => sum + item.survivorCount, 0),
    cosmeticCount: cosmetic.reduce((sum, item) => sum + item.survivorCount, 0),
  };
}
