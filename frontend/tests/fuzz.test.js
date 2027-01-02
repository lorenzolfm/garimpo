import assert from "node:assert/strict";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { createServer as createHttpServer } from "node:http";
import { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { createTestViteServer } from "./vite-server.js";

const token = "test-admin-token";
const slug = "fuzzdemo";
const artifactId = "019c1234-5678-7abc-8def-0123456789ab";
const artifactIdOlder = "019c1234-5678-7abc-8def-0123456789aa";
const projectPublicId = "019c1234-5678-7abc-8def-aaaaaaaaaaaa";
const targetPublicId = "019c1234-5678-7abc-8def-bbbbbbbbbbbb";
const runPublicId = "019c1234-5678-7abc-8def-cccccccccccc";
const jobPublicId = "019c1234-5678-7abc-8def-dddddddddddd";
const commitSha = "0123456789abcdef0123456789abcdef01234567";
const crashFilename =
  "cbor_reader-01234567-panic-deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef";
const crashBytes = Buffer.from([0xde, 0xad, 0xbe, 0xef, 0x00, 0x42]);
const crashSignature = "cbor_reader-panic-a1b2c3d4e5f60718";

const rpc = new Server();
/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {Record<string, any>} */
let fuzzLib;
/** @type {Record<string, any>} */
let mutantsLib;

let mutationJobs = 1;
/** @type {bigint[]} */
let reportRequests = [];
let acknowledged = false;
let mockTotalOccurrenceCount = 2;
let getProjectFuzzingCalls = 0;
let getProjectFuzzSummaryCalls = 0;
/** @type {string | undefined} */
let mockConfigSyncError = undefined;
/** @type {{ seconds: bigint; nanos: number } | undefined} */
let mockConfigSyncErrorAt = undefined;
/** @type {any[]} */
let mockFuzzSchedules = [];
let failListSchedules = false;
let failGetProject = false;
/** @type {{ artifactPublicId: string; acknowledgeMatchingSignature: boolean }[]} */
let acknowledgeCalls = [];

/**
 * @param {import("@protobuf-ts/runtime-rpc").ServiceType} service
 * @param {Record<string, (call: any, reply?: any) => any>} handlers
 */
function register(service, handlers) {
  /** @type {import("@grpc/grpc-js").ServiceDefinition} */
  const definition = {};
  /** @type {import("@grpc/grpc-js").UntypedServiceImplementation} */
  const implementation = {};
  for (const method of service.methods) {
    const handle = handlers[method.name];
    if (!handle) continue;
    const responseStream = method.serverStreaming === true;
    Object.assign(definition, {
      [method.name]: {
        path: `/${service.typeName}/${method.name}`,
        requestStream: false,
        responseStream,
        requestDeserialize: (/** @type {Buffer} */ data) => method.I.fromBinary(data),
        responseSerialize: (/** @type {object} */ data) => Buffer.from(method.O.toBinary(data)),
      },
    });
    if (responseStream) {
      Object.assign(implementation, {
        [method.name]: (/** @type {any} */ call) => {
          try {
            handle(call);
          } catch (error) {
            call.emit("error", error);
          }
        },
      });
    } else {
      Object.assign(implementation, {
        [method.name]: (/** @type {any} */ call, /** @type {any} */ reply) => {
          try {
            reply(null, handle(call));
          } catch (error) {
            reply(/** @type {Error} */ (error));
          }
        },
      });
    }
  }
  rpc.addService(definition, implementation);
}

function sampleProject() {
  return {
    id: 7n,
    publicId: projectPublicId,
    slug,
    githubOwner: "lorenzolfm",
    githubRepo: "fuzzdemo",
    githubRepoId: 90256n,
    installationId: 42n,
    defaultBranch: "main",
    visibility: 2,
    trustedAuthorsOnly: false,
    trustedAuthors: [],
    allowForks: false,
    defaultLabels: ["builder"],
    enabled: true,
    createdAt: { seconds: 1_700_000_000n, nanos: 0 },
    updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
    managedInGit: true,
    mode: 1,
    configSyncError: mockConfigSyncError,
    configSyncErrorAt: mockConfigSyncErrorAt,
  };
}

function sampleCrashGroup() {
  return {
    signature: crashSignature,
    targetName: "cbor_reader",
    kind: 1,
    latestArtifactPublicId: artifactId,
    latestRunId: 42n,
    latestJobId: 102n,
    latestCommitSha: commitSha,
    filename: crashFilename,
    sizeBytes: BigInt(crashBytes.byteLength),
    sha256Hex: "deadbeef".repeat(8),
    errorSummary: "thread '<unnamed>' panicked at src/cbor.rs:42:9: index out of bounds",
    occurrenceCount: 2,
    firstSeenAt: { seconds: 1_700_000_000n, nanos: 0 },
    lastSeenAt: { seconds: 1_700_086_400n, nanos: 0 },
    acknowledgedAt: acknowledged ? { seconds: 1_700_090_000n, nanos: 0 } : undefined,
  };
}

before(async () => {
  const port = await new Promise((resolve, reject) => {
    rpc.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, bound) => {
      if (error) reject(error);
      else resolve(bound);
    });
  });
  process.env.GARIMPO_GRPC_URL = process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${port}`;
  vite = await createTestViteServer();
  fuzzLib = await vite.ssrLoadModule("/src/lib/fuzz.ts");
  const { AdminService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const { ControlService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
  const { RunsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/runs.ts");
  const { SchedulesService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/schedules.ts");

  const { ProjectsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/projects.ts");
  register(ProjectsService, {
    GetProject: () => {
      if (failGetProject) {
        throw Object.assign(new Error("project unavailable"), { code: status.UNAVAILABLE });
      }
      return {
        project: sampleProject(),
        targets: [
          {
            publicId: targetPublicId,
            projectPublicId,
            name: "elo-mutants",
            kind: 5,
            cpuMillicores: 8000,
            memoryMib: 4096,
            defaultDurationSeconds: 3600,
            enabled: true,
            admissibility: { status: 2, reason: "Mutation exceeds the 2000m CPU limit" },
          },
        ],
      };
    },
  });

  register(AdminService, {
    WhoAmI: ({ metadata }) => {
      assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
      return { publicId: "admin" };
    },
  });

  register(ControlService, {
    ListProjects: () => ({
      projects: [
        {
          id: 7n,
          slug,
          githubOwner: "lorenzolfm",
          githubRepo: "fuzzdemo",
          githubRepoId: 90256n,
          installationId: 42n,
          visibility: 2,
          trustPolicy: { trustedAuthorsOnly: false, trustedAuthors: [], allowForks: false },
          defaultLabels: ["builder"],
          enabled: true,
          createdAt: { seconds: 1_700_000_000n, nanos: 0 },
          updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
          managedInGit: true,
          mode: 1,
        },
      ],
    }),
    ListWorkers: () => ({ workers: [] }),
    ListRuns: () => ({ runs: [] }),
    GetRun: ({ request }) => {
      if (request.runId !== 42n && request.runId !== 43n) {
        throw Object.assign(new Error("run not found"), { code: status.NOT_FOUND });
      }
      return {
        run: {
          id: request.runId,
          projectId: 7n,
          triggerEvent: 4,
          priority: 2,
          priorityReason: 9,
          refName: "refs/heads/main",
          headSha: commitSha,
          actor: "garimpo",
          state: request.runId === 43n ? 3 : 4,
          failureCause: 0,
          version: 2n,
          annotationsVersion: 0n,
          inputs: {},
          createdAt: { seconds: 1_700_086_000n, nanos: 0 },
          startedAt: { seconds: 1_700_086_010n, nanos: 0 },
          finishedAt: { seconds: 1_700_086_400n, nanos: 0 },
          updatedAt: { seconds: 1_700_086_400n, nanos: 0 },
        },
        jobIdsWaitingForDeployWorker: [],
        mcpActions: [
          { tool: "rerun_job", tokenName: "repair", at: { seconds: 1_700_086_405n, nanos: 0 } },
        ],
        annotations: [],
        jobs: [
          {
            id: request.runId === 43n ? 103n : 102n,
            runId: request.runId,
            name: request.runId === 43n ? "mutation:elo-mutants" : "fuzz:cbor_reader",
            kind: request.runId === 43n ? 5 : 4,
            dependsOn: [],
            requiredArch: 1,
            requiredLabels: ["builder"],
            specJson: "{}",
            state: request.runId === 43n ? 11 : 10,
            earlierAttempts: [],
            failureCause: 0,
            attempt: 1,
            maxAttempts: 1,
            leaseId: 1n,
            exitCode: 77,
            createdAt: { seconds: 1_700_086_000n, nanos: 0 },
            startedAt: { seconds: 1_700_086_010n, nanos: 0 },
            finishedAt: { seconds: 1_700_086_400n, nanos: 0 },
            updatedAt: { seconds: 1_700_086_400n, nanos: 0 },
            publicId: jobPublicId,
            lostOnWorkers: [],
            lostLeaseTerminal: false,
          },
        ],
      };
    },
  });

  register(SchedulesService, {
    ListCiSchedules: () => ({ schedules: [] }),
    ListSchedules: ({ request }) => {
      if (failListSchedules) {
        throw Object.assign(new Error("schedules unavailable"), { code: status.UNAVAILABLE });
      }
      assert.equal(request.projectPublicId, projectPublicId);
      return {
        schedules: [
          {
            publicId: "01950000-0000-7000-8000-000000000777",
            projectPublicId,
            projectSlug: slug,
            kind: 2,
            capacityUnit: "builder-1",
            daysOfWeek: {
              monday: true,
              tuesday: true,
              wednesday: true,
              thursday: true,
              friday: true,
              saturday: true,
              sunday: true,
            },
            startMinuteOfDay: 120,
            timeZone: "UTC",
            durationSeconds: 7200,
            enabled: true,
            createdAt: { seconds: 1_700_000_000n, nanos: 0 },
            updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
            shardCount: 7,
            nextShard: 4,
            shardCoverage: {
              shardCount: 7,
              nextShard: 4,
              recentSlotsCount: 5,
              coveredShards: [0, 1, 2, 3, 6],
            },
          },
          ...mockFuzzSchedules,
        ],
      };
    },
  });

  register(RunsService, {
    ListMutationJobs: ({ request }) => {
      assert.ok(request.scope.projectId === 7n || request.scope.runId === 43n);
      return {
        jobs: Array.from({ length: mutationJobs }, (_, index) => ({
          jobId: 103n + BigInt(index),
          runId: 43n,
          target: `elo-mutants-${index}`,
          state: 11,
          shardIndex: 3,
          shardCount: 7,
        })),
      };
    },
    GetMutationReport: ({ request }) => {
      reportRequests.push(request.jobId);
      const isFirstPage = request.offset === 0;
      const primarySurvivor = {
        file: "src/lib.rs",
        line: isFirstPage ? 17 : 22,
        column: 3,
        functionName: "add",
        replacement: "-",
        diff: "-a+b\n+a-b <script>alert(1)</script>",
        newlyMissed: isFirstPage,
        package: "elo",
        kind: "BinaryOperator",
        excludeRe: `^src/lib\\.rs:${isFirstPage ? 17 : 22}:3:`,
        mutantsTomlSnippet: `exclude_re = [\n  '^src/lib\\.rs:${isFirstPage ? 17 : 22}:3:',\n]`,
      };
      const cosmeticSurvivor = {
        file: "src/error.rs",
        line: 9,
        column: 5,
        functionName: "<impl std::fmt::Display for Error>::fmt",
        replacement: "Ok(Default::default())",
        diff: '-write!(f, "boom")\n+Ok(Default::default())',
        newlyMissed: false,
        package: "elo",
        kind: "FnValue",
        cosmeticReason: "Display / Debug formatting",
        excludeRe: "^src/error\\.rs:9:5:",
        mutantsTomlSnippet: "exclude_re = [\n  '^src/error\\.rs:9:5:',\n]",
      };
      return {
        caught: 12n,
        missed: 2n,
        timeout: 1n,
        unviable: 3n,
        total: 29n,
        previousRunId: 41n,
        newlyMissed: 1n,
        nextOffset: isFirstPage ? 1 : undefined,
        survivors: [primarySurvivor],
        actionableSurvivors: isFirstPage ? 1n : 0n,
        cosmeticSurvivors: isFirstPage ? 1n : 0n,
        actionableClusters: isFirstPage
          ? [
              {
                package: "elo",
                file: "src/lib.rs",
                functionName: "add",
                survivorCount: 1,
                newlyMissedCount: 1,
                priorityTier: 3,
                priorityScore: 28,
                cosmetic: false,
                cosmeticReasons: [],
                mutantKinds: [{ kind: "BinaryOperator", count: 1 }],
                sampleDiffs: [primarySurvivor.diff],
                exclusion: {
                  excludeRe: "src/lib\\.rs:.*add",
                  mutantsTomlSnippet: "exclude_re = [\n  'src/lib\\.rs:.*add',\n]",
                  skipAttributeSnippet: "#[mutants::skip]",
                },
                mutants: [primarySurvivor],
              },
            ]
          : [],
        cosmeticClusters: isFirstPage
          ? [
              {
                package: "elo",
                file: "src/error.rs",
                functionName: "<impl std::fmt::Display for Error>::fmt",
                survivorCount: 1,
                newlyMissedCount: 0,
                priorityTier: 1,
                priorityScore: 3,
                cosmetic: true,
                cosmeticReasons: ["Display / Debug formatting"],
                mutantKinds: [{ kind: "FnValue", count: 1 }],
                sampleDiffs: [cosmeticSurvivor.diff],
                exclusion: {
                  excludeRe: "src/error\\.rs:.*<impl std::fmt::Display for Error>::fmt",
                  mutantsTomlSnippet: [
                    "exclude_re = [",
                    "  'src/error\\.rs:.*<impl std::fmt::Display for Error>::fmt',",
                    "]",
                  ].join("\n"),
                  skipAttributeSnippet: "#[mutants::skip]",
                },
                mutants: [cosmeticSurvivor],
              },
            ]
          : [],
      };
    },
    GetRunFuzzSummary: ({ request }) => {
      if (request.runId !== 42n) {
        return { jobs: [] };
      }
      return {
        jobs: [
          {
            jobId: 102n,
            jobPublicId,
            jobName: "fuzz:cbor_reader",
            targetName: "cbor_reader",
            state: 10,
            metrics: {
              crashesFound: 1,
              executions: 2500n,
              execsPerSec: 625n,
              coverageEdges: 55n,
              features: 110n,
              corpusFiles: 12n,
              corpusTotalBytes: 2048n,
              peakRssMb: 72n,
            },
            previous: {
              runId: 41n,
              jobId: 101n,
              state: 4,
              finishedAt: { seconds: 1_700_000_400n, nanos: 0 },
              metrics: {
                crashesFound: 0,
                executions: 1000n,
                execsPerSec: 500n,
                coverageEdges: 40n,
                features: 80n,
                corpusFiles: 10n,
                corpusTotalBytes: 1024n,
                peakRssMb: 64n,
              },
            },
            crashes: [
              {
                artifactPublicId: artifactId,
                signature: crashSignature,
                kind: 1,
                filename: crashFilename,
                sizeBytes: BigInt(crashBytes.byteLength),
                sha256Hex: "deadbeef".repeat(8),
                errorSummary: "panicked at src/cbor.rs:42:9",
                acknowledgedAt: acknowledged ? { seconds: 1_700_090_000n, nanos: 0 } : undefined,
                createdAt: { seconds: 1_700_086_400n, nanos: 0 },
              },
            ],
          },
        ],
      };
    },

    GetProjectFuzzing: ({ request }) => {
      getProjectFuzzingCalls += 1;
      if (request.lookup.oneofKind !== "slug" || request.lookup.slug !== slug) {
        throw Object.assign(new Error("project not found"), { code: status.NOT_FOUND });
      }
      const group = sampleCrashGroup();
      return {
        project: sampleProject(),
        targets: [
          {
            target: {
              publicId: targetPublicId,
              projectPublicId,
              name: "cbor_reader",
              kind: 4,
              cpuMillicores: 1500,
              memoryMib: 2048,
              defaultDurationSeconds: 1800,
              admissibility: { status: 2, reason: "Fuzz exceeds the 1536 MiB limit" },
              enabled: true,
              createdAt: { seconds: 1_700_000_000n, nanos: 0 },
              updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
            },
            lastRun: {
              runId: 42n,
              runPublicId,
              jobId: 102n,
              jobPublicId,
              headSha: commitSha,
              state: 10,
              createdAt: { seconds: 1_700_086_000n, nanos: 0 },
              startedAt: { seconds: 1_700_086_010n, nanos: 0 },
              finishedAt: { seconds: 1_700_086_400n, nanos: 0 },
              metrics: {
                crashesFound: 1,
                executions: 2500n,
                execsPerSec: 625n,
                coverageEdges: 55n,
                features: 110n,
                corpusFiles: 12n,
                corpusTotalBytes: 2048n,
                peakRssMb: 72n,
              },
              previous: {
                runId: 41n,
                jobId: 101n,
                state: 4,
                finishedAt: { seconds: 1_700_000_400n, nanos: 0 },
                metrics: {
                  crashesFound: 0,
                  executions: 1000n,
                  execsPerSec: 500n,
                  coverageEdges: 40n,
                  features: 80n,
                  corpusFiles: 10n,
                  corpusTotalBytes: 1024n,
                  peakRssMb: 64n,
                },
              },
            },
          },
        ],
        unacknowledgedCrashes: acknowledged ? [] : [group],
        acknowledgedCrashes: acknowledged ? [group] : [],
      };
    },

    GetProjectFuzzSummary: ({ request }) => {
      getProjectFuzzSummaryCalls += 1;
      if (request.lookup.oneofKind !== "slug" || request.lookup.slug !== slug) {
        throw Object.assign(new Error("project not found"), { code: status.NOT_FOUND });
      }
      return {
        project: sampleProject(),
        fuzzTargetCount: 1,
        unacknowledgedCrashGroupCount: acknowledged ? 0 : 1,
      };
    },

    GetCrashReport: ({ request }) => {
      if (request.artifactPublicId !== artifactId) {
        throw Object.assign(new Error("crash not found"), { code: status.NOT_FOUND });
      }
      return {
        project: sampleProject(),
        artifact: {
          publicId: artifactId,
          jobPublicId,
          kind: 1,
          relativePath: `projects/fuzzdemo/crashes/r2/${crashFilename}`,
          sizeBytes: BigInt(crashBytes.byteLength),
          sha256: new Uint8Array(32).fill(0xaa),
          metadataJson: JSON.stringify({ filename: crashFilename }),
          acknowledgedAt: acknowledged ? { seconds: 1_700_090_000n, nanos: 0 } : undefined,
          createdAt: { seconds: 1_700_086_400n, nanos: 0 },
        },
        runId: 42n,
        runPublicId,
        jobId: 102n,
        jobPublicId,
        targetName: "cbor_reader",
        commitSha,
        commitUrl: `https://github.com/lorenzolfm/fuzzdemo/commit/${commitSha}`,
        kind: 1,
        filename: crashFilename,
        sha256Hex: "deadbeef".repeat(8),
        signature: crashSignature,
        errorSummary: "thread '<unnamed>' panicked at src/cbor.rs:42:9: index out of bounds",
        stackLines: [
          "thread '<unnamed>' panicked at src/cbor.rs:42:9: index out of bounds",
          "0: fuzzdemo::cbor::decode_header (at ./src/cbor.rs:42:9)",
        ],
        reproducerCommand: `cargo fuzz run 'cbor_reader' '${crashFilename}'`,
        inlineReproducerScript:
          `printf '%s' '3q2+7wBC' | base64 -d > '${crashFilename}' && ` +
          `cargo fuzz run 'cbor_reader' '${crashFilename}'`,
        regressionTest:
          "#[test]\nfn regression_cbor_reader_panic_deadbeefdead() {\n" +
          '    let input: &[u8] = b"\\xde\\xad\\xbe\\xef\\x00B";\n' +
          "    cbor_reader(input);\n}\n",
        payloadPreview: {
          hexDump: "00000000: de ad be ef 00 42  |.....B|",
          base64: "3q2+7wBC",
          shownBytes: 6n,
        },
        groupAcknowledgedAt: acknowledged ? { seconds: 1_700_090_000n, nanos: 0 } : undefined,
        occurrences: [
          {
            artifactPublicId: artifactId,
            runId: 42n,
            jobId: 102n,
            commitSha,
            acknowledgedAt: acknowledged ? { seconds: 1_700_090_000n, nanos: 0 } : undefined,
            createdAt: { seconds: 1_700_086_400n, nanos: 0 },
          },
          {
            artifactPublicId: artifactIdOlder,
            runId: 41n,
            jobId: 101n,
            commitSha,
            acknowledgedAt: acknowledged ? { seconds: 1_700_090_000n, nanos: 0 } : undefined,
            createdAt: { seconds: 1_700_000_000n, nanos: 0 },
          },
        ],
        totalOccurrenceCount: mockTotalOccurrenceCount,
      };
    },

    AcknowledgeCrash: ({ request }) => {
      acknowledgeCalls.push({
        artifactPublicId: request.artifactPublicId,
        acknowledgeMatchingSignature: request.acknowledgeMatchingSignature,
      });
      acknowledged = true;
      return {
        artifact: {
          publicId: request.artifactPublicId,
          jobPublicId,
          kind: 1,
          relativePath: `projects/fuzzdemo/crashes/r2/${crashFilename}`,
          sizeBytes: BigInt(crashBytes.byteLength),
          sha256: new Uint8Array(32).fill(0xaa),
          metadataJson: "{}",
          acknowledgedAt: { seconds: 1_700_090_000n, nanos: 0 },
          createdAt: { seconds: 1_700_086_400n, nanos: 0 },
        },
      };
    },

    GetArtifactPayload: (call) => {
      assert.deepEqual(call.metadata.get("authorization"), [`Bearer ${token}`]);
      if (call.request.artifactPublicId !== artifactId) {
        call.emit("error", Object.assign(new Error("not found"), { code: status.NOT_FOUND }));
        return;
      }
      call.write({
        payload: {
          oneofKind: "artifact",
          artifact: {
            publicId: artifactId,
            jobPublicId,
            kind: 1,
            relativePath: `projects/fuzzdemo/crashes/r2/${crashFilename}`,
            sizeBytes: BigInt(crashBytes.byteLength),
            sha256: new Uint8Array(32).fill(0xaa),
            metadataJson: JSON.stringify({ filename: crashFilename }),
            createdAt: { seconds: 1_700_086_400n, nanos: 0 },
          },
        },
      });
      call.write({
        payload: {
          oneofKind: "chunk",
          chunk: crashBytes.subarray(0, 3),
        },
      });
      call.write({
        payload: {
          oneofKind: "chunk",
          chunk: crashBytes.subarray(3),
        },
      });
      call.end();
    },
  });

  http = createHttpServer(vite.middlewares);
  mutantsLib = await vite.ssrLoadModule("/src/lib/mutants.ts");
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const address = /** @type {import("node:net").AddressInfo} */ (http.address());
  origin = `http://127.0.0.1:${address.port}`;
});

