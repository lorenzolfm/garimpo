import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  DEPLOY_WORKER_LABEL,
  applyDeployLabel,
  buildWorkerCliSnippet,
  buildWorkerDarwinSnippet,
  buildWorkerNixosSnippet,
  buildWorkerSetupSnippets,
  hasDeployLabel,
  pairingWorkerMode,
  summarizeFleet,
  type WorkerView,
} from "./machines.ts";

function makeWorker(overrides: Partial<WorkerView> = {}): WorkerView {
  return {
    id: "1",
    name: "worker-1",
    status: "online",
    os: "linux",
    arch: "x86_64",
    cpuCores: 8,
    memoryMib: 16384,
    diskFreeMib: "100000",
    capabilities: ["nix"],
    labels: [],
    maxConcurrency: 2,
    paused: false,
    acceptingWork: true,
    lastHeartbeatAt: null,
    revokedAt: null,
    ...overrides,
  };
}

describe("deploy worker labels and fleet readiness", () => {
  it("counts only online Linux workers advertising the deploy label", () => {
    const summary = summarizeFleet([
      makeWorker({ id: "1", os: "linux", status: "online", labels: ["deploy"] }),
      makeWorker({
        id: "2",
        os: "linux",
        status: "online",
        labels: ["nix", "deploy"],
        paused: true,
        acceptingWork: false,
      }),
      makeWorker({ id: "3", os: "darwin", status: "online", labels: ["deploy"] }),
      makeWorker({ id: "4", os: "linux", status: "draining", labels: ["deploy"] }),
      makeWorker({ id: "5", os: "linux", status: "offline", labels: ["deploy"] }),
      makeWorker({ id: "6", os: "linux", status: "revoked", labels: ["deploy"] }),
      makeWorker({ id: "7", os: "linux", status: "online", labels: ["nix"] }),
      makeWorker({ id: "8", os: "linux", status: "gated", labels: ["deploy"] }),
    ]);

    assert.equal(summary.online, 4);
    assert.equal(summary.gated, 1);
    assert.equal(summary.deployWorkers, 2);
  });

  it("reports zero deploy workers when none match", () => {
    const summary = summarizeFleet([
      makeWorker({ id: "1", os: "linux", status: "online", labels: ["nix"] }),
      makeWorker({ id: "2", os: "darwin", status: "online", labels: ["deploy"] }),
    ]);

    assert.equal(summary.deployWorkers, 0);
  });

  it("toggles deploy label in comma-separated label strings", () => {
    assert.equal(DEPLOY_WORKER_LABEL, "deploy");
    assert.equal(applyDeployLabel("", true), "deploy");
    assert.equal(applyDeployLabel("nix, homelab", true), "deploy, nix, homelab");
    assert.equal(applyDeployLabel("nix, deploy", true), "nix, deploy");
    assert.equal(applyDeployLabel("deploy", false), "");
    assert.equal(applyDeployLabel("deploy, nix", false), "nix");
    assert.equal(applyDeployLabel("nix, deploy, homelab", false), "nix, homelab");
    assert.equal(hasDeployLabel(["nix", "deploy"]), true);
    assert.equal(hasDeployLabel(["nix"]), false);
    assert.equal(pairingWorkerMode("nix, deploy"), "deploy");
    assert.equal(pairingWorkerMode("nix, deployment"), "standard");
    assert.equal(pairingWorkerMode(""), "standard");
  });
});

describe("worker setup snippet label serialization", () => {
  const serverUrl = "http://garimpo.tail174781.ts.net:50051";

  it("emits repeated --label flags in CLI snippets", () => {
    const cli = buildWorkerCliSnippet("deploy-linux-1", serverUrl, ["deploy", "nix"]);
    assert.equal(
      cli,
      "garimpo-worker run --name deploy-linux-1 --server http://garimpo.tail174781.ts.net:50051 " +
        "--label deploy --label nix --state-dir /var/lib/garimpo-worker " +
        "--token-file /etc/garimpo-worker/token",
    );
  });

  it("emits labels list in NixOS snippets without cache configuration", () => {
    const nixDedicated = buildWorkerNixosSnippet("deploy-linux-1", serverUrl, "dedicated", [
      "deploy",
    ]);
    assert.match(nixDedicated, /preset = "dedicated";/);
    assert.match(nixDedicated, /  labels = \[ "deploy" \];/);
    assert.doesNotMatch(nixDedicated, /\bcaches\b/);

    const nixWorkstation = buildWorkerNixosSnippet("deploy-linux-1", serverUrl, "workstation", [
      "deploy",
      "nix",
    ]);
    assert.match(nixWorkstation, /preset = "workstation";/);
    assert.match(nixWorkstation, /  labels = \[ "deploy" "nix" \];/);
    assert.doesNotMatch(nixWorkstation, /\bcaches\b/);
  });

  it("serializes labels across all setup snippets and rejects invalid labels", () => {
    const snippets = buildWorkerSetupSnippets("deploy-linux-1", serverUrl, "dedicated", [
      "deploy",
      "nix",
    ]);
    assert.match(snippets.cli, /--label deploy --label nix/);
    assert.match(snippets.nixos, /labels = \[ "deploy" "nix" \];/);
    assert.match(snippets.darwin, /labels = \[ "deploy" "nix" \];/);
    assert.doesNotMatch(snippets.nixos, /\bcaches\b/);
    assert.doesNotMatch(snippets.darwin, /\bcaches\b/);

    const darwinOnly = buildWorkerDarwinSnippet("macbook-m3", serverUrl, "dedicated", ["darwin"]);
    assert.match(darwinOnly, /labels = \[ "darwin" \];/);

    assert.throws(
      () => buildWorkerCliSnippet("deploy-linux-1", serverUrl, ["BAD LABEL"]),
      /Invariant violation: label must be a canonical worker label/,
    );
    assert.throws(
      () => buildWorkerNixosSnippet("deploy-linux-1", serverUrl, "dedicated", ["deploy", "deploy"]),
      /Invariant violation: duplicate worker label/,
    );
  });
});
