export const KUBERNETES_NAMESPACE_MAX_BYTES = 63;
export const OBSERVABILITY_SERVICE_NAME_MAX_BYTES = 128;
export const OBSERVABILITY_SERVICE_NAMES_MAX = 32;
export const OBSERVABILITY_LOKI_SELECTOR_MAX_BYTES = 1024;
export const OBSERVABILITY_PROBE_NAME_MAX_BYTES = 64;
export const OBSERVABILITY_PROBE_QUERY_MAX_BYTES = 4096;
export const OBSERVABILITY_WINDOW_SECONDS_MIN = 60;
export const OBSERVABILITY_WINDOW_SECONDS_MAX = 86_400;
export const OBSERVABILITY_WINDOW_SECONDS_DEFAULT = 3_600;
export const PROJECT_PROBES_MAX = 64;

export type ProjectProbeKindName = "metrics" | "logs" | "traces";
export type ObservabilityDatasourceUidName = "mimir" | "loki" | "tempo";
export type ProbeThresholdComparatorName = "gt" | "gte" | "lt" | "lte";
export type ProjectProbeSeverityName = "info" | "warning" | "high" | "critical";

export const PROBE_KIND_OPTIONS: readonly ProjectProbeKindName[] = ["metrics", "logs", "traces"];
export const DATASOURCE_UID_OPTIONS: readonly ObservabilityDatasourceUidName[] = [
  "mimir",
  "loki",
  "tempo",
];
export const COMPARATOR_OPTIONS: readonly {
  value: ProbeThresholdComparatorName;
  symbol: string;
  label: string;
}[] = [
  { value: "gt", symbol: ">", label: "> (greater than)" },
  { value: "gte", symbol: ">=", label: ">= (at least)" },
  { value: "lt", symbol: "<", label: "< (less than)" },
  { value: "lte", symbol: "<=", label: "<= (at most)" },
];
export const SEVERITY_OPTIONS: readonly ProjectProbeSeverityName[] = [
  "info",
  "warning",
  "high",
  "critical",
];

export interface ProbeThresholdView {
  comparator: ProbeThresholdComparatorName;
  value: number;
}

export interface ProjectObservabilityView {
  projectPublicId: string;
  projectSlug: string;
  namespace: string;
  serviceNames: string[];
  lokiSelector: string | null;
  effectiveLokiSelector: string;
  tempoService: string | null;
  enabled: boolean;
  createdAt: string | null;
  updatedAt: string | null;
}

export interface ProjectProbeView {
  publicId: string;
  projectPublicId: string;
  name: string;
  kind: ProjectProbeKindName;
  datasourceUid: ObservabilityDatasourceUidName;
  query: string;
  threshold: ProbeThresholdView | null;
  windowSeconds: number;
  severity: ProjectProbeSeverityName;
  enabled: boolean;
  createdAt: string | null;
  updatedAt: string | null;
}

export interface ProjectObservabilityPageData {
  projectPublicId: string;
  projectSlug: string;
  observability: ProjectObservabilityView | null;
  probes: ProjectProbeView[];
}

export interface ProbeDraftInput {
  name: string;
  kind: string;
  datasourceUid: string;
  query: string;
  thresholdComparator: string;
  thresholdValue: string;
  windowSeconds: string;
  severity: string;
  enabled: boolean;
}

export interface ProbeValidationResult {
  valid: boolean;
  errors: string[];
  summary: string;
}

const NAMESPACE_PATTERN = /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/;
const SERVICE_NAME_PATTERN = /^[a-z0-9]([a-z0-9._-]{0,126}[a-z0-9])?$/;
const PROBE_NAME_PATTERN = /^[a-z][a-z0-9-]{0,63}$/;
const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const CONTROL_CHAR_PATTERN = /[\x00-\x1f\x7f]/;
const QUERY_CONTROL_CHAR_PATTERN = /[\x00-\x08\x0b-\x1f\x7f]/;
const LOGQL_REGEX_SPECIAL = /[\\.+*?()|[\]{}^$]/g;

export function utf8ByteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

export function isValidUuid(value: string): boolean {
  return UUID_PATTERN.test(value.trim());
}

export function isValidKubernetesNamespace(value: string): boolean {
  const trimmed = value.trim();
  return (
    trimmed.length > 0 &&
    utf8ByteLength(trimmed) <= KUBERNETES_NAMESPACE_MAX_BYTES &&
    NAMESPACE_PATTERN.test(trimmed)
  );
}

