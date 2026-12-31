import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  DEPLOY_WORKER_LABEL,
  applyDeployLabel,
  buildPairingRecoveryDraft,
  buildWorkerCliSnippet,
  buildWorkerDarwinSnippet,
  buildWorkerNixosSnippet,
  buildWorkerSetupSnippets,
  formatWorkerBudget,
  formatWorkerBudgetLimit,
  formatWorkerGateLabel,
  formatWorkerHeadroom,
  hasDeployLabel,
  pairingTtlOptionFromSeconds,
  pairingWorkerMode,
  parseWorkerOwner,
  summarizeFleet,
  type WorkerOwner,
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

  it("validates workstation owner and emits ownerBudgets and batch.enable in Nix snippets", () => {
    const parsedOwner = parseWorkerOwner("  lorenzo  ");
    assert.deepEqual(parsedOwner, { ok: true, value: "lorenzo" });
    assert.deepEqual(parseWorkerOwner("   "), { ok: true, value: null });
    assert.deepEqual(parseWorkerOwner("_ci.user-1"), { ok: true, value: "_ci.user-1" });
    for (const invalidOwner of [
      "123user",
      "my user",
      'a"b${c}\\d\n',
      "alice@host",
      "a".repeat(65),
    ]) {
      assert.equal(parseWorkerOwner(invalidOwner).ok, false);
    }

    const owner = parsedOwner.ok ? parsedOwner.value : null;
    const nixWorkstation = buildWorkerNixosSnippet("desktop-1", serverUrl, "workstation", ["nix"], {
      owner,
      budgetMode: "budgets-and-batch",
    });
    assert.match(nixWorkstation, /  owner = "lorenzo";/);
    assert.ok(
      nixWorkstation.includes(
        [
          "  ownerBudgets = {",
          "    away = {",
          "      cores = 8;",
          "      memoryMiB = 16384;",
          "      maxJobs = 4;",
          "    };",
          "    present = {",
          "      cores = 2;",
          "      memoryMiB = 4096;",
          "      maxJobs = 1;",
          "    };",
          "  };",
        ].join("\n"),
      ),
    );
    assert.match(nixWorkstation, /  batch\.enable = true;/);

    const nixOwnerOnly = buildWorkerNixosSnippet("desktop-1", serverUrl, "workstation", [], {
      owner,
      budgetMode: "none",
    });
    assert.match(nixOwnerOnly, /  owner = "lorenzo";/);
    assert.doesNotMatch(nixOwnerOnly, /ownerBudgets/);
    assert.doesNotMatch(nixOwnerOnly, /batch\.enable/);

    const deployOwnerOnly = buildWorkerNixosSnippet(
      "deploy-1",
      serverUrl,
      "workstation",
      ["deploy"],
      { owner, budgetMode: "none" },
    );
    assert.match(deployOwnerOnly, /  owner = "lorenzo";/);
    assert.doesNotMatch(deployOwnerOnly, /ownerBudgets|batch\.enable/);

    assert.throws(
      () =>
        buildWorkerNixosSnippet("deploy-1", serverUrl, "workstation", ["deploy"], {
          owner,
          budgetMode: "budgets",
        }),
      /Invariant violation: deploy workers cannot use ownerBudgets or batch\.enable/,
    );
    assert.throws(
      () =>
        buildWorkerDarwinSnippet("deploy-1", serverUrl, "workstation", ["deploy"], {
          owner,
          useOwnerBudgets: true,
        }),
      /Invariant violation: deploy workers cannot use ownerBudgets or batch\.enable/,
    );
    assert.throws(
      () =>
        buildWorkerNixosSnippet("homelab-1", serverUrl, "dedicated", [], {
          owner,
          budgetMode: "budgets",
        }),
      /Invariant violation: workstation options require preset "workstation"/,
    );
    assert.throws(
      () =>
        buildWorkerNixosSnippet("desktop-1", serverUrl, "workstation", [], {
          owner: 'a"b${c}\\d\n' as WorkerOwner,
          budgetMode: "none",
        }),
      /Invariant violation: owner must be a canonical Unix user name/,
    );

    const snippets = buildWorkerSetupSnippets("desktop-1", serverUrl, "workstation", ["nix"], {
      owner,
      budgetMode: "budgets-and-batch",
    });
    assert.doesNotMatch(snippets.cli, /ownerBudgets|batch\.enable|workstation/);
    assert.match(snippets.nixos, /  owner = "lorenzo";/);
    assert.match(snippets.nixos, /  batch\.enable = true;/);
    assert.match(snippets.darwin, /  owner = "lorenzo";/);
    assert.match(snippets.darwin, /  ownerBudgets = \{/);
    assert.doesNotMatch(snippets.darwin, /batch\.enable/);
  });
});

