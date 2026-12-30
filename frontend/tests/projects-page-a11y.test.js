import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const PROJECTS_PAGE_PATH = new URL("../src/routes/projects/+page.svelte", import.meta.url);
const projectsPageSource = readFileSync(PROJECTS_PAGE_PATH, "utf8");

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let projectsPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

/**
 * @param {Record<string, any>} [overrides]
 */
function makeProject(overrides = {}) {
  return {
    id: "1",
    slug: "garimpo",
    repository: "lorenzolfm/garimpo",
    githubRepoId: "1001",
    defaultBranch: "main",
    visibility: "private",
    mode: "gate",
    labels: ["x86_64-linux"],
    trustedAuthors: ["lorenzolfm"],
    allowForks: false,
    enabled: true,
    managedInGit: true,
    holdBotPullRequests: false,
    heldRuns: null,
    appInstalled: true,
    appVisible: true,
    lastRunHasX8664LinuxChecks: true,
    configSyncError: null,
    configSyncErrorAt: null,
    defaultBranchRun: null,
    dispatchInputs: [],
    ...overrides,
  };
}

/**
 * @param {Record<string, any>} [overrides]
 */
function makePageData(overrides = {}) {
  return {
    pageTitle: "Projects",
    problem: null,
    runsProblem: null,
    heldRunsProblem: null,
    projects: [makeProject()],
    undeclaredState: { kind: "listed", repos: [] },
    ...overrides,
  };
}

/**
 * @param {string} attrs
 * @param {string[]} expectedClasses
 * @param {string} label
 */
function assertHasClasses(attrs, expectedClasses, label) {
  const classMatch = /\bclass="([^"]*)"/.exec(attrs);
  assert.ok(classMatch, `expected class attribute on ${label}`);
  const tokens = new Set(classMatch[1].replaceAll("&amp;", "&").split(/\s+/).filter(Boolean));
  for (const expected of expectedClasses) {
    assert.ok(tokens.has(expected), `expected ${label} to include class "${expected}"`);
  }
}

