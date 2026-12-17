import {
  ObservabilityDatasourceUid,
  ProbeThresholdComparator,
  ProjectProbeKind,
  ProjectProbeSeverity,
  type ProbeThreshold,
  type ProjectObservability,
  type ProjectProbe,
} from "$lib/proto/garimpo/v1/observability";
import { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import {
  OBSERVABILITY_SERVICE_NAMES_MAX,
  OBSERVABILITY_WINDOW_SECONDS_MAX,
  OBSERVABILITY_WINDOW_SECONDS_MIN,
  PROJECT_PROBES_MAX,
  isAllowedDatasource,
  isValidKubernetesNamespace,
  isValidLokiSelector,
  isValidProbeName,
  isValidProbeQuery,
  isValidServiceName,
  isValidUuid,
  type ObservabilityDatasourceUidName,
  type ProbeThresholdComparatorName,
  type ProbeThresholdView,
  type ProjectObservabilityPageData,
  type ProjectObservabilityView,
  type ProjectProbeKindName,
  type ProjectProbeSeverityName,
  type ProjectProbeView,
} from "$lib/observability";
import {
  InvalidResponseError,
  authMetadata,
  describeGrpcError,
  grpcStatusToHttp,
  invariant,
  observability,
  unary,
} from "$lib/server/grpc";

function iso(timestamp: Timestamp | undefined): string | null {
  return timestamp === undefined ? null : Timestamp.toDate(timestamp).toISOString();
}

function probeKindFromProto(kind: ProjectProbeKind): ProjectProbeKindName {
  switch (kind) {
    case ProjectProbeKind.METRICS:
      return "metrics";
    case ProjectProbeKind.LOGS:
      return "logs";
    case ProjectProbeKind.TRACES:
      return "traces";
    default:
      throw new InvalidResponseError(`Unexpected ProjectProbeKind enum value: ${String(kind)}`);
  }
}

function probeKindToProto(kind: ProjectProbeKindName): ProjectProbeKind {
  switch (kind) {
    case "metrics":
      return ProjectProbeKind.METRICS;
    case "logs":
      return ProjectProbeKind.LOGS;
    case "traces":
      return ProjectProbeKind.TRACES;
  }
}

function datasourceFromProto(uid: ObservabilityDatasourceUid): ObservabilityDatasourceUidName {
  switch (uid) {
    case ObservabilityDatasourceUid.MIMIR:
      return "mimir";
    case ObservabilityDatasourceUid.LOKI:
      return "loki";
    case ObservabilityDatasourceUid.TEMPO:
      return "tempo";
    default:
      throw new InvalidResponseError(
        `Unexpected ObservabilityDatasourceUid enum value: ${String(uid)}`,
      );
  }
}

function datasourceToProto(uid: ObservabilityDatasourceUidName): ObservabilityDatasourceUid {
  switch (uid) {
    case "mimir":
      return ObservabilityDatasourceUid.MIMIR;
    case "loki":
      return ObservabilityDatasourceUid.LOKI;
    case "tempo":
      return ObservabilityDatasourceUid.TEMPO;
  }
}

function comparatorFromProto(comparator: ProbeThresholdComparator): ProbeThresholdComparatorName {
  switch (comparator) {
    case ProbeThresholdComparator.GT:
      return "gt";
    case ProbeThresholdComparator.GTE:
      return "gte";
    case ProbeThresholdComparator.LT:
      return "lt";
    case ProbeThresholdComparator.LTE:
      return "lte";
    default:
      throw new InvalidResponseError(
        `Unexpected ProbeThresholdComparator enum value: ${String(comparator)}`,
      );
  }
}

function comparatorToProto(comparator: ProbeThresholdComparatorName): ProbeThresholdComparator {
  switch (comparator) {
    case "gt":
      return ProbeThresholdComparator.GT;
    case "gte":
      return ProbeThresholdComparator.GTE;
    case "lt":
      return ProbeThresholdComparator.LT;
    case "lte":
      return ProbeThresholdComparator.LTE;
  }
}

function severityFromProto(severity: ProjectProbeSeverity): ProjectProbeSeverityName {
  switch (severity) {
    case ProjectProbeSeverity.INFO:
      return "info";
    case ProjectProbeSeverity.WARNING:
      return "warning";
    case ProjectProbeSeverity.HIGH:
      return "high";
    case ProjectProbeSeverity.CRITICAL:
      return "critical";
    default:
      throw new InvalidResponseError(
        `Unexpected ProjectProbeSeverity enum value: ${String(severity)}`,
      );
  }
}

function severityToProto(severity: ProjectProbeSeverityName): ProjectProbeSeverity {
  switch (severity) {
    case "info":
      return ProjectProbeSeverity.INFO;
    case "warning":
      return ProjectProbeSeverity.WARNING;
    case "high":
      return ProjectProbeSeverity.HIGH;
    case "critical":
      return ProjectProbeSeverity.CRITICAL;
  }
}

function thresholdFromProto(threshold: ProbeThreshold | undefined): ProbeThresholdView | null {
  if (!threshold) {
    return null;
  }
  if (!Number.isFinite(threshold.value)) {
    throw new InvalidResponseError("ProjectProbe threshold value is not finite");
  }
  return {
    comparator: comparatorFromProto(threshold.comparator),
    value: threshold.value,
  };
}

export function observabilityView(raw: ProjectObservability): ProjectObservabilityView {
  return {
    projectPublicId: raw.projectPublicId,
    projectSlug: raw.projectSlug,
    namespace: raw.namespace,
    serviceNames: [...raw.serviceNames],
    lokiSelector: raw.lokiSelector ?? null,
    effectiveLokiSelector: raw.effectiveLokiSelector,
    tempoService: raw.tempoService ?? null,
    enabled: raw.enabled,
    createdAt: iso(raw.createdAt),
    updatedAt: iso(raw.updatedAt),
  };
}

export function probeView(raw: ProjectProbe): ProjectProbeView {
  if (
    !Number.isInteger(raw.windowSeconds) ||
    raw.windowSeconds < OBSERVABILITY_WINDOW_SECONDS_MIN ||
    raw.windowSeconds > OBSERVABILITY_WINDOW_SECONDS_MAX
  ) {
    throw new InvalidResponseError(`ProjectProbe ${raw.publicId} has invalid window_seconds`);
  }
  const kind = probeKindFromProto(raw.kind);
  const datasourceUid = datasourceFromProto(raw.datasourceUid);
  if (!isAllowedDatasource(kind, datasourceUid)) {
    throw new InvalidResponseError(
      `ProjectProbe ${raw.publicId} has incompatible datasource ${datasourceUid} for ${kind}`,
    );
  }
  const threshold = thresholdFromProto(raw.threshold);
  if (kind === "logs" && threshold !== null) {
    throw new InvalidResponseError(`ProjectProbe ${raw.publicId} logs probe has a threshold`);
  }
  return {
    publicId: raw.publicId,
    projectPublicId: raw.projectPublicId,
    name: raw.name,
    kind,
    datasourceUid,
    query: raw.query,
    threshold,
    windowSeconds: raw.windowSeconds,
    severity: severityFromProto(raw.severity),
    enabled: raw.enabled,
    createdAt: iso(raw.createdAt),
    updatedAt: iso(raw.updatedAt),
  };
}

export async function getProjectObservabilityBySlug(
  slug: string,
): Promise<ProjectObservabilityPageData> {
  const client = observability();
  const response = await unary(client, client.getObservability, {
    lookup: { oneofKind: "projectSlug", projectSlug: slug },
  });
  if (response.probes.length > PROJECT_PROBES_MAX) {
    throw new InvalidResponseError(
      `GetObservability returned ${response.probes.length} probes (max ${PROJECT_PROBES_MAX})`,
    );
  }
  return {
    projectPublicId: response.projectPublicId,
    projectSlug: response.projectSlug,
    observability: response.observability ? observabilityView(response.observability) : null,
    probes: response.probes.map(probeView),
  };
}

export interface SetProjectObservabilityInput {
  projectSlug: string;
  namespace: string;
  serviceNames: string[];
  lokiSelector: string | null;
  tempoService: string | null;
  enabled: boolean;
}

export async function setProjectObservability(
  token: string,
  input: SetProjectObservabilityInput,
): Promise<ProjectObservabilityView> {
  invariant(
    isValidKubernetesNamespace(input.namespace),
    "setProjectObservability requires a valid Kubernetes namespace",
  );
  invariant(
    input.serviceNames.length <= OBSERVABILITY_SERVICE_NAMES_MAX,
    "setProjectObservability exceeds maximum service_names",
  );
  const seenServices = new Set<string>();
  for (const name of input.serviceNames) {
    invariant(isValidServiceName(name), `invalid service name ${name}`);
    invariant(!seenServices.has(name), `duplicate service name ${name}`);
    seenServices.add(name);
  }
  if (input.lokiSelector !== null) {
    invariant(isValidLokiSelector(input.lokiSelector), "invalid loki_selector override");
  }
  if (input.tempoService !== null) {
    invariant(isValidServiceName(input.tempoService), "invalid tempo_service");
  }
  const client = observability();
  const response = await unary(
    client,
    client.setObservability,
    {
      lookup: { oneofKind: "projectSlug", projectSlug: input.projectSlug },
      namespace: input.namespace.trim(),
      serviceNames: input.serviceNames,
      lokiSelector: input.lokiSelector ?? undefined,
      tempoService: input.tempoService ?? undefined,
      enabled: input.enabled,
    },
    { metadata: authMetadata(token) },
  );
  if (!response.observability) {
    throw new InvalidResponseError("SetObservability returned no observability record");
  }
  return observabilityView(response.observability);
}

export interface UpsertProjectProbeInput {
  projectSlug: string;
  probePublicId: string | null;
  name: string;
  kind: ProjectProbeKindName;
  datasourceUid: ObservabilityDatasourceUidName;
  query: string;
  threshold: ProbeThresholdView | null;
  windowSeconds: number;
  severity: ProjectProbeSeverityName;
  enabled: boolean;
}

export async function upsertProjectProbe(
  token: string,
  input: UpsertProjectProbeInput,
): Promise<{ probe: ProjectProbeView; created: boolean }> {
  if (input.probePublicId !== null) {
    invariant(isValidUuid(input.probePublicId), "upsertProjectProbe requires a valid probe UUID");
  }
  invariant(isValidProbeName(input.name), "upsertProjectProbe requires a valid probe name");
  invariant(
    isAllowedDatasource(input.kind, input.datasourceUid),
    "upsertProjectProbe datasource must match probe kind",
  );
  invariant(isValidProbeQuery(input.query), "upsertProjectProbe requires a valid query");
  invariant(
    Number.isInteger(input.windowSeconds) &&
      input.windowSeconds >= OBSERVABILITY_WINDOW_SECONDS_MIN &&
      input.windowSeconds <= OBSERVABILITY_WINDOW_SECONDS_MAX,
    "upsertProjectProbe requires valid window_seconds",
  );
  if (input.threshold !== null) {
    invariant(input.kind !== "logs", "logs probes cannot carry a threshold");
    invariant(Number.isFinite(input.threshold.value), "threshold value must be finite");
  }

  const client = observability();
  const response = await unary(
    client,
    client.upsertProbe,
    {
      lookup: { oneofKind: "projectSlug", projectSlug: input.projectSlug },
      probePublicId: input.probePublicId ?? undefined,
      name: input.name.trim(),
      kind: probeKindToProto(input.kind),
      datasourceUid: datasourceToProto(input.datasourceUid),
      query: input.query.trim(),
      threshold: input.threshold
        ? {
            comparator: comparatorToProto(input.threshold.comparator),
            value: input.threshold.value,
          }
        : undefined,
      windowSeconds: input.windowSeconds,
      severity: severityToProto(input.severity),
      enabled: input.enabled,
    },
    { metadata: authMetadata(token) },
  );
  if (!response.probe) {
    throw new InvalidResponseError("UpsertProbe returned no probe");
  }
  return { probe: probeView(response.probe), created: response.created };
}

export async function setProjectProbeEnabled(
  token: string,
  probePublicId: string,
  enabled: boolean,
): Promise<ProjectProbeView> {
  invariant(isValidUuid(probePublicId), "setProjectProbeEnabled requires a valid probe UUID");
  const client = observability();
  const response = await unary(
    client,
    client.setProbeEnabled,
    {
      probePublicId,
      switch: enabled ? { oneofKind: "on", on: {} } : { oneofKind: "off", off: {} },
    },
    { metadata: authMetadata(token) },
  );
  if (!response.probe) {
    throw new InvalidResponseError("SetProbeEnabled returned no probe");
  }
  return probeView(response.probe);
}

export async function deleteProjectProbe(
  token: string,
  probePublicId: string,
): Promise<ProjectProbeView> {
  invariant(isValidUuid(probePublicId), "deleteProjectProbe requires a valid probe UUID");
  const client = observability();
  const response = await unary(
    client,
    client.deleteProbe,
    { probePublicId },
    { metadata: authMetadata(token) },
  );
  if (!response.probe) {
    throw new InvalidResponseError("DeleteProbe returned no probe");
  }
  return probeView(response.probe);
}

export function observabilityProblem(caught: unknown): { status: number; message: string } {
  const info = describeGrpcError(caught, { service: "control" });
  return {
    status: grpcStatusToHttp(info.code),
    message: info.message,
  };
}