describe("pairing token TTL options and expired token draft recovery", () => {
  it("maps valid TTL seconds to UI options and rejects out-of-range durations", () => {
    assert.equal(pairingTtlOptionFromSeconds(undefined), "15m");
    assert.equal(pairingTtlOptionFromSeconds(900), "15m");
    assert.equal(pairingTtlOptionFromSeconds(3600), "1h");
    assert.equal(pairingTtlOptionFromSeconds(86400), "24h");
    assert.equal(pairingTtlOptionFromSeconds(120), "15m");
    assert.throws(
      () => pairingTtlOptionFromSeconds(0),
      /Invariant violation: pairing ttlSeconds out of range/,
    );
    assert.throws(
      () => pairingTtlOptionFromSeconds(86401),
      /Invariant violation: pairing ttlSeconds out of range/,
    );
  });

  it("restores machine name, labels, code rule, projects, and TTL on token recovery", () => {
    const recoveredProjects = buildPairingRecoveryDraft({
      machineName: "desktop-1",
      labels: ["nix", "workstation"],
      codeRule: { kind: "named-projects", projects: ["garimpo", "homelab"] },
      ttlSeconds: 3600,
    });
    assert.deepEqual(recoveredProjects, {
      machineName: "desktop-1",
      labels: "nix, workstation",
      codeRule: "named-projects",
      codeProjects: "garimpo, homelab",
      ttl: "1h",
    });

    const recoveredPersonPushed = buildPairingRecoveryDraft({
      machineName: "desktop-1",
      labels: [],
      codeRule: { kind: "person-pushed", projects: [] },
      ttlSeconds: 86400,
    });
    assert.deepEqual(recoveredPersonPushed, {
      machineName: "desktop-1",
      labels: "",
      codeRule: "person-pushed",
      codeProjects: "",
      ttl: "24h",
    });

    const fallback = buildPairingRecoveryDraft({ machineName: "ci-server", labels: ["nix"] });
    assert.deepEqual(fallback, {
      machineName: "ci-server",
      labels: "nix",
      codeRule: "named-projects",
      codeProjects: "",
      ttl: "15m",
    });

    assert.throws(
      () =>
        buildPairingRecoveryDraft({
          machineName: "desktop-1",
          labels: [],
          codeRule: { kind: "person-pushed", projects: ["stale-slug"] },
        }),
      /Invariant violation: code rule person-pushed must not carry project slugs/,
    );
  });
});

describe("plain-language headroom, budget, and gate formatters", () => {
  const now = new Date("2026-12-21T16:00:00.000Z");

  it("omits missing headroom metrics instead of emitting unknown labels", () => {
    const partial = formatWorkerHeadroom(
      {
        coresFreeMillicores: 6400,
        memoryAvailableMib: null,
        rootDiskFreeMib: "86016",
        nixStoreDiskFreeMib: null,
        ownerActive: true,
        reportedAt: "2026-12-21T15:59:42.000Z",
        stale: false,
      },
      now,
    );
    assert.equal(partial.primary, "6.4 cores free");
    assert.equal(partial.diskSummary, "Root disk 84.0 GiB free");
    assert.equal(partial.ownerSummary, "Owner active");
    assert.equal(partial.reportedSummary, "Reported 18s ago");
    assert.equal(partial.known, true);
    assert.doesNotMatch(partial.primary, /unknown/);

    const empty = formatWorkerHeadroom(
      {
        coresFreeMillicores: null,
        memoryAvailableMib: null,
        rootDiskFreeMib: null,
        nixStoreDiskFreeMib: null,
        ownerActive: null,
        reportedAt: null,
        stale: false,
      },
      now,
    );
    assert.equal(empty.primary, "No live headroom");
    assert.equal(empty.known, false);
    assert.equal(empty.diskSummary, null);

    const memoryOnly = formatWorkerHeadroom(
      {
        coresFreeMillicores: null,
        memoryAvailableMib: 12288,
        rootDiskFreeMib: null,
        nixStoreDiskFreeMib: null,
        ownerActive: null,
        reportedAt: null,
        stale: false,
      },
      now,
    );
    assert.equal(memoryOnly.primary, "12.0 GiB memory free");
  });

  it("formats worker budget and gate labels in plain language", () => {
    assert.equal(
      formatWorkerBudget({
        budgetLeasing: false,
        supportsBudgetLeasing: true,
        ownerBudget: null,
        budget: {
          coresMillicores: 6000,
          memoryMib: 24576,
          maxJobs: 4,
          memoryFloorMib: 4096,
        },
      }),
      "Fixed slots (saved budget: up to 6.0 cores, 24.0 GiB memory, max 4 jobs, 4.0 GiB floor)",
    );
    assert.equal(
      formatWorkerBudgetLimit({ coresMillicores: 11_000, memoryMib: 9_216 }),
      "Largest budget its node can spare: 11.0 cores, 9.0 GiB memory",
    );
    assert.equal(formatWorkerBudgetLimit(null), null);
    assert.equal(
      formatWorkerGateLabel({ kind: "idle", reason: "hid_idle=14s < 300s", since: null }),
      "Paused by owner activity",
    );
    assert.equal(
      formatWorkerGateLabel({ kind: "disk", reason: "root disk at 85%", since: null }),
      "Paused for low disk space",
    );
    assert.equal(
      formatWorkerGateLabel({ kind: "power", reason: "on battery", since: null }),
      "Paused on battery power",
    );
    assert.equal(
      formatWorkerGateLabel({ kind: "custom", reason: "maintenance", since: null }),
      "Paused by worker gate",
    );
  });
});
