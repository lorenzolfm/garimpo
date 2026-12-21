import * as env from "$app/env/private";
import { badgeOrigin } from "$lib/badges";
import type {
  CrashGroupView,
  CrashKindName,
  CrashOccurrenceView,
  CrashPayloadPreviewView,
  CrashReportView,
  FuzzJobCrashRefView,
  FuzzJobSummaryView,
  FuzzMetricsView,
  FuzzTargetSummaryView,
  PreviousFuzzRunView,
  ProjectFuzzingSummaryView,
  ProjectFuzzingView,
  ProjectHeaderView,
  TargetLastRunView,
} from "$lib/fuzz";
import type { DomainProject } from "$lib/proto/garimpo/v1/projects";
import type {
  CrashGroup,
  CrashOccurrence,
  CrashPayloadPreview,
  FuzzJobCrashRef,
  FuzzJobSummary,
  FuzzMetrics,
  FuzzTargetSummary,
  GetArtifactPayloadResponse,
  GetCrashReportResponse,
  GetProjectFuzzSummaryResponse,
  GetProjectFuzzingResponse,
  PreviousFuzzRun,
  TargetLastRun,
} from "$lib/proto/garimpo/v1/runs";
import { CrashKind } from "$lib/proto/garimpo/v1/runs";
import { JobState, ProjectMode, ProjectVisibility } from "$lib/proto/garimpo/v1/types";
import { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import { InvalidResponseError, authMetadata, runs, unary } from "$lib/server/grpc";

const ARTIFACT_PAYLOAD_BYTES_MAX = 16_777_216;
const ARTIFACT_CHUNKS_MAX = 4_096;
const ARTIFACT_DOWNLOAD_TIMEOUT_MS = 30_000;
const MAX_SAFE_BIGINT = BigInt(Number.MAX_SAFE_INTEGER);

function iso(timestamp: Timestamp | undefined): string | null {
  return timestamp === undefined ? null : Timestamp.toDate(timestamp).toISOString();
}

function enumName(names: object, value: number): string {
  const name: unknown = (names as Record<number, unknown>)[value];
  return typeof name === "string" ? name.toLowerCase() : `unknown(${value})`;
}

function nonNegativeBigintToNumber(value: bigint, field: string): number {
  if (value < 0n || value > MAX_SAFE_BIGINT) {
    throw new InvalidResponseError(`${field} out of safe range: ${value.toString()}`);
  }
  return Number(value);
}

function optionalNonNegativeBigint(value: bigint | undefined, field: string): number | null {
  if (value === undefined) {
    return null;
  }
  return nonNegativeBigintToNumber(value, field);
}

function crashKindName(kind: CrashKind): CrashKindName {
  switch (kind) {
    case CrashKind.PANIC:
      return "panic";
    case CrashKind.ASAN:
      return "asan";
    case CrashKind.OOM:
      return "oom";
    case CrashKind.TIMEOUT:
      return "timeout";
    case CrashKind.LEAK:
      return "leak";
    case CrashKind.SLOW_UNIT:
      return "slow_unit";
    case CrashKind.CRASH:
      return "crash";
    default:
      throw new InvalidResponseError(`Unexpected CrashKind value: ${String(kind)}`);
  }
}

function projectVisibility(visibility: ProjectVisibility): "public" | "private" {
  switch (visibility) {
    case ProjectVisibility.PUBLIC:
      return "public";
    case ProjectVisibility.PRIVATE:
      return "private";
    default:
      throw new InvalidResponseError(`Unexpected ProjectVisibility value: ${String(visibility)}`);
  }
}

function projectMode(mode: ProjectMode): "gate" | "shadow" {
  switch (mode) {
    case ProjectMode.GATE:
      return "gate";
    case ProjectMode.SHADOW:
      return "shadow";
    default:
      throw new InvalidResponseError(`Unexpected ProjectMode value: ${String(mode)}`);
  }
}

export function domainProjectHeaderView(project: DomainProject): ProjectHeaderView {
  return {
    id: project.id.toString(),
    publicId: project.publicId,
    slug: project.slug,
    repository: `${project.githubOwner}/${project.githubRepo}`,
    defaultBranch: project.defaultBranch,
    visibility: projectVisibility(project.visibility),
    mode: projectMode(project.mode),
    enabled: project.enabled,
    managedInGit: project.managedInGit,
    configSyncError: project.configSyncError ?? null,
    configSyncErrorAt: iso(project.configSyncErrorAt),
    badgeToken: null,
  };
}

function fuzzMetricsView(metrics: FuzzMetrics | undefined): FuzzMetricsView {
  return {
    crashesFound: metrics?.crashesFound ?? 0,
    executions: optionalNonNegativeBigint(metrics?.executions, "executions"),
    execsPerSec: optionalNonNegativeBigint(metrics?.execsPerSec, "execs_per_sec"),
    coverageEdges: optionalNonNegativeBigint(metrics?.coverageEdges, "coverage_edges"),
    features: optionalNonNegativeBigint(metrics?.features, "features"),
    corpusFiles: optionalNonNegativeBigint(metrics?.corpusFiles, "corpus_files"),
    corpusTotalBytes: optionalNonNegativeBigint(metrics?.corpusTotalBytes, "corpus_total_bytes"),
    peakRssMb: optionalNonNegativeBigint(metrics?.peakRssMb, "peak_rss_mb"),
  };
}

function previousFuzzRunView(previous: PreviousFuzzRun | undefined): PreviousFuzzRunView | null {
  if (previous === undefined) {
    return null;
  }
  return {
    runId: previous.runId.toString(),
    jobId: previous.jobId.toString(),
    state: enumName(JobState, previous.state),
    finishedAt: iso(previous.finishedAt),
    metrics: fuzzMetricsView(previous.metrics),
  };
}

function fuzzJobCrashRefView(crash: FuzzJobCrashRef): FuzzJobCrashRefView {
  return {
    artifactPublicId: crash.artifactPublicId,
    signature: crash.signature,
    kind: crashKindName(crash.kind),
    filename: crash.filename,
    sizeBytes: nonNegativeBigintToNumber(crash.sizeBytes, "size_bytes"),
    sha256Hex: crash.sha256Hex,
    errorSummary: crash.errorSummary ?? null,
    acknowledgedAt: iso(crash.acknowledgedAt),
    createdAt: iso(crash.createdAt),
  };
}

export function fuzzJobSummaryView(summary: FuzzJobSummary): FuzzJobSummaryView {
  return {
    jobId: summary.jobId.toString(),
    jobPublicId: summary.jobPublicId,
    jobName: summary.jobName,
    targetName: summary.targetName,
    state: enumName(JobState, summary.state),
    metrics: fuzzMetricsView(summary.metrics),
    previous: previousFuzzRunView(summary.previous),
    crashes: summary.crashes.map(fuzzJobCrashRefView),
  };
}

function targetLastRunView(lastRun: TargetLastRun | undefined): TargetLastRunView | null {
  if (lastRun === undefined) {
    return null;
  }
  return {
    runId: lastRun.runId.toString(),
    runPublicId: lastRun.runPublicId,
    jobId: lastRun.jobId.toString(),
    jobPublicId: lastRun.jobPublicId,
    headSha: lastRun.headSha,
    state: enumName(JobState, lastRun.state),
    createdAt: iso(lastRun.createdAt),
    startedAt: iso(lastRun.startedAt),
    finishedAt: iso(lastRun.finishedAt),
    metrics: fuzzMetricsView(lastRun.metrics),
    previous: previousFuzzRunView(lastRun.previous),
  };
}

function fuzzTargetSummaryView(summary: FuzzTargetSummary): FuzzTargetSummaryView {
  const target = summary.target;
  if (target === undefined) {
    throw new InvalidResponseError("GetProjectFuzzing target entry missing target metadata");
  }
  return {
    publicId: target.publicId,
    name: target.name,
    enabled: target.enabled,
    cpuMillicores: target.cpuMillicores,
    memoryMib: target.memoryMib,
    defaultDurationSeconds: target.defaultDurationSeconds,
    lastRun: targetLastRunView(summary.lastRun),
  };
}

function crashGroupView(group: CrashGroup): CrashGroupView {
  return {
    signature: group.signature,
    targetName: group.targetName,
    kind: crashKindName(group.kind),
    latestArtifactPublicId: group.latestArtifactPublicId,
    latestRunId: group.latestRunId.toString(),
    latestJobId: group.latestJobId.toString(),
    latestCommitSha: group.latestCommitSha,
    filename: group.filename,
    sizeBytes: nonNegativeBigintToNumber(group.sizeBytes, "size_bytes"),
    sha256Hex: group.sha256Hex,
    errorSummary: group.errorSummary ?? null,
    occurrenceCount: group.occurrenceCount,
    firstSeenAt: iso(group.firstSeenAt),
    lastSeenAt: iso(group.lastSeenAt),
    acknowledgedAt: iso(group.acknowledgedAt),
  };
}

function crashOccurrenceView(item: CrashOccurrence): CrashOccurrenceView {
  return {
    artifactPublicId: item.artifactPublicId,
    runId: item.runId.toString(),
    jobId: item.jobId.toString(),
    commitSha: item.commitSha,
    acknowledgedAt: iso(item.acknowledgedAt),
    createdAt: iso(item.createdAt),
  };
}

function projectHeaderViewWithBadge(
  rawProject: DomainProject,
  restUrl: string | undefined,
): ProjectHeaderView {
  const project = domainProjectHeaderView(rawProject);
  if (project.visibility === "private" && badgeOrigin(restUrl)) {
    project.badgeToken = rawProject.badgeToken ?? null;
  }
  return project;
}

export function projectFuzzingView(
  response: GetProjectFuzzingResponse,
  restUrl: string | undefined,
): ProjectFuzzingView {
  if (response.project === undefined) {
    throw new InvalidResponseError("GetProjectFuzzing returned no project");
  }
  return {
    project: projectHeaderViewWithBadge(response.project, restUrl),
    targets: response.targets.map(fuzzTargetSummaryView),
    unacknowledgedCrashes: response.unacknowledgedCrashes.map(crashGroupView),
    acknowledgedCrashes: response.acknowledgedCrashes.map(crashGroupView),
  };
}

export function projectFuzzingSummaryView(
  response: GetProjectFuzzSummaryResponse,
  restUrl: string | undefined,
): ProjectFuzzingSummaryView {
  if (response.project === undefined) {
    throw new InvalidResponseError("GetProjectFuzzSummary returned no project");
  }
  return {
    project: projectHeaderViewWithBadge(response.project, restUrl),
    fuzzTargetCount: response.fuzzTargetCount,
    unacknowledgedCrashCount: response.unacknowledgedCrashGroupCount,
  };
}

function crashPayloadPreviewView(
  preview: CrashPayloadPreview | undefined,
): CrashPayloadPreviewView | null {
  if (preview === undefined) {
    return null;
  }
  return {
    hexDump: preview.hexDump,
    base64: preview.base64,
    shownBytes: nonNegativeBigintToNumber(preview.shownBytes, "payload_preview.shown_bytes"),
  };
}

export function crashReportView(response: GetCrashReportResponse): CrashReportView {
  if (response.project === undefined) {
    throw new InvalidResponseError("GetCrashReport returned no project");
  }
  if (response.artifact === undefined) {
    throw new InvalidResponseError("GetCrashReport returned no artifact");
  }
  if (
    response.totalOccurrenceCount !== 0 &&
    response.totalOccurrenceCount < response.occurrences.length
  ) {
    throw new InvalidResponseError(
      `GetCrashReport total_occurrence_count (${response.totalOccurrenceCount}) ` +
        `is less than occurrences length (${response.occurrences.length})`,
    );
  }
  return {
    project: domainProjectHeaderView(response.project),
    artifactPublicId: response.artifact.publicId,
    relativePath: response.artifact.relativePath,
    sizeBytes: nonNegativeBigintToNumber(response.artifact.sizeBytes, "artifact.size_bytes"),
    acknowledgedAt: iso(response.artifact.acknowledgedAt),
    createdAt: iso(response.artifact.createdAt),
    runId: response.runId.toString(),
    runPublicId: response.runPublicId,
    jobId: response.jobId.toString(),
    jobPublicId: response.jobPublicId,
    targetName: response.targetName,
    commitSha: response.commitSha,
    commitUrl: response.commitUrl,
    kind: crashKindName(response.kind),
    filename: response.filename,
    sha256Hex: response.sha256Hex,
    signature: response.signature,
    errorSummary: response.errorSummary ?? null,
    stackLines: response.stackLines,
    reproducerCommand: response.reproducerCommand,
    inlineReproducerScript: response.inlineReproducerScript ?? null,
    regressionTest: response.regressionTest,
    payloadPreview: crashPayloadPreviewView(response.payloadPreview),
    groupAcknowledgedAt: iso(response.groupAcknowledgedAt),
    occurrences: response.occurrences.map(crashOccurrenceView),
    totalOccurrenceCount:
      response.totalOccurrenceCount === 0
        ? response.occurrences.length
        : response.totalOccurrenceCount,
  };
}

export async function getRunFuzzSummary(
  runId: bigint,
  sessionToken: string,
): Promise<FuzzJobSummaryView[]> {
  const client = runs();
  const response = await unary(
    client,
    client.getRunFuzzSummary,
    { runId },
    { metadata: authMetadata(sessionToken) },
  );
  return response.jobs.map(fuzzJobSummaryView);
}

export async function getProjectFuzzingBySlug(
  slug: string,
  sessionToken: string,
): Promise<ProjectFuzzingView> {
  const client = runs();
  const response = await unary(
    client,
    client.getProjectFuzzing,
    {
      lookup: { oneofKind: "slug", slug },
    },
    { metadata: authMetadata(sessionToken) },
  );
  return projectFuzzingView(response, env.GARIMPO_REST_URL);
}

export async function getProjectFuzzSummaryBySlug(
  slug: string,
  sessionToken: string,
): Promise<ProjectFuzzingSummaryView> {
  const client = runs();
  const response = await unary(
    client,
    client.getProjectFuzzSummary,
    {
      lookup: { oneofKind: "slug", slug },
    },
    { metadata: authMetadata(sessionToken) },
  );
  return projectFuzzingSummaryView(response, env.GARIMPO_REST_URL);
}

export async function getCrashReport(
  artifactPublicId: string,
  sessionToken: string,
): Promise<CrashReportView> {
  const client = runs();
  const response = await unary(
    client,
    client.getCrashReport,
    { artifactPublicId },
    { metadata: authMetadata(sessionToken) },
  );
  return crashReportView(response);
}

export async function acknowledgeCrashGroup(
  artifactPublicId: string,
  sessionToken: string,
): Promise<void> {
  const client = runs();
  await unary(
    client,
    client.acknowledgeCrash,
    {
      artifactPublicId,
      acknowledgeMatchingSignature: true,
    },
    { metadata: authMetadata(sessionToken) },
  );
}

export type ArtifactPayloadDownload = {
  filename: string;
  content: Uint8Array<ArrayBuffer>;
};

export function fetchArtifactPayload(
  artifactPublicId: string,
  sessionToken: string,
): Promise<ArtifactPayloadDownload> {
  const client = runs();
  const stream = client.getArtifactPayload({ artifactPublicId }, authMetadata(sessionToken), {
    deadline: Date.now() + ARTIFACT_DOWNLOAD_TIMEOUT_MS,
  });
  return new Promise((resolve, reject) => {
    let settled = false;
    let filename: string | null = null;
    const chunks: Uint8Array[] = [];
    let chunkCount = 0;
    let totalBytes = 0;

    const failWith = (error: unknown) => {
      if (settled) {
        return;
      }
      settled = true;
      stream.cancel();
      reject(error);
    };

    stream.on("data", (response: GetArtifactPayloadResponse) => {
      if (settled) {
        return;
      }
      const payload = response.payload;
      if (payload.oneofKind === "artifact") {
        if (filename !== null) {
          failWith(new InvalidResponseError("GetArtifactPayload sent duplicate metadata frame"));
          return;
        }
        const meta = payload.artifact;
        let parsedFilename: string | null = null;
        try {
          const parsed: unknown = JSON.parse(meta.metadataJson);
          if (
            parsed !== null &&
            typeof parsed === "object" &&
            "filename" in parsed &&
            typeof parsed.filename === "string" &&
            parsed.filename.trim().length > 0
          ) {
            parsedFilename = parsed.filename.trim();
          }
        } catch {
          parsedFilename = null;
        }
        filename = parsedFilename ?? meta.relativePath.split("/").pop() ?? "crash-input.bin";
      } else if (payload.oneofKind === "chunk") {
        if (filename === null) {
          failWith(new InvalidResponseError("GetArtifactPayload sent chunk before metadata"));
          return;
        }
        const bytes = payload.chunk;
        if (bytes.byteLength === 0) {
          failWith(new InvalidResponseError("GetArtifactPayload sent empty chunk"));
          return;
        }
        chunkCount += 1;
        if (chunkCount > ARTIFACT_CHUNKS_MAX) {
          failWith(new InvalidResponseError("Artifact payload exceeded maximum chunk count"));
          return;
        }
        totalBytes += bytes.byteLength;
        if (totalBytes > ARTIFACT_PAYLOAD_BYTES_MAX) {
          failWith(new InvalidResponseError("Artifact payload exceeded maximum byte limit"));
          return;
        }
        chunks.push(bytes);
      }
    });

    stream.on("error", (caught: unknown) => {
      failWith(caught);
    });

    stream.on("end", () => {
      if (settled) {
        return;
      }
      settled = true;
      if (filename === null) {
        reject(new InvalidResponseError("GetArtifactPayload stream ended without metadata"));
        return;
      }
      const merged = new Uint8Array(totalBytes);
      let offset = 0;
      for (const chunk of chunks) {
        merged.set(chunk, offset);
        offset += chunk.byteLength;
      }
      resolve({ filename, content: merged });
    });
  });
}
