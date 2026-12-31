import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { createTestViteServer } from "./vite-server.js";

const TOKEN = "test-schedule-admin-token";
const COOKIE = `garimpo_session=${TOKEN}`;
const ELO_PROJECT_ID = "01950000-0000-7000-8000-000000000001";
const OTHER_PROJECT_ID = "01950000-0000-7000-8000-000000000002";
const TARGET_A_ID = "01950000-0000-7000-8000-000000000011";
const TARGET_B_ID = "01950000-0000-7000-8000-000000000012";
const TARGET_MUT_ID = "01950000-0000-7000-8000-000000000013";
const SCHEDULE_ID = "01950000-0000-7000-8000-000000000101";
const SLOT_ID = "01950000-0000-7000-8000-000000000201";
const RUN_PUBLIC_ID = "01950000-0000-7000-8000-000000000301";
const JOB_A_PUBLIC_ID = "01950000-0000-7000-8000-000000000401";
const JOB_B_PUBLIC_ID = "01950000-0000-7000-8000-000000000402";

const rpc = new Server();
/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {typeof import("../src/lib/schedule")} */
let scheduleLib;
/** @type {typeof import("../src/lib/server/schedule")} */
let serverScheduleLib;
/** @type {typeof import("../src/lib/server/grpc").controlSession} */
let controlSession;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let schedulePage;
/** @type {import("svelte").Component<any>} */
let bookingFormComponent;
/** @type {import("svelte").Component<any>} */
let slotDetailPanelComponent;
/** @type {import("svelte").Component<any>} */
let weekCalendarComponent;
/** @type {typeof import("../src/lib/week-calendar")} */
let weekCalendarLib;

/** @type {Array<any>} */
let mockSchedules = [];
/** @type {Array<any>} */
let mockCiSchedules = [];
/** @type {any[]} */
let mockCiScheduleRuns = [];
let failNextListCiScheduleRuns = false;
/** @type {any} */
let lastCiScheduleRunsRange = null;
/** @type {Array<any>} */
let mockSlots = [];
/** @type {Map<string, { run: any; jobs: any[] }>} */
let mockSlotRuns = new Map();
/** @type {any} */
let lastCreateScheduleReq = null;
let rejectNextCreateConflict = false;
let failNextGetSlotUnavailable = false;
let failNextListSchedules = false;

/** @param {Date} date */
function protoTs(date) {
  return {
    seconds: BigInt(Math.floor(date.getTime() / 1000)),
    nanos: (date.getTime() % 1000) * 1_000_000,
  };
}

/** @typedef {import("@grpc/grpc-js").ServerUnaryCall<any, any>} UnaryCall */

/**
 * @param {import("@protobuf-ts/runtime-rpc").ServiceType} service
 * @param {Record<string, (call: UnaryCall) => object>} handlers
 */
function register(service, handlers) {
  /** @type {import("@grpc/grpc-js").ServiceDefinition} */
  const definition = {};
  /** @type {import("@grpc/grpc-js").UntypedServiceImplementation} */
  const implementation = {};
  for (const method of service.methods) {
    const handle = handlers[method.name];
    if (!handle) continue;
    Object.assign(definition, {
      [method.name]: {
        path: `/${service.typeName}/${method.name}`,
        requestStream: false,
        responseStream: false,
        requestDeserialize: (/** @type {Buffer} */ data) => method.I.fromBinary(data),
        responseSerialize: (/** @type {object} */ data) => Buffer.from(method.O.toBinary(data)),
      },
    });
    Object.assign(implementation, {
      [method.name]: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<any, any>} */ call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<any>} */ reply,
      ) => {
        try {
          reply(null, handle(call));
        } catch (error) {
          reply(/** @type {Error} */ (error));
        }
      },
    });
  }
  rpc.addService(definition, implementation);
}

/** @param {import("@grpc/grpc-js").ServerUnaryCall<any, any>} call */
function requireBearer(call) {
  assert.deepEqual(call.metadata.get("authorization"), [`Bearer ${TOKEN}`]);
}

before(async () => {
  const port = await new Promise((resolve, reject) => {
    rpc.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, boundPort) => {
      if (error) reject(error);
      else resolve(boundPort);
    });
  });
  process.env.GARIMPO_GRPC_URL = process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${port}`;

  vite = await createTestViteServer();
  ({ controlSession } = await vite.ssrLoadModule("/src/lib/server/grpc.ts"));

  scheduleLib = /** @type {typeof scheduleLib} */ (
    await vite.ssrLoadModule("/src/lib/schedule.ts")
  );
  serverScheduleLib = /** @type {typeof serverScheduleLib} */ (
    await vite.ssrLoadModule("/src/lib/server/schedule.ts")
  );
  ({ render } = /** @type {{ render: typeof render }} */ (
    await vite.ssrLoadModule("svelte/server")
  ));
  schedulePage = (await vite.ssrLoadModule("/src/routes/schedule/+page.svelte")).default;
  bookingFormComponent = (
    await vite.ssrLoadModule("/src/lib/components/schedule/SlotBookingForm.svelte")
  ).default;
  slotDetailPanelComponent = (
    await vite.ssrLoadModule("/src/lib/components/schedule/SlotDetailPanel.svelte")
  ).default;
  weekCalendarComponent = (
    await vite.ssrLoadModule("/src/lib/components/schedule/WeekCalendar.svelte")
  ).default;
  weekCalendarLib = /** @type {typeof weekCalendarLib} */ (
    await vite.ssrLoadModule("/src/lib/week-calendar.ts")
  );

  const { AdminService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const { ControlService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
  const { ProjectsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/projects.ts");
  const { SchedulesService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/schedules.ts");

  const nowTs = protoTs(new Date("2026-12-16T10:00:00.000Z"));

  register(AdminService, {
    WhoAmI: (call) => {
      requireBearer(call);
      return { publicId: "admin-schedule-test" };
    },
  });

  register(ControlService, {
    ListWorkers: () => ({
      workers: [
        {
          id: 1n,
          name: "homelab-1",
          status: 1,
          os: 1,
          arch: 1,
          hardware: { cpuCores: 16, memoryMib: 32768, diskFreeMib: 204800n },
          capabilities: {
            nix: true,
            nixEvalJobs: true,
            podman: true,
            docker: false,
            fuzz: true,
          },
          labels: ["fuzz"],
          maxConcurrency: 4,
          paused: false,
          acceptingWork: true,
          fallback: false,
          createdAt: nowTs,
          lastHeartbeatAt: nowTs,
        },
      ],
    }),
  });

  register(ProjectsService, {
    ListDomainProjects: (call) => {
      requireBearer(call);
      const { request } = call;
      if (request.limit !== undefined && (request.limit === 0 || request.limit > 100)) {
        throw Object.assign(new Error("limit must be at most 100"), {
          code: status.INVALID_ARGUMENT,
        });
      }
      const allProjects = [
        {
          project: {
            id: 10n,
            publicId: ELO_PROJECT_ID,
            slug: "elo",
            githubOwner: "lorenzolfm",
            githubRepo: "elo",
            defaultBranch: "main",
            visibility: 1,
            trustedAuthorsOnly: true,
            trustedAuthors: ["lorenzolfm"],
            allowForks: false,
            defaultLabels: [],
            syncedConfigToml: '[project]\nslug = "elo"\n',
            enabled: true,
            createdAt: nowTs,
            updatedAt: nowTs,
            managedInGit: true,
            mode: 1,
          },
          targets: [
            {
              publicId: TARGET_A_ID,
              projectPublicId: ELO_PROJECT_ID,
              name: "parser",
              kind: 4,
              cpuMillicores: 2000,
              memoryMib: 2048,
              defaultDurationSeconds: 3600,
              enabled: true,
              createdAt: nowTs,
              updatedAt: nowTs,
            },
            {
              publicId: TARGET_B_ID,
              projectPublicId: ELO_PROJECT_ID,
              name: "evaluator",
              kind: 4,
              cpuMillicores: 2000,
              memoryMib: 2048,
              defaultDurationSeconds: 3600,
              enabled: true,
              createdAt: nowTs,
              updatedAt: nowTs,
            },
            {
              publicId: TARGET_MUT_ID,
              projectPublicId: ELO_PROJECT_ID,
              name: "core-mutants",
              kind: 5,
              cpuMillicores: 4000,
              memoryMib: 4096,
              defaultDurationSeconds: 7200,
              enabled: true,
              createdAt: nowTs,
              updatedAt: nowTs,
            },
          ],
        },
        {
          project: {
            id: 20n,
            publicId: OTHER_PROJECT_ID,
            slug: "garimpo",
            githubOwner: "lorenzolfm",
            githubRepo: "garimpo",
            defaultBranch: "main",
            visibility: 1,
            trustedAuthorsOnly: true,
            trustedAuthors: ["lorenzolfm"],
            allowForks: false,
            defaultLabels: [],
            enabled: true,
            createdAt: nowTs,
            updatedAt: nowTs,
            managedInGit: true,
            mode: 1,
          },
          targets: [],
        },
      ];
      const after = request.after;
      const filtered =
        after === undefined ? allProjects : allProjects.filter((item) => item.project.id > after);
      if (after === undefined) {
        return { projects: [filtered[0]], nextAfter: filtered[0].project.id };
      }
      return { projects: filtered, nextAfter: undefined };
    },
  });

  register(SchedulesService, {
    ListSchedules: (call) => {
      requireBearer(call);
      if (failNextListSchedules) {
        failNextListSchedules = false;
        throw Object.assign(new Error("backend unavailable"), { code: status.UNAVAILABLE });
      }
      return { schedules: mockSchedules };
    },
    ListCiSchedules: ({ request }) => ({
      schedules: request.projectPublicId
        ? mockCiSchedules.filter((item) => item.projectPublicId === request.projectPublicId)
        : mockCiSchedules,
    }),
    ListCiScheduleRuns: ({ request }) => {
      lastCiScheduleRunsRange = request;
      if (failNextListCiScheduleRuns) {
        failNextListCiScheduleRuns = false;
        throw Object.assign(new Error("backend unavailable"), { code: status.UNAVAILABLE });
      }
      return { schedules: mockCiScheduleRuns };
    },
    ListSlots: () => ({ slots: mockSlots }),
    GetSlot: ({ request }) => {
      if (failNextGetSlotUnavailable) {
        failNextGetSlotUnavailable = false;
        throw Object.assign(new Error("backend unavailable"), { code: status.UNAVAILABLE });
      }
      const slot = mockSlots.find((item) => item.publicId === request.publicId);
      if (!slot) {
        throw Object.assign(new Error("slot not found"), { code: status.NOT_FOUND });
      }
      const schedule = slot.schedulePublicId
        ? mockSchedules.find((item) => item.publicId === slot.schedulePublicId)
        : undefined;
      const attached = mockSlotRuns.get(slot.publicId);
      return {
        slot,
        schedule,
        run: attached?.run,
        jobs: attached?.jobs ?? [],
      };
    },
    CreateSchedule: (call) => {
      requireBearer(call);
      lastCreateScheduleReq = call.request;
      if (rejectNextCreateConflict) {
        rejectNextCreateConflict = false;
        throw Object.assign(
          new Error(`capacity unit ${call.request.capacityUnit} already has an overlapping slot`),
          { code: status.ALREADY_EXISTS },
        );
      }
      const req = call.request;
      const createdAt = protoTs(new Date());
      const schedule = {
        publicId: SCHEDULE_ID,
        projectPublicId: req.projectPublicId,
        projectSlug: "elo",
        kind: req.kind?.kind.oneofKind === "mutation" ? 2 : 1,
        capacityUnit: req.capacityUnit,
        daysOfWeek: req.daysOfWeek,
        startMinuteOfDay: req.startMinuteOfDay,
        timeZone: req.timeZone,
        durationSeconds: req.durationSeconds,
        enabled: req.enabled,
        createdAt,
        updatedAt: createdAt,
        shardCount: req.kind?.kind.oneofKind === "mutation" ? (req.shardCount ?? 7) : undefined,
        nextShard: req.kind?.kind.oneofKind === "mutation" ? 0 : undefined,
        shardCoverage:
          req.kind?.kind.oneofKind === "mutation"
            ? {
                shardCount: req.shardCount ?? 7,
                nextShard: 0,
                recentSlotsCount: 0,
                coveredShards: [],
              }
            : undefined,
      };
      const futureStart = new Date(Date.now() + 24 * 60 * 60 * 1000);
      const futureEnd = new Date(futureStart.getTime() + req.durationSeconds * 1000);
      const slot = {
        publicId: SLOT_ID,
        projectPublicId: req.projectPublicId,
        projectSlug: "elo",
        schedulePublicId: SCHEDULE_ID,
        scheduleDate: futureStart.toISOString().slice(0, 10),
        scheduleTimeZone: req.timeZone,
        kind: schedule.kind,
        capacityUnit: req.capacityUnit,
        startsAt: protoTs(futureStart),
        endsAt: protoTs(futureEnd),
        status: 1,
        hasCrashedJob: false,
        createdAt,
        updatedAt: createdAt,
      };
      mockSchedules = [schedule];
      mockSlots = [slot];
      return { schedule, materializedSlots: [slot] };
    },
    StartSlotNow: (call) => {
      requireBearer(call);
      const slot = mockSlots.find((item) => item.publicId === call.request.publicId);
      if (!slot) {
        throw Object.assign(new Error("slot not found"), { code: status.NOT_FOUND });
      }
      const now = new Date();
      const end = new Date(now.getTime() + 4 * 3600 * 1000);
      slot.status = 2;
      slot.startsAt = protoTs(now);
      slot.endsAt = protoTs(end);
      slot.runId = 77n;
      slot.runPublicId = RUN_PUBLIC_ID;
      slot.runState = 2;
      const run = {
        id: 77n,
        publicId: RUN_PUBLIC_ID,
        projectPublicId: slot.projectPublicId,
        triggerEvent: 4,
        refName: "refs/heads/main",
        headSha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        actor: "garimpo[bot]",
        state: 2,
        version: 1n,
        createdAt: protoTs(now),
        startedAt: protoTs(now),
        updatedAt: protoTs(now),
      };
      const jobs = [
        {
          id: 501n,
          publicId: JOB_A_PUBLIC_ID,
          name: "fuzz:parser",
          kind: 4,
          dependsOn: [],
          requiredArch: 1,
          requiredLabels: [],
          specJson: JSON.stringify({ duration_seconds: 7200 }),
          state: 3,
          attempt: 1,
          maxAttempts: 1,
          leaseId: 1n,
          summaryJson: "{}",
          createdAt: protoTs(now),
          startedAt: protoTs(now),
          updatedAt: protoTs(now),
          lostOnWorkers: [],
          lostLeaseTerminal: false,
        },
        {
          id: 502n,
          publicId: JOB_B_PUBLIC_ID,
          name: "fuzz:evaluator",
          kind: 4,
          dependsOn: [],
          requiredArch: 1,
          requiredLabels: [],
          specJson: JSON.stringify({ duration_seconds: 7200 }),
          state: 1,
          attempt: 0,
          maxAttempts: 1,
          leaseId: 0n,
          summaryJson: "{}",
          createdAt: protoTs(now),
          updatedAt: protoTs(now),
          lostOnWorkers: [],
          lostLeaseTerminal: false,
        },
      ];
      mockSlotRuns.set(slot.publicId, { run, jobs });
      return { slot, run, jobs };
    },
    CancelSlot: (call) => {
      requireBearer(call);
      const slot = mockSlots.find((item) => item.publicId === call.request.publicId);
      if (!slot) {
        throw Object.assign(new Error("slot not found"), { code: status.NOT_FOUND });
      }
      slot.status = 4;
      slot.runState = 5;
      const attached = mockSlotRuns.get(slot.publicId);
      if (attached) {
        attached.run.state = 5;
        for (const job of attached.jobs) {
          job.state = 6;
        }
      }
      return { slot };
    },
    SetScheduleEnabled: (call) => {
      requireBearer(call);
      const schedule = mockSchedules.find((item) => item.publicId === call.request.publicId);
      if (!schedule) {
        throw Object.assign(new Error("schedule not found"), { code: status.NOT_FOUND });
      }
      schedule.enabled = call.request.switch?.oneofKind === "on";
      return { schedule };
    },
  });

  http = createHttpServer(vite.middlewares);
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const address = /** @type {import("node:net").AddressInfo} */ (http.address());
  origin = `http://127.0.0.1:${address.port}`;
});

after(async () => {
  try {
    if (http?.listening) {
      await new Promise((resolve, reject) =>
        http.close((error) => (error ? reject(error) : resolve(undefined))),
      );
    }
  } finally {
    try {
      await vite?.close();
    } finally {
      rpc.forceShutdown();
    }
  }
});

beforeEach(() => {
  mockSchedules = [];
  mockSlots = [];
  mockSlotRuns = new Map();
  lastCreateScheduleReq = null;
  rejectNextCreateConflict = false;
  failNextGetSlotUnavailable = false;
  failNextListSchedules = false;
});

/**
 * @param {string} path
 * @param {Record<string, string>} body
 */
function postAction(path, body) {
  return fetch(`${origin}${path}`, {
    method: "POST",
    headers: {
      origin,
      cookie: COOKIE,
      accept: "application/json",
      "content-type": "application/x-www-form-urlencoded",
    },
    body: new URLSearchParams(body).toString(),
  });
}