beforeEach(() => {
  failGetProject = false;
  mutationJobs = 1;
  reportRequests = [];
  acknowledged = false;
  mockTotalOccurrenceCount = 2;
  getProjectFuzzingCalls = 0;
  getProjectFuzzSummaryCalls = 0;
  acknowledgeCalls = [];
});

after(async () => {
  http?.closeAllConnections();
  http?.close();
  await vite?.close();
  rpc.forceShutdown();
});

/** @param {string} path @param {Record<string, string>} [form] */
function visit(path, form) {
  return fetch(origin + path, {
    method: form ? "POST" : "GET",
    body: form && new URLSearchParams(form),
    redirect: "manual",
    headers: { origin, accept: "text/html", cookie: `garimpo_session=${token}` },
  });
}

describe("crash acknowledgement results", () => {
  it("refreshes success once and keeps the filtered URL on both success and failure", async () => {
    for (const type of ["success", "failure"]) {
      /** @type {string[]} */
      const calls = [];
      await fuzzLib.applyCrashAcknowledgement({
        result: { type },
        isCurrent: () => true,
        refreshAll: async () => {
          calls.push("refresh");
        },
        update: async (/** @type {unknown} */ options) => {
          assert.deepEqual(options, { navigate: false, refreshAll: false });
          calls.push("update");
        },
        finish: () => calls.push("finish"),
      });
      const expected = type === "success" ? ["refresh", "update", "finish"] : ["update", "finish"];
      assert.deepEqual(calls, expected);
    }
  });

  it("ignores navigation during the request or its refresh", async () => {
    let current = true;
    let refreshes = 0;
    const submission = {
      result: { type: "success" },
      isCurrent: () => current,
      refreshAll: async () => {
        refreshes += 1;
        current = false;
      },
      update: () => assert.fail("stale result would replace the destination form"),
      finish: () => assert.fail("stale result would reset a newer confirmation"),
    };
    await fuzzLib.applyCrashAcknowledgement(submission);
    assert.equal(refreshes, 1);
    await fuzzLib.applyCrashAcknowledgement(submission);
    assert.equal(refreshes, 1);
  });

  it("releases the submission guard if refreshing the crash list fails", async () => {
    let pending = true;
    await assert.rejects(
      fuzzLib.applyCrashAcknowledgement({
        result: { type: "success" },
        isCurrent: () => true,
        refreshAll: async () => {
          throw new Error("refresh failed");
        },
        update: () => assert.fail("cannot show success before the refresh completes"),
        finish: () => {
          pending = false;
        },
      }),
      /refresh failed/,
    );
    assert.equal(pending, false);
  });
});

