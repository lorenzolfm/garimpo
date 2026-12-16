import type {
  CrashGroupView,
  CrashOccurrenceView,
  CrashReportView,
  FuzzJobCrashRefView,
  FuzzJobSummaryView,
  FuzzMetricsView,
  FuzzTargetSummaryView,
  PreviousFuzzRunView,
  ProjectFuzzingView,
  ProjectHeaderView,
  TargetLastRunView,
} from "$lib/fuzz";
import type { DomainProject, Target } from "$lib/proto/garimpo/v1/projects";
import type {
  CrashGroup,
  CrashOccurrence,
  FuzzJobCrashRef,
  FuzzJobSummary,
  FuzzMetrics,
  FuzzTargetSummary,
  GetArtifactPayloadResponse,
  GetCrashReportResponse,
  GetProjectFuzzingResponse,
  PreviousFuzzRun,
  TargetLastRun,
} from "$lib/proto/garimpo/v1/runs";
import { JobState, ProjectMode, ProjectVisibility } from "$lib/proto/garimpo/v1/types";
import { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import { InvalidResponseError, projects, runs, unary } from "$lib/server/grpc";

const ARTIFACT_PAYLOAD_BYTES_MAX = 16_777_216;
const ARTIFACT_DOWNLOAD_TIMEOUT_MS = 30_000;

function iso(timestamp: Timestamp | undefined): string | null {
  return timestamp === undefined ? null : Timestamp.toDate(timestamp).toISOString();
}

function enumName(names: object, value: number): string {
  const name: unknown = (names as Record<number, unknown>)[value];
  return typeof name === "string" ? name.toLowerCase() : `unknown(${value})`;
}

function bigintToNumber(value: bigint | undefined): number | null {
  if (value === undefined) {
    return null;
  }
  return Number(value);
}

function projectMode(mode: ProjectMode): "gate" | "shadow" {
  return mode === ProjectMode.SHADOW ? "shadow" : "gate";
}

export function domainProjectHeaderView(project: DomainProject): ProjectHeaderView {
  return {
    id: project.id.toString(),
    publicId: project.publicId,
    slug: project.slug,
    repository: `${project.githubOwner}/${project.githubRepo}`,
    defaultBranch: project.defaultBranch,
    visibility: project.visibility === ProjectVisibility.PRIVATE ? "private" : "public",
    mode: projectMode(project.mode),
    enabled: project.enabled,
    managedInGit: project.managedInGit,
  };
}

function fuzzMetricsView(metrics: FuzzMetrics | undefined): FuzzMetricsView {
  return {
    crashesFound: metrics?.crashesFound ?? 0,
    executions: bigintToNumber(metrics?.executions),
    execsPerSec: bigintToNumber(metrics?.execsPerSec),
    coverageEdges: bigintToNumber(metrics?.coverageEdges),
    features: bigintToNumber(metrics?.features),
    corpusFiles: bigintToNumber(metrics?.corpusFiles),
    corpusTotalBytes: bigintToNumber(metrics?.corpusTotalBytes),
    peakRssMb: bigintToNumber(metrics?.peakRssMb),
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
    kind: crash.kind,
    filename: crash.filename,
    sizeBytes: Number(crash.sizeBytes),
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
    kind: group.kind,
    latestArtifactPublicId: group.latestArtifactPublicId,
    latestRunId: group.latestRunId.toString(),
    latestJobId: group.latestJobId.toString(),
    latestCommitSha: group.latestCommitSha,
    filename: group.filename,
    sizeBytes: Number(group.sizeBytes),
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

export function projectFuzzingView(response: GetProjectFuzzingResponse): ProjectFuzzingView {
  if (response.project === undefined) {
    throw new InvalidResponseError("GetProjectFuzzing returned no project");
  }
  return {
    project: domainProjectHeaderView(response.project),
    targets: response.targets.map(fuzzTargetSummaryView),
    unacknowledgedCrashes: response.unacknowledgedCrashes.map(crashGroupView),
    acknowledgedCrashes: response.acknowledgedCrashes.map(crashGroupView),
  };
}

export function crashReportView(response: GetCrashReportResponse): CrashReportView {
  if (response.project === undefined) {
    throw new InvalidResponseError("GetCrashReport returned no project");
  }
  if (response.artifact === undefined) {
    throw new InvalidResponseError("GetCrashReport returned no artifact");
  }
  return {
    project: domainProjectHeaderView(response.project),
    artifactPublicId: response.artifact.publicId,
    relativePath: response.artifact.relativePath,
    sizeBytes: Number(response.artifact.sizeBytes),
    acknowledgedAt: iso(response.artifact.acknowledgedAt),
    createdAt: iso(response.artifact.createdAt),
    runId: response.runId.toString(),
    runPublicId: response.runPublicId,
    jobId: response.jobId.toString(),
    jobPublicId: response.jobPublicId,
    targetName: response.targetName,
    commitSha: response.commitSha,
    commitUrl: response.commitUrl,
    kind: response.kind,
    filename: response.filename,
    sha256Hex: response.sha256Hex,
    signature: response.signature,
    errorSummary: response.errorSummary ?? null,
    stackLines: response.stackLines,
    hasPayload: response.hasPayload,
    reproducerCommand: response.reproducerCommand,
    inlineReproducerScript: response.inlineReproducerScript ?? null,
    regressionTest: response.regressionTest,
    payloadHexDump: response.payloadHexDump ?? null,
    payloadBase64: response.payloadBase64 ?? null,
    payloadShownBytes: bigintToNumber(response.payloadShownBytes),
    groupAcknowledged: response.groupAcknowledged,
    groupAcknowledgedAt: iso(response.groupAcknowledgedAt),
    occurrences: response.occurrences.map(crashOccurrenceView),
  };
}

export async function getProjectBySlug(
  slug: string,
): Promise<{ project: ProjectHeaderView; targets: Target[] }> {
  const client = projects();
  const response = await unary(client, client.getProject, {
    lookup: { oneofKind: "slug", slug },
  });
  if (response.project === undefined) {
    throw new InvalidResponseError("GetProject returned no project");
  }
  return {
    project: domainProjectHeaderView(response.project),
    targets: response.targets,
  };
}

export async function getRunFuzzSummary(runId: bigint): Promise<FuzzJobSummaryView[]> {
  const client = runs();
  const response = await unary(client, client.getRunFuzzSummary, { runId });
  return response.jobs.map(fuzzJobSummaryView);
}

export async function getProjectFuzzingBySlug(slug: string): Promise<ProjectFuzzingView> {
  const client = runs();
  const response = await unary(client, client.getProjectFuzzing, {
    lookup: { oneofKind: "slug", slug },
  });
  return projectFuzzingView(response);
}

export async function getCrashReport(artifactPublicId: string): Promise<CrashReportView> {
  const client = runs();
  const response = await unary(client, client.getCrashReport, { artifactPublicId });
  return crashReportView(response);
}

export async function acknowledgeCrashGroup(artifactPublicId: string): Promise<void> {
  const client = runs();
  await unary(client, client.acknowledgeCrash, {
    artifactPublicId,
    acknowledgeMatchingSignature: true,
  });
}

export type ArtifactPayloadDownload = {
  filename: string;
  content: Uint8Array;
};

export function fetchArtifactPayload(artifactPublicId: string): Promise<ArtifactPayloadDownload> {
  const client = runs();
  const stream = client.getArtifactPayload(
    { artifactPublicId },
    { deadline: Date.now() + ARTIFACT_DOWNLOAD_TIMEOUT_MS },
  );
  return new Promise((resolve, reject) => {
    let settled = false;
    let filename: string | null = null;
    const chunks: Uint8Array[] = [];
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
        const meta = payload.artifact;
        let parsedFilename: string | null = null;
        try {
          const parsed = JSON.parse(meta.metadataJson) as Record<string, unknown>;
          if (typeof parsed.filename === "string" && parsed.filename.trim().length > 0) {
            parsedFilename = parsed.filename.trim();
          }
        } catch {
          parsedFilename = null;
        }
        filename = parsedFilename ?? meta.relativePath.split("/").pop() ?? "crash-input.bin";
      } else if (payload.oneofKind === "chunk") {
        const bytes = payload.chunk;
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
