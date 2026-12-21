import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {typeof import("../src/lib/project-tabs")} */
let projectTabs;
/** @type {import("svelte").Component<any>} */
let projectLayout;
/** @type {import("svelte").Component<any>} */
let projectOverviewPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  projectTabs = /** @type {typeof projectTabs} */ (
    await vite.ssrLoadModule("/src/lib/project-tabs.ts")
  );
  projectLayout = (await vite.ssrLoadModule("/src/routes/projects/[slug]/+layout.svelte")).default;
  projectOverviewPage = (await vite.ssrLoadModule("/src/routes/projects/[slug]/+page.svelte"))
    .default;
});

after(async () => {
  await vite.close();
});

function makeProjectData(unackedCount = 0) {
  const project = {
    id: "1",
    publicId: "prj_01",
    slug: "garimpo",
    repository: "lorenzolfm/garimpo",
    defaultBranch: "main",
    visibility: "private",
    enabled: true,
    mode: "gate",
    configSyncError: null,
    configSyncErrorAt: null,
  };
  return {
    project,
    fuzzing: {
      project,
      targets: [
        { name: "parse_config" },
        { name: "parse_manifest" },
        { name: "decode_frame" },
        { name: "route_event" },
      ],
      unacknowledgedCrashes: Array.from({ length: unackedCount }, (_, index) => ({
        artifactId: `crash-${index + 1}`,
      })),
    },
  };
}

describe("project tab rail helpers", () => {
  it("maps all 8 project routes to the expected active tab", () => {
    const cases = [
      ["/projects/[slug]", "overview"],
      ["/projects/[slug]/fuzzing", "fuzzing"],
      ["/projects/[slug]/crashes/[artifactId]", "fuzzing"],
      ["/projects/[slug]/mutants", "mutants"],
      ["/projects/[slug]/observability", "observability"],
      ["/projects/[slug]/notifications", "notifications"],
      ["/projects/[slug]/secrets", "secrets"],
      ["/projects/[slug]/webhooks", "webhooks"],
    ];

    for (const [routeId, expectedActiveId] of cases) {
      for (const tab of projectTabs.PROJECT_TABS) {
        assert.equal(
          projectTabs.isProjectTabActive(tab.id, routeId),
          tab.id === expectedActiveId,
          `expected ${tab.id} active=${tab.id === expectedActiveId} on ${routeId}`,
        );
      }
    }
    assert.equal(projectTabs.isProjectTabActive("overview", null), false);
  });

  it("computes horizontal scroll fade visibility for overflowing and fitting rails", () => {
    assert.deepEqual(
      projectTabs.computeHorizontalScrollFades({
        scrollLeft: 0,
        clientWidth: 800,
        scrollWidth: 640,
      }),
      { showStartFade: false, showEndFade: false },
    );
    assert.deepEqual(
      projectTabs.computeHorizontalScrollFades({
        scrollLeft: 0,
        clientWidth: 342,
        scrollWidth: 680,
      }),
      { showStartFade: false, showEndFade: true },
    );
    assert.deepEqual(
      projectTabs.computeHorizontalScrollFades({
        scrollLeft: 120,
        clientWidth: 342,
        scrollWidth: 680,
      }),
      { showStartFade: true, showEndFade: true },
    );
    assert.deepEqual(
      projectTabs.computeHorizontalScrollFades({
        scrollLeft: 338,
        clientWidth: 342,
        scrollWidth: 680,
      }),
      { showStartFade: true, showEndFade: false },
    );
    assert.deepEqual(
      projectTabs.computeHorizontalScrollFades({
        scrollLeft: 0.5,
        clientWidth: 342,
        scrollWidth: 680,
      }),
      { showStartFade: false, showEndFade: true },
    );
    assert.deepEqual(
      projectTabs.computeHorizontalScrollFades({
        scrollLeft: 0,
        clientWidth: 0,
        scrollWidth: 0,
      }),
      { showStartFade: false, showEndFade: false },
    );
  });

  it("scrolls only the rail horizontally when revealing the current tab", () => {
    /** @type {unknown[]} */
    const calls = [];
    const rail = {
      clientWidth: 321,
      /** @param {unknown} options */
      scrollTo: (options) => calls.push(options),
    };
    projectTabs.scrollToProjectTab(rail, { offsetLeft: 400, offsetWidth: 100 }, "smooth");
    assert.deepEqual(calls, [{ left: 289.5, behavior: "smooth" }]);
  });

  it("uses auto scroll on initial load or reduced motion and smooth otherwise", () => {
    assert.equal(projectTabs.resolveTabScrollBehavior(false, true), "auto");
    assert.equal(projectTabs.resolveTabScrollBehavior(true, true), "auto");
    assert.equal(projectTabs.resolveTabScrollBehavior(true, false), "auto");
    assert.equal(projectTabs.resolveTabScrollBehavior(false, false), "smooth");
  });
});