describe("schedule pure logic", () => {
  it("maps every slot status and crash flag to a display state", () => {
    assert.equal(
      scheduleLib.slotDisplayState({ status: "scheduled", hasCrashedJob: false, runState: null }),
      "booked",
    );
    assert.equal(
      scheduleLib.slotDisplayState({ status: "active", hasCrashedJob: false, runState: "running" }),
      "running",
    );
    assert.equal(
      scheduleLib.slotDisplayState({
        status: "completed",
        hasCrashedJob: false,
        runState: "succeeded",
      }),
      "done",
    );
    assert.equal(
      scheduleLib.slotDisplayState({
        status: "completed",
        hasCrashedJob: true,
        runState: "failed",
      }),
      "crashed",
    );
    assert.equal(
      scheduleLib.slotDisplayState({ status: "missed", hasCrashedJob: false, runState: null }),
      "missed",
    );
    assert.equal(
      scheduleLib.slotDisplayState({ status: "cancelled", hasCrashedJob: false, runState: null }),
      "cancelled",
    );
  });

  it("allocates target slices fairly and deterministically", () => {
    const targets = [
      {
        publicId: "t1",
        name: "parser",
        kind: "fuzz",
        cpuMillicores: 1000,
        memoryMib: 1024,
        defaultDurationSeconds: 60,
        enabled: true,
      },
      {
        publicId: "t2",
        name: "decoder",
        kind: "fuzz",
        cpuMillicores: 1000,
        memoryMib: 1024,
        defaultDurationSeconds: 60,
        enabled: true,
      },
      {
        publicId: "t3",
        name: "eval",
        kind: "fuzz",
        cpuMillicores: 1000,
        memoryMib: 1024,
        defaultDurationSeconds: 60,
        enabled: true,
      },
    ];
    const slices = scheduleLib.allocateTargetSlices(10, targets);
    assert.deepEqual(
      slices.map((item) => [item.target.name, item.seconds]),
      [
        ["parser", 4],
        ["decoder", 3],
        ["eval", 3],
      ],
    );
  });

  it("splits midnight-crossing slots across days and assigns non-overlapping lanes", () => {
    const slots = [
      {
        publicId: "slot-cross",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        schedulePublicId: null,
        scheduleDate: null,
        scheduleTimeZone: "UTC",
        kind: /** @type {"fuzz"} */ ("fuzz"),
        capacityUnit: "homelab-1",
        startsAt: "2026-12-16T22:00:00.000Z",
        endsAt: "2026-12-17T02:00:00.000Z",
        status: /** @type {"scheduled"} */ ("scheduled"),
        runId: null,
        runPublicId: null,
        runState: null,
        hasCrashedJob: false,
        failureReason: null,
        createdAt: null,
        updatedAt: null,
        shardIndex: null,
        shardCount: null,
      },
      {
        publicId: "slot-parallel",
        projectPublicId: OTHER_PROJECT_ID,
        projectSlug: "garimpo",
        schedulePublicId: null,
        scheduleDate: null,
        scheduleTimeZone: "UTC",
        kind: /** @type {"mutation"} */ ("mutation"),
        capacityUnit: "ci-server",
        startsAt: "2026-12-16T23:00:00.000Z",
        endsAt: "2026-12-16T23:59:00.000Z",
        status: /** @type {"scheduled"} */ ("scheduled"),
        runId: null,
        runPublicId: null,
        runState: null,
        hasCrashedJob: false,
        failureReason: null,
        createdAt: null,
        updatedAt: null,
        shardIndex: null,
        shardCount: null,
      },
    ];

    const byDay = scheduleLib.segmentSlotsForWeek(slots, "2026-12-14", "UTC");
    assert.equal(byDay["2026-12-16"].length, 2);
    assert.equal(byDay["2026-12-16"][0].laneCount, 2);
    assert.equal(byDay["2026-12-16"][1].laneCount, 2);
    assert.notEqual(byDay["2026-12-16"][0].lane, byDay["2026-12-16"][1].lane);

    const dec17 = byDay["2026-12-17"];
    assert.equal(dec17.length, 1);
    assert.equal(dec17[0].slot.publicId, "slot-cross");
    assert.equal(dec17[0].continuesFromPreviousDay, true);
    assert.equal(dec17[0].startMinute, 0);
    assert.equal(dec17[0].endMinute, 120);
  });

  it("explains conflicts before saving and ignores self when editing", () => {
    const nowMs = Date.parse("2026-12-16T12:00:00.000Z");
    const existing = [
      {
        publicId: SLOT_ID,
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        schedulePublicId: SCHEDULE_ID,
        scheduleDate: "2026-12-17",
        scheduleTimeZone: "UTC",
        kind: /** @type {"fuzz"} */ ("fuzz"),
        capacityUnit: "homelab-1",
        startsAt: "2026-12-17T01:00:00.000Z",
        endsAt: "2026-12-17T05:00:00.000Z",
        status: /** @type {"scheduled"} */ ("scheduled"),
        runId: null,
        runPublicId: null,
        runState: null,
        hasCrashedJob: false,
        failureReason: null,
        createdAt: null,
        updatedAt: null,
        shardIndex: null,
        shardCount: null,
      },
    ];

    const overlap = scheduleLib.checkBookingConflicts(
      {
        capacityUnit: "homelab-1",
        repeat: "every_night",
        startDate: "2026-12-17",
        startTime: "03:00",
        durationMinutes: 120,
        timeZone: "UTC",
        daysOfWeek: scheduleLib.everyNightDays(),
      },
      existing,
      nowMs,
      "UTC",
    );
    assert.equal(overlap.ok, false);
    if (!overlap.ok) {
      assert.equal(overlap.reason, "conflict");
      assert.match(overlap.message, /Conflicts with elo fuzz on homelab-1/);
    }

    const otherMachine = scheduleLib.checkBookingConflicts(
      {
        capacityUnit: "ci-server",
        repeat: "every_night",
        startDate: "2026-12-17",
        startTime: "03:00",
        durationMinutes: 120,
        timeZone: "UTC",
        daysOfWeek: scheduleLib.everyNightDays(),
      },
      existing,
      nowMs,
      "UTC",
    );
    assert.equal(otherMachine.ok, true);

    const editingSelf = scheduleLib.checkBookingConflicts(
      {
        capacityUnit: "homelab-1",
        repeat: "every_night",
        startDate: "2026-12-17",
        startTime: "02:00",
        durationMinutes: 180,
        timeZone: "UTC",
        daysOfWeek: scheduleLib.everyNightDays(),
        excludeSchedulePublicId: SCHEDULE_ID,
      },
      existing,
      nowMs,
      "UTC",
    );
    assert.equal(editingSelf.ok, true);
  });

  it("resolves active running slots and next upcoming booked slot", () => {
    const nowMs = Date.parse("2026-12-16T12:00:00.000Z");
    const slots = [
      {
        publicId: "past-done",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        schedulePublicId: null,
        scheduleDate: null,
        scheduleTimeZone: null,
        kind: /** @type {"fuzz"} */ ("fuzz"),
        capacityUnit: "homelab-1",
        startsAt: "2026-12-16T01:00:00.000Z",
        endsAt: "2026-12-16T05:00:00.000Z",
        status: /** @type {"completed"} */ ("completed"),
        runId: "10",
        runPublicId: null,
        runState: /** @type {"succeeded"} */ ("succeeded"),
        hasCrashedJob: false,
        failureReason: null,
        createdAt: null,
        updatedAt: null,
        shardIndex: null,
        shardCount: null,
      },
      {
        publicId: "next-slot",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        schedulePublicId: SCHEDULE_ID,
        scheduleDate: "2026-12-17",
        scheduleTimeZone: "America/Sao_Paulo",
        kind: /** @type {"fuzz"} */ ("fuzz"),
        capacityUnit: "homelab-1",
        startsAt: "2026-12-17T04:00:00.000Z",
        endsAt: "2026-12-17T08:00:00.000Z",
        status: /** @type {"scheduled"} */ ("scheduled"),
        runId: null,
        runPublicId: null,
        runState: null,
        hasCrashedJob: false,
        failureReason: null,
        createdAt: null,
        updatedAt: null,
        shardIndex: null,
        shardCount: null,
      },
    ];
    const nextUp = scheduleLib.resolveNextUp(slots, nowMs);
    assert.equal(nextUp.running.length, 0);
    assert.equal(nextUp.next?.publicId, "next-slot");
    assert.equal(scheduleLib.isDifferentTimeZone("America/Sao_Paulo", "UTC"), true);
    assert.equal(scheduleLib.isDifferentTimeZone("UTC", "UTC"), false);
  });

  it("matches backend validation for capacity units, IANA time zones, and date keys", () => {
    assert.equal(scheduleLib.isValidCapacityUnit("homelab-1"), true);
    assert.equal(scheduleLib.isValidCapacityUnit("a"), true);
    assert.equal(scheduleLib.isValidCapacityUnit("gpu_0"), true);
    assert.equal(scheduleLib.isValidCapacityUnit("Homelab-1"), false);
    assert.equal(scheduleLib.isValidCapacityUnit("homelab.local"), false);
    assert.equal(scheduleLib.isValidCapacityUnit("gpu:0"), false);
    assert.equal(scheduleLib.isValidCapacityUnit("-homelab"), false);
    assert.equal(scheduleLib.isValidCapacityUnit("homelab-"), false);

    assert.equal(scheduleLib.isValidIanaTimeZone("America/Sao_Paulo"), true);
    assert.equal(scheduleLib.isValidIanaTimeZone("+03:00"), false);
    assert.equal(scheduleLib.isValidIanaTimeZone("America/../UTC"), false);
    assert.notEqual(scheduleLib.localDateTimeToUtcMs("2026-12-16", 60, " UTC "), null);

    assert.equal(scheduleLib.parseDateKey("9999-12-31"), null);
    assert.equal(scheduleLib.parseDateKey("0000-01-01"), null);
    assert.notEqual(scheduleLib.parseDateKey("2026-12-16"), null);
  });

  it("detects completed-slot conflicts, overnight yesterday windows, and DST self-overlaps", () => {
    const nowMs = Date.parse("2026-12-16T01:30:00.000Z");
    const completedHolding = [
      {
        publicId: SLOT_ID,
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        schedulePublicId: null,
        scheduleDate: null,
        scheduleTimeZone: null,
        kind: /** @type {"fuzz"} */ ("fuzz"),
        capacityUnit: "homelab-1",
        startsAt: "2026-12-16T00:00:00.000Z",
        endsAt: "2026-12-16T04:00:00.000Z",
        status: /** @type {"completed"} */ ("completed"),
        runId: "10",
        runPublicId: RUN_PUBLIC_ID,
        runState: /** @type {"succeeded"} */ ("succeeded"),
        hasCrashedJob: false,
        failureReason: null,
        createdAt: null,
        updatedAt: null,
        shardIndex: null,
        shardCount: null,
      },
    ];
    const completedConflict = scheduleLib.checkBookingConflicts(
      {
        capacityUnit: "homelab-1",
        repeat: "every_night",
        startDate: "2026-12-16",
        startTime: "22:00",
        durationMinutes: 360,
        timeZone: "UTC",
        daysOfWeek: scheduleLib.everyNightDays(),
      },
      completedHolding,
      nowMs,
      "UTC",
    );
    assert.equal(completedConflict.ok, false);
    if (!completedConflict.ok) {
      assert.equal(completedConflict.reason, "conflict");
    }

    const dstSelfOverlap = scheduleLib.checkBookingConflicts(
      {
        capacityUnit: "homelab-1",
        repeat: "every_night",
        startDate: "2026-03-01",
        startTime: "01:00",
        durationMinutes: 1440,
        timeZone: "America/New_York",
        daysOfWeek: scheduleLib.everyNightDays(),
      },
      [],
      Date.parse("2026-03-01T12:00:00.000Z"),
      "UTC",
    );
    assert.equal(dstSelfOverlap.ok, false);
    if (!dstSelfOverlap.ok) {
      assert.equal(dstSelfOverlap.reason, "invalid_input");
      assert.match(dstSelfOverlap.message, /Consecutive occurrences overlap/);
    }
  });

  it("formats mutation shard labels, parses job shards, and summarizes cycle coverage", () => {
    assert.equal(scheduleLib.isValidMutationShardCount(1), true);
    assert.equal(scheduleLib.isValidMutationShardCount(7), true);
    assert.equal(scheduleLib.isValidMutationShardCount(31), true);
    assert.equal(scheduleLib.isValidMutationShardCount(0), false);
    assert.equal(scheduleLib.isValidMutationShardCount(32), false);

    assert.equal(scheduleLib.formatShardLabel(3, 7), "shard 3/7");
    assert.equal(scheduleLib.formatShardLabel(0, 1), "shard 0/1");
    assert.equal(scheduleLib.formatShardLabel(7, 7), null);
    assert.equal(scheduleLib.formatShardLabel(null, 7), null);

    assert.deepEqual(
      scheduleLib.parseJobShard(JSON.stringify({ shard_index: 2, shard_count: 7 })),
      { index: 2, count: 7 },
    );
    assert.equal(
      scheduleLib.parseJobShard(JSON.stringify({ shard_index: 7, shard_count: 7 })),
      null,
    );
    assert.equal(scheduleLib.parseJobShard("{}"), null);

    const partial = {
      shardCount: 7,
      nextShard: 5,
      recentSlotsCount: 5,
      coveredShards: [0, 1, 2, 3, 4],
    };
    assert.equal(scheduleLib.formatShardCoverageSummary(partial), "5/7 shards in last 5 slots");
    assert.equal(scheduleLib.shardCoveragePercent(partial), 71);
    assert.equal(
      scheduleLib.formatShardCoverageSummary({
        shardCount: 7,
        nextShard: 0,
        recentSlotsCount: 0,
        coveredShards: [],
      }),
      "0/7 shards run yet",
    );
  });

  it("calculates grid cell times, keyboard moves, and grid-click booking prefill", () => {
    assert.equal(scheduleLib.CALENDAR_HOURS.length, 24);
    assert.equal(scheduleLib.gridCellStartMinute(0), 0);
    assert.equal(scheduleLib.gridCellStartMinute(14), 840);
    assert.equal(scheduleLib.gridCellStartMinute(23), 1380);
    assert.equal(scheduleLib.gridCellStartMinute(-5), 0);
    assert.equal(scheduleLib.gridCellStartMinute(99), 1380);

    assert.deepEqual(scheduleLib.nextGridCell(2, 5, "ArrowUp"), { dayIndex: 2, hourIndex: 4 });
    assert.deepEqual(scheduleLib.nextGridCell(2, 0, "ArrowUp"), { dayIndex: 2, hourIndex: 0 });
    assert.deepEqual(scheduleLib.nextGridCell(2, 23, "ArrowDown"), { dayIndex: 2, hourIndex: 23 });
    assert.deepEqual(scheduleLib.nextGridCell(0, 5, "ArrowLeft"), { dayIndex: 0, hourIndex: 5 });
    assert.deepEqual(scheduleLib.nextGridCell(6, 5, "ArrowRight"), { dayIndex: 6, hourIndex: 5 });
    assert.deepEqual(scheduleLib.nextGridCell(3, 8, "Home"), { dayIndex: 0, hourIndex: 8 });
    assert.deepEqual(scheduleLib.nextGridCell(3, 8, "End"), { dayIndex: 6, hourIndex: 8 });
    assert.equal(scheduleLib.nextGridCell(3, 8, "Tab"), null);
    assert.equal(scheduleLib.nextGridCell(Number.NaN, 8, "ArrowDown"), null);
    assert.equal(scheduleLib.nextGridCell(3, 8, "ArrowDown", Number.NaN, 24), null);
    assert.equal(scheduleLib.nextGridCell(3, 8, "ArrowDown", 0.5, 24), null);

    assert.deepEqual(
      scheduleLib.buildGridBookingPrefill("2026-12-17", 180, "America/Sao_Paulo", "homelab-1"),
      {
        repeat: "once",
        startDate: "2026-12-17",
        startTime: "03:00",
        timeZone: "America/Sao_Paulo",
        capacityUnit: "homelab-1",
      },
    );
    assert.deepEqual(scheduleLib.buildGridBookingPrefill("2026-12-17", 60, "UTC", null), {
      repeat: "once",
      startDate: "2026-12-17",
      startTime: "01:00",
      timeZone: "UTC",
    });
    assert.throws(() => scheduleLib.buildGridBookingPrefill("not-a-date", 60, "UTC", null));
    assert.throws(() => scheduleLib.buildGridBookingPrefill("2026-12-17", 1440, "UTC", null));
    assert.throws(() => scheduleLib.buildGridBookingPrefill("2026-12-17", 60, "Not/A_Zone", null));
  });

  it("parses schedule query prefill by slug or UUID and ignores invalid values", () => {
    const projects = [
      {
        publicId: ELO_PROJECT_ID,
        slug: "elo",
        enabled: true,
        config: /** @type {const} */ ({ status: "not_synced" }),
      },
      {
        publicId: OTHER_PROJECT_ID,
        slug: "garimpo",
        enabled: true,
        config: /** @type {const} */ ({ status: "not_synced" }),
      },
    ];

    assert.deepEqual(
      scheduleLib.parseScheduleQueryPrefill(
        new URLSearchParams("project=garimpo&kind=mutation"),
        projects,
      ),
      { openBooking: true, projectPublicId: OTHER_PROJECT_ID, kind: "mutation" },
    );
    assert.deepEqual(
      scheduleLib.parseScheduleQueryPrefill(
        new URLSearchParams(`project=${ELO_PROJECT_ID.toUpperCase()}&kind=FUZZ`),
        projects,
      ),
      { openBooking: true, projectPublicId: ELO_PROJECT_ID, kind: "fuzz" },
    );
    assert.deepEqual(
      scheduleLib.parseScheduleQueryPrefill(new URLSearchParams("book=1"), projects),
      { openBooking: true, projectPublicId: null, kind: null },
    );
    assert.deepEqual(
      scheduleLib.parseScheduleQueryPrefill(
        new URLSearchParams("project=garimpo&book=0"),
        projects,
      ),
      { openBooking: false },
    );
    assert.deepEqual(
      scheduleLib.parseScheduleQueryPrefill(
        new URLSearchParams("project=unknown&kind=invalid"),
        projects,
      ),
      { openBooking: false },
    );
  });

  it("formats worker metadata labels, badges, and booking warnings", () => {
    const onlineFuzz = /** @type {const} */ ({
      name: "homelab-1",
      status: "online",
      arch: "x86_64",
      fuzzCapable: true,
      paused: false,
      batchLane: null,
    });
    const pausedNoFuzz = /** @type {const} */ ({
      name: "arm-box",
      status: "draining",
      arch: "aarch64",
      fuzzCapable: false,
      paused: true,
      batchLane: null,
    });
    const offlineRevoked = /** @type {const} */ ({
      name: "old-box",
      status: "offline",
      arch: "x86_64",
      fuzzCapable: true,
      paused: false,
      batchLane: null,
    });

    const choices = scheduleLib.buildMachineChoices([onlineFuzz, pausedNoFuzz], ["legacy-1"]);
    assert.equal(choices.length, 3);
    assert.equal(choices[0].kind, "paired");
    assert.equal(choices[2].kind, "unpaired");
    assert.equal(scheduleLib.findWorkerByName([onlineFuzz], "  homelab-1  "), onlineFuzz);
    assert.equal(scheduleLib.findWorkerByName([onlineFuzz], "   "), null);
    assert.equal(
      scheduleLib.formatWorkerOptionLabel(choices[0]),
      "homelab-1 · online · x86-64 · fuzz",
    );
    assert.equal(
      scheduleLib.formatWorkerOptionLabel(choices[1]),
      "arm-box · draining · ARM64 · no fuzz · paused",
    );
    assert.equal(scheduleLib.formatWorkerOptionLabel(choices[2]), "legacy-1 · unpaired");

    assert.deepEqual(scheduleLib.workerMetadataBadges(onlineFuzz), [
      { tone: "ok", label: "online" },
      { tone: "neutral", label: "x86-64" },
      { tone: "info", label: "fuzz capable" },
    ]);
    assert.deepEqual(scheduleLib.workerMetadataBadges(pausedNoFuzz), [
      { tone: "warning", label: "draining" },
      { tone: "neutral", label: "ARM64" },
      { tone: "neutral", label: "no fuzz" },
      { tone: "warning", label: "paused" },
    ]);
    assert.deepEqual(scheduleLib.workerMetadataBadges(null), [
      { tone: "neutral", label: "unpaired" },
    ]);

    assert.equal(scheduleLib.workerBookingWarning(onlineFuzz, "fuzz"), null);
    assert.equal(scheduleLib.workerBookingWarning(onlineFuzz, "mutation"), null);
    assert.match(
      scheduleLib.workerBookingWarning(pausedNoFuzz, "fuzz") ?? "",
      /arm-box is draining, is paused, and is not fuzz-capable/,
    );
    assert.match(
      scheduleLib.workerBookingWarning(pausedNoFuzz, "mutation") ?? "",
      /arm-box is draining and is paused/,
    );
    assert.match(
      scheduleLib.workerBookingWarning(offlineRevoked, "fuzz") ?? "",
      /old-box is offline/,
    );
    assert.equal(
      scheduleLib.workerBookingWarning(
        { ...pausedNoFuzz, status: "online", paused: false },
        "mutation",
      ),
      null,
    );
    assert.match(
      scheduleLib.workerBookingWarning(
        { ...pausedNoFuzz, status: "online", paused: false },
        "fuzz",
      ) ?? "",
      /not fuzz-capable/,
    );
    assert.match(
      scheduleLib.workerBookingWarning({ ...onlineFuzz, status: "unknown" }, "mutation") ?? "",
      /has unknown status/,
    );

    const withLane = /** @type {const} */ ({
      ...onlineFuzz,
      name: "worker-mini",
      batchLane: { maxCpuMillicores: 2000, maxMemoryMib: 4096 },
    });
    const laneChoices = scheduleLib.buildMachineChoices([withLane]);
    assert.equal(
      scheduleLib.formatWorkerOptionLabel(laneChoices[0]),
      "worker-mini · online · x86-64 · fuzz · batch 2.0c / 4096 MiB",
    );
    assert.deepEqual(scheduleLib.workerMetadataBadges(withLane), [
      { tone: "ok", label: "online" },
      { tone: "neutral", label: "x86-64" },
      { tone: "info", label: "fuzz capable" },
      { tone: "neutral", label: "batch 2.0c · 4096 MiB" },
    ]);
  });

  it("checks whether enabled targets fit a worker batch lane", () => {
    const miniWorker = /** @type {const} */ ({
      name: "worker-mini",
      status: "online",
      arch: "x86_64",
      fuzzCapable: true,
      paused: false,
      batchLane: { maxCpuMillicores: 2000, maxMemoryMib: 4096 },
    });
    const noLaneWorker = /** @type {const} */ ({
      name: "worker-unbounded",
      status: "online",
      arch: "x86_64",
      fuzzCapable: true,
      paused: false,
      batchLane: null,
    });
    const exactFitTarget = {
      publicId: TARGET_A_ID,
      name: "exact_fuzz",
      kind: "fuzz",
      cpuMillicores: 2000,
      memoryMib: 4096,
      defaultDurationSeconds: 3600,
      enabled: true,
    };
    const disabledOversized = {
      publicId: TARGET_B_ID,
      name: "disabled_huge",
      kind: "fuzz",
      cpuMillicores: 8000,
      memoryMib: 16384,
      defaultDurationSeconds: 3600,
      enabled: false,
    };
    const oversizedCpuAndMem = {
      publicId: "01950000-0000-7000-8000-000000000013",
      name: "parser_fuzz",
      kind: "fuzz",
      cpuMillicores: 4000,
      memoryMib: 8192,
      defaultDurationSeconds: 3600,
      enabled: true,
    };
    const oversizedMemOnly = {
      publicId: "01950000-0000-7000-8000-000000000014",
      name: "codec_fuzz",
      kind: "fuzz",
      cpuMillicores: 1500,
      memoryMib: 6144,
      defaultDurationSeconds: 3600,
      enabled: true,
    };

    assert.equal(scheduleLib.checkTargetsFitBatchLane(null, [oversizedCpuAndMem]).ok, true);
    assert.equal(scheduleLib.checkTargetsFitBatchLane(noLaneWorker, [oversizedCpuAndMem]).ok, true);
    assert.equal(
      scheduleLib.checkTargetsFitBatchLane(miniWorker, [exactFitTarget, disabledOversized]).ok,
      true,
    );

    const singleFail = scheduleLib.checkTargetsFitBatchLane(miniWorker, [
      exactFitTarget,
      oversizedCpuAndMem,
    ]);
    assert.equal(singleFail.ok, false);
    assert.deepEqual([...singleFail.exceedingTargetIds], [oversizedCpuAndMem.publicId]);
    assert.match(
      singleFail.message,
      new RegExp(
        "worker-mini batch lane \\(2\\.0 CPU · 4096 MiB\\) cannot run 1 enabled target: " +
          "parser_fuzz \\(4\\.0 CPU · 8192 MiB\\)",
      ),
    );

    const multiFail = scheduleLib.checkTargetsFitBatchLane(miniWorker, [
      oversizedCpuAndMem,
      oversizedMemOnly,
    ]);
    assert.equal(multiFail.ok, false);
    assert.deepEqual(
      [...multiFail.exceedingTargetIds],
      [oversizedCpuAndMem.publicId, oversizedMemOnly.publicId],
    );
    assert.match(
      multiFail.message,
      new RegExp(
        "cannot run 2 enabled targets: parser_fuzz \\(4\\.0 CPU · 8192 MiB\\), " +
          "codec_fuzz \\(1\\.5 CPU · 6144 MiB\\)",
      ),
    );

    const barelyOver = scheduleLib.checkTargetsFitBatchLane(
      { ...miniWorker, batchLane: { maxCpuMillicores: 1960, maxMemoryMib: 4096 } },
      [exactFitTarget],
    );
    assert.equal(barelyOver.ok, false);
    assert.equal(
      barelyOver.message,
      "worker-mini batch lane (1.96 CPU · 4096 MiB) cannot run 1 enabled target: " +
        "exact_fuzz (2.0 CPU · 4096 MiB).",
    );
  });

  it("evaluates schedule and slot batch-lane fit against workers and projects", () => {
    /** @type {import("../src/lib/schedule").WorkerOption[]} */
    const workers = [
      {
        name: "mini-worker-02",
        status: "online",
        arch: "x86_64",
        fuzzCapable: true,
        paused: false,
        batchLane: { maxCpuMillicores: 2000, maxMemoryMib: 4096 },
      },
      {
        name: "bm-no-lane",
        status: "online",
        arch: "x86_64",
        fuzzCapable: true,
        paused: false,
        batchLane: null,
      },
      {
        name: "bm-fuzz-01",
        status: "online",
        arch: "x86_64",
        fuzzCapable: true,
        paused: false,
        batchLane: { maxCpuMillicores: 8000, maxMemoryMib: 16384 },
      },
    ];
    /** @type {import("../src/lib/schedule").ProjectScheduleOption[]} */
    const projects = [
      {
        publicId: ELO_PROJECT_ID,
        slug: "parser-rs",
        enabled: true,
        config: {
          status: "synced",
          targets: [
            {
              publicId: TARGET_A_ID,
              name: "fuzz_ast",
              kind: "fuzz",
              cpuMillicores: 4000,
              memoryMib: 4096,
              defaultDurationSeconds: 3600,
              enabled: true,
            },
            {
              publicId: TARGET_B_ID,
              name: "fuzz_lexer",
              kind: "fuzz",
              cpuMillicores: 1000,
              memoryMib: 1024,
              defaultDurationSeconds: 3600,
              enabled: true,
            },
            {
              publicId: "01950000-0000-7000-8000-000000000015",
              name: "fuzz_disabled_huge",
              kind: "fuzz",
              cpuMillicores: 16000,
              memoryMib: 32768,
              defaultDurationSeconds: 3600,
              enabled: false,
            },
            {
              publicId: TARGET_MUT_ID,
              name: "mut_mem_heavy",
              kind: "mutation",
              cpuMillicores: 1000,
              memoryMib: 8192,
              defaultDurationSeconds: 3600,
              enabled: true,
            },
          ],
        },
      },
      {
        publicId: OTHER_PROJECT_ID,
        slug: "unsynced-proj",
        enabled: true,
        config: { status: "not_synced" },
      },
    ];

    const cpuFail = scheduleLib.checkScheduleItemFitsBatchLane(
      { capacityUnit: "mini-worker-02", projectPublicId: ELO_PROJECT_ID, kind: "fuzz" },
      workers,
      projects,
    );
    assert.equal(cpuFail.ok, false);
    assert.deepEqual([...cpuFail.exceedingTargetIds], [TARGET_A_ID]);
    assert.match(cpuFail.message, /mini-worker-02 batch lane \(2\.0 CPU · 4096 MiB\)/);
    assert.match(cpuFail.message, /fuzz_ast \(4\.0 CPU · 4096 MiB\)/);

    const memFail = scheduleLib.checkScheduleItemFitsBatchLane(
      { capacityUnit: " mini-worker-02 ", projectPublicId: ELO_PROJECT_ID, kind: "mutation" },
      workers,
      projects,
    );
    assert.equal(memFail.ok, false);
    assert.deepEqual([...memFail.exceedingTargetIds], [TARGET_MUT_ID]);
    assert.match(memFail.message, /mut_mem_heavy \(1\.0 CPU · 8192 MiB\)/);

    assert.equal(
      scheduleLib.checkScheduleItemFitsBatchLane(
        { capacityUnit: "bm-fuzz-01", projectPublicId: ELO_PROJECT_ID, kind: "fuzz" },
        workers,
        projects,
      ).ok,
      true,
    );
    assert.equal(
      scheduleLib.checkScheduleItemFitsBatchLane(
        { capacityUnit: "unpaired-box", projectPublicId: ELO_PROJECT_ID, kind: "fuzz" },
        workers,
        projects,
      ).ok,
      true,
    );
    assert.equal(
      scheduleLib.checkScheduleItemFitsBatchLane(
        { capacityUnit: "bm-no-lane", projectPublicId: ELO_PROJECT_ID, kind: "fuzz" },
        workers,
        projects,
      ).ok,
      true,
    );
    assert.equal(
      scheduleLib.checkScheduleItemFitsBatchLane(
        { capacityUnit: "mini-worker-02", projectPublicId: OTHER_PROJECT_ID, kind: "fuzz" },
        workers,
        projects,
      ).ok,
      true,
    );
    assert.equal(
      scheduleLib.checkScheduleItemFitsBatchLane(
        { capacityUnit: "mini-worker-02", projectPublicId: "missing-project", kind: "fuzz" },
        workers,
        projects,
      ).ok,
      true,
    );

    assert.throws(
      () =>
        scheduleLib.checkScheduleItemFitsBatchLane(
          {
            capacityUnit: "mini-worker-02",
            projectPublicId: ELO_PROJECT_ID,
            kind: /** @type {any} */ ("ci"),
          },
          workers,
          projects,
        ),
      /checkScheduleItemFitsBatchLane requires a valid batch kind/,
    );

    const activeBlocked = scheduleLib.scheduleToggleControl(
      { enabled: true, projectSlug: "parser-rs", kind: "fuzz" },
      cpuFail,
    );
    assert.deepEqual(activeBlocked, {
      blocked: false,
      title: undefined,
      ariaLabel: "Pause schedule for parser-rs fuzz",
    });

    const pausedOk = scheduleLib.scheduleToggleControl(
      { enabled: false, projectSlug: "parser-rs", kind: "fuzz" },
      { ok: true },
    );
    assert.deepEqual(pausedOk, {
      blocked: false,
      title: undefined,
      ariaLabel: "Resume schedule for parser-rs fuzz",
    });

    const pausedBlocked = scheduleLib.scheduleToggleControl(
      { enabled: false, projectSlug: "parser-rs", kind: "fuzz" },
      cpuFail,
    );
    assert.equal(pausedBlocked.blocked, true);
    assert.match(pausedBlocked.title ?? "", /Edit the schedule to pick a larger machine\.$/);
    assert.match(
      pausedBlocked.ariaLabel,
      /^Resume schedule for parser-rs fuzz unavailable: .*Edit the schedule to pick a larger/,
    );

    assert.throws(
      () =>
        scheduleLib.scheduleToggleControl(
          { enabled: false, projectSlug: " ", kind: "fuzz" },
          { ok: true },
        ),
      /scheduleToggleControl requires a non-empty projectSlug/,
    );
  });

  it("filters slots and recurring schedules by combined machine, project, and kind", () => {
    const baseSlot = {
      schedulePublicId: null,
      scheduleDate: null,
      scheduleTimeZone: "UTC",
      startsAt: "2026-12-17T01:00:00.000Z",
      endsAt: "2026-12-17T03:00:00.000Z",
      status: /** @type {"scheduled"} */ ("scheduled"),
      runId: null,
      runPublicId: null,
      runState: null,
      hasCrashedJob: false,
      failureReason: null,
      createdAt: null,
      updatedAt: null,
      shardIndex: null,
      shardCount: null,
    };
    const slots = [
      {
        ...baseSlot,
        publicId: "slot-1",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        kind: /** @type {"mutation"} */ ("mutation"),
        capacityUnit: "m1",
      },
      {
        ...baseSlot,
        publicId: "slot-2",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        kind: /** @type {"fuzz"} */ ("fuzz"),
        capacityUnit: "m1",
      },
      {
        ...baseSlot,
        publicId: "slot-3",
        projectPublicId: OTHER_PROJECT_ID,
        projectSlug: "garimpo",
        kind: /** @type {"mutation"} */ ("mutation"),
        capacityUnit: "m1",
      },
      {
        ...baseSlot,
        publicId: "slot-4",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        kind: /** @type {"mutation"} */ ("mutation"),
        capacityUnit: "m2",
      },
    ];
    const baseSchedule = {
      daysOfWeek: scheduleLib.everyNightDays(),
      startMinuteOfDay: 60,
      timeZone: "UTC",
      durationSeconds: 7200,
      enabled: true,
      createdAt: null,
      updatedAt: null,
      shardCount: null,
      nextShard: null,
      shardCoverage: null,
    };
    const schedules = [
      {
        ...baseSchedule,
        publicId: "sched-1",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        kind: /** @type {"mutation"} */ ("mutation"),
        capacityUnit: "m1",
      },
      {
        ...baseSchedule,
        publicId: "sched-2",
        projectPublicId: OTHER_PROJECT_ID,
        projectSlug: "garimpo",
        kind: /** @type {"fuzz"} */ ("fuzz"),
        capacityUnit: "m2",
      },
    ];

    assert.deepEqual(
      scheduleLib.filtersForBooking({ machine: "m1", project: "elo", kind: "mutation" }, slots[1]),
      { machine: "m1", project: "elo", kind: null },
    );
    assert.deepEqual(
      scheduleLib.filtersForBooking({ machine: "m2", project: "elo", kind: "mutation" }, slots[2]),
      { machine: null, project: null, kind: "mutation" },
    );
    assert.equal(scheduleLib.hasActiveScheduleFilters({}), false);
    assert.equal(
      scheduleLib.hasActiveScheduleFilters({ machine: "m1", project: null, kind: null }),
      true,
    );
    assert.equal(scheduleLib.filterScheduleItems(slots, {}).length, 4);
    assert.deepEqual(
      scheduleLib
        .filterScheduleItems(slots, { machine: "m1", project: "ELO", kind: "mutation" })
        .map((slot) => slot.publicId),
      ["slot-1"],
    );
    assert.deepEqual(
      scheduleLib
        .filterScheduleItems(schedules, { machine: "m1", project: "elo", kind: "mutation" })
        .map((schedule) => schedule.publicId),
      ["sched-1"],
    );
    assert.deepEqual(
      scheduleLib.buildProjectChoices([{ slug: "garimpo" }, { slug: "elo" }], ["ELO", "raft-rs"]),
      ["elo", "garimpo", "raft-rs"],
    );
  });
});

