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
/** @type {typeof import("../src/lib/projects").projectStatus} */
let projectStatus;
/** @type {typeof import("../src/lib/projects").createCopyController} */
let createCopyController;
/** @type {typeof import("../src/lib/projects").copyButtonLabel} */
let copyButtonLabel;
/** @type {typeof import("../src/lib/projects").copyButtonTone} */
let copyButtonTone;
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
  ({ formatMib, workerStatusTone } = await vite.ssrLoadModule("/src/lib/machines.ts"));
  ({ projectStatus, createCopyController, copyButtonLabel, copyButtonTone } =
    await vite.ssrLoadModule("/src/lib/projects.ts"));
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("projects page", () => {
  it("consolidates status pills, metadata line, and single diagnostic note per row", () => {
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
              enabled: true,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: false,
            },
            {
              id: "5",
              slug: "paused-repo",
              repository: "lorenzolfm/paused-repo",
              githubRepoId: "1005",
              visibility: "private",
              mode: "gate",
              labels: [],
              trustedAuthors: [],
              allowForks: false,
              enabled: false,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: true,
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, />Ready</);
    assert.match(body, />No Linux checks</);
    assert.match(body, />Shadow</);
    assert.match(body, />Disabled</);
    assert.match(body, /managed in git/);
    assert.match(body, /trusted: lorenzolfm/);
    assert.match(body, /labels: nix, homelab-2/);
    assert.match(body, /Last run found no[\s\S]*checks\.x86_64-linux/);
    assert.doesNotMatch(body, /Read-only; edit/);
    assert.doesNotMatch(body, /no checks\.x86_64-linux/);
  });

  it("omits shadow badge for gating-only projects and marks unchecked repos", () => {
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
    assert.match(body, />Unchecked</);
    assert.doesNotMatch(body, /\bShadow\b/i);
  });

  it("uses one top alert banner and one plain inline diagnostic for invisible repos", () => {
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
              lastRunHasX8664LinuxChecks: false,
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /GitHub App cannot see 1 declared repository/);
    assert.match(body, />App access needed</);
    assert.doesNotMatch(body, /App not installed/);
    assert.doesNotMatch(body, /Repo ID unresolved/);
    assert.match(
      body,
      /Install the GitHub App on[\s\S]*lorenzolfm\/hohoyou[\s\S]*repository ID unresolved/,
    );
    assert.doesNotMatch(body, /Last run found no/);
    assert.equal((body.match(/role="alert"/g) ?? []).length, 1);
    assert.match(body, /<button[^>]*disabled[^>]*>[\s\S]*Run now/);
  });

  it("renders generic projects.toml guidance, labeled copy buttons, and live region", () => {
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
    assert.doesNotMatch(body, /lorenzolfm\/homelab/);
    assert.match(body, /Paste an\s+entry into the[\s\S]*projects\.toml[\s\S]*repository/);
    assert.match(body, /lorenzolfm\/serialmint/);
    assert.match(body, /\[\[projects\]\]/);
    assert.match(body, /slug = "serialmint"/);
    assert.match(body, /repo = "lorenzolfm\/serialmint"/);
    assert.match(body, /aria-label="Copy projects\.toml snippet for lorenzolfm\/serialmint"/);
    assert.match(body, /Copy TOML/);
    assert.match(body, /role="status"[^>]*aria-live="polite"/);
  });
});

