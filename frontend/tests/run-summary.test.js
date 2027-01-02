import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/markdown")} */
let markdownLib;
/** @type {typeof import("../src/lib/run-summary")} */
let runSummaryLib;
/** @type {typeof import("../src/lib/server/ci")} */
let ciServerLib;
/** @type {typeof import("../src/lib/server/grpc")} */
let grpcLib;
/** @type {typeof import("../src/lib/proto/garimpo/v1/types")} */
let protoTypes;
/** @type {import("svelte").Component<any>} */
let MarkdownSummary;
/** @type {import("svelte").Component<any>} */
let RunSummaryPanel;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  markdownLib = /** @type {typeof markdownLib} */ (
    await vite.ssrLoadModule("/src/lib/markdown.ts")
  );
  runSummaryLib = /** @type {typeof runSummaryLib} */ (
    await vite.ssrLoadModule("/src/lib/run-summary.ts")
  );
  ciServerLib = /** @type {typeof ciServerLib} */ (
    await vite.ssrLoadModule("/src/lib/server/ci.ts")
  );
  grpcLib = /** @type {typeof grpcLib} */ (await vite.ssrLoadModule("/src/lib/server/grpc.ts"));
  protoTypes = /** @type {typeof protoTypes} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts")
  );
  MarkdownSummary = (await vite.ssrLoadModule("/src/lib/components/MarkdownSummary.svelte"))
    .default;
  RunSummaryPanel = (await vite.ssrLoadModule("/src/lib/components/RunSummaryPanel.svelte"))
    .default;
});

after(async () => {
  await vite.close();
});

describe("markdown GFM tables and safe links", () => {
  it("parses http and https links and rejects unsafe URI schemes", () => {
    assert.equal(
      markdownLib.parseSafeHref("https://preview.example.com/pr/42"),
      "https://preview.example.com/pr/42",
    );
    assert.equal(
      markdownLib.parseSafeHref("http://localhost:8080/report"),
      "http://localhost:8080/report",
    );
    assert.equal(markdownLib.parseSafeHref("javascript:alert(1)"), null);
    assert.equal(markdownLib.parseSafeHref("data:text/html,<script>alert(1)</script>"), null);
    assert.equal(markdownLib.parseSafeHref("vbscript:msgbox(1)"), null);
    assert.equal(markdownLib.parseSafeHref("https://example.com/\nfoo"), null);

    const nodes = markdownLib.parseInline(
      "Visit [staging](https://staging.example.com) and ignore " +
        "[xss](javascript:alert(1)) or [data](data:text/html,hi)",
    );
    const links = nodes.filter((node) => node.type === "link");
    assert.equal(links.length, 1);
    assert.equal(links[0].href, "https://staging.example.com/");
    assert.deepEqual(links[0].children, [{ type: "text", text: "staging" }]);
  });

  it("parses GFM pipe tables with column alignments, inline code, and escaped pipes", () => {
    const source = [
      "| Crate | Lines | Delta | Link |",
      "| :--- | ---: | :---: | --- |",
      "| `worker` | 88.4% | +1.2% | [report](https://cov.example.com/worker) |",
      "| `a \\| b` | 92.1% | `0.0%` | [bad](javascript:alert(1)) |",
    ].join("\n");

    const blocks = markdownLib.parseMarkdown(source);
    assert.equal(blocks.length, 1);
    assert.equal(blocks[0].type, "table");
    assert.deepEqual(blocks[0].alignments, ["left", "right", "center", null]);
    assert.equal(blocks[0].headers.length, 4);
    assert.equal(blocks[0].rows.length, 2);
    assert.deepEqual(blocks[0].rows[0][0], [{ type: "code", text: "worker" }]);
    assert.equal(blocks[0].rows[0][3][0].type, "link");
    assert.deepEqual(blocks[0].rows[1][0], [{ type: "code", text: "a | b" }]);
    assert.equal(blocks[0].rows[1][3][0].type, "text");
  });

  it("keeps sparse rows proportional to their input and bounds dense markup", () => {
    const [table] = markdownLib.parseMarkdown("a|b|c\n---|---|---\n|short|");
    assert.equal(table.type, "table");
    assert.equal(table.rows[0].length, 1);
    const dense = "[".repeat(100_000);
    assert.deepEqual(markdownLib.parseMarkdown(dense), [
      { type: "code_block", language: "", code: dense },
    ]);
    assert.deepEqual(markdownLib.parseInline(dense), [{ type: "text", text: dense }]);
  });

  it("renders GFM tables via DataTable and safe links without raw HTML in MarkdownSummary", () => {
    const { body } = render(MarkdownSummary, {
      props: {
        content: [
          "| `Suite` | **Status** | [Pass](https://pass.example.com) |",
          "| --- | :---: | ---: |",
          "| `unit` | ok | 100% |",
          "",
          "```rust",
          "fn main() {}",
          "```",
          "",
          "Open [preview](https://preview.example.com) and " +
            "<script>alert(1)</script> [evil](data:text/html,1).",
        ].join("\n"),
        embedded: true,
      },
    });
    assert.doesNotMatch(body, /\bsurface-card\b/);
    assert.match(body, /class="[^"]*\bdata-table-frame\b[^"]*"/);
    assert.match(
      body,
      new RegExp(
        '<div[^>]*role="region"[^>]*aria-label="Summary table"[^>]*' +
          'class="[^"]*\\boverflow-x-auto\\b[^"]*\\bscroll-p-1\\b[^"]*' +
          '\\bfocus-visible:-outline-offset-2\\b[^"]*"[^>]*>' +
          "\\s*<table",
      ),
    );
    assert.doesNotMatch(body, /\btabindex=/, "a region that doesn't overflow is no tab stop");
    assert.match(
      body,
      new RegExp(
        '<div[^>]*role="region"[^>]*aria-label="rust code block"[^>]*' +
          'class="peer relative overflow-x-auto scroll-p-1[^"]*' +
          '\\bfocus-visible:-outline-offset-2\\b[^"]*"[^>]*>' +
          '\\s*<div class="w-fit min-w-full">[^]*?<pre',
      ),
    );
    assert.match(body, /data-scroll-fade="start" data-visible="false"/);
    assert.match(body, /data-scroll-fade="end" data-visible="false"/);
    assert.match(
      body,
      /<caption[^>]*class="[^"]*\bsr-only\b[^"]*"[^>]*>\s*Summary table\s*<\/caption>/,
    );
    const cleanBody = body.replace(/<!--[\s\S]*?-->/g, "");
    assert.doesNotMatch(cleanBody, /<thead[^>]*class="[^"]*\buppercase\b[^"]*"/);
    assert.match(cleanBody, /<th[^>]*scope="col"[^>]*><code[^>]*>Suite<\/code><\/th>/);
    assert.match(
      cleanBody,
      /<th[^>]*scope="col"[^>]*class="[^"]*\btext-center\b[^"]*"[^>]*><strong[^>]*>Status/,
    );
    assert.match(
      cleanBody,
      new RegExp(
        '<th[^>]*scope="col"[^>]*class="[^"]*\\btext-right\\b[^"]*"[^>]*>' +
          '<a[^>]*href="https://pass\\.example\\.com/"',
      ),
    );
    assert.match(cleanBody, /<td[^>]*class="[^"]*\btext-center\b[^"]*"[^>]*>\s*ok\s*<\/td>/);
    assert.match(body, /text-right tabular-nums/);
    assert.match(
      body,
      new RegExp(
        '<a[^>]*href="https://preview\\.example\\.com/"[^>]*target="_blank"[^>]*' +
          'rel="noopener noreferrer"[^>]*class="[^"]*\\bscroll-m-1\\b[^"]*' +
          '\\bfocus-visible:outline-offset-0\\b[^"]*"[^>]*>[\\s\\S]*preview[\\s\\S]*' +
          '<span[^>]*class="[^"]*\\bsr-only\\b[^"]*"[^>]*> \\(opens in new tab\\)<\\/span><\\/a>',
      ),
    );
    assert.ok(!body.includes("<script>alert(1)</script>"));
    assert.ok(!body.includes('href="data:'));

    const customCaptionBody = render(MarkdownSummary, {
      props: {
        content: "| Suite | Pass |\n| --- | ---: |\n| `unit` | 100% |",
        embedded: true,
        tableCaption: "Unit Coverage",
      },
    }).body;
    assert.match(customCaptionBody, /<div[^>]*role="region"[^>]*aria-label="Unit Coverage"[^>]*>/);
    assert.match(
      customCaptionBody,
      /<caption[^>]*class="[^"]*\bsr-only\b[^"]*"[^>]*>\s*Unit Coverage\s*<\/caption>/,
    );

    const edgeCaseBody = render(MarkdownSummary, {
      props: {
        content: "| | ` ` | After |\n| --- | :---: | ---: |\n| short |",
        embedded: true,
      },
    }).body.replace(/<!--[\s\S]*?-->/g, "");
    assert.equal((edgeCaseBody.match(/<th\b/g) ?? []).length, 3);
    assert.equal((edgeCaseBody.match(/<td\b/g) ?? []).length, 3);
    assert.match(
      edgeCaseBody,
      /<th[^>]*scope="col"[^>]*><span class="sr-only">Column 1<\/span><\/th>/,
    );
    assert.match(
      edgeCaseBody,
      new RegExp(
        '<th[^>]*scope="col"[^>]*class="[^"]*\\btext-center\\b[^"]*"[^>]*>' +
          '<code[^>]*> <\\/code><span class="sr-only">Column 2<\\/span><\\/th>',
      ),
    );
  });

  it("gives each table and code block a distinct label", () => {
    const table = "| A | B |\n| --- | --- |\n| 1 | 2 |";
    /** @param {string[]} parts */
    const labels = (...parts) =>
      markdownLib
        .labelRegions(markdownLib.parseMarkdown(parts.join("\n\n")), "Summary table")
        .flatMap((block) => ("label" in block ? [block.label] : []));

    assert.deepEqual(labels("Just text"), []);
    assert.deepEqual(labels(table), ["Summary table"]);
    assert.deepEqual(labels(table, "text", table), ["Summary table 1", "Summary table 2"]);
    assert.deepEqual(
      labels("## `worker`  **Coverage** [x](https://example.com)", table, "## Results", table),
      ["worker Coverage x", "Results"],
    );
    assert.deepEqual(labels("## Results", table, "##  ", table), ["Results", "Summary table"]);
    assert.deepEqual(
      labels("## Results", table, "## Results", table, "## Results 1", table),
      ["Results 2", "Results 3", "Results 1"],
      "a heading keeps its own text when a numbered label would repeat it",
    );
    assert.deepEqual(
      labels("```rust\na\n```", "```\nb\n```", "```rust\nc\n```", "~~~ sh \nd\n~~~"),
      ["rust code block 1", "Code block", "rust code block 2", "sh code block"],
    );
    assert.deepEqual(labels("## rust code block", table, "```rust\na\n```"), [
      "rust code block 1",
      "rust code block 2",
    ]);
  });

  it("renders each label as the name of the region and the caption of the table", () => {
    const { body } = render(MarkdownSummary, {
      props: {
        content: "## Results\n\n| A |\n| --- |\n| 1 |\n\n| B |\n| --- |\n| 2 |\n\n```rust\nx\n```",
        embedded: true,
      },
    });
    const regions = [...body.matchAll(/role="region" aria-label="([^"]*)"/g)];
    assert.deepEqual(
      regions.map((match) => match[1]),
      ["Results 1", "Results 2", "rust code block"],
    );
    const captions = [...body.matchAll(/<caption[^>]*>([^<]*)<\/caption>/g)];
    assert.deepEqual(
      captions.map((match) => match[1]),
      ["Results 1", "Results 2"],
    );
    assert.match(body, /aria-label="rust code block"[^]*?<pre[^>]*><code>x<\/code><\/pre>/);
  });

  it("demotes embedded headings to h4/h5/h6 and keeps standalone headings at h2/h3/h4", () => {
    const markdown = [
      "# Top heading",
      "## Section heading",
      "### Subheading",
      "#### Deep heading",
    ].join("\n\n");
    /** @param {string} html */
    const stripComments = (html) => html.replace(/<!--[\s\S]*?-->/g, "");

    const embeddedHtml = stripComments(
      render(MarkdownSummary, {
        props: { content: markdown, embedded: true },
      }).body,
    );
    assert.doesNotMatch(embeddedHtml, /<h[123]\b/);
    assert.match(
      embeddedHtml,
      new RegExp(
        '<h4[^>]*class="[^"]*\\btext-xs\\b[^"]*\\bfont-semibold\\b[^"]*\\btracking-tight\\b[^"]*"' +
          "[^>]*>\\s*Top heading\\s*<\\/h4>",
      ),
    );
    assert.match(
      embeddedHtml,
      new RegExp(
        '<h4[^>]*class="[^"]*\\btext-xs\\b[^"]*\\bfont-semibold\\b[^"]*\\btracking-tight\\b[^"]*"' +
          "[^>]*>\\s*Section heading\\s*<\\/h4>",
      ),
    );
    assert.match(
      embeddedHtml,
      new RegExp(
        '<h5[^>]*class="[^"]*\\bfont-mono\\b[^"]*\\btext-\\[11px\\][^"]*\\buppercase\\b[^"]*"' +
          "[^>]*>\\s*Subheading\\s*<\\/h5>",
      ),
    );
    assert.match(
      embeddedHtml,
      new RegExp(
        '<h6[^>]*class="[^"]*\\bfont-mono\\b[^"]*\\btext-\\[11px\\][^"]*\\buppercase\\b[^"]*"' +
          "[^>]*>\\s*Deep heading\\s*<\\/h6>",
      ),
    );

    const standaloneHtml = stripComments(
      render(MarkdownSummary, {
        props: { content: markdown },
      }).body,
    );
    assert.match(standaloneHtml, /<h2[^>]*>\s*Top heading\s*<\/h2>/);
    assert.match(standaloneHtml, /<h2[^>]*>\s*Section heading\s*<\/h2>/);
    assert.match(standaloneHtml, /<h3[^>]*>\s*Subheading\s*<\/h3>/);
    assert.match(standaloneHtml, /<h4[^>]*>\s*Deep heading\s*<\/h4>/);
    assert.doesNotMatch(standaloneHtml, /<h[56]\b/);
  });
});