describe("schedule SSR and accessibility", () => {
  it("renders conflict explanation and disables submit in SlotBookingForm", () => {
    const existingSlots = [
      {
        publicId: SLOT_ID,
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        schedulePublicId: SCHEDULE_ID,
        scheduleDate: "2026-12-17",
        scheduleTimeZone: "UTC",
        kind: "fuzz",
        capacityUnit: "homelab-1",
        startsAt: "2026-12-17T01:00:00.000Z",
        endsAt: "2026-12-17T05:00:00.000Z",
        status: "scheduled",
        runId: null,
        runPublicId: null,
        runState: null,
        hasCrashedJob: false,
        failureReason: null,
        createdAt: null,
        updatedAt: null,
        shardIndex: null,
        shardCount: null,
      },
    ];

    const { body } = render(bookingFormComponent, {
      props: {
        mode: { kind: "new" },
        projects: [
          {
            publicId: ELO_PROJECT_ID,
            slug: "elo",
            enabled: true,
            config: {
              status: "synced",
              targets: [
                {
                  publicId: TARGET_A_ID,
                  name: "parser",
                  kind: "fuzz",
                  cpuMillicores: 2000,
                  memoryMib: 2048,
                  defaultDurationSeconds: 3600,
                  enabled: true,
                },
                {
                  publicId: TARGET_B_ID,
                  name: "evaluator",
                  kind: "fuzz",
                  cpuMillicores: 2000,
                  memoryMib: 2048,
                  defaultDurationSeconds: 3600,
                  enabled: true,
                },
              ],
            },
          },
        ],
        workers: [
          {
            name: "homelab-1",
            status: "online",
            arch: "x86_64",
            fuzzCapable: true,
            paused: false,
            batchLane: null,
          },
        ],
        existingSlots,
        browserTimeZone: "UTC",
        now: new Date("2026-12-16T12:00:00.000Z"),
        serverProblem: null,
        initialValues: {
          projectPublicId: ELO_PROJECT_ID,
          kind: "fuzz",
          capacityUnit: "homelab-1",
          repeat: "every_night",
          startDate: "2026-12-17",
          startTime: "01:00",
          durationMinutes: "240",
          timeZone: "UTC",
          daysOfWeek: scheduleLib.everyNightDays(),
        },
        onClose: () => {},
        onSuccess: () => {},
      },
    });

    assert.match(body, /Targets that will run \(2\)/);
    assert.match(body, />parser</);
    assert.match(body, />evaluator</);
    assert.match(body, />2h</);
    assert.match(body, /role="alert"[^>]*>[\s\S]*Conflicts with elo fuzz on homelab-1/);
    assert.match(body, /<button[^>]*type="submit"[^>]*disabled/);
  });

  it("blocks SlotBookingForm submission and marks Exceeds lane rows", () => {
    const { body } = render(bookingFormComponent, {
      props: {
        mode: { kind: "new" },
        projects: [
          {
            publicId: ELO_PROJECT_ID,
            slug: "garimpo",
            enabled: true,
            config: {
              status: "synced",
              targets: [
                {
                  publicId: TARGET_A_ID,
                  name: "parser_fuzz",
                  kind: "fuzz",
                  cpuMillicores: 4000,
                  memoryMib: 8192,
                  defaultDurationSeconds: 3600,
                  enabled: true,
                },
                {
                  publicId: TARGET_B_ID,
                  name: "lexer_fuzz",
                  kind: "fuzz",
                  cpuMillicores: 1000,
                  memoryMib: 2048,
                  defaultDurationSeconds: 3600,
                  enabled: true,
                },
              ],
            },
          },
        ],
        workers: [
          {
            name: "worker-mini",
            status: "online",
            arch: "x86_64",
            fuzzCapable: true,
            paused: false,
            batchLane: { maxCpuMillicores: 2000, maxMemoryMib: 4096 },
          },
        ],
        existingSlots: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-16T12:00:00.000Z"),
        serverProblem: null,
        initialValues: {
          projectPublicId: ELO_PROJECT_ID,
          kind: "fuzz",
          capacityUnit: "worker-mini",
          repeat: "every_night",
          startDate: "2026-12-17",
          startTime: "01:00",
          durationMinutes: "240",
          timeZone: "UTC",
          daysOfWeek: scheduleLib.everyNightDays(),
        },
        onClose: () => {},
        onSuccess: () => {},
      },
    });

    assert.match(body, /batch 2\.0c \/ 4096 MiB/);
    assert.match(body, /batch 2\.0c · 4096 MiB/);
    assert.match(
      body,
      new RegExp(
        'role="alert"[^>]*>[\\s\\S]*worker-mini batch lane ' +
          "\\(2\\.0 CPU · 4096 MiB\\) cannot run 1 enabled target: parser_fuzz",
      ),
    );
    assert.match(body, /bg-status-error-bg/);
    assert.match(body, />Exceeds lane</);
    assert.match(body, /<button(?=[^>]*type="submit")(?=[^>]*disabled="")/);
  });

  it("lets a paused schedule be saved when a target exceeds the batch lane", () => {
    const schedule = {
      publicId: "01950000-0000-7000-8000-000000000921",
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "garimpo",
      kind: /** @type {const} */ ("fuzz"),
      capacityUnit: "worker-mini",
      daysOfWeek: scheduleLib.everyNightDays(),
      startMinuteOfDay: 60,
      timeZone: "UTC",
      durationSeconds: 14_400,
      createdAt: null,
      updatedAt: null,
      shardCount: null,
      nextShard: null,
      shardCoverage: null,
      lastRun: null,
    };
    /** @param {boolean} enabled */
    const renderEdit = (enabled) =>
      render(bookingFormComponent, {
        props: {
          mode: { kind: "edit-schedule", schedule: { ...schedule, enabled } },
          projects: [
            {
              publicId: ELO_PROJECT_ID,
              slug: "garimpo",
              enabled: true,
              config: {
                status: "synced",
                targets: [
                  {
                    publicId: TARGET_A_ID,
                    name: "parser_fuzz",
                    kind: "fuzz",
                    cpuMillicores: 4000,
                    memoryMib: 8192,
                    defaultDurationSeconds: 3600,
                    enabled: true,
                  },
                ],
              },
            },
          ],
          workers: [
            {
              name: "worker-mini",
              status: "online",
              arch: "x86_64",
              fuzzCapable: true,
              paused: false,
              batchLane: { maxCpuMillicores: 2000, maxMemoryMib: 4096 },
            },
          ],
          existingSlots: [],
          browserTimeZone: "UTC",
          now: new Date("2026-12-16T12:00:00.000Z"),
          serverProblem: null,
          onClose: () => {},
          onSuccess: () => {},
        },
      }).body;

    const paused = renderEdit(false);
    assert.match(paused, /cannot resume until every target fits/);
    assert.match(paused, />Exceeds lane</);
    assert.doesNotMatch(paused, /role="alert"/);
    assert.doesNotMatch(paused, /<button(?=[^>]*type="submit")(?=[^>]*disabled="")/);

    const active = renderEdit(true);
    assert.match(active, /role="alert"/);
    assert.match(active, /Choose a larger machine to continue/);
    assert.match(active, /<button(?=[^>]*type="submit")(?=[^>]*disabled="")/);
  });

  it("distinguishes never-synced config from synced projects without enabled targets", () => {
    const unsyncedProject = {
      publicId: OTHER_PROJECT_ID,
      slug: "garimpo",
      enabled: true,
      config: { status: "not_synced" },
    };
    const syncedFuzzOnlyProject = {
      publicId: ELO_PROJECT_ID,
      slug: "elo",
      enabled: true,
      config: {
        status: "synced",
        targets: [
          {
            publicId: TARGET_A_ID,
            name: "parser",
            kind: "fuzz",
            cpuMillicores: 2000,
            memoryMib: 2048,
            defaultDurationSeconds: 3600,
            enabled: true,
          },
        ],
      },
    };
    const baseProps = {
      mode: { kind: "new" },
      projects: [unsyncedProject, syncedFuzzOnlyProject],
      workers: [
        {
          name: "homelab-1",
          status: "online",
          arch: "x86_64",
          fuzzCapable: true,
          paused: false,
          batchLane: null,
        },
      ],
      existingSlots: [],
      browserTimeZone: "UTC",
      now: new Date("2026-12-16T12:00:00.000Z"),
      serverProblem: null,
      onClose: () => {},
      onSuccess: () => {},
    };

    const unsyncedForm = render(bookingFormComponent, {
      props: {
        ...baseProps,
        initialValues: {
          projectPublicId: OTHER_PROJECT_ID,
          kind: "fuzz",
          capacityUnit: "homelab-1",
          repeat: "every_night",
          startDate: "2026-12-17",
          startTime: "01:00",
          durationMinutes: "240",
          timeZone: "UTC",
          daysOfWeek: scheduleLib.everyNightDays(),
        },
      },
    });
    assert.match(unsyncedForm.body, /garimpo.*garimpo\.toml has never been synced/);
    assert.doesNotMatch(unsyncedForm.body, /has no enabled fuzz targets/);

    const syncedNoMutationForm = render(bookingFormComponent, {
      props: {
        ...baseProps,
        initialValues: {
          projectPublicId: ELO_PROJECT_ID,
          kind: "mutation",
          capacityUnit: "homelab-1",
          repeat: "every_night",
          startDate: "2026-12-17",
          startTime: "01:00",
          durationMinutes: "240",
          timeZone: "UTC",
          daysOfWeek: scheduleLib.everyNightDays(),
        },
      },
    });
    assert.match(syncedNoMutationForm.body, /elo has no enabled mutation targets/);
    assert.doesNotMatch(syncedNoMutationForm.body, /has never been synced/);

    const unsyncedSlotPanel = render(slotDetailPanelComponent, {
      props: {
        detail: {
          slot: {
            publicId: SLOT_ID,
            projectPublicId: OTHER_PROJECT_ID,
            projectSlug: "garimpo",
            schedulePublicId: null,
            scheduleDate: null,
            scheduleTimeZone: null,
            kind: "fuzz",
            capacityUnit: "homelab-1",
            startsAt: "2026-12-17T01:00:00.000Z",
            endsAt: "2026-12-17T05:00:00.000Z",
            status: "scheduled",
            runId: null,
            runPublicId: null,
            runState: null,
            hasCrashedJob: false,
            failureReason: null,
            createdAt: null,
            updatedAt: null,
          },
          schedule: null,
          run: null,
          jobs: [],
        },
        projects: [unsyncedProject, syncedFuzzOnlyProject],
        workers: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-16T12:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.match(unsyncedSlotPanel.body, /garimpo.*garimpo\.toml has never been synced/);
    assert.doesNotMatch(unsyncedSlotPanel.body, /No enabled fuzz targets are configured/);
  });

  it("renders desktop grid, mobile day list, schedule TZ difference, and slot jobs", () => {
    const slot = {
      publicId: SLOT_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      schedulePublicId: SCHEDULE_ID,
      scheduleDate: "2026-12-17",
      scheduleTimeZone: "America/Sao_Paulo",
      kind: "fuzz",
      capacityUnit: "homelab-1",
      startsAt: "2026-12-17T04:00:00.000Z",
      endsAt: "2026-12-17T08:00:00.000Z",
      status: "active",
      runId: "77",
      runPublicId: RUN_PUBLIC_ID,
      runState: "running",
      hasCrashedJob: false,
      failureReason: null,
      createdAt: "2026-12-16T10:00:00.000Z",
      updatedAt: "2026-12-16T10:00:00.000Z",
      shardIndex: null,
      shardCount: null,
    };
    const schedule = {
      publicId: SCHEDULE_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      kind: "fuzz",
      capacityUnit: "homelab-1",
      daysOfWeek: scheduleLib.everyNightDays(),
      startMinuteOfDay: 60,
      timeZone: "America/Sao_Paulo",
      durationSeconds: 14400,
      enabled: true,
      createdAt: "2026-12-16T10:00:00.000Z",
      updatedAt: "2026-12-16T10:00:00.000Z",
      shardCount: null,
      nextShard: null,
      shardCoverage: null,
    };

    const { body } = render(schedulePage, {
      props: {
        data: {
          pageTitle: "Schedule",
          problem: null,
          ciSchedules: [],
          ciSchedulesProblem: null,
          ciScheduleRuns: [],
          ciScheduleRunsProblem: null,
          loadedAt: "2026-12-17T04:30:00.000Z",
          weekStart: "2026-12-14",
          machineFilter: null,
          selectedSlotId: SLOT_ID,
          queryPrefill: { openBooking: false },
          selectedSlotState: {
            kind: "loaded",
            detail: {
              slot,
              schedule,
              run: {
                id: "77",
                publicId: RUN_PUBLIC_ID,
                state: "running",
                cancelReason: null,
                refName: "refs/heads/main",
                headSha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                actor: "garimpo[bot]",
                createdAt: "2026-12-17T04:00:00.000Z",
                startedAt: "2026-12-17T04:00:00.000Z",
                finishedAt: null,
              },
              jobs: [
                {
                  id: "501",
                  publicId: JOB_A_PUBLIC_ID,
                  name: "fuzz:parser",
                  targetName: "parser",
                  kind: "fuzz",
                  state: "running",
                  attempt: 1,
                  maxAttempts: 1,
                  exitCode: null,
                  budgetSeconds: 7200,
                  shard: null,
                  startedAt: "2026-12-17T04:00:00.000Z",
                  stoppingAt: null,
                  finishedAt: null,
                },
              ],
            },
          },
          projects: [],
          workers: [],
          schedules: [schedule],
          slots: [slot],
        },
        form: null,
      },
    });

    assert.match(body, /Pause updates/);
    assert.match(body, /aria-label="Weekly schedule by day"/);
    assert.match(body, /grid-cols-\[3\.5rem_repeat\(7,minmax\(0,1fr\)\)\]/);
    assert.match(body, /Schedule time zone:[\s\S]*America\/Sao_Paulo/);
    assert.match(body, /href="\/runs\/77#job-501"/);
    assert.match(body, /Live log/);
    assert.match(body, /Cancel this night/);
    assert.match(body, /Pause schedule/);
  });

  it("renders mutation shard labels and rolling cycle coverage on /schedule", () => {
    const slot = {
      publicId: SLOT_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      schedulePublicId: SCHEDULE_ID,
      scheduleDate: "2026-12-17",
      scheduleTimeZone: "UTC",
      kind: "mutation",
      capacityUnit: "homelab-1",
      startsAt: "2026-12-17T04:00:00.000Z",
      endsAt: "2026-12-17T06:00:00.000Z",
      status: "active",
      runId: "88",
      runPublicId: RUN_PUBLIC_ID,
      runState: "running",
      hasCrashedJob: false,
      failureReason: null,
      createdAt: "2026-12-16T10:00:00.000Z",
      updatedAt: "2026-12-16T10:00:00.000Z",
      shardIndex: 3,
      shardCount: 7,
    };
    const schedule = {
      publicId: SCHEDULE_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      kind: "mutation",
      capacityUnit: "homelab-1",
      daysOfWeek: scheduleLib.everyNightDays(),
      startMinuteOfDay: 240,
      timeZone: "UTC",
      durationSeconds: 7200,
      enabled: true,
      createdAt: "2026-12-16T10:00:00.000Z",
      updatedAt: "2026-12-16T10:00:00.000Z",
      shardCount: 7,
      nextShard: 4,
      shardCoverage: {
        shardCount: 7,
        nextShard: 4,
        recentSlotsCount: 5,
        coveredShards: [0, 1, 2, 3, 6],
      },
    };
    const { body } = render(schedulePage, {
      props: {
        data: {
          pageTitle: "Schedule",
          problem: null,
          ciSchedules: [],
          ciSchedulesProblem: null,
          ciScheduleRuns: [],
          ciScheduleRunsProblem: null,
          loadedAt: "2026-12-17T04:30:00.000Z",
          weekStart: "2026-12-14",
          machineFilter: null,
          selectedSlotId: SLOT_ID,
          queryPrefill: { openBooking: false },
          selectedSlotState: {
            kind: "loaded",
            detail: {
              slot,
              schedule,
              run: {
                id: "88",
                publicId: RUN_PUBLIC_ID,
                state: "running",
                cancelReason: null,
                refName: "refs/heads/main",
                headSha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                actor: "garimpo[bot]",
                createdAt: "2026-12-17T04:00:00.000Z",
                startedAt: "2026-12-17T04:00:00.000Z",
                finishedAt: null,
              },
              jobs: [
                {
                  id: "601",
                  publicId: JOB_A_PUBLIC_ID,
                  name: "mutation:core-mutants",
                  targetName: "core-mutants",
                  kind: "mutation",
                  state: "running",
                  attempt: 1,
                  maxAttempts: 1,
                  exitCode: null,
                  budgetSeconds: 7200,
                  shard: { index: 3, count: 7 },
                  startedAt: "2026-12-17T04:00:00.000Z",
                  stoppingAt: null,
                  finishedAt: null,
                },
              ],
            },
          },
          projects: [],
          workers: [],
          schedules: [schedule],
          slots: [slot],
        },
        form: null,
      },
    });
    assert.match(body, /shard 3\/7/);
    assert.match(body, /5\/7 shards in last 5 slots/);
    assert.match(body, /next shard 4\/7/);
  });

  it("renders worker metadata badges and warning banner in SlotBookingForm", () => {
    const { body } = render(bookingFormComponent, {
      props: {
        mode: { kind: "new" },
        projects: [
          {
            publicId: ELO_PROJECT_ID,
            slug: "elo",
            enabled: true,
            config: { status: "not_synced" },
          },
        ],
        workers: [
          {
            name: "arm-box",
            status: "offline",
            arch: "aarch64",
            fuzzCapable: false,
            paused: true,
            batchLane: null,
          },
        ],
        existingSlots: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-16T12:00:00.000Z"),
        serverProblem: null,
        initialValues: {
          projectPublicId: ELO_PROJECT_ID,
          kind: "fuzz",
          capacityUnit: "arm-box",
        },
        onClose: () => {},
        onSuccess: () => {},
      },
    });

    assert.match(body, /arm-box · offline · ARM64 · no fuzz · paused/);
    assert.match(body, /aria-label="Machine metadata"/);
    assert.match(body, />offline</);
    assert.match(body, />ARM64</);
    assert.match(body, />no fuzz</);
    assert.match(body, />paused</);
    assert.match(body, /Worker arm-box is offline, is paused, and is not fuzz-capable/);
  });

  it("renders grid cells, mobile quick-book, filter badges, and dialog drawers", () => {
    const { body } = render(schedulePage, {
      props: {
        data: {
          pageTitle: "Schedule",
          problem: null,
          ciSchedules: [],
          ciSchedulesProblem: null,
          ciScheduleRuns: [],
          ciScheduleRunsProblem: null,
          loadedAt: "2026-12-17T04:30:00.000Z",
          weekStart: "2026-12-14",
          machineFilter: "homelab-1",
          selectedSlotId: null,
          selectedSlotState: { kind: "none" },
          queryPrefill: {
            openBooking: true,
            projectPublicId: OTHER_PROJECT_ID,
            kind: "mutation",
          },
          projects: [
            {
              publicId: ELO_PROJECT_ID,
              slug: "elo",
              enabled: true,
              config: { status: "not_synced" },
            },
            {
              publicId: OTHER_PROJECT_ID,
              slug: "garimpo",
              enabled: true,
              config: { status: "not_synced" },
            },
          ],
          workers: [
            {
              name: "homelab-1",
              status: "online",
              arch: "x86_64",
              fuzzCapable: true,
              paused: false,
              batchLane: null,
            },
          ],
          schedules: [],
          slots: [],
        },
        form: null,
      },
    });

    assert.match(body, /<dialog[^>]*aria-labelledby="booking-form-heading"/);
    assert.doesNotMatch(body, /<dialog[^>]*aria-labelledby="slot-detail-heading"/);
    assert.match(body, /00:00 – 04:00 · 4 quiet hours/);
    assert.match(body, /tabindex="0"[^>]*data-date="2026-12-14"[^>]*data-hour="4"/);
    assert.match(body, /tabindex="-1"[^>]*data-date="2026-12-15"[^>]*data-hour="4"/);
    assert.match(body, /aria-label="Book slot on Monday, Dec 14 at 04:00"/);
    assert.match(
      body,
      /aria-label="Book slot on Monday, Dec 14"[^>]*>\s*(?:<!--[^>]*-->\s*)*\+ Book/,
    );
    assert.match(body, /aria-label="Selected machine status"/);
    assert.match(body, /homelab-1 · online · x86-64 · fuzz/);
  });

  it("renders cross-route links across detail, recurring, and booking UI", () => {
    const fuzzSlot = {
      publicId: SLOT_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      schedulePublicId: SCHEDULE_ID,
      scheduleDate: "2026-12-17",
      scheduleTimeZone: "UTC",
      kind: "fuzz",
      capacityUnit: "m1",
      startsAt: "2026-12-17T04:00:00.000Z",
      endsAt: "2026-12-17T06:00:00.000Z",
      status: "completed",
      runId: "42",
      runPublicId: RUN_PUBLIC_ID,
      runState: "succeeded",
      hasCrashedJob: false,
      failureReason: null,
      createdAt: null,
      updatedAt: null,
      shardIndex: null,
      shardCount: null,
    };

    const fuzzDetail = render(slotDetailPanelComponent, {
      props: {
        detail: { slot: fuzzSlot, schedule: null, run: null, jobs: [] },
        projects: [],
        workers: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-17T10:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.match(fuzzDetail.body, /href="\/projects\/elo"/);
    assert.match(fuzzDetail.body, /href="\/projects\/elo\/fuzzing"/);
    assert.match(fuzzDetail.body, /href="\/machines"/);
    assert.match(fuzzDetail.body, /href="\/runs\/42"/);

    const mutationDetail = render(slotDetailPanelComponent, {
      props: {
        detail: { slot: { ...fuzzSlot, kind: "mutation" }, schedule: null, run: null, jobs: [] },
        projects: [],
        workers: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-17T10:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.match(mutationDetail.body, /href="\/projects\/elo\/mutants"/);

    const emptyBooking = render(bookingFormComponent, {
      props: {
        mode: { kind: "new" },
        projects: [],
        workers: [],
        existingSlots: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-17T10:00:00.000Z"),
        serverProblem: null,
        onClose: () => {},
        onSuccess: () => {},
      },
    });
    assert.match(emptyBooking.body, /href="\/projects"/);

    const fallbackEditBooking = render(bookingFormComponent, {
      props: {
        mode: { kind: "edit-slot", slot: { ...fuzzSlot, status: "scheduled" } },
        projects: [],
        workers: [],
        existingSlots: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-16T10:00:00.000Z"),
        serverProblem: null,
        onClose: () => {},
        onSuccess: () => {},
      },
    });
    assert.match(
      fallbackEditBooking.body,
      /<option[^>]*value="01950000-0000-7000-8000-000000000001"[^>]*>elo<\/option>/,
    );
    assert.doesNotMatch(fallbackEditBooking.body, /SyncProjectConfig/);
  });

  it("filters Next up, calendar, and Recurring schedules and renders reset empty states", () => {
    const matchingSlot = {
      publicId: SLOT_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      schedulePublicId: SCHEDULE_ID,
      scheduleDate: "2026-12-17",
      scheduleTimeZone: "UTC",
      kind: "mutation",
      capacityUnit: "m1",
      startsAt: "2026-12-17T10:00:00.000Z",
      endsAt: "2026-12-17T12:00:00.000Z",
      status: "scheduled",
      runId: null,
      runPublicId: null,
      runState: null,
      hasCrashedJob: false,
      failureReason: null,
      createdAt: null,
      updatedAt: null,
      shardIndex: 1,
      shardCount: 7,
    };
    const hiddenSlot = {
      ...matchingSlot,
      publicId: "01950000-0000-7000-8000-000000000299",
      projectPublicId: OTHER_PROJECT_ID,
      projectSlug: "garimpo",
      kind: "fuzz",
      capacityUnit: "m2",
      shardIndex: null,
      shardCount: null,
    };
    const matchingSchedule = {
      publicId: SCHEDULE_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      kind: "mutation",
      capacityUnit: "m1",
      daysOfWeek: scheduleLib.everyNightDays(),
      startMinuteOfDay: 600,
      timeZone: "UTC",
      durationSeconds: 7200,
      enabled: true,
      createdAt: null,
      updatedAt: null,
      shardCount: 7,
      nextShard: 2,
      shardCoverage: null,
    };
    const hiddenSchedule = {
      ...matchingSchedule,
      publicId: "01950000-0000-7000-8000-000000000199",
      projectPublicId: OTHER_PROJECT_ID,
      projectSlug: "garimpo",
      kind: "fuzz",
      capacityUnit: "m2",
      shardCount: null,
      nextShard: null,
    };

    const filtered = render(schedulePage, {
      props: {
        data: {
          pageTitle: "Schedule",
          problem: null,
          ciSchedules: [],
          ciSchedulesProblem: null,
          ciScheduleRuns: [],
          ciScheduleRunsProblem: null,
          loadedAt: "2026-12-17T08:00:00.000Z",
          weekStart: "2026-12-14",
          machineFilter: "m1",
          projectFilter: "elo",
          kindFilter: "mutation",
          selectedSlotId: null,
          selectedSlotState: { kind: "none" },
          queryPrefill: { openBooking: false },
          projects: [
            {
              publicId: ELO_PROJECT_ID,
              slug: "elo",
              enabled: true,
              config: { status: "not_synced" },
            },
            {
              publicId: OTHER_PROJECT_ID,
              slug: "garimpo",
              enabled: true,
              config: { status: "not_synced" },
            },
          ],
          workers: [],
          schedules: [matchingSchedule, hiddenSchedule],
          slots: [matchingSlot, hiddenSlot],
        },
        form: null,
      },
    });

    assert.match(filtered.body, /Filtered: m1 · elo · Mutation/);
    assert.match(filtered.body, /1 of 2/);
    assert.match(filtered.body, /href="\/projects\/elo"/);
    assert.match(filtered.body, /href="\/machines"/);
    assert.ok(
      filtered.body.includes(
        'href="/schedule?week=2026-12-21&amp;machine=m1' +
          '&amp;project=elo&amp;kind=mutation&amp;book=0"',
      ),
    );
    assert.doesNotMatch(filtered.body, /href="\/projects\/garimpo"/);

    const emptyFiltered = render(schedulePage, {
      props: {
        data: {
          pageTitle: "Schedule",
          problem: null,
          ciSchedules: [],
          ciSchedulesProblem: null,
          ciScheduleRuns: [],
          ciScheduleRunsProblem: null,
          loadedAt: "2026-12-17T08:00:00.000Z",
          weekStart: "2026-12-14",
          machineFilter: "m1",
          projectFilter: "garimpo",
          kindFilter: "mutation",
          selectedSlotId: null,
          selectedSlotState: { kind: "none" },
          queryPrefill: { openBooking: false },
          projects: [],
          workers: [],
          schedules: [matchingSchedule],
          slots: [matchingSlot],
        },
        form: null,
      },
    });
    assert.match(emptyFiltered.body, /No slots match the current filters/);
    assert.match(emptyFiltered.body, /No recurring schedules match the current filters/);
    assert.match(emptyFiltered.body, /Clear filters/);
  });

  it("hides the empty-slots banner for a project-only filter with visible CI runs", () => {
    /** @param {Record<string, unknown>} overrides */
    const renderWith = (overrides) =>
      render(schedulePage, {
        props: {
          data: {
            pageTitle: "Schedule",
            problem: null,
            ciSchedules: [],
            ciSchedulesProblem: null,
            ciScheduleRuns: [],
            ciScheduleRunsProblem: null,
            loadedAt: "2026-12-17T08:00:00.000Z",
            weekStart: "2026-12-14",
            machineFilter: null,
            projectFilter: "elo",
            kindFilter: null,
            selectedSlotId: null,
            selectedSlotState: { kind: "none" },
            queryPrefill: { openBooking: false },
            projects: [],
            workers: [],
            schedules: [],
            slots: [],
            ...overrides,
          },
          form: null,
        },
      });

    const eachCiRun = {
      schedulePublicId: "01950000-0000-7000-8000-000000000901",
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      name: "nightly-check",
      cronExpression: "0 3 * * *",
      branch: "main",
      timeZone: "UTC",
      runs: {
        kind: "each",
        occurrences: [{ scheduledAt: "2026-12-17T03:00:00.000Z", outcome: { kind: "upcoming" } }],
      },
    };

    const hourlyCiRun = {
      schedulePublicId: "01950000-0000-7000-8000-000000000902",
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      name: "frequent-smoke",
      cronExpression: "*/15 * * * *",
      branch: "main",
      timeZone: "UTC",
      runs: {
        kind: "hourly",
        hours: [
          {
            startsAt: "2026-12-17T03:00:00.000Z",
            upcoming: 4,
            started: 0,
            skipped: 0,
            missed: 0,
          },
        ],
      },
    };

    const projectOnlyEach = renderWith({ ciScheduleRuns: [eachCiRun] });
    assert.doesNotMatch(projectOnlyEach.body, /No slots match the current filters/);

    const projectOnlyHourly = renderWith({ ciScheduleRuns: [hourlyCiRun] });
    assert.doesNotMatch(projectOnlyHourly.body, /No slots match the current filters/);

    const projectOnlyEmptyRuns = renderWith({ ciScheduleRuns: [] });
    assert.match(projectOnlyEmptyRuns.body, /No slots match the current filters/);

    const projectOnlyEmptyOccurrences = renderWith({
      ciScheduleRuns: [
        { ...eachCiRun, runs: { kind: "each", occurrences: [] } },
        { ...hourlyCiRun, runs: { kind: "hourly", hours: [] } },
      ],
    });
    assert.match(projectOnlyEmptyOccurrences.body, /No slots match the current filters/);

    const projectOnlyOutOfWeekEach = renderWith({
      ciScheduleRuns: [
        {
          ...eachCiRun,
          runs: {
            kind: "each",
            occurrences: [
              { scheduledAt: "2026-12-13T23:00:00.000Z", outcome: { kind: "missed" } },
              { scheduledAt: "2026-12-21T03:00:00.000Z", outcome: { kind: "upcoming" } },
            ],
          },
        },
      ],
    });
    assert.match(projectOnlyOutOfWeekEach.body, /No slots match the current filters/);

    const projectOnlyOutOfWeekHourly = renderWith({
      ciScheduleRuns: [
        {
          ...hourlyCiRun,
          runs: {
            kind: "hourly",
            hours: [
              {
                startsAt: "2026-12-21T03:00:00.000Z",
                upcoming: 4,
                started: 0,
                skipped: 0,
                missed: 0,
              },
            ],
          },
        },
      ],
    });
    assert.match(projectOnlyOutOfWeekHourly.body, /No slots match the current filters/);

    const projectOnlyOtherProjectRuns = renderWith({
      ciScheduleRuns: [
        {
          ...eachCiRun,
          projectPublicId: OTHER_PROJECT_ID,
          projectSlug: "garimpo",
        },
      ],
    });
    assert.match(projectOnlyOtherProjectRuns.body, /No slots match the current filters/);

    const withMachineFilter = renderWith({
      machineFilter: "m1",
      ciScheduleRuns: [eachCiRun],
    });
    assert.match(withMachineFilter.body, /No slots match the current filters/);

    const withKindFilter = renderWith({
      kindFilter: "fuzz",
      ciScheduleRuns: [eachCiRun],
    });
    assert.match(withKindFilter.body, /No slots match the current filters/);

    assert.equal(
      scheduleLib.hasCiScheduleRunsInWeek(
        [
          {
            ...eachCiRun,
            runs: {
              kind: "each",
              occurrences: [
                { scheduledAt: "2026-12-14T01:00:00.000Z", outcome: { kind: "missed" } },
              ],
            },
          },
        ],
        "2026-12-14",
        "UTC",
      ),
      true,
    );
    assert.equal(
      scheduleLib.hasCiScheduleRunsInWeek(
        [
          {
            ...eachCiRun,
            runs: {
              kind: "each",
              occurrences: [
                { scheduledAt: "2026-12-14T01:00:00.000Z", outcome: { kind: "missed" } },
              ],
            },
          },
        ],
        "2026-12-14",
        "America/Sao_Paulo",
      ),
      false,
    );
    assert.equal(
      scheduleLib.hasCiScheduleRunsInWeek(
        [
          {
            ...eachCiRun,
            runs: {
              kind: "each",
              occurrences: [
                { scheduledAt: "2026-12-21T01:00:00.000Z", outcome: { kind: "upcoming" } },
              ],
            },
          },
        ],
        "2026-12-14",
        "America/Sao_Paulo",
      ),
      true,
    );

    assert.equal(scheduleLib.shouldShowEmptySlotsBanner({}, 0, false), false);
    assert.equal(scheduleLib.shouldShowEmptySlotsBanner({ project: "elo" }, 1, false), false);
    assert.equal(scheduleLib.shouldShowEmptySlotsBanner({ project: "elo" }, 0, true), false);
    assert.equal(scheduleLib.shouldShowEmptySlotsBanner({ project: "elo" }, 0, false), true);
    assert.equal(
      scheduleLib.shouldShowEmptySlotsBanner({ project: "elo", machine: "m1" }, 0, true),
      true,
    );
    assert.equal(
      scheduleLib.shouldShowEmptySlotsBanner({ project: "elo", kind: "fuzz" }, 0, true),
      true,
    );
    assert.throws(
      () => scheduleLib.shouldShowEmptySlotsBanner({ project: "elo" }, -1, false),
      /non-negative/,
    );
    assert.throws(
      () => scheduleLib.hasCiScheduleRunsInWeek([], "not-a-date", "UTC"),
      /valid weekStartDateKey/,
    );
    assert.throws(
      () => scheduleLib.hasCiScheduleRunsInWeek([], "2026-12-14", "Not/A_Zone"),
      /valid IANA time zone/,
    );
  });

  describe("week calendar", () => {
    const WEEK_START = "2026-12-21";
    const THURSDAY = "2026-12-24";

    /** @param {Record<string, unknown>} overrides */
    function weekSlot(overrides) {
      return /** @type {import("../src/lib/schedule").SlotView} */ ({
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "garimpo",
        schedulePublicId: null,
        scheduleDate: null,
        scheduleTimeZone: "UTC",
        kind: "fuzz",
        capacityUnit: "homelab-1",
        status: "scheduled",
        runId: null,
        runPublicId: null,
        runState: null,
        hasCrashedJob: false,
        failureReason: null,
        createdAt: null,
        updatedAt: null,
        shardIndex: null,
        shardCount: null,
        ...overrides,
      });
    }

    const WEEK_SLOTS = [
      weekSlot({
        publicId: "slot-mon-running",
        startsAt: "2026-12-21T09:00:00.000Z",
        endsAt: "2026-12-21T13:00:00.000Z",
        status: "active",
      }),
      weekSlot({
        publicId: "slot-thu-1",
        projectSlug: "lune",
        kind: "mutation",
        startsAt: "2026-12-24T14:00:00.000Z",
        endsAt: "2026-12-24T18:00:00.000Z",
        shardIndex: 2,
        shardCount: 7,
      }),
      weekSlot({
        publicId: "slot-thu-2",
        capacityUnit: "ci-server",
        startsAt: "2026-12-24T14:00:00.000Z",
        endsAt: "2026-12-24T18:00:00.000Z",
        status: "active",
      }),
      weekSlot({
        publicId: "slot-thu-3",
        projectSlug: "hohoyou",
        kind: "mutation",
        capacityUnit: "homelab-3",
        startsAt: "2026-12-24T14:00:00.000Z",
        endsAt: "2026-12-24T17:00:00.000Z",
        status: "completed",
        shardIndex: 3,
        shardCount: 7,
      }),
    ];

    /**
     * @param {number} nowHour
     * @param {readonly number[]} [expandedHours]
     */
    function weekBands(nowHour, expandedHours = []) {
      return weekCalendarLib.buildCalendarBands({
        days: scheduleLib.weekDateKeys(WEEK_START),
        segmentsByDay: scheduleLib.segmentSlotsForWeek(WEEK_SLOTS, WEEK_START, "UTC"),
        ciEntriesByDay: scheduleLib.groupCiScheduleRunsByDay([], new Map(), WEEK_START, "UTC"),
        now: { dateKey: THURSDAY, hour: nowHour },
        expandedHours: new Set(expandedHours),
      });
    }

    /** @param {number} nowHour @param {readonly number[]} [expandedHours] */
    function bandSummary(nowHour, expandedHours) {
      return weekBands(nowHour, expandedHours).map(
        (band) =>
          `${band.id} ${weekCalendarLib.bandRangeLabel(band)}` +
          (band.kind === "idle" && band.expanded ? " expanded" : ""),
      );
    }

    /** @param {readonly import("../src/lib/schedule").SlotView[]} slots */
    function renderCalendar(slots) {
      return render(weekCalendarComponent, {
        props: {
          slots,
          ciSchedules: [],
          ciScheduleRuns: [],
          weekStart: WEEK_START,
          browserTimeZone: "UTC",
          now: new Date("2026-12-24T15:20:00.000Z"),
          selectedSlotId: null,
          slotHref: (/** @type {string} */ id) => `/schedule?slot=${id}`,
          onSelectOpenSlot: () => {},
        },
      }).body;
    }

    it("collapses runs of three idle hours and keeps shorter gaps and the current hour", () => {
      assert.deepEqual(bandSummary(15), [
        "idle-0 00:00 – 09:00",
        "hours-9 09:00 – 18:00",
        "idle-18 18:00 – 24:00",
      ]);
      assert.deepEqual(bandSummary(3), [
        "idle-0 00:00 – 03:00",
        "hours-3 03:00 – 04:00",
        "idle-4 04:00 – 09:00",
        "hours-9 09:00 – 18:00",
        "idle-18 18:00 – 24:00",
      ]);
      assert.deepEqual(bandSummary(2), [
        "hours-0 00:00 – 03:00",
        "idle-3 03:00 – 09:00",
        "hours-9 09:00 – 18:00",
        "idle-18 18:00 – 24:00",
      ]);
    });

    it("keeps an expanded band open when the current hour moves into it", () => {
      const evening = [18, 19, 20, 21, 22, 23];
      assert.deepEqual(bandSummary(17, evening).slice(1), [
        "hours-9 09:00 – 18:00",
        "idle-18 18:00 – 24:00 expanded",
      ]);
      assert.deepEqual(bandSummary(18, evening).slice(1), [
        "hours-9 09:00 – 19:00",
        "idle-19 19:00 – 24:00 expanded",
      ]);
    });

    it("moves keyboard focus over the visible hours only", () => {
      const collapsed = weekCalendarLib.visibleBandHours(weekBands(15));
      assert.deepEqual(collapsed, [9, 10, 11, 12, 13, 14, 15, 16, 17]);
      const expanded = weekCalendarLib.visibleBandHours(weekBands(15, [0, 1, 2, 3, 4, 5, 6, 7, 8]));
      assert.equal(expanded.length, 18);
      assert.equal(expanded[0], 0);

      assert.equal(weekCalendarLib.resolveFocusedHour(null, collapsed), 9);
      assert.equal(weekCalendarLib.resolveFocusedHour(2, collapsed), 9);
      assert.equal(weekCalendarLib.resolveFocusedHour(10, collapsed), 10);
      assert.equal(weekCalendarLib.resolveFocusedHour(22, collapsed), 17);
      assert.equal(weekCalendarLib.resolveFocusedHour(5, []), null);
    });

    it("groups the slots past the second lane by when they are hidden", () => {
      const thursday = scheduleLib.segmentSlotsForWeek(WEEK_SLOTS, WEEK_START, "UTC")[THURSDAY];
      const [group, ...others] = weekCalendarLib.groupHiddenSegments(thursday);
      assert.equal(others.length, 0);
      assert.equal(group.id, `overflow-${THURSDAY}-slot-thu-3`);
      assert.equal(group.hiddenCount, 1);
      assert.equal(group.segments.length, 3);

      /** @param {string} publicId @param {string} from @param {string} to */
      const mondaySlot = (publicId, from, to) =>
        weekSlot({
          publicId,
          startsAt: `2026-12-21T${from}:00.000Z`,
          endsAt: `2026-12-21T${to}:00.000Z`,
        });
      const monday = scheduleLib.segmentSlotsForWeek(
        [
          mondaySlot("all-day", "00:00", "20:00"),
          mondaySlot("early-a", "00:00", "04:00"),
          mondaySlot("early-b", "00:00", "04:00"),
          mondaySlot("late-a", "10:00", "14:00"),
          mondaySlot("late-b", "10:00", "14:00"),
        ],
        WEEK_START,
        "UTC",
      )[WEEK_START];
      assert.deepEqual(
        weekCalendarLib.groupHiddenSegments(monday).map(({ startMinute, endMinute, segments }) => ({
          startMinute,
          endMinute,
          slots: segments.map((segment) => segment.slot.publicId),
        })),
        [
          { startMinute: 0, endMinute: 240, slots: ["all-day", "early-a", "early-b"] },
          { startMinute: 600, endMinute: 840, slots: ["all-day", "late-a", "late-b"] },
        ],
      );
    });

    it("renders the grid from lg with only the visible hours", () => {
      const body = renderCalendar(WEEK_SLOTS);
      assert.match(body, /\blg:block\b/);
      assert.match(body, /\blg:hidden\b/);
      assert.doesNotMatch(body, /\bmd:(?:block|hidden)\b/);
      assert.match(body, /00:00 – 09:00 · 9 quiet hours/);
      assert.match(body, /18:00 – 24:00 · 6 quiet hours/);
      assert.match(body, /aria-label="Expand 00:00 – 09:00"/);
      assert.equal(body.match(/data-hour="/g)?.length, 9 * 7);
      assert.equal(body.match(/tabindex="0"[^>]*data-hour="/g)?.length, 1);
      assert.match(body, /aria-label="\+1 more overlapping slot on Thursday, Dec 24"/);
      assert.match(body, /tracking-tight">Today<\/span>/);
      assert.match(body, /tracking-tight">shard 2\/7<\/span>/);
      assert.match(body, /tracking-tight">running<\/span>/);
    });

    it("uses the shared badge for the slot and shard states in the detail panel", () => {
      const { body } = render(slotDetailPanelComponent, {
        props: {
          detail: {
            slot: { ...WEEK_SLOTS[1], status: "active", hasCrashedJob: true },
            schedule: null,
            run: null,
            jobs: [
              {
                id: "1",
                publicId: JOB_A_PUBLIC_ID,
                name: "mutation:core",
                targetName: "core",
                kind: "mutation",
                state: "running",
                attempt: 1,
                maxAttempts: 1,
                exitCode: null,
                budgetSeconds: 3600,
                shard: { index: 2, count: 7 },
                startedAt: "2026-12-24T14:00:00.000Z",
                stoppingAt: null,
                finishedAt: null,
              },
            ],
          },
          projects: [],
          workers: [],
          browserTimeZone: "UTC",
          now: new Date("2026-12-24T15:20:00.000Z"),
          closeHref: "/schedule",
          onEditSchedule: () => {},
          onEditSlot: () => {},
          onActionCompleted: () => {},
        },
      });
      assert.match(body, /tracking-tight">running<\/span>/);
      assert.equal(body.match(/tracking-tight">shard 2\/7<\/span>/g)?.length, 2);
      assert.match(body, /tracking-tight">crash found<\/span>/);
      assert.doesNotMatch(body, /border-category-border/);
    });
  });
});

describe("schedule end-to-end HTTP flow", () => {
  it("books elo nightly fuzzing, rejects conflicts, starts, watches, and cancels", async () => {
    const projectOptions = await controlSession.run(TOKEN, serverScheduleLib.listProjectOptions);
    const eloOption = projectOptions.find((project) => project.slug === "elo");
    const garimpoOption = projectOptions.find((project) => project.slug === "garimpo");
    assert.equal(eloOption?.config.status, "synced");
    assert.equal(garimpoOption?.config.status, "not_synced");

    const initial = await fetch(`${origin}/schedule`, { headers: { cookie: COOKIE } });
    const initialHtml = await initial.text();
    assert.equal(initial.status, 200);
    assert.match(initialHtml, /<title>Schedule \| garimpo<\/title>/);
    assert.match(initialHtml, /href="\/schedule"/);

    const bookRes = await postAction("/schedule?/book", {
      projectPublicId: ELO_PROJECT_ID,
      kind: "fuzz",
      capacityUnit: "homelab-1",
      repeat: "every_night",
      startTime: "01:00",
      durationMinutes: "240",
      timeZone: "UTC",
    });
    assert.equal(bookRes.status, 200);
    assert.ok(lastCreateScheduleReq !== null);
    assert.equal(lastCreateScheduleReq.projectPublicId, ELO_PROJECT_ID);
    assert.equal(lastCreateScheduleReq.kind.kind.oneofKind, "fuzz");
    assert.equal(lastCreateScheduleReq.startMinuteOfDay, 60);
    assert.equal(lastCreateScheduleReq.durationSeconds, 14400);
    assert.equal(lastCreateScheduleReq.daysOfWeek.monday, true);
    assert.equal(lastCreateScheduleReq.daysOfWeek.sunday, true);

    rejectNextCreateConflict = true;
    const conflictRes = await postAction("/schedule?/book", {
      projectPublicId: ELO_PROJECT_ID,
      kind: "fuzz",
      capacityUnit: "homelab-1",
      repeat: "every_night",
      startTime: "02:00",
      durationMinutes: "120",
      timeZone: "UTC",
    });
    const conflictJson = await conflictRes.json();
    assert.equal(conflictJson.type, "failure");
    assert.equal(conflictJson.status, 409);

    const startRes = await postAction("/schedule?/startSlotNow", {
      slotPublicId: SLOT_ID,
    });
    assert.equal(startRes.status, 200);
    assert.equal(mockSlots[0].status, 2);

    const detailRes = await fetch(`${origin}/schedule?slot=${SLOT_ID}`, {
      headers: { cookie: COOKIE },
    });
    const detailHtml = await detailRes.text();
    assert.equal(detailRes.status, 200);
    assert.match(detailHtml, /Jobs \(2\)/);
    assert.match(detailHtml, />parser</);
    assert.match(detailHtml, />evaluator</);
    assert.match(detailHtml, /href="\/runs\/77#job-501"/);
    assert.match(detailHtml, /href="\/runs\/77#job-502"/);

    const cancelRes = await postAction("/schedule?/cancelSlot", {
      slotPublicId: SLOT_ID,
    });
    assert.equal(cancelRes.status, 200);
    assert.equal(mockSlots[0].status, 4);

    const pauseRes = await postAction("/schedule?/setScheduleEnabled", {
      schedulePublicId: SCHEDULE_ID,
      enabled: "false",
    });
    assert.equal(pauseRes.status, 200);
    assert.equal(mockSchedules[0].enabled, false);
  });

  it("handles extreme weeks, slot load errors, and invalid booking inputs", async () => {
    const extremeWeek = await fetch(`${origin}/schedule?week=9999-12-31`, {
      headers: { cookie: COOKIE },
    });
    assert.equal(extremeWeek.status, 200);

    failNextGetSlotUnavailable = true;
    const slotErrRes = await fetch(`${origin}/schedule?slot=${SLOT_ID}`, {
      headers: { cookie: COOKIE },
    });
    const slotErrHtml = await slotErrRes.text();
    assert.equal(slotErrRes.status, 200);
    assert.match(slotErrHtml, /Could not load the requested slot/);
    assert.doesNotMatch(slotErrHtml, /The requested slot was not found/);

    const missingRes = await fetch(`${origin}/schedule?slot=${SLOT_ID}`, {
      headers: { cookie: COOKIE },
    });
    const missingHtml = await missingRes.text();
    assert.equal(missingRes.status, 200);
    assert.match(missingHtml, /The requested slot was not found/);

    const badUnitRes = await postAction("/schedule?/book", {
      projectPublicId: ELO_PROJECT_ID,
      kind: "fuzz",
      capacityUnit: "Homelab.1",
      repeat: "every_night",
      startTime: "01:00",
      durationMinutes: "60",
      timeZone: "UTC",
    });
    const badUnitJson = await badUnitRes.json();
    assert.equal(badUnitJson.type, "failure");
    assert.equal(badUnitJson.status, 400);

    const missingTzRes = await postAction("/schedule?/book", {
      projectPublicId: ELO_PROJECT_ID,
      kind: "fuzz",
      capacityUnit: "homelab-1",
      repeat: "every_night",
      startTime: "01:00",
      durationMinutes: "60",
      timeZone: "",
    });
    const missingTzJson = await missingTzRes.json();
    assert.equal(missingTzJson.type, "failure");
    assert.equal(missingTzJson.status, 400);

    const badEnabledRes = await postAction("/schedule?/updateSchedule", {
      schedulePublicId: SCHEDULE_ID,
      kind: "fuzz",
      capacityUnit: "homelab-1",
      repeat: "every_night",
      startTime: "01:00",
      durationMinutes: "60",
      timeZone: "UTC",
      enabled: "maybe",
    });
    const badEnabledJson = await badEnabledRes.json();
    assert.equal(badEnabledJson.type, "failure");
    assert.equal(badEnabledJson.status, 400);

    const badShardRes = await postAction("/schedule?/book", {
      projectPublicId: ELO_PROJECT_ID,
      kind: "mutation",
      capacityUnit: "homelab-1",
      repeat: "every_night",
      startTime: "01:00",
      durationMinutes: "60",
      timeZone: "UTC",
      shardCount: "32",
    });
    const badShardJson = await badShardRes.json();
    assert.equal(badShardJson.type, "failure");
    assert.equal(badShardJson.status, 400);

    const emptyShardRes = await postAction("/schedule?/updateSchedule", {
      schedulePublicId: SCHEDULE_ID,
      kind: "mutation",
      capacityUnit: "homelab-1",
      repeat: "every_night",
      startTime: "01:00",
      durationMinutes: "60",
      timeZone: "UTC",
      enabled: "true",
      shardCount: "",
    });
    const emptyShardJson = await emptyShardRes.json();
    assert.equal(emptyShardJson.type, "failure");
    assert.equal(emptyShardJson.status, 400);

    const mutBookRes = await postAction("/schedule?/book", {
      projectPublicId: ELO_PROJECT_ID,
      kind: "mutation",
      capacityUnit: "homelab-1",
      repeat: "every_night",
      startTime: "01:00",
      durationMinutes: "120",
      timeZone: "UTC",
      shardCount: "7",
    });
    assert.equal(mutBookRes.status, 200);
    assert.equal(lastCreateScheduleReq.kind.kind.oneofKind, "mutation");
    assert.equal(lastCreateScheduleReq.shardCount, 7);

    const serverSchedule = await vite.ssrLoadModule("/src/lib/server/schedule.ts");
    const baseScheduleProto = {
      publicId: SCHEDULE_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      kind: 2,
      capacityUnit: "homelab-1",
      daysOfWeek: scheduleLib.everyNightDays(),
      startMinuteOfDay: 60,
      timeZone: "UTC",
      durationSeconds: 3600,
      enabled: true,
      shardCount: 7,
      nextShard: 1,
      shardCoverage: {
        shardCount: 7,
        nextShard: 1,
        recentSlotsCount: 2,
        coveredShards: [0, 6],
      },
    };
    assert.throws(() => serverSchedule.scheduleView({ ...baseScheduleProto, kind: 1 }));
    assert.throws(() =>
      serverSchedule.scheduleView({ ...baseScheduleProto, shardCoverage: undefined }),
    );
    assert.throws(() =>
      serverSchedule.scheduleView({
        ...baseScheduleProto,
        shardCoverage: {
          shardCount: 7,
          nextShard: 2,
          recentSlotsCount: 2,
          coveredShards: [0, 6],
        },
      }),
    );
    assert.throws(() =>
      serverSchedule.scheduleView({
        ...baseScheduleProto,
        shardCoverage: {
          shardCount: 7,
          nextShard: 1,
          recentSlotsCount: 2,
          coveredShards: [0, 0],
        },
      }),
    );
    assert.throws(() =>
      serverSchedule.scheduleView({
        ...baseScheduleProto,
        shardCoverage: {
          shardCount: 7,
          nextShard: 1,
          recentSlotsCount: 1,
          coveredShards: [0, 1],
        },
      }),
    );

    const baseSlotProto = {
      publicId: SLOT_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      kind: 2,
      capacityUnit: "homelab-1",
      startsAt: { seconds: 1_700_000_000n, nanos: 0 },
      endsAt: { seconds: 1_700_003_600n, nanos: 0 },
      status: 2,
      runId: 88n,
      hasCrashedJob: false,
      shardIndex: 0,
      shardCount: 7,
    };
    assert.throws(() => serverSchedule.slotView({ ...baseSlotProto, kind: 1 }));
    assert.throws(() => serverSchedule.slotView({ ...baseSlotProto, status: 1, runId: undefined }));
  });

  it("prefills booking drawer from query params and ignores invalid ones", async () => {
    const validRes = await fetch(`${origin}/schedule?project=garimpo&kind=mutation`, {
      headers: { cookie: COOKIE },
    });
    const validHtml = await validRes.text();
    assert.equal(validRes.status, 200);
    assert.match(validHtml, /<dialog[^>]*aria-labelledby="booking-form-heading"/);
    assert.match(validHtml, new RegExp(`value="${OTHER_PROJECT_ID}"[^>]*selected`));
    assert.match(validHtml, /name="kind"[^>]*value="mutation"[^>]*checked/);

    const invalidRes = await fetch(`${origin}/schedule?project=does-not-exist&kind=bogus`, {
      headers: { cookie: COOKIE },
    });
    const invalidHtml = await invalidRes.text();
    assert.equal(invalidRes.status, 200);
    assert.doesNotMatch(invalidHtml, /<dialog[^>]*aria-labelledby="booking-form-heading"/);

    const disabledRes = await fetch(`${origin}/schedule?project=garimpo&kind=mutation&book=0`, {
      headers: { cookie: COOKIE },
    });
    const disabledHtml = await disabledRes.text();
    assert.equal(disabledRes.status, 200);
    assert.doesNotMatch(disabledHtml, /<dialog[^>]*aria-labelledby="booking-form-heading"/);
  });

  it("surfaces garimpo.toml sync errors in missingTargetsNotice", () => {
    const failedUnsynced = {
      publicId: OTHER_PROJECT_ID,
      slug: "garimpo",
      enabled: true,
      config: /** @type {const} */ ({ status: "not_synced" }),
      configSyncError: "unknown field `bogus`",
    };
    const neverSynced = {
      publicId: OTHER_PROJECT_ID,
      slug: "garimpo",
      enabled: true,
      config: /** @type {const} */ ({ status: "not_synced" }),
      configSyncError: null,
    };
    const failedSynced = {
      publicId: ELO_PROJECT_ID,
      slug: "elo",
      enabled: true,
      config: { status: /** @type {const} */ ("synced"), targets: [] },
      configSyncError: "invalid TOML syntax",
    };

    const bookingFailed = scheduleLib.missingTargetsNotice(failedUnsynced, "fuzz", {
      kind: "booking",
    });
    assert.match(bookingFailed, /garimpo's garimpo\.toml failed to sync: unknown field `bogus`/);
    assert.doesNotMatch(bookingFailed, /has never been synced/);

    const slotFailed = scheduleLib.missingTargetsNotice(failedUnsynced, "mutation", {
      kind: "slot",
      fallbackSlug: "garimpo",
    });
    assert.match(slotFailed, /before starting this slot\./);

    const bookingNeverSynced = scheduleLib.missingTargetsNotice(neverSynced, "fuzz", {
      kind: "booking",
    });
    assert.match(bookingNeverSynced, /has never been synced/);
    assert.match(bookingNeverSynced, /Push garimpo.toml to its default branch to sync targets/);
    assert.doesNotMatch(bookingNeverSynced, /SyncProjectConfig/);

    const syncedWithError = scheduleLib.missingTargetsNotice(failedSynced, "fuzz", {
      kind: "booking",
    });
    assert.match(syncedWithError, /Latest garimpo\.toml sync failed: invalid TOML syntax\./);
  });

  it("parses machine, project, and kind query params for week links", async () => {
    const res = await fetch(
      `${origin}/schedule?week=2026-12-14&machine=homelab-1&project=elo&kind=mutation&book=0`,
      { headers: { cookie: COOKIE } },
    );
    const html = await res.text();
    assert.equal(res.status, 200);
    assert.match(html, /Filtered: homelab-1 · elo · Mutation/);
    for (const week of ["2026-12-07", "2026-12-21"]) {
      const href = html.match(new RegExp(`href="(/schedule\\?week=${week}[^"]*)"`))?.[1];
      assert.ok(href);
      const link = new URL(href.replaceAll("&amp;", "&"), origin);
      assert.equal(link.searchParams.get("machine"), "homelab-1");
      assert.equal(link.searchParams.get("project"), "elo");
      assert.equal(link.searchParams.get("kind"), "mutation");
      const page = await fetch(link, { headers: { cookie: COOKIE } });
      assert.equal(page.status, 200);
      assert.doesNotMatch(await page.text(), /<dialog[^>]*aria-labelledby="booking-form-heading"/);
    }
  });

  it("rejects project filters outside the project slug grammar", async () => {
    const res = await fetch(`${origin}/schedule?project=bad.slug&book=0`, {
      headers: { cookie: COOKIE },
    });
    assert.equal(res.status, 200);
    assert.doesNotMatch(await res.text(), /Clear filters/);
  });

  it("maps lastRun and renders failed last-run reason on the schedule row", async () => {
    const nowTs = protoTs(new Date("2026-12-16T04:00:00.000Z"));
    const refusal =
      "mutation target `elo-mutants` batch Job was refused by the cluster (HTTP 422 Invalid): " +
      "memory limit 8Gi exceeds batch-jobs limit 4Gi";
    const scheduleProto = {
      publicId: SCHEDULE_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      kind: 2,
      capacityUnit: "homelab-1",
      daysOfWeek: scheduleLib.everyNightDays(),
      startMinuteOfDay: 120,
      timeZone: "UTC",
      durationSeconds: 3600,
      enabled: true,
      createdAt: nowTs,
      updatedAt: nowTs,
      shardCount: 7,
      nextShard: 1,
      shardCoverage: {
        shardCount: 7,
        nextShard: 1,
        recentSlotsCount: 1,
        coveredShards: [0],
      },
      lastRun: {
        runId: 404n,
        runPublicId: RUN_PUBLIC_ID,
        state: 4,
        finishedAt: nowTs,
        failureReason: refusal,
      },
    };
    const mapped = serverScheduleLib.scheduleView(scheduleProto);
    assert.deepEqual(mapped.lastRun, {
      runId: "404",
      runPublicId: RUN_PUBLIC_ID,
      state: "failed",
      startedAt: null,
      finishedAt: "2026-12-16T04:00:00.000Z",
      failureReason: refusal,
    });

    mockSchedules = [scheduleProto];
    const res = await fetch(`${origin}/schedule?book=0`, {
      headers: { cookie: COOKIE },
    });
    assert.equal(res.status, 200);
    const html = await res.text();
    assert.match(html, /Last run/);
    assert.match(html, /href="\/runs\/404"/);
    assert.match(html, /#404/);
    assert.match(html, /memory limit 8Gi exceeds batch-jobs limit 4Gi/);
    assert.match(
      html,
      /id="schedule-failure-01950000-0000-7000-8000-000000000101"[^>]*line-clamp-2/,
    );
    assert.match(
      html,
      new RegExp('aria-expanded="false"[^>]*aria-controls="schedule-failure-' + `${SCHEDULE_ID}"`),
    );
    assert.match(
      html,
      /aria-label="Show full reason for [^"]+ failure"[^>]*>[^]*?Show full reason/,
    );

    assert.throws(
      () =>
        serverScheduleLib.scheduleView({
          ...scheduleProto,
          lastRun: { ...scheduleProto.lastRun, state: 0 },
        }),
      /Unexpected RunState/,
    );
    assert.throws(
      () =>
        serverScheduleLib.scheduleView({
          ...scheduleProto,
          lastRun: { ...scheduleProto.lastRun, runPublicId: "" },
        }),
      /invalid run_public_id/,
    );
    assert.throws(
      () =>
        serverScheduleLib.scheduleView({
          ...scheduleProto,
          lastRun: { ...scheduleProto.lastRun, state: 3, failureReason: "stale error" },
        }),
      /failure_reason on state/,
    );
  });

  it("shows a failed slot with the reason of its own run on the schedule page", async () => {
    const endsAt = new Date(Date.now() - 3_600_000);
    const reason = "batch admission denied: 4 CPU exceeds the 1 CPU quota of homelab-1";
    mockSlots = [
      {
        publicId: SLOT_ID,
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        kind: 1,
        capacityUnit: "homelab-1",
        startsAt: protoTs(new Date(endsAt.getTime() - 3_600_000)),
        endsAt: protoTs(endsAt),
        status: 3,
        runId: 405n,
        runPublicId: RUN_PUBLIC_ID,
        runState: 4,
        hasCrashedJob: false,
        createdAt: protoTs(endsAt),
        updatedAt: protoTs(endsAt),
        failureReason: reason,
      },
    ];
    const res = await fetch(`${origin}/schedule?slot=${SLOT_ID}`, {
      headers: { cookie: COOKIE },
    });
    assert.equal(res.status, 200);
    const html = await res.text();
    assert.match(html, /role="alert"[^>]*>[^]*?Run failed/);
    assert.ok(html.includes(`>${reason}</p>`));
    assert.match(html, /bg-status-error-dot[^>]*><\/span>\s*failed/);
  });

  it("renders declarative CI schedules table, badges, filter, and run links", async () => {
    const prev = mockCiSchedules;
    mockCiSchedules = [
      {
        publicId: "01950000-0000-7000-8000-000000000901",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        name: "weekly-audit",
        cronExpression: "0 6 * * 1",
        refName: "refs/heads/main",
        timeZone: "UTC",
        nextRunAt: protoTs(new Date("2026-12-21T06:00:00.000Z")),
        lastFiredAt: protoTs(new Date("2026-12-14T06:00:00.000Z")),
        readiness: 1,
        createdAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
        updatedAt: protoTs(new Date("2026-12-14T06:00:00.000Z")),
      },
      {
        publicId: "01950000-0000-7000-8000-000000000902",
        projectPublicId: OTHER_PROJECT_ID,
        projectSlug: "lune",
        name: "staging-smoke",
        cronExpression: "30 4 * * 1-5",
        refName: "refs/heads/staging",
        timeZone: "America/New_York",
        nextRunAt: protoTs(new Date("2026-12-21T09:30:00.000Z")),
        lastFiredAt: undefined,
        readiness: 3,
        createdAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
        updatedAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
      },
    ];
    try {
      const allRes = await fetch(`${origin}/schedule`, { headers: { cookie: COOKIE } });
      assert.equal(allRes.status, 200);
      const allHtml = await allRes.text();
      assert.match(allHtml, /Declarative CI schedules/);
      assert.match(allHtml, /Synced read-only from/);
      assert.match(allHtml, /2 of 2/);
      assert.match(allHtml, /weekly-audit/);
      assert.match(allHtml, /0 6 \* \* 1/);
      assert.match(allHtml, /staging-smoke/);
      assert.match(allHtml, />Ready</);
      assert.match(allHtml, />Missing branch head</);
      assert.match(allHtml, />Never</);
      assert.match(allHtml, /href="\/runs\?project=elo&amp;trigger=schedule"/);
      assert.match(allHtml, /href="\/runs\?project=lune&amp;trigger=schedule"/);

      const filteredRes = await fetch(`${origin}/schedule?project=elo&book=0`, {
        headers: { cookie: COOKIE },
      });
      assert.equal(filteredRes.status, 200);
      const filteredHtml = await filteredRes.text();
      const renderedMarkup = filteredHtml.split("<script>")[0];
      assert.match(renderedMarkup, /1 of 2/);
      assert.match(renderedMarkup, /weekly-audit/);
      assert.doesNotMatch(renderedMarkup, /staging-smoke/);
    } finally {
      mockCiSchedules = prev;
    }
  });

  const NIGHTLY_ID = "01950000-0000-7000-8000-000000000911";
  const BLOCKED_ID = "01950000-0000-7000-8000-000000000912";

  /** @param {Record<string, unknown>} overrides */
  function ciSchedule(overrides) {
    return {
      publicId: NIGHTLY_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      name: "batch-images",
      cronExpression: "0 1 * * *",
      refName: "refs/heads/main",
      timeZone: "UTC",
      readiness: 1,
      createdAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
      updatedAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
      ...overrides,
    };
  }

  /**
   * @param {string} at
   * @param {Record<string, unknown>} outcome
   */
  function occurrence(at, outcome) {
    return { scheduledAt: protoTs(new Date(at)), outcome };
  }

  it("shows each CI schedule run on the week calendar and links past ones to the run", async () => {
    const prevSchedules = mockCiSchedules;
    const prevRuns = mockCiScheduleRuns;
    const { name, cronExpression, refName, timeZone, projectSlug, projectPublicId } = ciSchedule(
      {},
    );
    const nightly = { name, cronExpression, refName, timeZone, projectSlug, projectPublicId };
    mockCiSchedules = [
      ciSchedule({
        lastRun: {
          scheduledAt: protoTs(new Date("2026-12-15T01:00:00.000Z")),
          runId: 4711n,
          runPublicId: RUN_PUBLIC_ID,
          state: 3,
        },
      }),
      ciSchedule({
        publicId: BLOCKED_ID,
        projectPublicId: OTHER_PROJECT_ID,
        projectSlug: "garimpo",
        name: "blocked-audit",
        readiness: 3,
      }),
    ];
    mockCiScheduleRuns = [
      {
        ...nightly,
        ciSchedulePublicId: NIGHTLY_ID,
        occurrences: {
          oneofKind: "each",
          each: {
            occurrences: [
              occurrence("2026-12-13T01:00:00.000Z", { oneofKind: "missed", missed: {} }),
              occurrence("2026-12-14T01:00:00.000Z", { oneofKind: "missed", missed: {} }),
              occurrence("2026-12-15T01:00:00.000Z", {
                oneofKind: "started",
                started: { runId: 4711n, runPublicId: RUN_PUBLIC_ID, state: 3 },
              }),
              occurrence("2026-12-16T01:00:00.000Z", { oneofKind: "skipped", skipped: 1 }),
              occurrence("2026-12-17T01:00:00.000Z", { oneofKind: "upcoming", upcoming: {} }),
            ],
          },
        },
      },
      {
        ...nightly,
        ciSchedulePublicId: BLOCKED_ID,
        projectPublicId: OTHER_PROJECT_ID,
        projectSlug: "garimpo",
        name: "blocked-audit",
        occurrences: {
          oneofKind: "each",
          each: {
            occurrences: [
              occurrence("2026-12-18T23:30:00.000Z", { oneofKind: "upcoming", upcoming: {} }),
            ],
          },
        },
      },
      {
        ...nightly,
        ciSchedulePublicId: undefined,
        name: undefined,
        cronExpression: "*/5 * * * *",
        occurrences: {
          oneofKind: "hourly",
          hourly: {
            hours: Array.from({ length: 9 * 24 }, (_, hour) => ({
              startsAt: protoTs(new Date(Date.UTC(2026, 11, 13, hour))),
              upcoming: hour < 96 ? 0 : 12,
              started: hour < 96 ? 10 : 0,
              skipped: hour < 96 ? 1 : 0,
              missed: hour < 96 ? 1 : 0,
            })),
          },
        },
      },
    ];
    try {
      const res = await fetch(`${origin}/schedule?week=2026-12-14`, {
        headers: { cookie: COOKIE },
      });
      assert.equal(res.status, 200);
      const markup = (await res.text()).split("<script>")[0];
      assert.equal(lastCiScheduleRunsRange.rangeStart.seconds, 1_797_033_600n + 86_400n);
      assert.equal(
        lastCiScheduleRunsRange.rangeEnd.seconds - lastCiScheduleRunsRange.rangeStart.seconds,
        9n * 86_400n,
      );

      const desktopStart = markup.indexOf('data-ci-schedules="desktop"');
      const phoneStart = markup.indexOf('aria-label="Weekly schedule by day"');
      assert.ok(desktopStart > 0 && phoneStart > desktopStart);
      for (const layout of [markup.slice(desktopStart, phoneStart), markup.slice(phoneStart)]) {
        assert.equal(layout.match(/title="batch-images · elo · 0 1 \* \* \*/g)?.length, 4);
        assert.match(layout, />\s*01:00\s*</);
        assert.match(layout, />Missed</);
        assert.match(layout, />Skipped: project disabled</);
        assert.match(layout, />Upcoming</);
        assert.match(layout, />Won't run: missing branch head</);
        assert.match(
          layout,
          /href="\/runs\/4711"[^>]*aria-label="CI schedule batch-images, elo, 01:00 on [^"]*: Succ/,
        );
        assert.equal(layout.match(/title="\*\/5 \* \* \* \*/g)?.length, 7);
        assert.match(layout, />240 started · 24 skipped · 24 missed</);
        assert.match(layout, />288 upcoming</);
      }
      assert.equal(markup.match(/data-ci-marker=/g)?.length, 5);
      assert.match(markup, /CI schedule, reserves no machine/);
      assert.match(
        markup,
        /href="\/runs\/4711"[^>]*>(?:\s|<!--.*?-->)*<time datetime="2026-12-15T01:00:00.000Z"/,
      );

      const filtered = await fetch(`${origin}/schedule?week=2026-12-14&project=garimpo`, {
        headers: { cookie: COOKIE },
      });
      const filteredMarkup = (await filtered.text()).split("<script>")[0];
      assert.match(filteredMarkup, /title="blocked-audit · garimpo/);
      assert.doesNotMatch(filteredMarkup, /title="batch-images/);
    } finally {
      mockCiSchedules = prevSchedules;
      mockCiScheduleRuns = prevRuns;
    }
  });

  it("keeps the calendar and its slots when the CI schedule runs do not load", async () => {
    failNextListCiScheduleRuns = true;
    const res = await fetch(`${origin}/schedule`, { headers: { cookie: COOKIE } });
    assert.equal(res.status, 200);
    const html = await res.text();
    assert.match(html, /Could not load CI schedules for the calendar/);
    assert.match(html, /aria-label="Weekly schedule by day"/);
    assert.doesNotMatch(html, /data-ci-schedules="desktop"/);
  });

  it("says that a frequent CI schedule won't run while something blocks it", () => {
    const counts = { upcoming: 276, started: 0, skipped: 12, missed: 0 };
    assert.deepEqual(scheduleLib.ciCalendarFrequentStatus(counts, "ready"), {
      label: "12 skipped · 276 upcoming",
      tone: "warning",
    });
    assert.deepEqual(scheduleLib.ciCalendarFrequentStatus(counts, "missing_branch_head"), {
      label: "12 skipped · 276 won't run: missing branch head",
      tone: "error",
    });
    const past = { ...counts, upcoming: 0, missed: 3 };
    assert.deepEqual(scheduleLib.ciCalendarFrequentStatus(past, "project_disabled"), {
      label: "12 skipped · 3 missed",
      tone: "missed",
    });
  });

  it("puts a CI schedule run on the viewer's local day", () => {
    /** @type {any} */
    const nightly = {
      schedulePublicId: NIGHTLY_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "elo",
      name: "batch-images",
      cronExpression: "0 1 * * *",
      branch: "main",
      timeZone: "UTC",
      runs: {
        kind: "each",
        occurrences: [
          { scheduledAt: "2026-12-14T01:00:00.000Z", outcome: { kind: "missed" } },
          { scheduledAt: "2026-12-21T01:00:00.000Z", outcome: { kind: "upcoming" } },
        ],
      },
    };
    /** @param {string} timeZone */
    const placed = (timeZone) =>
      Object.entries(
        scheduleLib.groupCiScheduleRunsByDay([nightly], new Map(), "2026-12-14", timeZone),
      ).flatMap(([dateKey, entries]) =>
        entries.map((entry) => [dateKey, entry.kind === "run" && entry.minuteOfDay]),
      );
    assert.deepEqual(placed("UTC"), [["2026-12-14", 60]]);
    assert.deepEqual(placed("America/Sao_Paulo"), [["2026-12-20", 22 * 60]]);
  });

  it("lists a CI schedule in a zone only the server knows and flags a missing app", async () => {
    const prev = mockCiSchedules;
    mockCiSchedules = [
      {
        publicId: "01950000-0000-7000-8000-000000000903",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        name: "server-zone",
        cronExpression: "0 6 * * 1",
        refName: "refs/heads/main",
        timeZone: "posix/UTC",
        nextRunAt: protoTs(new Date("2026-12-21T06:00:00.000Z")),
        lastFiredAt: undefined,
        readiness: 4,
        createdAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
        updatedAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
      },
    ];
    try {
      const res = await fetch(`${origin}/schedule`, { headers: { cookie: COOKIE } });
      assert.equal(res.status, 200);
      const html = await res.text();
      assert.doesNotMatch(html, /Could not load declarative CI schedules/);
      assert.match(html, /server-zone/);
      assert.match(html, /posix\/UTC/);
      assert.match(html, />App not installed</);
      assert.match(html, />2026-12-21 06:00:00 UTC</);
    } finally {
      mockCiSchedules = prev;
    }
  });

  it("does not claim that no CI schedules are synced when the page fails to load", async () => {
    failNextListSchedules = true;
    const res = await fetch(`${origin}/schedule`, { headers: { cookie: COOKIE } });
    assert.equal(res.status, 200);
    const html = await res.text();
    assert.match(html, /Could not load declarative CI schedules/);
    assert.doesNotMatch(html, /No declarative CI schedules synced yet/);
  });

  it("filters project schedules by kind in listProjectSchedulesByKind", async () => {
    const prev = mockSchedules;
    mockSchedules = [
      {
        publicId: "01950000-0000-7000-8000-000000000911",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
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
        durationSeconds: 7200,
        enabled: true,
        createdAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
        updatedAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
      },
      {
        publicId: "01950000-0000-7000-8000-000000000912",
        projectPublicId: ELO_PROJECT_ID,
        projectSlug: "elo",
        kind: 2,
        capacityUnit: "worker-large",
        daysOfWeek: {
          monday: true,
          tuesday: false,
          wednesday: false,
          thursday: false,
          friday: false,
          saturday: false,
          sunday: false,
        },
        startMinuteOfDay: 120,
        timeZone: "UTC",
        durationSeconds: 3600,
        enabled: true,
        shardCount: 4,
        nextShard: 0,
        shardCoverage: {
          shardCount: 4,
          nextShard: 0,
          recentSlotsCount: 1,
          coveredShards: [3],
        },
        createdAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
        updatedAt: protoTs(new Date("2026-12-10T00:00:00.000Z")),
      },
    ];
    try {
      const fuzzSchedules = await controlSession.run(
        TOKEN,
        serverScheduleLib.listProjectSchedulesByKind,
        ELO_PROJECT_ID,
        "fuzz",
      );
      assert.equal(fuzzSchedules.length, 1);
      assert.equal(fuzzSchedules[0].kind, "fuzz");
      assert.equal(fuzzSchedules[0].capacityUnit, "worker-mini");

      const mutationSchedules = await controlSession.run(
        TOKEN,
        serverScheduleLib.listProjectSchedulesByKind,
        ELO_PROJECT_ID,
        "mutation",
      );
      assert.equal(mutationSchedules.length, 1);
      assert.equal(mutationSchedules[0].kind, "mutation");
      assert.equal(mutationSchedules[0].capacityUnit, "worker-large");
    } finally {
      mockSchedules = prev;
    }

    await assert.rejects(
      () => serverScheduleLib.listProjectSchedulesByKind("not-a-uuid", "fuzz"),
      /listProjectSchedulesByKind requires a valid project UUID/,
    );
  });
});

describe("schedule batch-lane inline warnings and guards", () => {
  const disabledResumeButton = new RegExp(
    '<button(?=[^>]*disabled="")' +
      '(?=[^>]*aria-label="Resume schedule for parser-rs fuzz unavailable:)',
  );
  /** @type {import("../src/lib/schedule").WorkerOption[]} */
  const workers = [
    {
      name: "mini-worker-02",
      status: "online",
      arch: "x86_64",
      fuzzCapable: true,
      paused: false,
      batchLane: { maxCpuMillicores: 2000, maxMemoryMib: 4096 },
    },
    {
      name: "bm-fuzz-01",
      status: "online",
      arch: "x86_64",
      fuzzCapable: true,
      paused: false,
      batchLane: { maxCpuMillicores: 8000, maxMemoryMib: 16384 },
    },
  ];

  /** @type {import("../src/lib/schedule").ProjectScheduleOption[]} */
  const projects = [
    {
      publicId: ELO_PROJECT_ID,
      slug: "parser-rs",
      enabled: true,
      config: {
        status: "synced",
        targets: [
          {
            publicId: TARGET_A_ID,
            name: "fuzz_ast",
            kind: "fuzz",
            cpuMillicores: 4000,
            memoryMib: 8192,
            defaultDurationSeconds: 3600,
            enabled: true,
          },
          {
            publicId: TARGET_B_ID,
            name: "fuzz_lexer",
            kind: "fuzz",
            cpuMillicores: 1500,
            memoryMib: 1024,
            defaultDurationSeconds: 3600,
            enabled: true,
          },
        ],
      },
    },
  ];

  const baseSchedule = {
    projectPublicId: ELO_PROJECT_ID,
    projectSlug: "parser-rs",
    kind: /** @type {"fuzz"} */ ("fuzz"),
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
    durationSeconds: 21600,
    createdAt: "2026-12-16T10:00:00.000Z",
    updatedAt: "2026-12-16T10:00:00.000Z",
    shardCount: null,
    nextShard: null,
    shardCoverage: null,
    lastRun: null,
  };

  it("renders inline Exceeds lane warnings and disables Resume for paused schedules", () => {
    const activeExceeding = {
      ...baseSchedule,
      publicId: "01950000-0000-7000-8000-000000000921",
      capacityUnit: "mini-worker-02",
      enabled: true,
    };
    const pausedExceeding = {
      ...baseSchedule,
      publicId: "01950000-0000-7000-8000-000000000922",
      capacityUnit: "mini-worker-02",
      enabled: false,
    };
    const activeFitting = {
      ...baseSchedule,
      publicId: "01950000-0000-7000-8000-000000000923",
      capacityUnit: "bm-fuzz-01",
      enabled: true,
    };

    const { body } = render(schedulePage, {
      props: {
        data: {
          pageTitle: "Schedule",
          problem: null,
          ciSchedules: [],
          ciSchedulesProblem: null,
          ciScheduleRuns: [],
          ciScheduleRunsProblem: null,
          loadedAt: "2026-12-27T12:00:00.000Z",
          weekStart: "2026-12-28",
          machineFilter: null,
          projectFilter: null,
          kindFilter: null,
          selectedSlotId: null,
          queryPrefill: { openBooking: false },
          selectedSlotState: { kind: "none" },
          projects,
          workers,
          schedules: [activeExceeding, pausedExceeding, activeFitting],
          slots: [],
        },
        form: null,
      },
    });

    assert.equal(body.match(/>Exceeds lane</g)?.length, 2);
    assert.match(body, /border-status-error-border[^>]*>[\s\S]*?>Exceeds lane</);
    assert.match(body, /border-status-warning-border[^>]*>[\s\S]*?>Exceeds lane</);
    assert.match(
      body,
      /mini-worker-02 batch lane \(2\.0 CPU · 4096 MiB\) cannot run 1 enabled target: fuzz_ast/,
    );
    assert.match(body, disabledResumeButton);
    assert.match(body, /aria-label="Edit schedule for parser-rs fuzz"/);
    assert.match(body, /aria-label="Pause schedule for parser-rs fuzz"/);
    assert.doesNotMatch(
      body,
      /<button(?=[^>]*disabled="")(?=[^>]*aria-label="Edit schedule for parser-rs fuzz")/,
    );
    assert.doesNotMatch(
      body,
      /<button(?=[^>]*disabled="")(?=[^>]*aria-label="Pause schedule for parser-rs fuzz")/,
    );
  });

  it("renders SlotDetailPanel alert, disables Start now, and flags exceeding targets", () => {
    /** @type {import("../src/lib/schedule").SlotView} */
    const scheduledSlot = {
      publicId: SLOT_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "parser-rs",
      schedulePublicId: SCHEDULE_ID,
      scheduleDate: "2026-12-28",
      scheduleTimeZone: "UTC",
      kind: "fuzz",
      capacityUnit: "mini-worker-02",
      startsAt: "2026-12-28T01:00:00.000Z",
      endsAt: "2026-12-28T07:00:00.000Z",
      status: "scheduled",
      runId: null,
      runPublicId: null,
      runState: null,
      hasCrashedJob: false,
      failureReason: null,
      createdAt: null,
      updatedAt: null,
      shardIndex: null,
      shardCount: null,
    };

    const exceedingPanel = render(slotDetailPanelComponent, {
      props: {
        detail: {
          slot: scheduledSlot,
          schedule: {
            ...baseSchedule,
            publicId: SCHEDULE_ID,
            capacityUnit: "mini-worker-02",
            enabled: true,
          },
          run: null,
          jobs: [],
        },
        projects,
        workers,
        browserTimeZone: "UTC",
        now: new Date("2026-12-27T12:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });

    assert.match(exceedingPanel.body, /role="alert"/);
    assert.match(
      exceedingPanel.body,
      /mini-worker-02 batch lane \(2\.0 CPU · 4096 MiB\) cannot run 1 enabled target: fuzz_ast/,
    );
    assert.match(
      exceedingPanel.body,
      /Edit the schedule to pick a larger machine to run this slot\./,
    );
    assert.match(
      exceedingPanel.body,
      /<button(?=[^>]*disabled="")(?=[^>]*aria-label="Start now unavailable:)/,
    );
    assert.match(exceedingPanel.body, /4\.0 CPU · 8192 MiB/);
    assert.match(exceedingPanel.body, /1\.5 CPU · 1024 MiB/);
    assert.equal(exceedingPanel.body.match(/>Exceeds lane</g)?.length, 1);
    assert.match(exceedingPanel.body, /<tr class="bg-status-error-bg text-status-error-text">/);

    const fittingPanel = render(slotDetailPanelComponent, {
      props: {
        detail: {
          slot: { ...scheduledSlot, capacityUnit: "bm-fuzz-01" },
          schedule: {
            ...baseSchedule,
            publicId: SCHEDULE_ID,
            capacityUnit: "bm-fuzz-01",
            enabled: true,
          },
          run: null,
          jobs: [],
        },
        projects,
        workers,
        browserTimeZone: "UTC",
        now: new Date("2026-12-27T12:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.doesNotMatch(fittingPanel.body, /role="alert"/);
    assert.doesNotMatch(fittingPanel.body, />Exceeds lane</);
    assert.doesNotMatch(fittingPanel.body, /Start now unavailable:/);

    const completedPanel = render(slotDetailPanelComponent, {
      props: {
        detail: {
          slot: { ...scheduledSlot, status: "completed", runState: "succeeded" },
          schedule: null,
          run: null,
          jobs: [],
        },
        projects,
        workers,
        browserTimeZone: "UTC",
        now: new Date("2026-12-28T12:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.doesNotMatch(completedPanel.body, /role="alert"/);
    assert.doesNotMatch(completedPanel.body, />Exceeds lane</);

    const slotWithJobsPanel = render(slotDetailPanelComponent, {
      props: {
        detail: {
          slot: scheduledSlot,
          schedule: null,
          run: null,
          jobs: [
            {
              id: "10",
              publicId: JOB_A_PUBLIC_ID,
              name: "fuzz:fuzz_ast",
              targetName: "fuzz_ast",
              kind: "fuzz",
              state: "running",
              attempt: 1,
              maxAttempts: 1,
              exitCode: null,
              budgetSeconds: 3600,
              shard: null,
              startedAt: "2026-12-28T01:00:00.000Z",
              stoppingAt: null,
              finishedAt: null,
            },
          ],
        },
        projects,
        workers,
        browserTimeZone: "UTC",
        now: new Date("2026-12-27T12:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.doesNotMatch(slotWithJobsPanel.body, /role="alert"/);
    assert.doesNotMatch(slotWithJobsPanel.body, />Exceeds lane</);
  });

  it("surfaces schedule batch-lane warnings in SlotDetailPanel for paused/completed slots", () => {
    /** @type {import("../src/lib/schedule").SlotView} */
    const completedSlot = {
      publicId: SLOT_ID,
      projectPublicId: ELO_PROJECT_ID,
      projectSlug: "parser-rs",
      schedulePublicId: SCHEDULE_ID,
      scheduleDate: "2026-12-27",
      scheduleTimeZone: "UTC",
      kind: "fuzz",
      capacityUnit: "mini-worker-02",
      startsAt: "2026-12-27T01:00:00.000Z",
      endsAt: "2026-12-27T07:00:00.000Z",
      status: "completed",
      runId: "99",
      runPublicId: "01950000-0000-7000-8000-000000000999",
      runState: "succeeded",
      hasCrashedJob: false,
      failureReason: null,
      createdAt: null,
      updatedAt: null,
      shardIndex: null,
      shardCount: null,
    };

    const pausedScheduleCompletedSlot = render(slotDetailPanelComponent, {
      props: {
        detail: {
          slot: completedSlot,
          schedule: {
            ...baseSchedule,
            publicId: SCHEDULE_ID,
            capacityUnit: "mini-worker-02",
            enabled: false,
          },
          run: null,
          jobs: [],
        },
        projects,
        workers,
        browserTimeZone: "UTC",
        now: new Date("2026-12-28T12:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.match(pausedScheduleCompletedSlot.body, /role="status"/);
    assert.doesNotMatch(pausedScheduleCompletedSlot.body, /role="alert"/);
    assert.match(
      pausedScheduleCompletedSlot.body,
      /Edit the schedule to pick a larger machine before resuming it\./,
    );
    assert.match(pausedScheduleCompletedSlot.body, disabledResumeButton);

    const activeScheduleCompletedSlot = render(slotDetailPanelComponent, {
      props: {
        detail: {
          slot: completedSlot,
          schedule: {
            ...baseSchedule,
            publicId: SCHEDULE_ID,
            capacityUnit: "mini-worker-02",
            enabled: true,
          },
          run: null,
          jobs: [],
        },
        projects,
        workers,
        browserTimeZone: "UTC",
        now: new Date("2026-12-28T12:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.match(activeScheduleCompletedSlot.body, /role="alert"/);
    assert.match(
      activeScheduleCompletedSlot.body,
      /Edit the schedule to pick a larger machine for upcoming slots\./,
    );
    assert.match(
      activeScheduleCompletedSlot.body,
      /aria-label="Pause schedule for parser-rs fuzz"/,
    );
    assert.doesNotMatch(
      activeScheduleCompletedSlot.body,
      /<button(?=[^>]*disabled="")(?=[^>]*aria-label="Pause schedule for parser-rs fuzz")/,
    );

    const pausedScheduleSameMachineScheduledSlot = render(slotDetailPanelComponent, {
      props: {
        detail: {
          slot: {
            ...completedSlot,
            status: "scheduled",
            runId: null,
            runPublicId: null,
            runState: null,
            startsAt: "2026-12-28T01:00:00.000Z",
            endsAt: "2026-12-28T07:00:00.000Z",
          },
          schedule: {
            ...baseSchedule,
            publicId: SCHEDULE_ID,
            capacityUnit: "mini-worker-02",
            enabled: false,
          },
          run: null,
          jobs: [],
        },
        projects,
        workers,
        browserTimeZone: "UTC",
        now: new Date("2026-12-27T12:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.equal(pausedScheduleSameMachineScheduledSlot.body.match(/role="alert"/g)?.length, 1);
    assert.doesNotMatch(pausedScheduleSameMachineScheduledSlot.body, /role="status"/);
    assert.match(
      pausedScheduleSameMachineScheduledSlot.body,
      /Edit the schedule to pick a larger machine before starting or resuming it\./,
    );
    assert.match(
      pausedScheduleSameMachineScheduledSlot.body,
      /<button(?=[^>]*disabled="")(?=[^>]*aria-label="Start now unavailable:)/,
    );
    assert.match(pausedScheduleSameMachineScheduledSlot.body, disabledResumeButton);

    const fittingSlotWithOversizedPausedSchedule = render(slotDetailPanelComponent, {
      props: {
        detail: {
          slot: {
            ...completedSlot,
            capacityUnit: "bm-fuzz-01",
            status: "scheduled",
            runId: null,
            runPublicId: null,
            runState: null,
            startsAt: "2026-12-28T01:00:00.000Z",
            endsAt: "2026-12-28T07:00:00.000Z",
          },
          schedule: {
            ...baseSchedule,
            publicId: SCHEDULE_ID,
            capacityUnit: "mini-worker-02",
            enabled: false,
          },
          run: null,
          jobs: [],
        },
        projects,
        workers,
        browserTimeZone: "UTC",
        now: new Date("2026-12-27T12:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.doesNotMatch(fittingSlotWithOversizedPausedSchedule.body, /role="alert"/);
    assert.match(fittingSlotWithOversizedPausedSchedule.body, /role="status"/);
    assert.doesNotMatch(fittingSlotWithOversizedPausedSchedule.body, /Start now unavailable:/);
    assert.match(fittingSlotWithOversizedPausedSchedule.body, disabledResumeButton);
  });
});

describe("idle fuzzing runs on /schedule", () => {
  /** @type {import("../src/lib/schedule").IdleRunView} */
  const activeIdleRun = {
    id: "901",
    publicId: "01950000-0000-7000-8000-000000000901",
    projectId: "1",
    projectSlug: "elo",
    trigger: "idle",
    state: "running",
    createdAt: "2026-12-27T11:55:00.000Z",
    startedAt: "2026-12-27T11:55:05.000Z",
    finishedAt: null,
  };
  /** @type {import("../src/lib/schedule").IdleRunView} */
  const completedIdleRun = {
    id: "900",
    publicId: "01950000-0000-7000-8000-000000000900",
    projectId: "2",
    projectSlug: "other",
    trigger: "idle",
    state: "succeeded",
    createdAt: "2026-12-27T10:00:00.000Z",
    startedAt: "2026-12-27T10:00:02.000Z",
    finishedAt: "2026-12-27T10:30:00.000Z",
  };

  it("classifies active idle runs and filters by project and kind", () => {
    assert.equal(scheduleLib.isActiveIdleRun(activeIdleRun), true);
    assert.equal(scheduleLib.isActiveIdleRun({ ...activeIdleRun, state: "pending" }), true);
    assert.equal(scheduleLib.isActiveIdleRun({ ...activeIdleRun, state: "waiting" }), true);
    assert.equal(scheduleLib.isActiveIdleRun(completedIdleRun), false);
    assert.equal(scheduleLib.isActiveIdleRun({ ...completedIdleRun, state: "failed" }), false);
    assert.equal(scheduleLib.isActiveIdleRun({ ...completedIdleRun, state: "cancelled" }), false);

    const all = [activeIdleRun, completedIdleRun];
    assert.equal(scheduleLib.filterIdleRuns(all, { project: null, kind: null }).length, 2);
    assert.equal(scheduleLib.filterIdleRuns(all, { project: null, kind: "fuzz" }).length, 2);
    assert.equal(scheduleLib.filterIdleRuns(all, { project: null, kind: "mutation" }).length, 0);
    const eloOnly = scheduleLib.filterIdleRuns(all, { project: "ELO", kind: null });
    assert.deepEqual(
      eloOnly.map((run) => run.id),
      ["901"],
    );
    const missingSlugRun = { ...completedIdleRun, id: "902", projectId: "99", projectSlug: null };
    assert.equal(
      scheduleLib.filterIdleRuns([missingSlugRun], { project: null, kind: null }).length,
      1,
    );
    assert.equal(
      scheduleLib.filterIdleRuns([missingSlugRun], { project: "elo", kind: null }).length,
      0,
    );
  });

  it("renders active Idle badge in Next up and recent Idle fuzzing runs section", () => {
    /** @type {import("../src/lib/schedule").IdleRunView} */
    const unresolvedProjectRun = {
      ...completedIdleRun,
      id: "902",
      projectId: "99",
      projectSlug: null,
    };
    const { body } = render(schedulePage, {
      props: {
        data: {
          pageTitle: "Schedule",
          problem: null,
          ciSchedules: [],
          ciSchedulesProblem: null,
          ciScheduleRuns: [],
          ciScheduleRunsProblem: null,
          idleRuns: [activeIdleRun, completedIdleRun, unresolvedProjectRun],
          idleRunsProblem: null,
          loadedAt: "2026-12-27T12:00:00.000Z",
          weekStart: "2026-12-28",
          machineFilter: "ci-server",
          projectFilter: null,
          kindFilter: null,
          selectedSlotId: null,
          queryPrefill: { openBooking: false },
          selectedSlotState: { kind: "none" },
          projects: [],
          workers: [],
          schedules: [],
          slots: [],
        },
        form: null,
      },
    });

    assert.match(body, /Idle fuzzing runs/);
    assert.match(body, /border-dashed/);
    assert.match(body, />Idle</);
    assert.match(body, /href="\/runs\/901"/);
    assert.match(body, /href="\/runs\?trigger=idle"/);
    assert.match(body, />#99</);
    assert.doesNotMatch(body, /\/projects\/%2399/);
    const idleSectionStart = body.indexOf("Idle fuzzing runs");
    assert.ok(idleSectionStart >= 0);
    const idleSection = body.slice(idleSectionStart, idleSectionStart + 600);
    assert.doesNotMatch(idleSection, /Filtered: ci-server/);
  });
});