describe("project helpers", () => {
  it("derives primary status pill with clear precedence", () => {
    assert.equal(
      projectStatus({
        enabled: false,
        appVisible: false,
        lastRunHasX8664LinuxChecks: false,
      }).label,
      "Disabled",
    );
    assert.equal(
      projectStatus({
        enabled: true,
        appVisible: false,
        lastRunHasX8664LinuxChecks: true,
      }).label,
      "App access needed",
    );
    assert.equal(
      projectStatus({
        enabled: true,
        appVisible: true,
        lastRunHasX8664LinuxChecks: false,
      }).label,
      "No Linux checks",
    );
    assert.equal(
      projectStatus({
        enabled: true,
        appVisible: true,
        lastRunHasX8664LinuxChecks: true,
      }).label,
      "Ready",
    );
    assert.equal(
      projectStatus({
        enabled: true,
        appVisible: true,
        lastRunHasX8664LinuxChecks: null,
      }).label,
      "Unchecked",
    );
  });

  it("handles clipboard success, rejection, and missing API without throwing", async () => {
    /** @type {Array<{ id: number; callback: () => void; cleared: boolean }>} */
    const timers = [];
    let nextId = 1;
    /** @type {(cb: () => void) => any} */
    const setTimer = (callback) => {
      const entry = { id: nextId++, callback, cleared: false };
      timers.push(entry);
      return entry;
    };
    /** @type {(handle: any) => void} */
    const clearTimer = (handle) => {
      handle.cleared = true;
    };

    /** @type {string[]} */
    const written = [];
    const okController = createCopyController({
      getClipboard: () => ({
        writeText: async (text) => {
          written.push(text);
        },
      }),
      setTimer,
      clearTimer,
    });

    const okResult = await okController.copy("org/alpha", "slug = 'alpha'");
    assert.equal(okResult, "copied");
    assert.deepEqual(written, ["slug = 'alpha'"]);
    assert.equal(copyButtonLabel(okController.getState(), "org/alpha"), "Copied");
    assert.match(copyButtonTone(okController.getState(), "org/alpha"), /emerald/);
    assert.match(okController.getState().announcement, /Copied.*org\/alpha/);
    assert.equal(timers.length, 1);

    timers[0].callback();
    assert.equal(okController.getState().status, "idle");
    assert.equal(copyButtonLabel(okController.getState(), "org/alpha"), "Copy TOML");

    const rejectController = createCopyController({
      getClipboard: () => ({
        writeText: async () => {
          throw new Error("denied");
        },
      }),
      setTimer,
      clearTimer,
    });
    const rejectResult = await rejectController.copy("org/beta", "slug = 'beta'");
    assert.equal(rejectResult, "failed");
    assert.equal(copyButtonLabel(rejectController.getState(), "org/beta"), "Copy failed");
    assert.match(copyButtonTone(rejectController.getState(), "org/beta"), /rose/);
    assert.match(rejectController.getState().announcement, /Unable to copy.*org\/beta/);

    const missingController = createCopyController({
      getClipboard: () => undefined,
      setTimer,
      clearTimer,
    });
    const missingResult = await missingController.copy("org/gamma", "slug = 'gamma'");
    assert.equal(missingResult, "failed");
    assert.equal(copyButtonLabel(missingController.getState(), "org/gamma"), "Copy failed");
    assert.match(missingController.getState().announcement, /Unable to copy.*org\/gamma/);
  });

  it("cancels prior reset timer and ignores stale completions on rapid clicks", async () => {
    /** @type {Array<{ id: number; callback: () => void; cleared: boolean }>} */
    const timers = [];
    let nextId = 1;
    /** @type {(cb: () => void) => any} */
    const setTimer = (callback) => {
      const entry = { id: nextId++, callback, cleared: false };
      timers.push(entry);
      return entry;
    };
    /** @type {(handle: any) => void} */
    const clearTimer = (handle) => {
      handle.cleared = true;
    };

    /** @type {Array<() => void>} */
    const resolvers = [];
    const controller = createCopyController({
      getClipboard: () => ({
        writeText: () =>
          new Promise((resolve) => {
            resolvers.push(resolve);
          }),
      }),
      setTimer,
      clearTimer,
    });

    const first = controller.copy("org/one", "a = 1");
    resolvers[0]();
    await first;
    assert.equal(controller.getState().repository, "org/one");
    assert.equal(timers.length, 1);
    assert.equal(timers[0].cleared, false);

    const second = controller.copy("org/two", "b = 2");
    assert.equal(timers[0].cleared, true);
    const third = controller.copy("org/three", "c = 3");
    resolvers[2]();
    await third;
    assert.equal(controller.getState().repository, "org/three");
    assert.equal(controller.getState().status, "copied");

    resolvers[1]();
    await second;
    assert.equal(controller.getState().repository, "org/three");
    assert.equal(controller.getState().status, "copied");

    timers[0].callback();
    assert.equal(controller.getState().repository, "org/three");
    assert.equal(controller.getState().status, "copied");
    controller.dispose();
    assert.equal(timers[1].cleared, true);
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
});
