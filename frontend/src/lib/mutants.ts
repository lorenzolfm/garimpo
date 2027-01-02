import { assertInvariant, assertNever } from "./invariant.ts";
import type {
  GetMutationReportResponse,
  MutationPriorityTier,
  MutationTool,
  SurvivingMutant,
  SurvivingMutantCluster,
} from "./proto/garimpo/v1/runs.ts";
import type { StatusTone } from "./components/ui/StatusBadge.svelte";
import type { TargetAdmissibilityView } from "./fuzz.ts";

export type MutationTargetView = {
  publicId: string;
  name: string;
  enabled: boolean;
  cpuMillicores: number;
  memoryMib: number;
  defaultDurationSeconds: number;
  admissibility: TargetAdmissibilityView | null;
};

export type PriorityTierName = "configured" | "security" | "core" | "standard";

export type MutationToolName = "cargo_mutants" | "stryker";

const MUTATION_TOOL_UNSPECIFIED: MutationTool = 0;

const MUTATION_TOOL_NAMES: Record<MutationTool, MutationToolName> = {
  0: "cargo_mutants",
  1: "cargo_mutants",
  2: "stryker",
};

export function normalizeMutationTool(
  raw: MutationTool | MutationToolName | undefined,
): MutationToolName {
  if (raw === undefined) {
    return "cargo_mutants";
  }
  if (typeof raw === "string") {
    return raw === "stryker" ? "stryker" : "cargo_mutants";
  }
  return Object.hasOwn(MUTATION_TOOL_NAMES, raw) ? MUTATION_TOOL_NAMES[raw] : "cargo_mutants";
}

export function resolveMutationTool(
  detailsTool: MutationTool | undefined,
  fallbackTool: MutationToolName | undefined,
): MutationToolName {
  if (detailsTool !== undefined && detailsTool !== MUTATION_TOOL_UNSPECIFIED) {
    return normalizeMutationTool(detailsTool);
  }
  return normalizeMutationTool(fallbackTool);
}

export function mutationToolLabel(tool: MutationToolName): string {
  return tool === "stryker" ? "stryker" : "cargo-mutants";
}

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
  excludeRe: string | null;
  mutantsTomlSnippet: string | null;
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
  exclusion: ExclusionHelperView | null;
  mutants: ClusteredMutantView[];
};

export type ResolvedMutationClusters = {
  actionable: MutantClusterView[];
  cosmetic: MutantClusterView[];
  actionableCount: number;
  cosmeticCount: number;
};

export const PRIORITY_TIER_FILTERS = [
  "all",
  "configured",
  "security",
  "core",
  "standard",
] as const satisfies readonly ("all" | PriorityTierName)[];

export type PriorityTierFilter = (typeof PRIORITY_TIER_FILTERS)[number];

export type MutantClusterFilterState = {
  priorityTier: PriorityTierFilter;
  newlyMissedOnly: boolean;
};

export const DEFAULT_MUTANT_CLUSTER_FILTER: MutantClusterFilterState = Object.freeze({
  priorityTier: "all",
  newlyMissedOnly: false,
});

export type FilteredMutationClusters = {
  actionable: MutantClusterView[];
  cosmetic: MutantClusterView[];
  visibleClusterCount: number;
  totalClusterCount: number;
  hasActiveFilter: boolean;
};

