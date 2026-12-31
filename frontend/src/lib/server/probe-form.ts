import {
  COMPARATOR_OPTIONS,
  OBSERVABILITY_WINDOW_SECONDS_MAX,
  OBSERVABILITY_WINDOW_SECONDS_MIN,
  PROBE_KIND_OPTIONS,
  SEVERITY_OPTIONS,
  isValidProbeQuery,
  normalizeProbeQueryInput,
  type ProbeThresholdView,
  type ProjectProbeKindName,
  type ProjectProbeSeverityName,
} from "$lib/observability";
import { readFormString } from "$lib/server/auth";

export function parseProbeKind(raw: string): ProjectProbeKindName | null {
  return PROBE_KIND_OPTIONS.find((kind) => kind === raw) ?? null;
}

export function parseSeverity(raw: string): ProjectProbeSeverityName | null {
  return SEVERITY_OPTIONS.find((severity) => severity === raw) ?? null;
}

function readThreshold(
  form: FormData,
  kind: ProjectProbeKindName,
): ProbeThresholdView | null | string {
  const comparatorRaw = readFormString(form, "thresholdComparator").trim();
  const valueRaw = readFormString(form, "thresholdValue").trim();
  if (comparatorRaw === "" && valueRaw === "") {
    return null;
  }
  if (kind === "logs") {
    return "Log probes do not accept a numeric threshold.";
  }
  if (comparatorRaw === "" || valueRaw === "") {
    return "Provide both threshold comparator and value, or leave both blank.";
  }
  const comparator = COMPARATOR_OPTIONS.find((item) => item.value === comparatorRaw)?.value;
  const value = Number(valueRaw);
  if (comparator === undefined || !Number.isFinite(value)) {
    return "Threshold must have a valid comparator and finite number.";
  }
  return { comparator, value };
}

interface EditedProbe {
  query: string;
  threshold: ProbeThresholdView | null;
  windowSeconds: number;
}

export function readEditedProbe(form: FormData, kind: ProjectProbeKindName): EditedProbe | string {
  const query = normalizeProbeQueryInput(readFormString(form, "query"));
  if (!isValidProbeQuery(query)) {
    return "Query must be 1..=4096 bytes with no invalid control characters.";
  }
  const windowRaw = readFormString(form, "windowSeconds").trim();
  const windowSeconds = Number(windowRaw);
  if (
    !/^[0-9]+$/.test(windowRaw) ||
    windowSeconds < OBSERVABILITY_WINDOW_SECONDS_MIN ||
    windowSeconds > OBSERVABILITY_WINDOW_SECONDS_MAX
  ) {
    return (
      `Window must be between ${OBSERVABILITY_WINDOW_SECONDS_MIN} and ` +
      `${OBSERVABILITY_WINDOW_SECONDS_MAX} seconds.`
    );
  }
  const threshold = readThreshold(form, kind);
  return typeof threshold === "string" ? threshold : { query, threshold, windowSeconds };
}
