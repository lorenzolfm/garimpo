import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";
import { assertInvariant, assertNever } from "../src/lib/invariant.ts";
import {
  UUID_PATTERN,
  isNullableTrimmedUuid,
  isStrictUuid,
  isTrimmedUuid,
} from "../src/lib/uuid.ts";

const VALID_UUID = "019c1234-5678-7abc-8def-0123456789ab";
const PADDED_UUID = `  ${VALID_UUID}  `;
const UPPER_UUID = VALID_UUID.toUpperCase();

describe("shared invariant helpers", () => {
  it("assertInvariant passes on truthy values and throws with prefix on falsy values", () => {
    assert.doesNotThrow(() => assertInvariant(true, "should pass"));
    assert.doesNotThrow(() => assertInvariant(1, "truthy number"));
    assert.throws(
      () => assertInvariant(false, "expected non-empty"),
      (err) => err instanceof Error && err.message === "Invariant violation: expected non-empty",
    );
    assert.throws(
      () => assertInvariant(null, "missing value"),
      (err) => err instanceof Error && err.message === "Invariant violation: missing value",
    );
  });

  it("assertNever formats default and contextual messages", () => {
    assert.throws(
      () => assertNever(/** @type {never} */ ("bogus")),
      (err) =>
        err instanceof Error && err.message === "Invariant violation: unexpected variant bogus",
    );
    assert.throws(
      () => assertNever(/** @type {never} */ ("pending"), "CopyButtonState"),
      (err) =>
        err instanceof Error &&
        err.message === "Invariant violation: unexpected CopyButtonState: pending",
    );
  });
});

describe("shared UUID helpers", () => {
  it("distinguishes strict, trimmed, and nullable trimmed UUID validation", () => {
    assert.ok(UUID_PATTERN.test(VALID_UUID));

    assert.equal(isStrictUuid(VALID_UUID), true);
    assert.equal(isStrictUuid(UPPER_UUID), true);
    assert.equal(isStrictUuid(PADDED_UUID), false);
    assert.equal(isStrictUuid("not-a-uuid"), false);

    assert.equal(isTrimmedUuid(VALID_UUID), true);
    assert.equal(isTrimmedUuid(PADDED_UUID), true);
    assert.equal(isTrimmedUuid("   "), false);

    assert.equal(isNullableTrimmedUuid(VALID_UUID), true);
    assert.equal(isNullableTrimmedUuid(PADDED_UUID), true);
    assert.equal(isNullableTrimmedUuid(null), false);
    assert.equal(isNullableTrimmedUuid(undefined), false);
    assert.equal(isNullableTrimmedUuid("not-a-uuid"), false);
  });
});

