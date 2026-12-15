import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/machines").formatMib} */
let formatMib;
/** @type {typeof import("../src/lib/machines").workerStatusTone} */
let workerStatusTone;
/** @type {typeof import("../src/lib/machines")} */
let machinesLib;
/** @type {Record<string, (event: any) => Promise<any>>} */
let machinesActions;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let machinesPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  machinesLib = /** @type {typeof import("../src/lib/machines")} */ (
    await vite.ssrLoadModule("/src/lib/machines.ts")
  );
  ({ formatMib, workerStatusTone } = machinesLib);
  ({ actions: machinesActions } = await vite.ssrLoadModule("/src/routes/machines/+page.server.ts"));
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("projects page", () => {
  it("marks git-managed projects read-only, shows flake checks, and disables Run now", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          undeclaredState: { kind: "listed", repos: [] },
          projects: [
            {
              id: "1",
              slug: "ci",
              repository: "lorenzolfm/ci",
              githubRepoId: "1001",
              visibility: "public",
              mode: "gate",
              labels: ["nix", "homelab-2"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: true,
            },
            {
              id: "2",
              slug: "elo",
              repository: "lorenzolfm/elo",
              githubRepoId: "1002",
              visibility: "private",
              mode: "shadow",
              labels: [],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: false,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: false,
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /managed in git/);
    assert.match(body, /shadow/);
    assert.match(body, /Read-only; edit/);
    assert.match(body, /trusted: lorenzolfm/);
    assert.match(body, /labels: nix, homelab-2/);
    assert.match(body, /disabled/);
    assert.match(body, /checks\.x86_64-linux/);
    assert.match(body, /no checks\.x86_64-linux/);
    assert.match(body, /Last run found no[\s\S]*checks\.x86_64-linux/);
  });

  it("omits shadow badge for gating-only projects", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          undeclaredState: { kind: "listed", repos: [] },
          projects: [
            {
              id: "4",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              githubRepoId: "1004",
              visibility: "public",
              mode: "gate",
              labels: ["nix"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: null,
            },
          ],
        },
        form: null,
      },
    });
    assert.doesNotMatch(body, /\bshadow\b/);
  });

  it("fails loudly when the GitHub App cannot see a declared repository", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          undeclaredState: { kind: "listed", repos: [] },
          projects: [
            {
              id: "3",
              slug: "hohoyou",
              repository: "lorenzolfm/hohoyou",
              githubRepoId: null,
              visibility: "private",
              mode: "gate",
              labels: ["nix"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              appInstalled: false,
              appVisible: false,
              lastRunHasX8664LinuxChecks: null,
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /GitHub App cannot see 1 declared repository/);
    assert.match(body, /App not installed/);
    assert.match(body, /Repo ID unresolved/);
    assert.match(body, /Install the GitHub App on[\s\S]*lorenzolfm\/hohoyou/);
    assert.match(body, /checks\.x86_64-linux: not checked/);
    assert.match(body, /<button[^>]*disabled[^>]*>[\s\S]*Run now/);
  });

  it("lists undeclared visible repositories with ready-to-paste projects.toml entries", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          projects: [],
          undeclaredState: {
            kind: "listed",
            repos: [
              {
                repository: "lorenzolfm/serialmint",
                githubRepoId: "9001",
                visibility: "private",
                defaultBranch: "main",
                archived: false,
                suggestedSlug: "serialmint",
                projectsTomlSnippet:
                  '[[projects]]\nslug = "serialmint"\nrepo = "lorenzolfm/serialmint"',
              },
            ],
          },
        },
        form: null,
      },
    });
    assert.match(body, /Undeclared repositories/);
    assert.match(body, /lorenzolfm\/serialmint/);
    assert.match(body, /\[\[projects\]\]/);
    assert.match(body, /slug = "serialmint"/);
    assert.match(body, /repo = "lorenzolfm\/serialmint"/);
    assert.match(body, /Copy TOML/);
  });
});