describe("fuzzing pure helpers", () => {
  it("classifies every crash kind for badges and rejects unknown kinds", () => {
    assert.equal(fuzzLib.crashKindStatusTone("panic"), "error");
    assert.equal(fuzzLib.crashKindStatusTone("asan"), "error");
    assert.equal(fuzzLib.crashKindStatusTone("crash"), "error");
    assert.equal(fuzzLib.crashKindStatusTone("oom"), "warning");
    assert.equal(fuzzLib.crashKindStatusTone("timeout"), "warning");
    assert.equal(fuzzLib.crashKindStatusTone("leak"), "warning");
    assert.equal(fuzzLib.crashKindStatusTone("slow_unit"), "info");
    assert.throws(() => fuzzLib.crashKindStatusTone("unknown"), /CrashKindName/);
  });

  it("formats byte sizes, counts, deltas, and download filenames safely", () => {
    assert.equal(fuzzLib.parseCrashFilterTab(null), "unacknowledged");
    assert.equal(fuzzLib.parseCrashFilterTab("acknowledged"), "acknowledged");
    assert.equal(fuzzLib.parseCrashFilterTab("other"), "unacknowledged");

    assert.equal(fuzzLib.formatBytes(0), "0 B");
    assert.equal(fuzzLib.formatBytes(2048), "2.0 KiB");
    assert.equal(fuzzLib.formatCompactCount(2500), "2,500");
    assert.equal(fuzzLib.formatCompactCount(2_500_000), "2.50M");

    assert.deepEqual(fuzzLib.formatMetricDelta(55, 40, "count"), {
      text: "+15",
      tone: "positive",
    });
    assert.deepEqual(fuzzLib.formatMetricDelta(1, 0, "crashes"), {
      text: "+1",
      tone: "negative",
    });
    assert.deepEqual(fuzzLib.formatMetricDelta(0, 2, "crashes"), {
      text: "−2",
      tone: "positive",
    });
    assert.deepEqual(fuzzLib.formatMetricDelta(10, 10, "count"), {
      text: "no change",
      tone: "neutral",
    });
    assert.deepEqual(fuzzLib.formatMetricDelta(10, 10, "files"), {
      text: "no change",
      tone: "neutral",
    });
    assert.deepEqual(fuzzLib.formatMetricDelta(11, 10, "files"), {
      text: "+1 file",
      tone: "positive",
    });
    assert.deepEqual(fuzzLib.formatMetricDelta(12, 10, "files"), {
      text: "+2 files",
      tone: "positive",
    });

    assert.equal(fuzzLib.sanitizeDownloadFilename(crashFilename), crashFilename);
    assert.equal(fuzzLib.sanitizeDownloadFilename('../bad";name\r\n.bin'), "bad__name__.bin");
    assert.equal(fuzzLib.sanitizeDownloadFilename(".."), "crash-input.bin");

    assert.equal(fuzzLib.deltaToneClass("positive"), "text-status-ok-text");
    assert.equal(fuzzLib.deltaToneClass("negative"), "text-status-error-text");
    assert.equal(fuzzLib.deltaToneClass("neutral"), "text-fg-muted");

    assert.equal(
      fuzzLib.crashKindTone("panic"),
      "border-status-error-border bg-status-error-bg text-status-error-text",
    );
    assert.equal(
      fuzzLib.crashKindTone("oom"),
      "border-status-warning-border bg-status-warning-bg text-status-warning-text",
    );
    assert.equal(
      fuzzLib.crashKindTone("slow_unit"),
      "border-status-info-border bg-status-info-bg text-status-info-text",
    );

    assert.equal(fuzzLib.acknowledgeConfirmPrompt(1), "Acknowledge this occurrence?");
    assert.equal(fuzzLib.acknowledgeConfirmPrompt(4), "Acknowledge all 4 occurrences?");

    const sampleCrashes = [
      { signature: "s1", targetName: "parse_manifest", kind: "panic" },
      { signature: "s2", targetName: "parse_manifest", kind: "oom" },
      { signature: "s3", targetName: "eval_nix_expr", kind: "timeout" },
    ];
    assert.deepEqual(fuzzLib.collectCrashTargets(sampleCrashes, [{ name: "decode_wire_frame" }]), [
      "decode_wire_frame",
      "eval_nix_expr",
      "parse_manifest",
    ]);
    assert.deepEqual(fuzzLib.collectCrashKinds(sampleCrashes), ["oom", "panic", "timeout"]);
    assert.equal(fuzzLib.filterCrashGroups(sampleCrashes, "", "").length, 3);
    assert.deepEqual(
      fuzzLib
        .filterCrashGroups(sampleCrashes, "parse_manifest", "")
        .map((/** @type {any} */ c) => c.signature),
      ["s1", "s2"],
    );
    assert.deepEqual(
      fuzzLib
        .filterCrashGroups(sampleCrashes, "parse_manifest", "oom")
        .map((/** @type {any} */ c) => c.signature),
      ["s2"],
    );
    assert.deepEqual(fuzzLib.filterCrashGroups(sampleCrashes, "decode_wire_frame", ""), []);
  });

  it("formats target resources and parses/builds fuzzing filter URLs", () => {
    assert.equal(fuzzLib.formatTargetCpu(1500), "1.5 CPU");
    assert.equal(fuzzLib.formatTargetCpu(1000), "1 CPU");
    assert.equal(fuzzLib.formatTargetCpu(250), "0.25 CPU");
    assert.equal(fuzzLib.formatTargetCpu(-0), "0 CPU");
    assert.equal(fuzzLib.formatTargetCpu(null), "—");
    assert.equal(fuzzLib.formatTargetCpu(-1), "—");

    assert.equal(fuzzLib.formatTargetMemory(2048), "2 GiB");
    assert.equal(fuzzLib.formatTargetMemory(1536), "1.5 GiB");
    assert.equal(fuzzLib.formatTargetMemory(1025), "1 GiB");
    assert.equal(fuzzLib.formatTargetMemory(1023.6), "1 GiB");
    assert.equal(fuzzLib.formatTargetMemory(512), "512 MiB");
    assert.equal(fuzzLib.formatTargetMemory(-0), "0 MiB");
    assert.equal(fuzzLib.formatTargetMemory(null), "—");
    assert.equal(fuzzLib.formatTargetMemory(-1), "—");

    assert.equal(
      fuzzLib.formatTargetResources({
        cpuMillicores: 1500,
        memoryMib: 2048,
        defaultDurationSeconds: 1800,
      }),
      "1.5 CPU · 2 GiB · 30m",
    );

    assert.deepEqual(
      fuzzLib.parseCrashListFilters(new URLSearchParams("target=%20cbor_reader%20&kind=PANIC")),
      { target: "cbor_reader", kind: "panic" },
    );
    assert.deepEqual(fuzzLib.parseCrashListFilters(new URLSearchParams("")), {
      target: "",
      kind: "",
    });

    assert.equal(
      fuzzLib.buildFuzzingHref("fuzzdemo", {
        crashes: "acknowledged",
        target: "cbor_reader",
        kind: "PANIC",
      }),
      "/projects/fuzzdemo/fuzzing?crashes=acknowledged&target=cbor_reader&kind=panic",
    );
    assert.equal(
      fuzzLib.buildFuzzingHref("fuzzdemo", { crashes: "unacknowledged", target: " ", kind: "" }),
      "/projects/fuzzdemo/fuzzing?crashes=unacknowledged",
    );
    assert.throws(() => fuzzLib.buildFuzzingHref("../admin"), /invalid project slug/);
    assert.throws(() => fuzzLib.buildFuzzingHref("bad/slug"), /invalid project slug/);
    assert.throws(() => fuzzLib.buildFuzzingHref(""), /invalid project slug/);

    const updatedUrl = fuzzLib.buildFuzzingFilterUrl(
      new URL("https://ci.example/projects/fuzzdemo/fuzzing?crashes=acknowledged&kind=oom"),
      { target: "cbor_reader", kind: "" },
    );
    assert.equal(
      updatedUrl.href,
      "https://ci.example/projects/fuzzdemo/fuzzing?crashes=acknowledged&target=cbor_reader",
    );

    assert.equal(
      fuzzLib.shouldDismissAcknowledgeConfirmOnEscape({
        ackState: "confirming",
        key: "Escape",
        isComposing: false,
        defaultPrevented: false,
        externalDialogOpen: false,
      }),
      true,
    );
    assert.equal(
      fuzzLib.shouldDismissAcknowledgeConfirmOnEscape({
        ackState: "submitting",
        key: "Escape",
        isComposing: false,
        defaultPrevented: false,
        externalDialogOpen: false,
      }),
      false,
    );
    assert.equal(
      fuzzLib.shouldDismissAcknowledgeConfirmOnEscape({
        ackState: "idle",
        key: "Escape",
        isComposing: false,
        defaultPrevented: false,
        externalDialogOpen: false,
      }),
      false,
    );
    assert.equal(
      fuzzLib.shouldDismissAcknowledgeConfirmOnEscape({
        ackState: "confirming",
        key: "Escape",
        isComposing: true,
        defaultPrevented: false,
        externalDialogOpen: false,
      }),
      false,
    );
    assert.equal(
      fuzzLib.shouldDismissAcknowledgeConfirmOnEscape({
        ackState: "confirming",
        key: "Escape",
        isComposing: false,
        defaultPrevented: true,
        externalDialogOpen: false,
      }),
      false,
    );
    assert.equal(
      fuzzLib.shouldDismissAcknowledgeConfirmOnEscape({
        ackState: "confirming",
        key: "Escape",
        isComposing: false,
        defaultPrevented: false,
        externalDialogOpen: true,
      }),
      false,
    );
    assert.equal(
      fuzzLib.shouldDismissAcknowledgeConfirmOnEscape({
        ackState: "confirming",
        key: "Enter",
        isComposing: false,
        defaultPrevented: false,
        externalDialogOpen: false,
      }),
      false,
    );
  });
});