describe("projects page accessibility and controls", () => {
  it("exposes Shadow and Bot PRs held explanations inline without hover titles", () => {
    const { body } = render(projectsPage, {
      props: {
        data: makePageData({
          projects: [
            makeProject({
              mode: "shadow",
              holdBotPullRequests: true,
            }),
          ],
        }),
        form: null,
      },
    });

    assert.match(body, />Shadow</);
    assert.match(body, />Bot PRs held</);
    assert.doesNotMatch(body, /<span\b[^>]*\btitle=/);
    assert.match(
      body,
      new RegExp(
        "<p>Shadow mode: posts neutral GitHub checks immediately and yields worker priority to " +
          "gating projects\\.</p>",
      ),
    );
    assert.match(
      body,
      /<p>Bot pull requests are held until an operator releases them manually\.<\/p>/,
    );
  });

  it("renders short configSyncError directly without title or nested disclosure", () => {
    const shortError = "garimpo.toml parse error at line 14:\nunknown field `fuzz_timeout`";
    const { body } = render(projectsPage, {
      props: {
        data: makePageData({
          projects: [makeProject({ configSyncError: shortError })],
        }),
        form: null,
      },
    });

    assert.doesNotMatch(body, /<p\b[^>]*\btitle=/);
    assert.match(body, /garimpo\.toml parse error at line 14: unknown field `fuzz_timeout`/);
    assert.match(body, /href="\/projects\/garimpo"[^>]*>[\s\S]*View details/);
    assert.doesNotMatch(body, /Show full sync error/);
  });

  it("reveals truncated configSyncError in an inline disclosure without a title attribute", () => {
    const longError =
      "garimpo.toml parse error at line 42: invalid schedule cron expression " +
      "`every 5 minutes` in [[schedules]] entry `nightly-benchmark-and-mutation-suite` " +
      "(expected 5-field standard cron syntax)";
    const { body } = render(projectsPage, {
      props: {
        data: makePageData({
          projects: [makeProject({ configSyncError: longError })],
        }),
        form: null,
      },
    });

    assert.doesNotMatch(body, /<p\b[^>]*\btitle=/);
    assert.match(body, /href="\/projects\/garimpo"[^>]*>[\s\S]*View details/);
    assert.match(
      body,
      new RegExp(
        '<details\\b[^>]*class="[^"]*\\bgroup\\b[^"]*"[^>]*>[\\s\\S]*?' +
          "<summary\\b[^>]*>[\\s\\S]*?Show full sync error[\\s\\S]*?" +
          "group-open:rotate-180[\\s\\S]*?</summary>[\\s\\S]*?" +
          "expected 5-field standard cron syntax",
      ),
    );
  });

  it("enforces touch-target floors and screen-reader new-tab cues on links", () => {
    const { body } = render(projectsPage, {
      props: {
        data: makePageData({
          projects: [
            makeProject({
              id: "1",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              appVisible: false,
              githubRepoId: null,
            }),
          ],
          undeclaredState: {
            kind: "listed",
            repos: [
              {
                repository: "lorenzolfm/serialmint",
                githubOwner: "lorenzolfm",
                githubRepo: "serialmint",
                githubRepoId: "9001",
                installationId: "42",
                defaultBranch: "main",
                visibility: "public",
                archived: false,
                suggestedSlug: "serialmint",
                projectsTomlSnippet: '[[projects]]\nslug = "serialmint"\n',
              },
            ],
          },
        }),
        form: null,
      },
    });

    const slugLink = /<a\b([^>]*href="\/projects\/garimpo"[^>]*)>\s*garimpo\s*<\/a>/.exec(body);
    assert.ok(slugLink, "expected project slug link");
    assertHasClasses(
      slugLink[1],
      ["inline-flex", "min-h-11", "sm:min-h-9", "items-center"],
      "project slug link",
    );

    const externalRepoLink =
      /<a\b([^>]*href="https:\/\/github\.com\/lorenzolfm\/garimpo"[^>]*)>([\s\S]*?)<\/a>/.exec(
        body,
      );
    assert.ok(externalRepoLink, "expected external repository link");
    assertHasClasses(
      externalRepoLink[1],
      ["inline-flex", "min-h-11", "sm:min-h-9", "items-center"],
      "external repository link",
    );
    assert.doesNotMatch(externalRepoLink[1], /\bmin-h-7\b/);

    const undeclaredRepoLink =
      /<a\b([^>]*href="https:\/\/github\.com\/lorenzolfm\/serialmint"[^>]*)>([\s\S]*?)<\/a>/.exec(
        body,
      );
    assert.ok(undeclaredRepoLink, "expected undeclared repository link");
    assertHasClasses(
      undeclaredRepoLink[1],
      ["inline-flex", "min-h-11", "sm:min-h-9", "items-center"],
      "undeclared repository link",
    );

    const blankLinks = [...body.matchAll(/<a\b([^>]*\btarget="_blank"[^>]*)>([\s\S]*?)<\/a>/g)];
    assert.equal(blankLinks.length, 5, "expected all five target=_blank links to render");
    for (const [, attrs, inner] of blankLinks) {
      assert.match(
        inner,
        /<span class="sr-only"> \(opens in new tab\)<\/span>/,
        `expected new-tab sr-only cue inside link with attrs: ${attrs}`,
      );
    }
  });

  it("standardizes disclosure summaries with touch targets and rotating chevrons", () => {
    const { body } = render(projectsPage, {
      props: {
        data: makePageData(),
        form: null,
      },
    });

    const disclosures = [
      ...body.matchAll(/<details\b([^>]*)>\s*<summary\b([^>]*)>([\s\S]*?)<\/summary>/g),
    ];
    assert.equal(disclosures.length, 3, "expected starter-ci, local-form, and advanced details");

    for (const [, detailsAttrs, summaryAttrs, summaryInner] of disclosures) {
      assertHasClasses(detailsAttrs, ["group"], "details element");
      assertHasClasses(
        summaryAttrs,
        [
          "flex",
          "min-h-11",
          "sm:min-h-9",
          "cursor-pointer",
          "list-none",
          "items-center",
          "justify-between",
          "gap-2",
          "[&::-webkit-details-marker]:hidden",
        ],
        "summary element",
      );
      assert.match(summaryInner, /<svg\b[^>]*aria-hidden="true"/);
      assert.match(summaryInner, /group-open:rotate-180/);
    }
  });

  it("uses AlertBanner and HiddenInput in the local project form", () => {
    const { body } = render(projectsPage, {
      props: {
        data: makePageData(),
        form: {
          action: "upsert",
          problem: "Slug is already taken.",
          values: {
            slug: "local-demo",
            owner: "lorenzolfm",
            repo: "local-demo",
            repoId: "",
            installationId: "",
            defaultBranch: "main",
            isPrivate: false,
            mode: "gate",
            createOnly: true,
          },
        },
      },
    });

    assert.match(
      body,
      new RegExp(
        '<div\\b[^>]*role="status"[^>]*border-status-warning-border[^>]*>[\\s\\S]*' +
          "For local development or non-GitOps environments only\\.",
      ),
    );
    assert.match(body, /<input\b[^>]*type="hidden"[^>]*name="createOnly"[^>]*value="on"/);

    assert.match(
      projectsPageSource,
      /import HiddenInput from "\$lib\/components\/ui\/HiddenInput\.svelte";/,
    );
    assert.match(projectsPageSource, /<AlertBanner tone="warning" class="mt-3 px-3 py-2 text-xs">/);
    assert.match(projectsPageSource, /<HiddenInput name="createOnly" value="on" \/>/);
    assert.doesNotMatch(projectsPageSource, /<input\b[^>]*type="hidden"/);
  });
});