export type MutationClusterInsightDraft = {
  metric: "mutation_cluster_survivors";
  scope: "project";
  title: string;
  action: string;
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

const PRIORITY_TIER_NAMES: Record<MutationPriorityTier, PriorityTierName> = {
  0: "standard",
  1: "standard",
  2: "core",
  3: "security",
  4: "configured",
};

export function priorityTierName(tier: MutationPriorityTier | undefined): PriorityTierName {
  if (tier === undefined) {
    return "standard";
  }
  return Object.hasOwn(PRIORITY_TIER_NAMES, tier) ? PRIORITY_TIER_NAMES[tier] : "standard";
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
  const trimmedFile = sanitizeSingleLine(file);
  const trimmedFunction = functionName === null ? "" : sanitizeSingleLine(functionName);
  if (trimmedFile.length > 0 && trimmedFunction.length > 0) {
    return `${trimmedFile}::${trimmedFunction}`;
  }
  if (trimmedFile.length > 0) {
    return trimmedFile;
  }
  return trimmedFunction;
}

export const CLUSTER_MUTANTS_DISPLAY_MAX = 4096;

export function formatMutantLocation(file: string, line: number, column: number): string {
  assertInvariant(Number.isInteger(line) && line >= 0, `invalid mutant line ${String(line)}`);
  assertInvariant(
    Number.isInteger(column) && column >= 0,
    `invalid mutant column ${String(column)}`,
  );
  const trimmedFile = sanitizeSingleLine(file);
  if (trimmedFile.length > 0) {
    return `${trimmedFile}:${line}:${column}`;
  }
  return `line ${line}, column ${column}`;
}

export type MutationScrollRegion =
  | {
      readonly kind: "sample_diff";
      readonly clusterLabel: string;
      readonly cosmetic: boolean;
    }
  | {
      readonly kind: "exclusion_preview";
      readonly clusterLabel: string;
      readonly cosmetic: boolean;
    }
  | {
      readonly kind: "mutant_diff";
      readonly location: string;
      readonly disambiguator?: string;
    };

export function formatMutationScrollRegionLabel(region: MutationScrollRegion): string {
  let label: string;
  switch (region.kind) {
    case "sample_diff": {
      const target = sanitizeSingleLine(region.clusterLabel);
      const suffix = region.cosmetic ? " (likely cosmetic)" : "";
      label =
        target.length > 0
          ? `Sample diff preview for ${target}${suffix}`
          : `Sample diff preview${suffix}`;
      break;
    }
    case "exclusion_preview": {
      const target = sanitizeSingleLine(region.clusterLabel);
      const suffix = region.cosmetic ? " (likely cosmetic)" : "";
      label =
        target.length > 0
          ? `.cargo/mutants.toml exclusion preview for ${target}${suffix}`
          : `.cargo/mutants.toml exclusion preview${suffix}`;
      break;
    }
    case "mutant_diff": {
      const target = sanitizeSingleLine(region.location);
      const qualifier =
        region.disambiguator === undefined ? "" : sanitizeSingleLine(region.disambiguator);
      if (target.length > 0 && qualifier.length > 0) {
        label = `Mutant diff for ${target} (${qualifier})`;
      } else if (target.length > 0) {
        label = `Mutant diff for ${target}`;
      } else if (qualifier.length > 0) {
        label = `Mutant diff (${qualifier})`;
      } else {
        label = "Mutant diff";
      }
      break;
    }
    default:
      return assertNever(region, "MutationScrollRegion");
  }

  assertInvariant(label.length > 0, "scroll region aria-label must be non-empty");
  assertInvariant(
    !/[\u0000-\u001f\u007f]/.test(label),
    "scroll region aria-label must not contain control characters",
  );
  return label;
}

export function resolveMutantDiffLabels(
  mutants: readonly Pick<ClusteredMutantView, "file" | "line" | "column" | "replacement">[],
): string[] {
  assertInvariant(
    mutants.length <= CLUSTER_MUTANTS_DISPLAY_MAX,
    `mutant count ${mutants.length} exceeds ${CLUSTER_MUTANTS_DISPLAY_MAX}`,
  );
  const locations = mutants.map((mutant) =>
    formatMutantLocation(mutant.file, mutant.line, mutant.column),
  );
  const locationCounts = new Map<string, number>();
  const locationReplacementCounts = new Map<string, number>();
  for (let index = 0; index < mutants.length; index += 1) {
    const location = locations[index];
    locationCounts.set(location, (locationCounts.get(location) ?? 0) + 1);
    const replacement = sanitizeSingleLine(mutants[index].replacement);
    if (replacement.length > 0) {
      const pairKey = `${location}\0${replacement}`;
      locationReplacementCounts.set(pairKey, (locationReplacementCounts.get(pairKey) ?? 0) + 1);
    }
  }

  const seenPerLocation = new Map<string, number>();
  const labels: string[] = [];
  for (let index = 0; index < mutants.length; index += 1) {
    const location = locations[index];
    const totalAtLocation = locationCounts.get(location) ?? 0;
    let disambiguator: string | undefined;
    if (totalAtLocation > 1) {
      const ordinal = (seenPerLocation.get(location) ?? 0) + 1;
      seenPerLocation.set(location, ordinal);
      const replacement = sanitizeSingleLine(mutants[index].replacement);
      const pairKey = `${location}\0${replacement}`;
      if (replacement.length > 0 && (locationReplacementCounts.get(pairKey) ?? 0) === 1) {
        disambiguator = replacement;
      } else if (replacement.length > 0) {
        disambiguator = `${replacement}, #${ordinal}`;
      } else {
        disambiguator = `#${ordinal}`;
      }
    }
    labels.push(
      formatMutationScrollRegionLabel({
        kind: "mutant_diff",
        location,
        disambiguator,
      }),
    );
  }

  assertInvariant(labels.length === mutants.length, "mutant diff label count must match mutants");
  assertInvariant(
    new Set(labels).size === labels.length,
    "mutant diff labels within a cluster must be unique",
  );
  return labels;
}

function mapMutant(
  mutant: SurvivingMutant,
  fallbackPackage: string,
  tool: MutationToolName,
): ClusteredMutantView {
  const fallbackExclusion =
    tool === "stryker" ? null : buildMutantExclusionHelper(mutant.file, mutant.line, mutant.column);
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
    excludeRe:
      fallbackExclusion === null ? null : (mutant.excludeRe ?? fallbackExclusion.excludeRe),
    mutantsTomlSnippet:
      fallbackExclusion === null
        ? null
        : (mutant.mutantsTomlSnippet ?? fallbackExclusion.mutantsTomlSnippet),
  };
}