describe("mutation results UI", () => {
  it("distinguishes unavailable targets from an empty project and keeps reports", async () => {
    failGetProject = true;
    const response = await visit(`/projects/${slug}/mutants`);
    assert.equal(response.status, 200);
    const html = await response.text();
    assert.match(html, /Could not load mutation targets/);
    assert.match(html, /shard 3\/7/);
  });

  it("bounds report downloads and follows links to later targets", async () => {
    mutationJobs = 5;
    const path = `/projects/${slug}/mutants`;
    const first = await visit(path);
    assert.match(await first.text(), /mutants=107#mutants-107/);
    assert.deepEqual(reportRequests, [103n, 104n, 105n, 106n]);
    reportRequests = [];
    const last = await visit(`${path}?mutants=107`);
    assert.match(await last.text(), /src\/lib.rs:17:3/);
    assert.deepEqual(reportRequests, [107n]);
  });

  it("renders partial progress, comparisons and escaped diffs on both pages", async () => {
    for (const path of ["/runs/43", `/projects/${slug}/mutants`]) {
      const response = await visit(path);
      const html = await response.text();
      assert.equal(response.status, 200);
      assert.match(html, /Incomplete/);
      assert.match(html, /shard 3\/7/);
      if (path.endsWith("/mutants")) {
        assert.match(html, /Mutation shard rotation/);
        assert.match(html, /not admissible/);
        assert.match(html, /Mutation exceeds the 2000m CPU limit/);
        assert.match(html, /5\/7 shards in last 5 slots/);
        assert.match(html, /next shard 4\/7/);
      }
      assert.match(html, /18 \/ 29 tested/);
      assert.match(html, /1 new since run #41/);
      assert.match(html, /1 actionable · 1 likely cosmetic/);
      assert.match(html, /Security/);
      assert.match(html, /src\/lib\.rs::add/);
      assert.match(html, /BinaryOperator ×1/);
      assert.match(html, /src\/lib.rs:17:3/);
      assert.match(html, /a-b &lt;script/);
      assert.doesNotMatch(html, /<script>alert/);
      assert.match(html, /Likely cosmetic \/ review for exclusion \(1\)/);
      assert.match(html, /Display \/ Debug formatting/);
      assert.match(html, /Copy \.cargo\/mutants\.toml/);
      assert.match(html, /Copy #\[mutants::skip\]/);
      assert.match(html, /Next survivors/);
      const next = await visit(`${path}?mutants=103&offset=1`);
      const second = await next.text();
      assert.match(second, /src\/lib.rs:22:3/);
      assert.doesNotMatch(second, /Next survivors/);
    }
  });

  it("clusters fallback flat survivors and formats exclusion helpers cleanly", () => {
    const helper = mutantsLib.buildClusterExclusionHelper(
      "database/src/error.rs",
      "<impl Display for RowError<'a>>::fmt",
    );
    assert.match(
      helper.excludeRe,
      /^\^database\/src\/error\\\.rs:\.\*<impl Display for RowError<'a>>::fmt$/,
    );
    assert.match(helper.mutantsTomlSnippet, /^exclude_re = \[\n  "/);
    assert.equal(helper.skipAttributeSnippet, "#[mutants::skip]");

    const resolved = mutantsLib.resolveMutationClusters({
      caught: 5n,
      missed: 2n,
      timeout: 0n,
      unviable: 0n,
      newlyMissed: 1n,
      actionableSurvivors: 0n,
      cosmeticSurvivors: 0n,
      actionableClusters: [],
      cosmeticClusters: [],
      survivors: [
        {
          file: "seal/src/lib.rs",
          line: 10,
          column: 4,
          functionName: "open",
          replacement: "replace == with !=",
          newlyMissed: true,
        },
        {
          file: "seal/src/lib.rs",
          line: 14,
          column: 4,
          functionName: "open",
          replacement: "delete !",
          newlyMissed: false,
        },
      ],
    });
    assert.equal(resolved.actionable.length, 1);
    assert.equal(resolved.actionableCount, 2);
    assert.equal(resolved.actionable[0].packageName, "seal");
    assert.equal(resolved.actionable[0].newlyMissedCount, 1);
    assert.equal(resolved.cosmetic.length, 0);
  });

  it("builds validated crash acknowledgement element IDs and rejects invalid inputs", () => {
    assert.equal(fuzzLib.crashAckElementId("trigger", artifactId), `acknowledge-${artifactId}`);
    assert.equal(
      fuzzLib.crashAckElementId("confirm", artifactId),
      `acknowledge-confirm-${artifactId}`,
    );
    assert.equal(
      fuzzLib.crashAckElementId("prompt", artifactId),
      `acknowledge-prompt-${artifactId}`,
    );
    assert.equal(
      fuzzLib.crashAckElementId("cancel", artifactId),
      `cancel-acknowledge-${artifactId}`,
    );
    for (const invalidId of ["", "not-a-uuid", `${artifactId} extra`]) {
      assert.throws(
        () => fuzzLib.crashAckElementId("confirm", invalidId),
        /invalid artifactPublicId for crash ack ID/,
      );
    }
    assert.throws(
      () => fuzzLib.crashAckElementId("bogus", artifactId),
      /unknown crash ack element part/,
    );
  });
});

describe("fuzzing results UI", () => {
  it("shows fuzz metrics and comparison against previous run on a fuzz job", async () => {
    const response = await visit("/runs/42");
    const html = await response.text();
    assert.equal(response.status, 200);
    assert.match(html, /normal priority/);
    assert.match(html, /rerun by mcp:repair/);
    assert.match(html, /Fuzzing target: cbor_reader/);
    assert.match(html, /last run #41/);
    assert.match(html, /2,500/);
    assert.match(html, /\+1,500/);
    assert.match(html, /55/);
    assert.match(html, /\+15/);
    assert.match(html, /2\.0 KiB/);
    assert.match(html, /\+1\.0 KiB/);
    assert.match(html, new RegExp(`/projects/${slug}/crashes/${artifactId}`));
  });

  it("shows project fuzzing targets, grouped crash once, and moves crash on ack", async () => {
    const initial = await visit(`/projects/${slug}/fuzzing`);
    const initialHtml = await initial.text();
    assert.equal(initial.status, 200);
    assert.match(initialHtml, /Fuzz targets/);
    assert.match(initialHtml, /Book fuzz slot/);
    assert.match(initialHtml, new RegExp(`/schedule\\?project=${slug}&amp;kind=fuzz`));
    assert.match(initialHtml, /1\.5 CPU · 2 GiB · 30m/);
    assert.doesNotMatch(initialHtml, /1500m CPU/);
    assert.match(initialHtml, /aria-label="Filter by target"/);
    assert.match(initialHtml, /aria-label="Filter by kind"/);
    assert.match(initialHtml, /aria-label="Inspect and reproduce cbor_reader panic crash"/);
    assert.match(initialHtml, /aria-label="Acknowledge cbor_reader panic crash"/);
    assert.match(initialHtml, /aria-pressed="true"[^>]*>Unacknowledged \(1\)<\/button>/);
    assert.match(initialHtml, /aria-pressed="false"[^>]*>Acknowledged \(0\)<\/button>/);
    assert.match(initialHtml, /aria-current="page"[^>]*>Unacknowledged \(1\)<\/a>/);
    assert.match(initialHtml, /cbor_reader/);
    assert.match(initialHtml, /not admissible/);
    assert.match(initialHtml, /Fuzz exceeds the 1536 MiB limit/);
    assert.match(initialHtml, /Run #42/);
    assert.match(initialHtml, /Seen 2×/);
    assert.match(initialHtml, new RegExp(crashSignature));
    assert.doesNotMatch(initialHtml, /Confirm acknowledge/);

    const wrongProjectAck = await visit("/projects/other-project/fuzzing?/acknowledge", {
      artifactPublicId: artifactId,
    });
    assert.equal(wrongProjectAck.status, 404);
    assert.deepEqual(acknowledgeCalls, []);

    const ackResponse = await visit(`/projects/${slug}/fuzzing?/acknowledge`, {
      artifactPublicId: artifactId,
    });
    assert.equal(ackResponse.status, 200);
    assert.deepEqual(acknowledgeCalls, [
      { artifactPublicId: artifactId, acknowledgeMatchingSignature: true },
    ]);

    const afterUnacked = await visit(`/projects/${slug}/fuzzing`);
    const afterUnackedHtml = await afterUnacked.text();
    assert.equal(afterUnacked.status, 200);
    assert.match(afterUnackedHtml, /No unacknowledged crashes/);

    const afterAcked = await visit(`/projects/${slug}/fuzzing?crashes=acknowledged`);
    const afterAckedHtml = await afterAcked.text();
    assert.equal(afterAcked.status, 200);
    assert.match(afterAckedHtml, /aria-pressed="false"[^>]*>Unacknowledged \(0\)<\/button>/);
    assert.match(afterAckedHtml, /aria-pressed="true"[^>]*>Acknowledged \(1\)<\/button>/);
    assert.match(afterAckedHtml, /aria-current="page"[^>]*>Acknowledged \(1\)<\/a>/);
    assert.doesNotMatch(afterAckedHtml, /aria-label="Acknowledge cbor_reader panic crash"/);
    assert.match(afterAckedHtml, new RegExp(crashSignature));
    assert.match(afterAckedHtml, /Seen 2×/);
  });

  it("reads URL filters, carries them on tab links, and handles stale values", async () => {
    const filtered = await visit(`/projects/${slug}/fuzzing?target=cbor_reader&kind=panic`);
    const filteredHtml = await filtered.text();
    assert.equal(filtered.status, 200);
    assert.match(filteredHtml, new RegExp(crashSignature));
    const filterSuffix = "&amp;target=cbor_reader&amp;kind=panic";
    assert.match(
      filteredHtml,
      new RegExp(`href="/projects/${slug}/fuzzing\\?crashes=acknowledged${filterSuffix}"`),
    );
    assert.match(
      filteredHtml,
      new RegExp(`href="/projects/${slug}/fuzzing\\?crashes=unacknowledged${filterSuffix}"`),
    );

    const stale = await visit(`/projects/${slug}/fuzzing?target=missing_target&kind=missing_kind`);
    const staleHtml = await stale.text();
    assert.equal(stale.status, 200);
    assert.match(
      staleHtml,
      /<option[^>]*value="missing_target"[^>]*>Target: missing_target \(no matches\)<\/option>/,
    );
    assert.match(
      staleHtml,
      /<option[^>]*value="missing_kind"[^>]*>Kind: missing_kind \(no matches\)<\/option>/,
    );
    assert.match(staleHtml, /No crashes match the active filters\./);
    assert.match(staleHtml, /Reset filters/);
  });

  it("shows capped totalOccurrenceCount and run-specific inspect labels", async () => {
    mockTotalOccurrenceCount = 120;
    const response = await visit(`/projects/${slug}/crashes/${artifactId}`);
    const html = await response.text();
    assert.equal(response.status, 200);
    assert.match(html, /Showing 2 of 120\s+occurrences with this signature/);
    assert.match(html, /aria-label="Inspect crash occurrence from run #41"/);
  });

  it("renders crash detail with stack, reproducer, Rust test, download, and ack", async () => {
    const response = await visit(`/projects/${slug}/crashes/${artifactId}`);
    const html = await response.text();
    assert.equal(response.status, 200);
    assert.match(html, /cbor_reader/);
    assert.match(html, new RegExp(`https://github\\.com/lorenzolfm/fuzzdemo/commit/${commitSha}`));
    assert.match(html, /decode_header/);
    assert.match(html, /cargo fuzz run/);
    assert.match(html, /regression_cbor_reader_panic_deadbeefdead/);
    assert.match(html, new RegExp(`/projects/${slug}/crashes/${artifactId}/download`));
    assert.match(html, /Unacknowledged/);
    assert.match(html, /2\s+occurrences with this signature/);
    assert.match(html, /Ready-to-paste Rust regression test/);
    assert.doesNotMatch(html, /artifacts::report/);
    assert.doesNotMatch(html, /Confirm acknowledge/);

    const ackResponse = await visit(`/projects/${slug}/crashes/${artifactId}?/acknowledge`, {});
    assert.equal(ackResponse.status, 200);
    assert.equal(acknowledgeCalls.length, 1);

    const afterAck = await visit(`/projects/${slug}/crashes/${artifactId}`);
    const afterAckHtml = await afterAck.text();
    assert.equal(afterAck.status, 200);
    assert.match(afterAckHtml, /Acknowledged/);
  });

  it("streams crash bytes with matching filename and blocks cross-project access", async () => {
    const download = await visit(`/projects/${slug}/crashes/${artifactId}/download`);
    assert.equal(download.status, 200);
    assert.equal(download.headers.get("content-type"), "application/octet-stream");
    assert.equal(
      download.headers.get("content-disposition"),
      `attachment; filename="${crashFilename}"`,
    );
    assert.equal(download.headers.get("x-content-type-options"), "nosniff");
    assert.equal(download.headers.get("cache-control"), "no-store");
    const downloadedBytes = Buffer.from(await download.arrayBuffer());
    assert.deepEqual(downloadedBytes, crashBytes);

    const wrongProject = await visit(`/projects/other-project/crashes/${artifactId}/download`);
    assert.equal(wrongProject.status, 404);

    const unauth = await fetch(origin + `/projects/${slug}/crashes/${artifactId}/download`, {
      redirect: "manual",
    });
    assert.equal(unauth.status, 303);
    assert.match(unauth.headers.get("location") ?? "", /^\/login/);
  });

  it("skips GetProjectFuzzing on non-fuzzing routes and omits full fuzzing", async () => {
    for (const path of [
      `/projects/${slug}`,
      `/projects/${slug}/mutants`,
      `/projects/${slug}/crashes/${artifactId}`,
    ]) {
      getProjectFuzzingCalls = 0;
      getProjectFuzzSummaryCalls = 0;
      const res = await visit(path);
      assert.equal(res.status, 200, `${path} should return 200`);
      assert.equal(getProjectFuzzingCalls, 0, `${path} must not call GetProjectFuzzing`);
      assert.equal(getProjectFuzzSummaryCalls, 1, `${path} should call GetProjectFuzzSummary once`);

      const dataRes = await fetch(`${origin}${path}/__data.json`, {
        headers: { origin, cookie: `garimpo_session=${token}` },
      });
      assert.equal(dataRes.status, 200);
      const dataText = await dataRes.text();
      assert.doesNotMatch(dataText, /"unacknowledgedCrashes"/);
      assert.doesNotMatch(dataText, /"acknowledgedCrashes"/);
      assert.match(dataText, /"fuzzTargetCount"/);
      assert.match(dataText, /"unacknowledgedCrashCount"/);
    }

    getProjectFuzzingCalls = 0;
    getProjectFuzzSummaryCalls = 0;
    const fuzzingRes = await visit(`/projects/${slug}/fuzzing`);
    assert.equal(fuzzingRes.status, 200);
    assert.equal(getProjectFuzzSummaryCalls, 1);
    assert.equal(getProjectFuzzingCalls, 1);
  });

  it("maps totalOccurrenceCount above CRASH_OCCURRENCES_MAX in crashReportView", async () => {
    const serverFuzz = await vite.ssrLoadModule("/src/lib/server/fuzz.ts");
    const baseReport = {
      project: sampleProject(),
      artifact: {
        publicId: artifactId,
        jobPublicId,
        kind: 1,
        relativePath: `projects/fuzzdemo/crashes/r2/${crashFilename}`,
        sizeBytes: BigInt(crashBytes.byteLength),
        sha256: new Uint8Array(32).fill(0xaa),
        metadataJson: "{}",
        createdAt: { seconds: 1_700_086_400n, nanos: 0 },
      },
      runId: 42n,
      runPublicId,
      jobId: 102n,
      jobPublicId,
      targetName: "cbor_reader",
      commitSha,
      commitUrl: `https://github.com/lorenzolfm/fuzzdemo/commit/${commitSha}`,
      kind: 1,
      filename: crashFilename,
      sha256Hex: "deadbeef".repeat(8),
      signature: crashSignature,
      stackLines: [],
      reproducerCommand: "cargo fuzz run cbor_reader crash",
      regressionTest: "#[test] fn t() {}",
      occurrences: [
        {
          artifactPublicId: artifactId,
          runId: 42n,
          jobId: 102n,
          commitSha,
          createdAt: { seconds: 1_700_086_400n, nanos: 0 },
        },
        {
          artifactPublicId: "01900000-0000-7000-8000-000000000099",
          runId: 41n,
          jobId: 101n,
          commitSha,
          createdAt: { seconds: 1_700_000_000n, nanos: 0 },
        },
      ],
      totalOccurrenceCount: 120,
    };
    const mapped = serverFuzz.crashReportView(baseReport);
    assert.equal(mapped.totalOccurrenceCount, 120);
    assert.equal(
      fuzzLib.acknowledgeConfirmPrompt(mapped.totalOccurrenceCount),
      "Acknowledge all 120 occurrences?",
    );
    const omitted = serverFuzz.crashReportView({ ...baseReport, totalOccurrenceCount: 0 });
    assert.equal(omitted.totalOccurrenceCount, 2);
    assert.throws(
      () => serverFuzz.crashReportView({ ...baseReport, totalOccurrenceCount: 1 }),
      /total_occurrence_count \(1\) is less than occurrences length \(2\)/,
    );
  });

  it("renders garimpo.toml sync error banner across project tabs when present", async () => {
    const cleanResponse = await visit(`/projects/${slug}`);
    const cleanHtml = await cleanResponse.text();
    assert.equal(cleanResponse.status, 200);
    assert.doesNotMatch(cleanHtml, /garimpo\.toml sync failed/);

    mockConfigSyncError = "unknown field `bogus_key`, expected one of `name`, `image`";
    mockConfigSyncErrorAt = { seconds: 1_700_086_400n, nanos: 0 };
    try {
      for (const path of [`/projects/${slug}`, `/projects/${slug}/fuzzing`]) {
        const res = await visit(path);
        const html = await res.text();
        assert.equal(res.status, 200);
        assert.match(html, /garimpo\.toml sync failed/);
        assert.match(html, /unknown field `bogus_key`/);
        assert.match(html, /Last failed .*2023-11-15 22:13:20 UTC/);
      }
    } finally {
      mockConfigSyncError = undefined;
      mockConfigSyncErrorAt = undefined;
    }
  });

  it("renders fuzz schedule cards with failed lastRun and degrades on gRPC error", async () => {
    const emptyRes = await visit(`/projects/${slug}/fuzzing`);
    assert.equal(emptyRes.status, 200);
    const emptyHtml = await emptyRes.text();
    assert.doesNotMatch(emptyHtml, /Scheduled fuzz runs/);

    mockFuzzSchedules = [
      {
        publicId: "01950000-0000-7000-8000-000000000881",
        projectPublicId,
        projectSlug: slug,
        kind: 1,
        capacityUnit: "worker-mini",
        daysOfWeek: {
          monday: true,
          tuesday: true,
          wednesday: true,
          thursday: true,
          friday: true,
          saturday: true,
          sunday: true,
        },
        startMinuteOfDay: 60,
        timeZone: "UTC",
        durationSeconds: 14400,
        enabled: true,
        createdAt: { seconds: 1_700_000_000n, nanos: 0 },
        updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
        lastRun: {
          runId: 88n,
          runPublicId: "01950000-0000-7000-8000-000000000888",
          state: 4,
          startedAt: { seconds: 1_700_080_000n, nanos: 0 },
          finishedAt: { seconds: 1_700_080_300n, nanos: 0 },
          failureReason: "target 'parser_fuzz' exceeds worker-mini batch lane limit",
        },
      },
      {
        publicId: "01950000-0000-7000-8000-000000000882",
        projectPublicId,
        projectSlug: slug,
        kind: 1,
        capacityUnit: "worker-large",
        daysOfWeek: {
          monday: false,
          tuesday: false,
          wednesday: true,
          thursday: false,
          friday: false,
          saturday: false,
          sunday: false,
        },
        startMinuteOfDay: 180,
        timeZone: "UTC",
        durationSeconds: 3600,
        enabled: false,
        createdAt: { seconds: 1_700_000_000n, nanos: 0 },
        updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
      },
    ];
    try {
      const res = await visit(`/projects/${slug}/fuzzing`);
      assert.equal(res.status, 200);
      const html = await res.text();
      assert.match(html, /Scheduled fuzz runs/);
      assert.match(html, /worker-mini/);
      assert.match(html, /worker-large/);
      assert.match(html, />Active</);
      assert.match(html, />Paused</);
      assert.match(html, /Last scheduled run failed/);
      assert.match(html, /target 'parser_fuzz' exceeds worker-mini batch lane limit/);
      assert.match(html, /href="\/runs\/88"/);
      assert.match(html, /Run #88/);
    } finally {
      mockFuzzSchedules = [];
    }

    failListSchedules = true;
    try {
      const degradedRes = await visit(`/projects/${slug}/fuzzing`);
      assert.equal(degradedRes.status, 200);
      const degradedHtml = await degradedRes.text();
      assert.match(degradedHtml, /Fuzz targets/);
      assert.doesNotMatch(degradedHtml, /Scheduled fuzz runs/);
    } finally {
      failListSchedules = false;
    }
  });

  it("enforces focus, touch-target, scroll-region, and disclosure a11y", async () => {
    const fuzzingRes = await visit(`/projects/${slug}/fuzzing`);
    assert.equal(fuzzingRes.status, 200);
    const fuzzingHtml = await fuzzingRes.text();

    assert.match(
      fuzzingHtml,
      /<ul[^>]*class="[^"]*divide-y divide-border-subtle rounded-card[^"]*"/,
    );
    assert.doesNotMatch(
      fuzzingHtml,
      /<ul[^>]*class="[^"]*divide-y divide-border-subtle[^"]*overflow-hidden[^"]*"/,
    );
    const fuzzingAckButton = fuzzingHtml.match(
      new RegExp(`<button\\b[^>]*id="acknowledge-${artifactId}"[^>]*>`),
    );
    assert.ok(fuzzingAckButton !== null, "expected fuzzing acknowledge trigger button");
    assert.match(fuzzingAckButton[0], /\baria-expanded="false"/);
    assert.doesNotMatch(
      fuzzingAckButton[0],
      /\baria-controls=/,
      "collapsed fuzzing acknowledge button must omit aria-controls when panel is unmounted",
    );
    assert.match(fuzzingAckButton[0], /class="[^"]*\bmin-h-11\b[^"]*\bsm:min-h-9\b[^"]*"/);
    for (const selectName of ["target", "kind"]) {
      const selectTag = fuzzingHtml.match(new RegExp(`<select\\b[^>]*name="${selectName}"[^>]*>`));
      assert.ok(selectTag !== null, `expected ${selectName} filter select`);
      assert.match(selectTag[0], /class="[^"]*\bmin-h-11\b[^"]*\bsm:min-h-9\b[^"]*"/);
    }
    assert.match(fuzzingHtml, /Fuzz exceeds the 1536 MiB limit/);
    assert.doesNotMatch(fuzzingHtml, /title="Fuzz exceeds the 1536 MiB limit"/);

    const crashRes = await visit(`/projects/${slug}/crashes/${artifactId}`);
    assert.equal(crashRes.status, 200);
    const crashHtml = await crashRes.text();

    assert.doesNotMatch(
      crashHtml,
      /<section[^>]*aria-labelledby="crash-title"[^>]*overflow-hidden/,
    );
    assert.match(
      crashHtml,
      /id="crash-back-to-fuzzing"[^>]*class="[^"]*\bmin-h-11\b[^"]*\bsm:min-h-9\b[^"]*"/,
    );
    const crashAckButton = crashHtml.match(/<button\b[^>]*id="acknowledge-crash"[^>]*>/);
    assert.ok(crashAckButton !== null, "expected crash detail acknowledge trigger button");
    assert.match(crashAckButton[0], /\baria-expanded="false"/);
    assert.doesNotMatch(
      crashAckButton[0],
      /\baria-controls=/,
      "collapsed crash acknowledge button must omit aria-controls when panel is unmounted",
    );
    assert.match(crashAckButton[0], /class="[^"]*\bmin-h-11\b[^"]*\bsm:min-h-9\b[^"]*"/);
    assert.match(
      crashHtml,
      new RegExp(
        '<summary[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>' +
          "[\\s\\S]*?group-open:rotate-90[\\s\\S]*?Payload preview",
      ),
    );
    assert.match(
      crashHtml,
      new RegExp(
        'aria-label="Inspect crash occurrence from run #41"[^>]*' +
          'class="[^"]*\\binline-flex\\b[^"]*\\bmin-h-11\\b[^"]*\\bpx-2\\b[^"]*' +
          '\\btext-xs\\b[^"]*\\bsm:min-h-7\\b[^"]*"',
      ),
    );

    for (const label of [
      "Reproducer command",
      "Self-contained inline reproducer script",
      "Crash stack trace",
      "Rust regression test",
      "Crash payload hex dump",
      "Crash payload base64",
    ]) {
      assert.match(
        crashHtml,
        new RegExp(`role="region"[^>]*aria-label="${label}"`),
        `expected MarkdownScrollRegion with aria-label="${label}"`,
      );
    }

    const fuzzingSrc = readFileSync(
      new URL("../src/routes/projects/[slug]/fuzzing/+page.svelte", import.meta.url),
      "utf8",
    );
    const crashSrc = readFileSync(
      new URL("../src/routes/projects/[slug]/crashes/[artifactId]/+page.svelte", import.meta.url),
      "utf8",
    );

    assert.doesNotMatch(fuzzingSrc, /(?<![:\w-])min-h-9\b/);
    assert.doesNotMatch(crashSrc, /(?<![:\w-])min-h-9\b/);
    assert.doesNotMatch(fuzzingSrc, /id="acknowledge-prompt"/);
    assert.match(
      fuzzingSrc,
      new RegExp(
        "aria-controls=\\{isConfirming[\\s\\S]*?" +
          'crashAckElementId\\("confirm", crash\\.latestArtifactPublicId\\)' +
          "[\\s\\S]*?: undefined\\}",
      ),
    );
    assert.match(
      fuzzingSrc,
      /id=\{crashAckElementId\("confirm", crash\.latestArtifactPublicId\)\}/,
    );
    assert.match(
      fuzzingSrc,
      /aria-labelledby=\{crashAckElementId\("prompt", crash\.latestArtifactPublicId\)\}/,
    );
    assert.match(crashSrc, /aria-controls=\{isAckOpen \? ackConfirmId : undefined\}/);
    assert.match(crashSrc, /id=\{ackConfirmId\}/);
    assert.match(crashSrc, /aria-labelledby=\{ackPromptId\}/);
  });
});