describe("project layout scrollable tab rail and shared Button quick-jump links", () => {
  it("renders a single-row scrollable rail, edge fades, and Button header links", () => {
    const child = createRawSnippet(() => ({ render: () => "<div>child</div>" }));
    const context = new Map([
      ["__request__", { page: { route: { id: "/projects/[slug]/crashes/[artifactId]" } } }],
    ]);
    const { body } = render(projectLayout, {
      context,
      props: { data: makeProjectData(2), children: child },
    });

    assert.match(body, /<nav[^>]*aria-label="garimpo sections"[^>]*border-b border-border-subtle/);
    assert.match(
      body,
      /class="[^"]*\bno-scrollbar\b[^"]*\bflex-nowrap\b[^"]*\boverflow-x-auto\b[^"]*\bsnap-x\b/,
    );
    assert.doesNotMatch(body, /<nav[^>]*flex-wrap/);

    for (const [href, label] of [
      ["/projects/garimpo", "Overview"],
      ["/projects/garimpo/fuzzing", "Fuzzing"],
      ["/projects/garimpo/mutants", "Mutants"],
      ["/projects/garimpo/observability", "Observability"],
      ["/projects/garimpo/notifications", "Notifications"],
      ["/projects/garimpo/secrets", "Secrets"],
      ["/projects/garimpo/webhooks", "Webhooks"],
    ]) {
      const escapedHref = href.replaceAll("/", "\\/");
      assert.match(
        body,
        new RegExp(
          `<a[^>]*href="${escapedHref}"[^>]*class="[^"]*\\bmin-h-10\\b[^"]*\\bshrink-0\\b` +
            `[^"]*\\bfocus-visible:-outline-offset-2\\b[^"]*"[^>]*>[\\s\\S]*?${label}`,
        ),
      );
    }

    assert.match(body, /href="\/projects\/garimpo\/fuzzing"[^>]*aria-current="page"/);
    assert.equal(body.match(/aria-current="page"/g)?.length, 1);
    assert.match(body, /href="\/projects\/garimpo\/fuzzing"[\s\S]*?>2<\/span>/);

    assert.match(body, /data-scroll-fade="start"[^>]*data-visible="false"/);
    assert.match(body, /data-scroll-fade="end"[^>]*data-visible="false"/);

    for (const [href, label] of [
      ["/runs?project=garimpo", "Runs"],
      ["/schedule?project=garimpo&amp;book=0", "Schedule"],
      ["/insights?project=garimpo", "Insights"],
    ]) {
      const escapedHref = href.replaceAll("/", "\\/").replaceAll("?", "\\?");
      assert.match(
        body,
        new RegExp(
          `<a[^>]*href="${escapedHref}"[^>]*class="[^"]*\\brounded-control\\b[^"]*\\bmin-h-9\\b` +
            `[^"]*"[^>]*>(?:<!--.*?-->|\\s)*${label}(?:<!--.*?-->|\\s)*<\\/a>`,
        ),
      );
    }
  });

  it("renders Open Fuzzing tab in the overview card using shared Button", () => {
    const { body } = render(projectOverviewPage, {
      props: {
        data: {
          ...makeProjectData(2),
          runsProblem: null,
          recentRuns: [],
        },
      },
    });

    assert.match(
      body,
      new RegExp(
        '<a[^>]*href="/projects/garimpo/fuzzing"[^>]*class="[^"]*\\brounded-control\\b' +
          '[^"]*\\bbg-status-warning-bg\\b[^"]*\\bmin-h-9\\b[^"]*"[^>]*>' +
          "(?:<!--.*?-->|\\s)*Open Fuzzing tab(?:<!--.*?-->|\\s)*</a>",
      ),
    );
  });
});