function mapProtoCluster(
  cluster: SurvivingMutantCluster,
  index: number,
  tool: MutationToolName,
): MutantClusterView {
  const fnName = cluster.functionName?.trim() ? cluster.functionName.trim() : null;
  const exclusion: ExclusionHelperView | null =
    tool === "stryker"
      ? null
      : (() => {
          const fallbackExclusion = buildClusterExclusionHelper(cluster.file, fnName);
          return cluster.exclusion
            ? {
                excludeRe: cluster.exclusion.excludeRe || fallbackExclusion.excludeRe,
                mutantsTomlSnippet:
                  cluster.exclusion.mutantsTomlSnippet || fallbackExclusion.mutantsTomlSnippet,
                skipAttributeSnippet:
                  cluster.exclusion.skipAttributeSnippet || fallbackExclusion.skipAttributeSnippet,
              }
            : fallbackExclusion;
        })();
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
    mutants: cluster.mutants.map((item) => mapMutant(item, cluster.package, tool)),
  };
}

export function resolveMutationClusters(
  details: GetMutationReportResponse,
  toolOverride?: MutationToolName,
): ResolvedMutationClusters {
  const tool = resolveMutationTool(details.tool, toolOverride);
  const protoActionable = details.actionableClusters ?? [];
  const protoCosmetic = details.cosmeticClusters ?? [];
  if (protoActionable.length > 0 || protoCosmetic.length > 0) {
    const actionable = protoActionable.map((cluster, index) =>
      mapProtoCluster(cluster, index, tool),
    );
    const cosmetic = protoCosmetic.map((cluster, index) => mapProtoCluster(cluster, index, tool));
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
    const mapped = mapMutant(raw, packageName, tool);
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
      exclusion:
        tool === "stryker" ? null : buildClusterExclusionHelper(group.file, group.functionName),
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

export function firstClusterSampleDiff(cluster: MutantClusterView): string | null {
  for (const diff of cluster.sampleDiffs) {
    if (diff.trim().length > 0) {
      return diff;
    }
  }
  for (const mutant of cluster.mutants) {
    if (mutant.diff !== null && mutant.diff.trim().length > 0) {
      return mutant.diff;
    }
  }
  return null;
}

export function priorityTierFilterLabel(tier: PriorityTierFilter): string {
  return tier === "all" ? "All priorities" : priorityTierLabel(tier);
}

export function matchesMutantClusterFilter(
  cluster: MutantClusterView,
  filter: MutantClusterFilterState,
): boolean {
  if (filter.priorityTier !== "all" && cluster.priorityTier !== filter.priorityTier) {
    return false;
  }
  if (filter.newlyMissedOnly && cluster.newlyMissedCount <= 0) {
    return false;
  }
  return true;
}

export function filterMutationClusters(
  clustered: ResolvedMutationClusters,
  filter: MutantClusterFilterState,
): FilteredMutationClusters {
  const actionable = clustered.actionable.filter((cluster) =>
    matchesMutantClusterFilter(cluster, filter),
  );
  const cosmetic = clustered.cosmetic.filter((cluster) =>
    matchesMutantClusterFilter(cluster, filter),
  );
  const visibleClusterCount = actionable.length + cosmetic.length;
  const totalClusterCount = clustered.actionable.length + clustered.cosmetic.length;
  if (visibleClusterCount > totalClusterCount) {
    throw new Error("Invariant violation: visible clusters exceed total clusters");
  }
  const hasActiveFilter = filter.priorityTier !== "all" || filter.newlyMissedOnly;
  return {
    actionable,
    cosmetic,
    visibleClusterCount,
    totalClusterCount,
    hasActiveFilter,
  };
}

const UTF8_ENCODER = new TextEncoder();
const INSIGHT_TITLE_MAX_BYTES = 200;
const INSIGHT_ACTION_MAX_BYTES = 1024;
const ELLIPSIS = "…";
const ELLIPSIS_BYTES = UTF8_ENCODER.encode(ELLIPSIS).length;

function sanitizeSingleLine(raw: string): string {
  return raw.replace(/[\u0000-\u001f\u007f]+/g, " ").trim();
}

function sanitizeActionText(raw: string): string {
  return raw
    .replace(/\r\n?/g, "\n")
    .replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, "")
    .trim();
}

function truncateUtf8(text: string, maxBytes: number): string {
  if (!Number.isInteger(maxBytes) || maxBytes < ELLIPSIS_BYTES) {
    throw new Error(`Invariant violation: invalid maxBytes ${String(maxBytes)}`);
  }
  if (UTF8_ENCODER.encode(text).length <= maxBytes) {
    return text;
  }
  const budget = maxBytes - ELLIPSIS_BYTES;
  let used = 0;
  let out = "";
  for (const ch of text) {
    const size = UTF8_ENCODER.encode(ch).length;
    if (used + size > budget) {
      break;
    }
    out += ch;
    used += size;
  }
  const result = `${out.trimEnd()}${ELLIPSIS}`;
  if (UTF8_ENCODER.encode(result).length > maxBytes) {
    throw new Error("Invariant violation: truncated UTF-8 text exceeded maxBytes");
  }
  return result;
}

export function buildClusterInsightDraft(
  cluster: MutantClusterView,
  target?: string,
): MutationClusterInsightDraft {
  const heading = sanitizeSingleLine(formatClusterHeading(cluster.file, cluster.functionName));
  const safePackage = sanitizeSingleLine(cluster.packageName);
  const safeTarget = target ? sanitizeSingleLine(target) : "";
  const survivorWord = cluster.survivorCount === 1 ? "survivor" : "survivors";
  const rawTitle = `Kill ${cluster.survivorCount} ${survivorWord} in ${heading}`;

  const summaryParts = [
    `Package: ${safePackage}`,
    safeTarget.length > 0 ? `Target: ${safeTarget}` : null,
    `Priority: ${priorityTierLabel(cluster.priorityTier)}`,
    `${cluster.survivorCount} ${survivorWord}`,
    cluster.newlyMissedCount > 0 ? `${cluster.newlyMissedCount} newly missed` : null,
  ].filter((part): part is string => part !== null);

  const lines = [
    `Add targeted behavioural tests covering surviving mutants in ${heading}.`,
    summaryParts.join(" · "),
  ];
  if (cluster.mutantKinds.length > 0) {
    const kindsSummary = cluster.mutantKinds
      .map((entry) => `${sanitizeSingleLine(entry.kind)} x${entry.count}`)
      .join(", ");
    lines.push(`Mutant kinds: ${kindsSummary}`);
  }
  const firstDiff = firstClusterSampleDiff(cluster);
  if (firstDiff !== null) {
    const cleanDiff = sanitizeActionText(firstDiff);
    if (cleanDiff.length > 0) {
      lines.push(`Sample diff:\n${cleanDiff}`);
    }
  }

  const title = truncateUtf8(rawTitle, INSIGHT_TITLE_MAX_BYTES);
  const action = truncateUtf8(sanitizeActionText(lines.join("\n")), INSIGHT_ACTION_MAX_BYTES);
  if (title.length === 0 || action.length === 0) {
    throw new Error("Invariant violation: cluster insight draft must be non-empty");
  }
  return {
    metric: "mutation_cluster_survivors",
    scope: "project",
    title,
    action,
  };
}