describe("run summary rollup and panel", () => {
  const sampleJobs = [
    {
      id: "101",
      name: "test:unit",
      kind: "step",
      state: "succeeded",
      attempt: 1,
      maxAttempts: 1,
      workerId: "1",
      exitCode: 0,
      summary: "`step test:unit` passed in 12.4s.",
      leaseExpiresAt: null,
      createdAt: null,
      updatedAt: null,
      startedAt: null,
      finishedAt: null,
      dependsOn: [],
    },
    {
      id: "102",
      name: "deploy:staging",
      kind: "step",
      state: "succeeded",
      attempt: 1,
      maxAttempts: 1,
      workerId: "1",
      exitCode: 0,
      summary: "### Preview ready\n\nDeployed to [staging](https://staging.example.com).",
      leaseExpiresAt: null,
      createdAt: null,
      updatedAt: null,
      startedAt: null,
      finishedAt: null,
      dependsOn: ["test:unit"],
    },
    {
      id: "103",
      name: "db:migrate-check",
      kind: "step",
      state: "failed",
      attempt: 1,
      maxAttempts: 1,
      workerId: "1",
      exitCode: 1,
      summary: "`step db:migrate-check` exited with code 1 after 3.1s.",
      leaseExpiresAt: null,
      createdAt: null,
      updatedAt: null,
      startedAt: null,
      finishedAt: null,
      dependsOn: [],
    },
  ];

  /** @type {import("../src/lib/runs").RunAnnotationView[]} */
  const sampleAnnotations = [
    {
      id: "1",
      runId: "55",
      jobId: "101",
      context: "coverage-report",
      style: "success",
      markdown: "| Crate | Line % |\n| --- | ---: |\n| `worker` | 88.4% |",
      createdAt: null,
      updatedAt: null,
    },
    {
      id: "2",
      runId: "55",
      jobId: "103",
      context: "migration-drift",
      style: "warning",
      markdown: "Detected **1 unapplied migration** in `migrations/`.",
      createdAt: null,
      updatedAt: null,
    },
  ];

  it("prioritizes error/warning banners ahead of cards and skips boilerplate", () => {
    const items = runSummaryLib.buildRunSummaryItems(sampleJobs, sampleAnnotations);
    assert.equal(items.length, 3);
    assert.equal(items[0].style, "warning");
    assert.equal(items[0].layout, "banner");
    assert.equal(items[0].context, "migration-drift");
    assert.equal(items[1].style, "success");
    assert.equal(items[1].layout, "card");
    assert.equal(items[1].context, "coverage-report");
    assert.equal(items[2].style, "info");
    assert.equal(items[2].layout, "card");
    assert.equal(items[2].jobId, "102");

    const partitioned = runSummaryLib.partitionRunSummaryItems(items);
    assert.equal(partitioned.banners.length, 1);
    assert.equal(partitioned.cards.length, 2);
  });

  it("does not repeat a distilled annotation as a separate job summary", () => {
    const job = { ...sampleJobs[0], summary: "passed\n\n#### [SUCCESS] coverage-report" };
    const items = runSummaryLib.buildRunSummaryItems([job], [sampleAnnotations[0]]);
    assert.equal(items.length, 1);
    assert.equal(items[0].context, "coverage-report");
  });

  it("renders RunSummaryPanel in SurfaceCard with static badges and single actions", () => {
    const items = runSummaryLib.buildRunSummaryItems(sampleJobs, [
      ...sampleAnnotations,
      {
        id: "3",
        runId: "55",
        jobId: "999",
        context: "orphan-note",
        style: "info",
        markdown: "## Detached report\n\nNo matching job record.",
        createdAt: null,
        updatedAt: null,
      },
    ]);
    const body = render(RunSummaryPanel, {
      props: {
        runId: "55",
        items,
        selectedJobId: "101",
        onSelectJob: () => {},
      },
    }).body.replace(/<!--[\s\S]*?-->/g, "");
    assert.match(
      body,
      new RegExp(
        '<section[^>]*aria-labelledby="run-summary-heading"[^>]*' +
          'class="[^"]*\\bsurface-card\\b[^"]*\\brounded-card\\b[^"]*"',
      ),
    );
    assert.match(body, /<h2[^>]*id="run-summary-heading"[^>]*>\s*Run Summary\s*<\/h2>/);
    assert.match(body, /4\s+annotations/);
    assert.match(body, /<div[^>]*role="group"[^>]*aria-label="Filter annotations by style"[^>]*>/);
    assert.match(body, /<button[^>]*aria-pressed="true"[^>]*>\s*All \(4\)\s*<\/button>/);
    assert.match(body, /<button[^>]*aria-pressed="false"[^>]*>\s*Warning \(1\)\s*<\/button>/);
    assert.match(body, /<button[^>]*aria-pressed="false"[^>]*>\s*Success \(1\)\s*<\/button>/);
    assert.match(body, /<button[^>]*aria-pressed="false"[^>]*>\s*Info \(2\)\s*<\/button>/);
    assert.match(
      body,
      new RegExp(
        '<button[^>]*aria-controls="run-summary-body"[^>]*' +
          'class="[^"]*\\bmin-h-9\\b[^"]*"[^>]*>[\\s\\S]*Collapse',
      ),
    );
    assert.match(
      body,
      new RegExp(
        '<div[^>]*id="run-summary-body"[^>]*' +
          'class="[^"]*\\bmax-h-\\[32rem\\][^"]*\\boverflow-y-auto\\b[^"]*"',
      ),
    );
    assert.match(body, /Migration Drift/);
    assert.match(body, /Coverage Report/);
    assert.doesNotMatch(body, /Select job /);
    assert.match(body, /https:\/\/staging\.example\.com\//);

    const cards = [...body.matchAll(/<article\b[^>]*>[\s\S]*?<\/article>/g)].map((m) => m[0]);
    assert.equal(cards.length, 4);

    for (const card of cards) {
      assert.match(card, /<h3[^>]*class="[^"]*\btext-sm\b[^"]*\bfont-semibold\b[^"]*"/);
      assert.doesNotMatch(card, /<h[12]\b/);
      assert.match(card, /<span[^>]*class="inline-block max-w-44 truncate\b/);
      const buttons = [...card.matchAll(/<button\b[^>]*>[\s\S]*?<\/button>/g)].map((m) => m[0]);
      const jumpButtons = buttons.filter((button) => button.includes('aria-label="Jump to job '));
      const collapseButtons = buttons.filter((button) =>
        button.includes('aria-controls="run-summary-card-body-'),
      );
      if (card.includes('data-annotation-context="orphan-note"')) {
        assert.equal(jumpButtons.length, 0);
        assert.equal(collapseButtons.length, 1);
        assert.match(collapseButtons[0], /aria-expanded="true"/);
        assert.match(card, /<span[^>]*>\s*job #999\s*<\/span>/);
        assert.match(card, /<h4[^>]*>\s*Detached report\s*<\/h4>/);
      } else if (card.includes('data-annotation-context="migration-drift"')) {
        assert.equal(jumpButtons.length, 1);
        assert.equal(collapseButtons.length, 0);
        assert.match(jumpButtons[0], /\bmin-h-9\b/);
      } else {
        assert.equal(jumpButtons.length, 1);
        assert.equal(collapseButtons.length, 1);
        assert.match(jumpButtons[0], /\bmin-h-9\b/);
        assert.match(collapseButtons[0], /aria-expanded="true"/);
      }
      if (card.includes('data-annotation-context="coverage-report"')) {
        assert.match(jumpButtons[0], /aria-label="Jump to job test:unit"/);
        assert.match(collapseButtons[0], /aria-label="Collapse Coverage Report for test:unit"/);
        assert.match(jumpButtons[0], /border-fg-primary!/);
        assert.match(jumpButtons[0], /aria-current="true"/);
        assert.match(
          card,
          /<caption[^>]*class="[^"]*\bsr-only\b[^"]*"[^>]*>\s*Coverage Report\s*<\/caption>/,
        );
        assert.match(card, /<th[^>]*scope="col"/);
      } else {
        assert.doesNotMatch(card, /border-fg-primary!/);
        assert.doesNotMatch(card, /aria-current/);
      }
      if (card.includes('data-annotation-context="step-summary"')) {
        assert.match(card, /<h5[^>]*>\s*Preview ready\s*<\/h5>/);
      }
    }

    const singleStyleBody = render(RunSummaryPanel, {
      props: {
        runId: "55",
        items: items.filter((item) => item.style === "info"),
        selectedJobId: null,
        onSelectJob: () => {},
      },
    }).body;
    assert.doesNotMatch(singleStyleBody, /aria-label="Filter annotations by style"/);
  });

  it("validates RunAnnotation gRPC boundary values strictly", () => {
    const valid = {
      id: 7n,
      runId: 55n,
      jobId: 101n,
      context: "coverage",
      style: protoTypes.AnnotationStyle.INFO,
      markdown: "90% covered",
    };
    assert.equal(ciServerLib.runAnnotationView(valid).style, "info");
    assert.equal(
      ciServerLib.runAnnotationView({ ...valid, style: protoTypes.AnnotationStyle.ERROR }).style,
      "error",
    );
    assert.throws(
      () =>
        ciServerLib.runAnnotationView({
          ...valid,
          style: protoTypes.AnnotationStyle.UNSPECIFIED,
        }),
      grpcLib.InvalidResponseError,
    );
    assert.throws(
      () =>
        ciServerLib.runAnnotationView({
          ...valid,
          style: /** @type {any} */ (99),
        }),
      grpcLib.InvalidResponseError,
    );
    assert.throws(
      () => ciServerLib.runAnnotationView({ ...valid, id: 0n }),
      grpcLib.InvalidResponseError,
    );
    assert.throws(
      () => ciServerLib.runAnnotationView({ ...valid, context: "" }),
      grpcLib.InvalidResponseError,
    );
    assert.throws(
      () => ciServerLib.runAnnotationView({ ...valid, markdown: "" }),
      grpcLib.InvalidResponseError,
    );
  });
});