export function isValidServiceName(value: string): boolean {
  const trimmed = value.trim();
  return (
    trimmed.length > 0 &&
    utf8ByteLength(trimmed) <= OBSERVABILITY_SERVICE_NAME_MAX_BYTES &&
    SERVICE_NAME_PATTERN.test(trimmed)
  );
}

export function isValidProbeName(value: string): boolean {
  const trimmed = value.trim();
  return (
    trimmed.length > 0 &&
    utf8ByteLength(trimmed) <= OBSERVABILITY_PROBE_NAME_MAX_BYTES &&
    PROBE_NAME_PATTERN.test(trimmed)
  );
}

export function isValidLokiSelector(value: string): boolean {
  const trimmed = value.trim();
  if (trimmed.length < 3 || utf8ByteLength(trimmed) > OBSERVABILITY_LOKI_SELECTOR_MAX_BYTES) {
    return false;
  }
  if (!trimmed.startsWith("{") || !trimmed.endsWith("}")) {
    return false;
  }
  if (CONTROL_CHAR_PATTERN.test(trimmed)) {
    return false;
  }
  return trimmed.slice(1, -1).trim().length > 0;
}

export function normalizeProbeQueryInput(value: string): string {
  return value.replaceAll("\r\n", "\n").trim();
}

export function isValidProbeQuery(value: string): boolean {
  const trimmed = value.trim();
  if (trimmed.length === 0 || utf8ByteLength(trimmed) > OBSERVABILITY_PROBE_QUERY_MAX_BYTES) {
    return false;
  }
  return !QUERY_CONTROL_CHAR_PATTERN.test(trimmed);
}

export function parseServiceNamesInput(raw: string): {
  names: string[];
  error: string | null;
} {
  const tokens = raw
    .split(/[\n,]+/)
    .map((entry) => entry.trim())
    .filter((entry) => entry.length > 0);
  if (tokens.length > OBSERVABILITY_SERVICE_NAMES_MAX) {
    return {
      names: [],
      error: `At most ${OBSERVABILITY_SERVICE_NAMES_MAX} service names are allowed.`,
    };
  }
  const seen = new Set<string>();
  const names: string[] = [];
  for (const token of tokens) {
    if (!isValidServiceName(token)) {
      return {
        names: [],
        error: `Invalid service name "${token}". Use lowercase letters, digits, '.', '_', or '-'.`,
      };
    }
    if (seen.has(token)) {
      return {
        names: [],
        error: `Duplicate service name "${token}".`,
      };
    }
    seen.add(token);
    names.push(token);
  }
  return { names, error: null };
}

export function allowedDatasourcesForKind(
  kind: ProjectProbeKindName,
): readonly ObservabilityDatasourceUidName[] {
  switch (kind) {
    case "metrics":
      return ["mimir"];
    case "logs":
      return ["loki"];
    case "traces":
      return ["tempo", "mimir"];
  }
}

export function defaultDatasourceForKind(
  kind: ProjectProbeKindName,
): ObservabilityDatasourceUidName {
  return allowedDatasourcesForKind(kind)[0];
}

export function isAllowedDatasource(
  kind: ProjectProbeKindName,
  datasourceUid: ObservabilityDatasourceUidName,
): boolean {
  return allowedDatasourcesForKind(kind).includes(datasourceUid);
}

export function buildEffectiveLokiSelector(
  namespace: string,
  serviceNames: readonly string[],
  lokiSelectorOverride: string | null | undefined,
): string {
  const override = lokiSelectorOverride?.trim() ?? "";
  if (override.length > 0) {
    return override;
  }
  const ns = namespace.trim() || "default";
  if (serviceNames.length === 0) {
    return `{namespace="${ns}"}`;
  }
  if (serviceNames.length === 1) {
    return `{namespace="${ns}", service_name="${serviceNames[0]}"}`;
  }
  const escaped = serviceNames.map((name) => name.replace(LOGQL_REGEX_SPECIAL, "\\$&"));
  return `{namespace="${ns}", service_name=~"${escaped.join("|")}"}`;
}

export function comparatorSymbol(comparator: ProbeThresholdComparatorName): string {
  switch (comparator) {
    case "gt":
      return ">";
    case "gte":
      return ">=";
    case "lt":
      return "<";
    case "lte":
      return "<=";
  }
}

export function formatProbeThreshold(threshold: ProbeThresholdView | null): string {
  if (!threshold) {
    return "—";
  }
  return `${comparatorSymbol(threshold.comparator)} ${threshold.value}`;
}

