import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const FRONTEND_ROOT = resolve(import.meta.dirname, "..");

const LIST_PAGE_FILES = [
  "src/routes/runs/+page.svelte",
  "src/routes/machines/+page.svelte",
  "src/routes/schedule/+page.svelte",
  "src/routes/projects/[slug]/notifications/+page.svelte",
  "src/routes/projects/[slug]/secrets/+page.svelte",
  "src/routes/admin/+page.svelte",
  "src/routes/admin/permissions/+page.svelte",
  "src/lib/components/inbox/Learning.svelte",
];

/** @param {string} relativePath */
function readSource(relativePath) {
  return readFileSync(resolve(FRONTEND_ROOT, relativePath), "utf8");
}

/** @param {string} source */
function extractDataTableTags(source) {
  return [...source.matchAll(/<DataTable\b[\s\S]*?>/g)].map((match) => match[0]);
}

describe("1,280 px list-page overflow containment and sticky action columns", () => {
  /** @type {import("vite").ViteDevServer} */
  let vite;

  before(async () => {
    vite = await createServer({
      root: FRONTEND_ROOT,
      server: { middlewareMode: true },
      appType: "custom",
      logLevel: "error",
    });
  });

  after(async () => {
    await vite.close();
  });

  it("DataTable defines sticky right-edge styles, opaque surface, and focus elevation", () => {
    const source = readSource("src/lib/components/ui/DataTable.svelte");
    assert.match(source, /stickyLastColumn\?:\s*boolean/);
    assert.match(source, /data-sticky-last-column=\{stickyLastColumn \? "true" : undefined\}/);
    assert.match(source, /position:\s*sticky;/);
    assert.match(source, /right:\s*0;/);
    assert.match(source, /background-color:\s*var\(--color-surface\);/);
    assert.match(source, /background-color:\s*var\(--color-surface-header\);/);
    assert.match(source, /:not\(\[colspan\]\)/);
    assert.match(source, /:focus-within\)\s*\{\s*z-index:\s*20;/);
    assert.match(source, /data-scroll-end="true"/);
    assert.match(source, /horizontalScrollFades/);
  });

  it("enables stickyLastColumn on wide list pages with trailing action/summary columns", () => {
    for (const relativePath of LIST_PAGE_FILES) {
      const source = readSource(relativePath);
      const tags = extractDataTableTags(source);
      assert.ok(tags.length > 0, `Expected at least one <DataTable> in ${relativePath}`);
      const stickyTags = tags.filter((tag) => /\bstickyLastColumn\b/.test(tag));
      assert.ok(
        stickyTags.length > 0,
        `Expected stickyLastColumn on wide list DataTable in ${relativePath}`,
      );
      assert.doesNotMatch(
        source,
        /<table\b/,
        `Raw <table> in ${relativePath} should use DataTable so 1,280 px overflow is contained`,
      );
    }
  });

  it("computes horizontal scroll shadows accurately for a 1,280 px wide runs table", async () => {
    const { horizontalScrollFades } = await vite.ssrLoadModule("/src/lib/scroll-fades.ts");

    const atStart = horizontalScrollFades({
      scrollLeft: 0,
      clientWidth: 1216,
      scrollWidth: 1450,
    });
    assert.deepEqual(atStart, { showStartFade: false, showEndFade: true });

    const midScroll = horizontalScrollFades({
      scrollLeft: 120,
      clientWidth: 1216,
      scrollWidth: 1450,
    });
    assert.deepEqual(midScroll, { showStartFade: true, showEndFade: true });

    const atEnd = horizontalScrollFades({
      scrollLeft: 234,
      clientWidth: 1216,
      scrollWidth: 1450,
    });
    assert.deepEqual(atEnd, { showStartFade: true, showEndFade: false });

    const fitsViewport = horizontalScrollFades({
      scrollLeft: 0,
      clientWidth: 1216,
      scrollWidth: 1180,
    });
    assert.deepEqual(fitsViewport, { showStartFade: false, showEndFade: false });
  });

  it("renders /runs DataTable with overflow containment and sticky actions column", async () => {
    const { render } = await vite.ssrLoadModule("svelte/server");
    const { default: RunsPage } = await vite.ssrLoadModule("/src/routes/runs/+page.svelte");
    const rendered = render(RunsPage, {
      props: {
        data: {
          runs: [
            {
              id: "101",
              projectId: "proj-1",
              state: "failed",
              priority: "high",
              refName: "refs/heads/main",
              headSha: "abcdef1234567890",
              trigger: "push",
              actor: "lorenzo",
              createdAt: "2026-04-01T10:00:00Z",
              startedAt: "2026-04-01T10:00:05Z",
              finishedAt: "2026-04-01T10:02:00Z",
              heldAt: null,
              failureCause: null,
              canCancel: false,
              canRerun: true,
              canRelease: false,
            },
          ],
          projects: [{ id: "proj-1", slug: "garimpo", repoFullName: "lorenzolfm/garimpo" }],
          projectSummaries: {
            "proj-1": {
              slug: "garimpo",
              repoFullName: "lorenzolfm/garimpo",
              mode: "gate",
              botPrsHeld: false,
            },
          },
          filters: {
            projectId: null,
            state: null,
            branch: null,
            trigger: null,
            actor: null,
            sha: null,
          },
          unknownProjectSlug: null,
          show: 50,
          paging: { state: "done" },
          problem: null,
          csrfToken: "test-csrf",
        },
        form: null,
      },
    });

    assert.match(rendered.body, /data-sticky-last-column="true"/);
    assert.match(rendered.body, /class="[^"]*\boverflow-x-auto\b/);
    assert.match(rendered.body, />actions<\/th>/);
    assert.match(rendered.body, /href="\/runs\/101"/);
  });

  it("renders Learning outcomes DataTable with sticky column and overflow-x-auto", async () => {
    const { render } = await vite.ssrLoadModule("svelte/server");
    const { default: Learning } = await vite.ssrLoadModule(
      "/src/lib/components/inbox/Learning.svelte",
    );
    const rendered = render(Learning, {
      props: {
        learning: {
          scorecard: {
            since: "2026-03-01T00:00:00Z",
            until: "2026-04-01T00:00:00Z",
            total: {
              raised: 10,
              acted: 6,
              dismissed: 2,
              ignored: 1,
              undecided: 1,
              precision: 0.75,
              minutesToAction: 15,
            },
            regrades: { up: 1, down: 0 },
            opinions: { useful: 5, notWorthIt: 1, expected: 1, wrong: 0 },
            fixes: { gone: 3, reduced: 1, unchanged: 0, tooEarly: 1, unknown: 1 },
            probes: [
              {
                probe: "garimpo-outbox-failed",
                kind: "metric",
                project: "garimpo",
                raised: 10,
                acted: 6,
                dismissed: 2,
                ignored: 1,
                undecided: 1,
                precision: 0.75,
                minutesToAction: 15,
                regrades: { up: 1, down: 0 },
                opinions: { useful: 5, notWorthIt: 1, expected: 1, wrong: 0 },
              },
            ],
          },
          suggested: [],
          accepted: [],
          past: [],
        },
      },
    });

    assert.match(rendered.body, /data-sticky-last-column="true"/);
    assert.match(rendered.body, /class="[^"]*\boverflow-x-auto\b/);
    assert.match(rendered.body, />People said<\/th>/);
  });
});