describe("shared server proto helpers and preserved module exports", () => {
  /** @type {import("vite").ViteDevServer} */
  let vite;
  /** @type {typeof import("../src/lib/server/proto")} */
  let proto;
  /** @type {typeof import("../src/lib/server/grpc")} */
  let grpc;
  /** @type {typeof import("../src/lib/server/ci")} */
  let ci;
  /** @type {typeof import("../src/lib/server/auth")} */
  let auth;
  /** @type {typeof import("../src/lib/fuzz")} */
  let fuzzLib;
  /** @type {typeof import("../src/lib/schedule")} */
  let scheduleLib;
  /** @type {typeof import("../src/lib/proto/garimpo/v1/types")} */
  let protoTypes;

  before(async () => {
    vite = await createTestViteServer({ appType: "custom" });
    proto = /** @type {typeof import("../src/lib/server/proto")} */ (
      await vite.ssrLoadModule("/src/lib/server/proto.ts")
    );
    grpc = /** @type {typeof import("../src/lib/server/grpc")} */ (
      await vite.ssrLoadModule("/src/lib/server/grpc.ts")
    );
    ci = /** @type {typeof import("../src/lib/server/ci")} */ (
      await vite.ssrLoadModule("/src/lib/server/ci.ts")
    );
    auth = /** @type {typeof import("../src/lib/server/auth")} */ (
      await vite.ssrLoadModule("/src/lib/server/auth.ts")
    );
    fuzzLib = /** @type {typeof import("../src/lib/fuzz")} */ (
      await vite.ssrLoadModule("/src/lib/fuzz.ts")
    );
    scheduleLib = /** @type {typeof import("../src/lib/schedule")} */ (
      await vite.ssrLoadModule("/src/lib/schedule.ts")
    );
    protoTypes = /** @type {typeof import("../src/lib/proto/garimpo/v1/types")} */ (
      await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts")
    );
  });

  after(async () => {
    await vite?.close();
  });

  it("preserves isValidUuid semantics on fuzz and schedule modules", () => {
    assert.equal(fuzzLib.isValidUuid(VALID_UUID), true);
    assert.equal(fuzzLib.isValidUuid(PADDED_UUID), false);

    assert.equal(scheduleLib.isValidUuid(VALID_UUID), true);
    assert.equal(scheduleLib.isValidUuid(PADDED_UUID), true);
    assert.equal(scheduleLib.isValidUuid(null), false);
    assert.equal(scheduleLib.isValidUuid(undefined), false);
  });

  it("re-exports invariant from grpc.ts", () => {
    assert.doesNotThrow(() => grpc.invariant(true, "ok"));
    assert.throws(
      () => grpc.invariant(false, "broken"),
      (err) => err instanceof Error && err.message === "Invariant violation: broken",
    );
  });

  it("converts timestamps with iso and guarded timestampToIso", () => {
    const ts = { seconds: 1_700_000_000n, nanos: 0 };
    const expected = "2023-11-14T22:13:20.000Z";

    assert.equal(proto.iso(undefined), null);
    assert.equal(proto.iso(ts), expected);
    assert.equal(ci.iso(ts), expected);

    assert.equal(proto.timestampToIso(undefined), null);
    assert.equal(proto.timestampToIso(ts), expected);
    assert.equal(auth.timestampToIso(ts), expected);
    assert.equal(auth.timestampToIso({ seconds: 10n ** 30n, nanos: 0 }), null);
    assert.equal(auth.timestampToIso({ seconds: 10n ** 400n, nanos: 0 }), null);
  });

  it("requireIso returns present timestamps and throws the caller's error for missing ones", () => {
    const missing = (/** @type {string} */ field) =>
      new grpc.InvalidResponseError(`Schedule response missing '${field}'`);
    const ts = { seconds: 1_700_000_000n, nanos: 0 };
    assert.equal(proto.requireIso(ts, "starts_at", missing), "2023-11-14T22:13:20.000Z");
    assert.throws(
      () => proto.requireIso(undefined, "starts_at", missing),
      (err) =>
        err instanceof grpc.InvalidResponseError &&
        err.message === "Schedule response missing 'starts_at'",
    );
  });

  it("projectMode defaults UNSPECIFIED to gate and requireProjectMode rejects it", () => {
    const { ProjectMode } = protoTypes;

    assert.equal(proto.projectMode(ProjectMode.GATE), "gate");
    assert.equal(proto.projectMode(ProjectMode.SHADOW), "shadow");
    assert.equal(proto.projectMode(ProjectMode.UNSPECIFIED), "gate");
    assert.equal(ci.projectMode(ProjectMode.UNSPECIFIED), "gate");

    assert.throws(
      () => proto.projectMode(/** @type {any} */ (99)),
      (err) =>
        err instanceof Error &&
        !(err instanceof grpc.InvalidResponseError) &&
        err.message === "unexpected ProjectMode enum value: 99",
    );

    assert.equal(proto.requireProjectMode(ProjectMode.GATE), "gate");
    assert.equal(proto.requireProjectMode(ProjectMode.SHADOW), "shadow");
    assert.throws(
      () => proto.requireProjectMode(ProjectMode.UNSPECIFIED),
      (err) =>
        err instanceof grpc.InvalidResponseError &&
        err.message === "Unexpected ProjectMode value: 0",
    );
    assert.throws(
      () => proto.requireProjectMode(/** @type {any} */ (99)),
      (err) =>
        err instanceof grpc.InvalidResponseError &&
        err.message === "Unexpected ProjectMode value: 99",
    );
  });

  it("projectVisibility fails closed on missing/UNSPECIFIED and rejects unknown values", () => {
    const { ProjectVisibility } = protoTypes;

    assert.equal(proto.projectVisibility(ProjectVisibility.PUBLIC), "public");
    assert.equal(proto.projectVisibility(ProjectVisibility.PRIVATE), "private");
    assert.equal(proto.projectVisibility(ProjectVisibility.UNSPECIFIED), "private");
    assert.equal(proto.projectVisibility(undefined), "private");

    assert.throws(
      () => proto.projectVisibility(/** @type {any} */ (99)),
      (err) =>
        err instanceof Error &&
        !(err instanceof grpc.InvalidResponseError) &&
        err.message === "unexpected ProjectVisibility enum value: 99",
    );

    assert.equal(proto.requireProjectVisibility(ProjectVisibility.PUBLIC), "public");
    assert.equal(proto.requireProjectVisibility(ProjectVisibility.PRIVATE), "private");
    assert.throws(
      () => proto.requireProjectVisibility(ProjectVisibility.UNSPECIFIED),
      (err) =>
        err instanceof grpc.InvalidResponseError &&
        err.message === "Unexpected ProjectVisibility value: 0",
    );
    assert.throws(
      () => proto.requireProjectVisibility(/** @type {any} */ (99)),
      (err) =>
        err instanceof grpc.InvalidResponseError &&
        err.message === "Unexpected ProjectVisibility value: 99",
    );
  });

  it("names every worker gate kind that the server can send", () => {
    const { WorkerGateKind } = protoTypes;
    const kinds = Object.values(WorkerGateKind).filter((kind) => typeof kind === "number");
    assert.ok(kinds.length > 1);
    for (const kind of kinds) {
      const expected =
        kind === WorkerGateKind.UNSPECIFIED ? "unknown" : proto.enumName(WorkerGateKind, kind);
      assert.equal(proto.workerGateKindName(kind), expected);
    }
    assert.equal(proto.workerGateKindName(/** @type {any} */ (999)), "unknown");
  });

  it("maps enumName and workerStatusName consistently", () => {
    const { WorkerStatus, WorkerOs } = protoTypes;
    assert.equal(proto.enumName(WorkerOs, WorkerOs.LINUX), "linux");
    assert.equal(proto.enumName(WorkerOs, 999), "unknown(999)");

    assert.equal(proto.workerStatusName(WorkerStatus.ONLINE), "online");
    assert.equal(proto.workerStatusName(WorkerStatus.GATED), "gated");
    assert.equal(proto.workerStatusName(WorkerStatus.OFFLINE), "offline");
    assert.equal(proto.workerStatusName(WorkerStatus.DRAINING), "draining");
    assert.equal(proto.workerStatusName(WorkerStatus.REVOKED), "revoked");
    assert.equal(proto.workerStatusName(WorkerStatus.UNSPECIFIED), "unknown");
  });
});