export function formatWindowSeconds(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 60) {
    return `${seconds}s`;
  }
  if (seconds % 3600 === 0) {
    const hours = seconds / 3600;
    return `${hours}h`;
  }
  if (seconds % 60 === 0) {
    const mins = seconds / 60;
    return `${mins}m`;
  }
  return `${seconds}s`;
}

export function severityTone(severity: ProjectProbeSeverityName): "info" | "warning" | "error" {
  switch (severity) {
    case "info":
      return "info";
    case "warning":
      return "warning";
    case "high":
    case "critical":
      return "error";
  }
}

export function validateProbeDraft(draft: ProbeDraftInput): ProbeValidationResult {
  const errors: string[] = [];
  const name = draft.name.trim();
  if (!isValidProbeName(name)) {
    errors.push(
      "Probe name must start with a lowercase letter and use only lowercase letters, digits, or " +
        "'-'.",
    );
  }
  const kind = PROBE_KIND_OPTIONS.includes(draft.kind as ProjectProbeKindName)
    ? (draft.kind as ProjectProbeKindName)
    : null;
  if (!kind) {
    errors.push("Probe kind must be metrics, logs, or traces.");
  }
  const datasourceUid = DATASOURCE_UID_OPTIONS.includes(
    draft.datasourceUid as ObservabilityDatasourceUidName,
  )
    ? (draft.datasourceUid as ObservabilityDatasourceUidName)
    : null;
  if (!datasourceUid) {
    errors.push("Datasource must be mimir, loki, or tempo.");
  }
  if (kind && datasourceUid && !isAllowedDatasource(kind, datasourceUid)) {
    const allowed = allowedDatasourcesForKind(kind).join(" or ");
    errors.push(`${kind} probes require datasource ${allowed}.`);
  }
  const query = draft.query.trim();
  if (!isValidProbeQuery(query)) {
    errors.push("Query must be 1..=4096 bytes with no invalid control characters.");
  }
  const rawWindow = draft.windowSeconds.trim();
  const parsedWindow = Number(rawWindow);
  if (
    !/^[0-9]+$/.test(rawWindow) ||
    !Number.isInteger(parsedWindow) ||
    parsedWindow < OBSERVABILITY_WINDOW_SECONDS_MIN ||
    parsedWindow > OBSERVABILITY_WINDOW_SECONDS_MAX
  ) {
    errors.push(
      `Window must be an integer between ${OBSERVABILITY_WINDOW_SECONDS_MIN} and ` +
        `${OBSERVABILITY_WINDOW_SECONDS_MAX} seconds.`,
    );
  }
  const severity = SEVERITY_OPTIONS.includes(draft.severity as ProjectProbeSeverityName)
    ? (draft.severity as ProjectProbeSeverityName)
    : null;
  if (!severity) {
    errors.push("Severity must be info, warning, high, or critical.");
  }

  const hasComp = draft.thresholdComparator.trim().length > 0;
  const hasVal = draft.thresholdValue.trim().length > 0;
  let thresholdSummary = "default (> 0)";
  if (kind === "logs") {
    if (hasComp || hasVal) {
      errors.push("Log probes do not accept a numeric threshold.");
    }
    thresholdSummary = "spike / new error volume";
  } else if (hasComp !== hasVal) {
    errors.push("Set both threshold comparator and numeric value, or leave both blank.");
  } else if (hasComp && hasVal) {
    const comp = COMPARATOR_OPTIONS.find((item) => item.value === draft.thresholdComparator);
    const val = Number(draft.thresholdValue.trim());
    if (!comp) {
      errors.push("Invalid threshold comparator.");
    }
    if (!Number.isFinite(val)) {
      errors.push("Threshold value must be a finite number.");
    }
    if (comp && Number.isFinite(val)) {
      thresholdSummary = `${comp.symbol} ${val}`;
    }
  }

  const windowLabel =
    Number.isInteger(parsedWindow) && parsedWindow >= OBSERVABILITY_WINDOW_SECONDS_MIN
      ? formatWindowSeconds(parsedWindow)
      : `${rawWindow || "?"}s`;
  const statusWord = draft.enabled ? "enabled" : "paused";
  const summary =
    `${name || "unnamed-probe"} · ${kind ?? "?"} via ${datasourceUid ?? "?"} · ` +
    `trigger ${thresholdSummary} over ${windowLabel} · ${severity ?? "?"} (${statusWord})`;

  return {
    valid: errors.length === 0,
    errors,
    summary,
  };
}