describe("machines page", () => {
  it("shows enrolled machines online with platform, hardware, and labels", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          pageTitle: "Machines",
          problem: null,
          workers: [
            {
              id: "7",
              name: "homelab-2",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 16,
              memoryMib: 32768,
              diskFreeMib: "204800",
              capabilities: ["nix", "podman"],
              labels: ["homelab-2", "nix"],
              maxConcurrency: 4,
              paused: false,
              acceptingWork: true,
              lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
              revokedAt: null,
            },
          ],
        },
      },
    });
    assert.match(body, /homelab-2/);
    assert.match(body, /online/);
    assert.match(body, /linux\/x86_64/);
    assert.match(body, /16c/);
    assert.match(body, /32\.0 GiB/);
    assert.match(body, /nix, podman/);
  });

  it("explains CLI enrollment when no machines are paired yet", () => {
    const { body } = render(machinesPage, {
      props: {
        data: { pageTitle: "Machines", problem: null, workers: [] },
      },
    });
    assert.match(body, /garimpo admin pairing-token create/);
    assert.match(body, /--token-file/);
  });

  it("formats MiB safely and rejects empty or invalid strings", () => {
    assert.equal(formatMib(""), "—");
    assert.equal(formatMib("   "), "—");
    assert.equal(formatMib("-1"), "—");
    assert.equal(formatMib(512), "512 MiB");
    assert.equal(formatMib("2048"), "2.0 GiB");
    assert.match(workerStatusTone("online"), /emerald/);
    assert.match(workerStatusTone("revoked"), /rose/);
    assert.match(workerStatusTone("offline"), /zinc/);
  });

  it("renders inline worker controls and hides mutations for revoked workers", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          pageTitle: "Machines",
          problem: null,
          workers: [
            {
              id: "1",
              name: "homelab-2",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 16,
              memoryMib: 65536,
              diskFreeMib: "422400",
              capabilities: ["nix"],
              labels: ["homelab", "nix"],
              maxConcurrency: 4,
              paused: false,
              acceptingWork: true,
              lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
              revokedAt: null,
            },
            {
              id: "2",
              name: "nixos",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 12,
              memoryMib: 32768,
              diskFreeMib: "184525",
              capabilities: ["nix"],
              labels: ["workstation", "nix"],
              maxConcurrency: 2,
              paused: true,
              acceptingWork: false,
              lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
              revokedAt: null,
            },
            {
              id: "3",
              name: "macbook-m3",
              status: "draining",
              os: "darwin",
              arch: "aarch64",
              cpuCores: 10,
              memoryMib: 24576,
              diskFreeMib: "97280",
              capabilities: ["nix"],
              labels: ["darwin", "arm64"],
              maxConcurrency: 2,
              paused: false,
              acceptingWork: false,
              lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
              revokedAt: null,
            },
            {
              id: "4",
              name: "old-mini",
              status: "revoked",
              os: "linux",
              arch: "x86_64",
              cpuCores: 4,
              memoryMib: 8192,
              diskFreeMib: "22528",
              capabilities: [],
              labels: ["homelab"],
              maxConcurrency: 1,
              paused: false,
              acceptingWork: false,
              lastHeartbeatAt: "2026-12-10T15:00:00.000Z",
              revokedAt: "2026-12-10T16:00:00.000Z",
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /Pair machine/);
    assert.match(body, /action="\?\/togglePause"/);
    assert.match(body, /action="\?\/drain"/);
    assert.match(body, />Pause</);
    assert.match(body, />Resume</);
    assert.match(body, />Drain</);
    assert.match(body, />Edit</);
    assert.match(body, />Revoke</);
    const oldMiniRow = body.slice(body.indexOf("old-mini"));
    assert.match(oldMiniRow, />Revoked</);
    assert.doesNotMatch(oldMiniRow, /action="\?\/togglePause"/);
    assert.doesNotMatch(oldMiniRow, /action="\?\/drain"/);
  });

  it("displays the one-time pairing token reveal banner when pair action succeeds", () => {
    const { body } = render(machinesPage, {
      props: {
        data: { pageTitle: "Machines", problem: null, workers: [] },
        form: {
          action: "pair",
          ok: true,
          pairing: {
            tokenId: "42",
            token: "grp_pair_test_token_12345",
            expiresAt: new Date(Date.now() + 14 * 60 * 1000).toISOString(),
            machineName: "homelab-3",
          },
        },
      },
    });
    assert.match(body, /Create pairing token/);
    assert.match(body, /grp_pair_test_token_12345/);
    assert.match(body, /garimpo-worker --token-file/);
    assert.match(body, /Copy token/);
    assert.match(body, /Dismiss/);
  });

  it("validates machine names, labels, slots, and TTLs matching backend rules", () => {
    assert.deepEqual(machinesLib.parseMachineName("homelab-3"), { ok: true, value: "homelab-3" });
    assert.equal(machinesLib.parseMachineName("").ok, false);
    assert.equal(machinesLib.parseMachineName("BAD_NAME").ok, false);

    assert.deepEqual(machinesLib.parseLabelsInput(""), { ok: true, value: [] });
    assert.deepEqual(machinesLib.parseLabelsInput("homelab, nix, gpu_0.1"), {
      ok: true,
      value: ["homelab", "nix", "gpu_0.1"],
    });
    assert.equal(machinesLib.parseLabelsInput("nix, nix").ok, false);
    assert.equal(machinesLib.parseLabelsInput("BAD LABEL").ok, false);

    assert.deepEqual(machinesLib.parseMaxConcurrency("1"), { ok: true, value: 1 });
    assert.deepEqual(machinesLib.parseMaxConcurrency("256"), { ok: true, value: 256 });
    assert.equal(machinesLib.parseMaxConcurrency("0").ok, false);
    assert.equal(machinesLib.parseMaxConcurrency("257").ok, false);
    assert.equal(machinesLib.parseMaxConcurrency("abc").ok, false);

    assert.deepEqual(machinesLib.parsePairingTtlSeconds("15m"), { ok: true, value: 900 });
    assert.deepEqual(machinesLib.parsePairingTtlSeconds("1h"), { ok: true, value: 3600 });
    assert.deepEqual(machinesLib.parsePairingTtlSeconds("24h"), { ok: true, value: 86400 });
    assert.equal(machinesLib.parsePairingTtlSeconds("0s").ok, false);
    assert.equal(machinesLib.parsePairingTtlSeconds("25h").ok, false);
  });

  it("rejects invalid inputs in machines form actions with 400 and field errors", async () => {
    /** @param {Record<string, string>} entries */
    const makeEvent = (entries) => {
      const formData = new FormData();
      for (const [k, v] of Object.entries(entries)) {
        formData.set(k, v);
      }
      return {
        request: new Request("http://localhost/machines", { method: "POST", body: formData }),
      };
    };

    const badPair = await machinesActions.pair(
      makeEvent({ machineName: "BAD_NAME", labels: "nix", ttl: "15m" }),
    );
    assert.equal(badPair.status, 400);
    assert.equal(badPair.data.action, "pair");
    assert.equal(badPair.data.ok, false);

    const badUpdate = await machinesActions.update(
      makeEvent({ workerId: "7", maxConcurrency: "300", labels: "BAD LABEL" }),
    );
    assert.equal(badUpdate.status, 400);
    assert.equal(badUpdate.data.action, "update");
    assert.equal(badUpdate.data.ok, false);
    assert.match(badUpdate.data.fieldErrors.maxConcurrency, /1 and 256/);
    assert.match(badUpdate.data.fieldErrors.labels, /Invalid label/);

    const badRevoke = await machinesActions.revoke(makeEvent({ workerId: "not-an-id" }));
    assert.equal(badRevoke.status, 400);
    assert.equal(badRevoke.data.action, "revoke");
  });
});
