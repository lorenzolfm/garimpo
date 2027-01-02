import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

const EXTRACTED_ELEMENTS_MAX = 64;

const NO_PUBLISHERS = {
  kind: /** @type {const} */ ("loaded"),
  inventory: { machines: [], machinesMax: 64, usedBytes: "0", maxBytes: "10737418240" },
};

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {import("svelte").Component<any>} */
let adminPage;
/** @type {import("svelte").Component<any>} */
let passkeysPage;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let dataTable;
/** @type {typeof import("../src/lib/components/ui/DataTable.svelte").measureTableScroll} */
let measureTableScroll;
/** @type {typeof import("../src/lib/components/ui/DataTable.svelte").transitionTableTooltip} */
let transitionTableTooltip;
/** @type {typeof import("../src/lib/components/ui/DataTable.svelte").CLOSED_TABLE_TOOLTIP_STATE} */
let closedTableTooltipState;
/**
 * @type {typeof import("../src/lib/components/ui/DataTable.svelte").computeTableTooltipPosition}
 */
let computeTableTooltipPosition;
/** @type {typeof import("../src/lib/components/ui/DataTable.svelte").isRectVisibleInBounds} */
let isRectVisibleInBounds;
/** @type {import("svelte").Component<any>} */
let statusBadge;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  adminPage = (await vite.ssrLoadModule("/src/routes/admin/+page.svelte")).default;
  passkeysPage = (await vite.ssrLoadModule("/src/routes/admin/passkeys/+page.svelte")).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  const dataTableModule = await vite.ssrLoadModule("/src/lib/components/ui/DataTable.svelte");
  dataTable = dataTableModule.default;
  measureTableScroll = dataTableModule.measureTableScroll;
  transitionTableTooltip = dataTableModule.transitionTableTooltip;
  closedTableTooltipState = dataTableModule.CLOSED_TABLE_TOOLTIP_STATE;
  computeTableTooltipPosition = dataTableModule.computeTableTooltipPosition;
  isRectVisibleInBounds = dataTableModule.isRectVisibleInBounds;
  statusBadge = (await vite.ssrLoadModule("/src/lib/components/ui/StatusBadge.svelte")).default;
});

after(async () => {
  if (vite) {
    await vite.close();
  }
});

/**
 * Escape literal text for safe interpolation in a RegExp.
 * @param {string} value
 */
function escapeRegExp(value) {
  assert.equal(typeof value, "string", "escapeRegExp value must be a string");
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * Extract all matching blocks for a non-nested HTML tag from rendered HTML.
 * @param {string} html
 * @param {"table" | "fieldset" | "button"} tagName
 */
function extractElements(html, tagName) {
  assert.ok(html.length > 0, `expected non-empty HTML when extracting <${tagName}>`);
  const pattern = new RegExp(`<${tagName}\\b[^>]*>[\\s\\S]*?<\\/${tagName}>`, "g");
  const elements = [...html.matchAll(pattern)].map((match) => match[0]);
  assert.ok(
    elements.length <= EXTRACTED_ELEMENTS_MAX,
    `extracted <${tagName}> count ${elements.length} exceeded ${EXTRACTED_ELEMENTS_MAX}`,
  );
  return elements;
}

/**
 * Find a `<button>` element in `html` whose opening tag matches every attribute expectation and
 * whose inner text equals `expectedText` (order-independent across attributes, bounded to a single
 * button element).
 * @param {string} html
 * @param {Record<string, string>} expectedAttrs
 * @param {string} expectedText
 */
function assertSingleButton(html, expectedAttrs, expectedText) {
  const attrEntries = Object.entries(expectedAttrs);
  assert.ok(attrEntries.length > 0, "expectedAttrs must include at least one attribute");
  assert.ok(expectedText.trim().length > 0, "expectedText must be non-empty");

  const buttons = extractElements(html, "button");
  const matching = buttons.filter((buttonHtml) => {
    const match = /^<button\b([^>]*)>([\s\S]*?)<\/button>$/.exec(buttonHtml);
    if (match === null) {
      return false;
    }
    const [, openAttrs, innerHtml] = match;
    const text = innerHtml
      .replace(/<!--[\s\S]*?-->/g, "")
      .replace(/<[^>]+>/g, "")
      .replace(/\s+/g, " ")
      .trim();
    if (text !== expectedText) {
      return false;
    }
    return attrEntries.every(([name, value]) =>
      new RegExp(`\\b${escapeRegExp(name)}="${escapeRegExp(value)}"`).test(openAttrs),
    );
  });

  assert.equal(
    matching.length,
    1,
    `expected 1 button with text "${expectedText}" and attrs ${JSON.stringify(expectedAttrs)}, ` +
      `found ${matching.length}`,
  );
}

/**
 * Assert that a table HTML block has the expected sr-only caption and `<th scope="col">` headers.
 * @param {string} tableHtml
 * @param {string} expectedCaption
 * @param {Array<string | { label: string; align?: "left" | "right" }>} expectedHeaders
 */
function assertAccessibleTable(tableHtml, expectedCaption, expectedHeaders) {
  assert.ok(expectedCaption.trim().length > 0, "expectedCaption must be non-empty");
  assert.ok(expectedHeaders.length > 0, "expectedHeaders must be non-empty");

  assert.match(
    tableHtml,
    new RegExp(
      `<caption[^>]*class="[^"]*\\bsr-only\\b[^"]*"[^>]*>\\s*` +
        `${escapeRegExp(expectedCaption)}\\s*</caption>`,
    ),
    `expected sr-only caption "${expectedCaption}"`,
  );

  const thMatches = [...tableHtml.matchAll(/<th\b([^>]*)>([\s\S]*?)<\/th>/g)];
  assert.equal(
    thMatches.length,
    expectedHeaders.length,
    `expected ${expectedHeaders.length} <th> elements in "${expectedCaption}"`,
  );

  for (let i = 0; i < expectedHeaders.length; i += 1) {
    const expected = expectedHeaders[i];
    const label = typeof expected === "string" ? expected : expected.label;
    const align = typeof expected === "string" ? "left" : (expected.align ?? "left");
    const [, attrs, content] = thMatches[i];
    assert.match(
      attrs,
      /\bscope="col"/,
      `expected scope="col" on header "${label}" in "${expectedCaption}"`,
    );
    if (align === "right") {
      assert.match(
        attrs,
        /\btext-right\b/,
        `expected text-right on right-aligned header "${label}" in "${expectedCaption}"`,
      );
    } else {
      assert.doesNotMatch(
        attrs,
        /\btext-right\b/,
        `unexpected text-right on left-aligned header "${label}" in "${expectedCaption}"`,
      );
    }
    assert.equal(content.trim(), label);
  }
}

describe("DataTable semantics", () => {
  it("renders visible captions, right-aligned headers, and compact density when requested", () => {
    const rows = createRawSnippet(() => ({
      render: () => "<tr><td>alpha</td><td class='text-right'>1</td></tr>",
    }));
    const { body } = render(dataTable, {
      props: {
        caption: "Sample Metrics",
        captionVisible: true,
        density: "compact",
        columns: [{ label: "Name" }, { label: "Count", align: "right" }],
        children: rows,
      },
    });

    assert.match(body, /<caption[^>]*>\s*Sample Metrics\s*<\/caption>/);
    assert.doesNotMatch(body, /<caption[^>]*class="[^"]*\bsr-only\b[^"]*"[^>]*>/);
    assert.match(body, /<th[^>]*scope="col"[^>]*class="[^"]*\btext-right\b[^"]*"[^>]*>\s*Count/);
  });

  it("supports center alignment, custom headerCell snippets, and preserveHeaderCase", () => {
    const rows = createRawSnippet(() => ({
      render: () => "<tr><td>alpha</td><td class='text-center'>ok</td><td>1</td></tr>",
    }));
    const headerCell = createRawSnippet(
      /** @param {() => { label: string }} getColumn */
      (getColumn, /** @type {() => number} */ getIndex) => ({
        render: () => `<code>${getColumn().label}</code><span data-col-idx="${getIndex()}"></span>`,
      }),
    );
    const { body } = render(dataTable, {
      props: {
        caption: "Centered Metrics",
        variant: "embedded",
        density: "compact",
        preserveHeaderCase: true,
        columns: [
          { label: "Crate" },
          {
            label: "Status",
            align: "center",
            title: "Latest verification status",
          },
          { label: "Delta", align: "center" },
        ],
        headerCell,
        children: rows,
      },
    });

    assert.doesNotMatch(body, /<thead[^>]*class="[^"]*\buppercase\b[^"]*"/);
    assert.match(
      body,
      /<th[^>]*scope="col"[^>]*class="[^"]*\btext-center\b[^"]*"[^>]*>[\s\S]*<code>Status<\/code>/,
    );
    assert.match(
      body,
      /<span[^>]*data-col-tooltip="1"[^>]*class="[^"]*\bjustify-center\b[^"]*"[^>]*>/,
    );
    assert.match(body, /<button[^>]*aria-label="Status info"/);
    assert.match(
      body.replace(/<!--[\s\S]*?-->/g, ""),
      new RegExp(
        '<th[^>]*scope="col"[^>]*class="[^"]*\\btext-center\\b[^"]*"[^>]*>' +
          '\\s*<code>Delta<\\/code><span data-col-idx="2"><\\/span>\\s*<\\/th>',
      ),
    );
  });

  it("holds a column for each machine that the server reports, and no more", () => {
    const machinesMax = 256;
    const machines = Array.from({ length: machinesMax }, (_, index) => ({
      label: `machine-${index}`,
    }));
    const columns = [{ label: "Date" }, ...machines, { label: "Tracked change" }];
    const children = createRawSnippet(() => ({ render: () => "<tr><td>2026-12-12</td></tr>" }));
    const caption = "Worker utilisation per machine daily values";

    const { body } = render(dataTable, { props: { caption, columns, children } });
    assert.equal((body.match(/<th /g) ?? []).length, machinesMax + 2);

    assert.throws(
      () =>
        render(dataTable, {
          props: { caption, columns: [...columns, { label: "Extra" }], children },
        }).body,
      /column count 259 exceeds 258/,
    );
  });

  it("rejects empty captions, empty columns, and blank column labels", () => {
    const emptyRows = createRawSnippet(() => ({ render: () => "" }));

    assert.throws(
      () =>
        render(dataTable, {
          props: {
            caption: "   ",
            columns: [{ label: "Name" }],
            children: emptyRows,
          },
        }).body,
      /caption must be non-empty/,
    );

    assert.throws(
      () =>
        render(dataTable, {
          props: {
            caption: "Empty Table",
            columns: [],
            children: emptyRows,
          },
        }).body,
      /at least one column/,
    );

    assert.throws(
      () =>
        render(dataTable, {
          props: {
            caption: "Blank Header",
            columns: [{ label: " " }],
            children: emptyRows,
          },
        }).body,
      /column label must be non-empty/,
    );

    assert.throws(
      () =>
        render(dataTable, {
          props: {
            caption: "Invalid Variant",
            variant: "floating",
            columns: [{ label: "Name" }],
            children: emptyRows,
          },
        }).body,
      /unknown DataTableVariant/,
    );

    for (const blankTitle of ["", "   "]) {
      assert.throws(
        () =>
          render(dataTable, {
            props: {
              caption: "Blank Title",
              columns: [{ label: "Name", title: blankTitle }],
              children: emptyRows,
            },
          }).body,
        /column title must be non-empty/,
      );
    }

    assert.throws(
      () =>
        render(dataTable, {
          props: {
            caption: "Sticky Without Scroll",
            stickyHeader: true,
            columns: [{ label: "Name" }],
            children: emptyRows,
          },
        }).body,
      /stickyHeader requires maxHeight/,
    );

    assert.throws(
      () =>
        render(dataTable, {
          props: {
            caption: "Unknown Height",
            maxHeight: "xl",
            columns: [{ label: "Name" }],
            children: emptyRows,
          },
        }).body,
      /unknown DataTableMaxHeight/,
    );

    const scrollable = render(dataTable, {
      props: {
        caption: "Scrollable Values",
        maxHeight: "sm",
        stickyHeader: true,
        columns: [{ label: "Time" }, { label: "Value", align: "right" }],
        children: emptyRows,
      },
    });
    assert.match(
      scrollable.body,
      new RegExp(
        'tabindex="0"[^>]*role="region"[^>]*aria-label="Scrollable Values"' +
          "[^>]*max-h-64 overflow-y-auto",
      ),
    );
    assert.match(scrollable.body, /sticky top-0/);
  });

  it("supports embedded variant without SurfaceCard and column title tooltips", () => {
    const rows = createRawSnippet(() => ({
      render: () => "<tr><td>alpha</td><td class='text-right'>+0.5s</td></tr>",
    }));
    const { body } = render(dataTable, {
      props: {
        caption: "Slowest tests",
        variant: "embedded",
        density: "compact",
        columns: [
          { label: "Test" },
          {
            label: "Change from main median",
            align: "right",
            title: "Median of up to three earlier main runs",
          },
        ],
        children: rows,
      },
    });

    assert.doesNotMatch(body, /\bsurface-card\b/);
    assert.match(body, /\boverflow-x-auto\b/);
    assert.match(body, /<caption[^>]*>\s*Slowest tests\s*<\/caption>/);
    assert.doesNotMatch(body, /<th[^>]*\btitle=/);
    assert.match(
      body,
      new RegExp(
        '<span[^>]*\\brole="tooltip"[^>]*>[\\s\\S]*?' +
          "Median of up to three earlier main runs[\\s\\S]*?<\\/span>",
      ),
    );
    assert.match(body, /<tbody[^>]*class="[^"]*\bdivide-y\b[^"]*\bdivide-border-subtle\b[^"]*"/);
  });

  it("exposes region semantics without extra tab stops or edge fades when non-overflowing", () => {
    const rows = createRawSnippet(() => ({
      render: () => "<tr><td>alpha</td><td>ok</td></tr>",
    }));
    const { body } = render(dataTable, {
      props: {
        caption: "Operational Runs",
        columns: [{ label: "Name" }, { label: "State" }],
        children: rows,
      },
    });

    assert.match(
      body,
      new RegExp(
        `<div[^>]*role="region"[^>]*aria-label="Operational Runs"[^>]*` +
          `class="[^"]*\\boverflow-x-auto\\b[^"]*"[^>]*>`,
      ),
    );
    assert.doesNotMatch(body, /role="region"[^>]*tabindex=/);
    assert.doesNotMatch(body, /data-table-scroll-fade=/);
  });

  it("computes horizontal overflow and edge fade state across scroll boundaries", () => {
    /** @type {[number, number, number, boolean, boolean, boolean][]} */
    const cases = [
      [0, 800, 640, false, false, false],
      [0, 342, 343, false, false, false],
      [0, 342, 680, true, false, true],
      [120, 342, 680, true, true, true],
      [338, 342, 680, true, true, false],
      [1, 342, 344, true, false, false],
      [0, 0, 0, false, false, false],
      [0, -10, 680, false, false, false],
      [Number.NaN, 342, 680, false, false, false],
      [Number.POSITIVE_INFINITY, 342, 680, false, false, false],
      [0, Number.NaN, 680, false, false, false],
    ];

    for (const [
      scrollLeft,
      clientWidth,
      scrollWidth,
      canScroll,
      showStartFade,
      showEndFade,
    ] of cases) {
      assert.deepEqual(measureTableScroll({ scrollLeft, clientWidth, scrollWidth }), {
        canScroll,
        showStartFade,
        showEndFade,
      });
    }
  });

  it("transitions column tooltip state without dual-open or stuck-toggle states", () => {
    const columnCount = 3;

    // Hover -> pin on click -> stays open on mouse leave -> closes on second click.
    let state = transitionTableTooltip(
      closedTableTooltipState,
      { kind: "mouse_enter", columnIndex: 0 },
      columnCount,
    );
    assert.deepEqual(state, { kind: "open", columnIndex: 0, reason: "hover" });

    state = transitionTableTooltip(state, { kind: "toggle", columnIndex: 0 }, columnCount);
    assert.deepEqual(state, { kind: "open", columnIndex: 0, reason: "pinned" });

    state = transitionTableTooltip(state, { kind: "mouse_leave", columnIndex: 0 }, columnCount);
    assert.deepEqual(state, { kind: "open", columnIndex: 0, reason: "pinned" });

    state = transitionTableTooltip(state, { kind: "toggle", columnIndex: 0 }, columnCount);
    assert.deepEqual(state, closedTableTooltipState);

    // Keyboard focus opens and first toggle closes immediately; focus + hover retains active cue.
    state = transitionTableTooltip(
      closedTableTooltipState,
      { kind: "focus", columnIndex: 1 },
      columnCount,
    );
    assert.deepEqual(state, { kind: "open", columnIndex: 1, reason: "focus" });

    assert.deepEqual(
      transitionTableTooltip(state, { kind: "toggle", columnIndex: 1 }, columnCount),
      closedTableTooltipState,
    );

    state = transitionTableTooltip(state, { kind: "mouse_enter", columnIndex: 1 }, columnCount);
    assert.deepEqual(state, { kind: "open", columnIndex: 1, reason: "hover-focus" });

    state = transitionTableTooltip(state, { kind: "blur", columnIndex: 1 }, columnCount);
    assert.deepEqual(state, { kind: "open", columnIndex: 1, reason: "hover" });

    // Switching to another column replaces the active tooltip; dismiss closes any state.
    state = transitionTableTooltip(state, { kind: "mouse_enter", columnIndex: 2 }, columnCount);
    assert.deepEqual(state, { kind: "open", columnIndex: 2, reason: "hover" });

    state = transitionTableTooltip(state, { kind: "dismiss" }, columnCount);
    assert.deepEqual(state, closedTableTooltipState);

    // Rejects out-of-range column indices and invalid column counts.
    assert.throws(
      () =>
        transitionTableTooltip(
          closedTableTooltipState,
          { kind: "focus", columnIndex: 3 },
          columnCount,
        ),
      /out of range/,
    );
    assert.throws(
      () => transitionTableTooltip(closedTableTooltipState, { kind: "dismiss" }, 0),
      /column count/,
    );
  });

  it("exposes keyboard-focusable info tooltips only for columns with title descriptions", () => {
    const rows = createRawSnippet(() => ({
      render: () => "<tr><td>alpha</td><td class='text-right'>+0.5s</td></tr>",
    }));
    const { body } = render(dataTable, {
      props: {
        caption: "Slowest tests",
        variant: "embedded",
        density: "compact",
        columns: [
          { label: "Test" },
          {
            label: "Change from main median",
            align: "right",
            title: "Median of up to three earlier main runs",
          },
        ],
        children: rows,
      },
    });

    const buttons = extractElements(body, "button");
    assert.equal(buttons.length, 1, "expected info button only on column with title");
    assert.match(buttons[0], /\btype="button"/);
    assert.match(buttons[0], /\baria-label="Change from main median info"/);
    assert.match(buttons[0], /\baria-expanded="false"/);
    assert.match(buttons[0], /\bh-11\b/);
    assert.doesNotMatch(buttons[0], /-my-/);
    assert.match(body, /<span[^>]*data-col-tooltip="1"[^>]*class="[^"]*-my-1\.5\b/);
    assert.match(buttons[0], /\bscroll-m-1\b/);
    assert.match(buttons[0], /\bw-11\b/);
    assert.match(buttons[0], /\bsm:pointer-fine:h-6\b/);
    assert.match(buttons[0], /\bsm:pointer-fine:w-6\b/);
    assert.doesNotMatch(body, /<th[^>]*\btitle=/);
    const describedByMatch = /\baria-describedby="([^"]+)"/.exec(buttons[0]);
    assert.ok(describedByMatch !== null, "expected aria-describedby on column info button");

    const tooltipId = describedByMatch[1];
    assert.match(
      body,
      new RegExp(
        `<span[^>]*\\bid="${escapeRegExp(tooltipId)}"[^>]*\\brole="tooltip"[^>]*` +
          `class="[^"]*\\bfixed\\b[^"]*\\binvisible\\b[^"]*"[^>]*>` +
          `[\\s\\S]*?Median of up to three earlier main runs[\\s\\S]*?<\\/span>`,
      ),
    );
  });

  it("clamps fixed tooltip coordinates to the visible viewport", () => {
    const viewport = { left: 0, top: 0, right: 1280, bottom: 720 };
    const size = { width: 224, height: 52 };

    // Left-aligned trigger with plenty of space renders below, aligned to trigger left.
    assert.deepEqual(
      computeTableTooltipPosition(
        { top: 120, right: 244, bottom: 144, left: 220 },
        size,
        viewport,
        "left",
      ),
      { left: 220, top: 144, placement: "bottom" },
    );

    // Center-aligned trigger centers tooltip horizontally on the trigger and clamps to margins.
    assert.deepEqual(
      computeTableTooltipPosition(
        { top: 120, right: 652, bottom: 144, left: 628 },
        size,
        viewport,
        "center",
      ),
      { left: 528, top: 144, placement: "bottom" },
    );
    assert.deepEqual(
      computeTableTooltipPosition(
        { top: 120, right: 52, bottom: 144, left: 28 },
        size,
        viewport,
        "center",
      ),
      { left: 8, top: 144, placement: "bottom" },
    );
    assert.deepEqual(
      computeTableTooltipPosition(
        { top: 120, right: 1276, bottom: 144, left: 1252 },
        size,
        viewport,
        "center",
      ),
      { left: 1048, top: 144, placement: "bottom" },
    );
    assert.throws(
      () =>
        computeTableTooltipPosition(
          { top: 120, right: 244, bottom: 144, left: 220 },
          size,
          viewport,
          /** @type {any} */ ("justify"),
        ),
      /unexpected DataTableAlign: justify/,
    );

    // Right-aligned trigger near right edge aligns right edge and stays within viewport margin.
    assert.deepEqual(
      computeTableTooltipPosition(
        { top: 120, right: 1276, bottom: 144, left: 1252 },
        size,
        viewport,
        "right",
      ),
      { left: 1048, top: 144, placement: "bottom" },
    );

    // Right-aligned trigger near left edge clamps to left viewport margin (8px).
    assert.deepEqual(
      computeTableTooltipPosition(
        { top: 120, right: 64, bottom: 144, left: 40 },
        size,
        viewport,
        "right",
      ),
      { left: 8, top: 144, placement: "bottom" },
    );

    // Trigger near bottom edge flips above the trigger.
    assert.deepEqual(
      computeTableTooltipPosition(
        { top: 680, right: 500, bottom: 704, left: 476 },
        size,
        viewport,
        "right",
      ),
      { left: 276, top: 628, placement: "top" },
    );

    // Narrow mobile viewport (390px) clamps cleanly within 8px margins.
    assert.deepEqual(
      computeTableTooltipPosition(
        { top: 200, right: 382, bottom: 244, left: 338 },
        size,
        { left: 0, top: 0, right: 390, bottom: 844 },
        "right",
      ),
      { left: 158, top: 244, placement: "bottom" },
    );

    // A panned, zoomed viewport starts away from the layout viewport origin.
    assert.deepEqual(
      computeTableTooltipPosition(
        { top: 290.5, right: 231, bottom: 314.5, left: 207 },
        size,
        { left: 180, top: 200, right: 420, bottom: 320 },
        "right",
      ),
      { left: 188, top: 238.5, placement: "top" },
    );

    const trigger = { top: 126, right: 400, bottom: 170, left: 356 };
    assert.deepEqual(
      computeTableTooltipPosition(
        trigger,
        size,
        { left: 120, top: 80, right: 400, bottom: 202 },
        "left",
      ),
      { left: 168, top: 88, placement: "top" },
    );
    assert.throws(
      () => computeTableTooltipPosition(trigger, { width: 0, height: 52 }, viewport, "left"),
      /tooltip width/,
    );
    assert.throws(
      () => computeTableTooltipPosition(trigger, { width: 224, height: NaN }, viewport, "left"),
      /tooltip height/,
    );
  });

  it("requires positive overlap between the trigger and its visible bounds", () => {
    const bounds = { top: 100, left: 20, right: 400, bottom: 360 };
    const hidden = { top: 110, left: 400, right: 424, bottom: 134 };
    assert.equal(isRectVisibleInBounds(hidden, bounds), false);
    assert.equal(isRectVisibleInBounds({ ...hidden, left: 399.5 }, bounds), true);
    assert.equal(isRectVisibleInBounds({ ...hidden, left: 100, right: 100 }, bounds), false);
    assert.equal(isRectVisibleInBounds({ ...hidden, left: 100, bottom: 110 }, bounds), false);
    assert.throws(
      () => computeTableTooltipPosition(hidden, { width: 224, height: 52 }, bounds, "right"),
      /trigger must be visible/,
    );
    assert.equal(
      isRectVisibleInBounds({ top: 110, left: 30, right: 54, bottom: 134 }, bounds),
      true,
    );
    assert.equal(
      isRectVisibleInBounds({ top: 110, left: 410, right: 434, bottom: 134 }, bounds),
      false,
    );
    assert.equal(
      isRectVisibleInBounds({ top: 60, left: 30, right: 54, bottom: 90 }, bounds),
      false,
    );
  });
});

describe("StatusBadge semantics", () => {
  it("keeps role=status by default and hides decorative dot from assistive technology", () => {
    const { body } = render(statusBadge, {
      props: { tone: "ok", label: "Control plane connected" },
    });
    assert.match(body, /role="status"/);
    assert.match(body, /<span[^>]*aria-hidden="true"[^>]*><\/span>/);
    assert.match(body, /Control plane connected/);
  });

  it("omits role=status when live is false while keeping decorative dot aria-hidden", () => {
    const { body } = render(statusBadge, {
      props: { tone: "neutral", label: "Disabled", live: false, size: "sm" },
    });
    assert.doesNotMatch(body, /role="status"/);
    assert.match(body, /<span[^>]*aria-hidden="true"[^>]*><\/span>/);
    assert.match(body, /Disabled/);
  });

  it("rejects blank labels", () => {
    assert.throws(
      () => render(statusBadge, { props: { tone: "ok", label: "   " } }).body,
      /label must be non-empty/,
    );
  });
});

describe("admin route accessibility", () => {
  const sampleAdminData = {
    publicId: "admin-0192f3b4",
    passkeys: { status: "ok", items: [{ credentialId: "cred-1", name: "YubiKey" }] },
    crons: {
      status: "ok",
      items: [
        {
          key: "cleanup_expired_sessions",
          intervalSeconds: 300,
          timeoutSeconds: 60,
          state: {
            kind: "changed",
            enabled: true,
            at: "2026-12-13T15:00:00.000Z",
            by: "admin-0192f3b4",
          },
        },
        {
          key: "prune_artifacts",
          intervalSeconds: 3600,
          timeoutSeconds: 120,
          state: { kind: "never_changed" },
        },
        {
          key: "sync_mirrors",
          intervalSeconds: 900,
          timeoutSeconds: 120,
          state: {
            kind: "changed",
            enabled: false,
            at: "2026-12-13T14:00:00.000Z",
            by: "admin-0192f3b4",
          },
        },
      ],
    },
    permissions: {
      status: "ok",
      truncated: false,
      items: [
        {
          method: "/garimpo.admin.v1.AdminService/ListCrons",
          status: { kind: "active" },
          grantedAt: "2026-12-01T10:00:00.000Z",
          granter: { kind: "at_creation" },
        },
      ],
    },
  };

  it("renders accessible DataTables, non-live cron badges, and scoped toggle labels", () => {
    const { body } = render(adminPage, {
      props: { data: sampleAdminData, form: null },
    });

    const tables = extractElements(body, "table");
    assert.equal(tables.length, 2, "expected Background Crons and Granted Permissions tables");

    const [cronsTable, permissionsTable] = tables;

    assertAccessibleTable(cronsTable, "Background Crons", [
      "Cron Key",
      "Schedule",
      "Status",
      "Last Changed",
      { label: "Action", align: "right" },
    ]);
    assertAccessibleTable(permissionsTable, "Granted Permissions", [
      "Permission",
      "State",
      "Granted",
      "Origin / Expiry",
    ]);

    assert.doesNotMatch(cronsTable, /role="status"/);
    const hiddenDots = [...cronsTable.matchAll(/<span[^>]*aria-hidden="true"[^>]*><\/span>/g)];
    assert.equal(hiddenDots.length, 3, "expected aria-hidden decorative dot on each cron badge");
    assert.match(cronsTable, />Enabled</);
    assert.match(cronsTable, />Disabled \(default\)</);
    assert.match(cronsTable, />Disabled</);

    assertSingleButton(
      cronsTable,
      { "aria-label": "Turn Off cron cleanup_expired_sessions" },
      "Turn Off",
    );
    assertSingleButton(cronsTable, { "aria-label": "Turn On cron prune_artifacts" }, "Turn On");
    assertSingleButton(cronsTable, { "aria-label": "Turn On cron sync_mirrors" }, "Turn On");
  });
});

describe("admin passkeys route accessibility", () => {
  const samplePasskeysData = {
    passkeys: {
      ok: true,
      items: [
        {
          credentialId: "cred-alpha-1234",
          name: "YubiKey 5C",
          addedAt: "2026-12-10T12:00:00.000Z",
        },
        {
          credentialId: "cred-beta-5678",
          name: "Work Laptop",
          addedAt: "2026-12-11T12:00:00.000Z",
        },
      ],
    },
  };

  it("exposes collapsed disclosure attributes and passkey-scoped labels by default", () => {
    const { body } = render(passkeysPage, {
      props: { data: samplePasskeysData, form: null },
    });

    assertSingleButton(
      body,
      {
        "aria-expanded": "false",
        "aria-controls": "rm-form-cred-alpha-1234",
        "aria-label": "Remove passkey YubiKey 5C",
      },
      "Remove",
    );
    assertSingleButton(
      body,
      {
        "aria-expanded": "false",
        "aria-controls": "rm-form-cred-beta-5678",
        "aria-label": "Remove passkey Work Laptop",
      },
      "Remove",
    );
    assert.doesNotMatch(body, /id="rm-form-cred-alpha-1234"/);
    assert.doesNotMatch(body, /id="rm-form-cred-beta-5678"/);
  });

  it("exposes expanded disclosure state and matching form id when removal form is open", () => {
    const { body } = render(passkeysPage, {
      props: {
        data: samplePasskeysData,
        form: {
          removeCredentialId: "cred-alpha-1234",
          removeError: "Incorrect password",
        },
      },
    });

    assertSingleButton(
      body,
      {
        "aria-expanded": "true",
        "aria-controls": "rm-form-cred-alpha-1234",
        "aria-label": "Cancel removing passkey YubiKey 5C",
      },
      "Cancel",
    );
    assert.match(body, /<form[^>]*id="rm-form-cred-alpha-1234"[^>]*>/);
    assertSingleButton(
      body,
      {
        "aria-expanded": "false",
        "aria-controls": "rm-form-cred-beta-5678",
        "aria-label": "Remove passkey Work Laptop",
      },
      "Remove",
    );
    assert.doesNotMatch(body, /id="rm-form-cred-beta-5678"/);
  });

  it("keeps removal forms collapsed after removal succeeds or when credentialId is empty", () => {
    for (const form of [
      { removed: true },
      { removeCredentialId: "", removeError: "Invalid credentialId" },
    ]) {
      const { body } = render(passkeysPage, {
        props: { data: samplePasskeysData, form },
      });

      assertSingleButton(
        body,
        {
          "aria-expanded": "false",
          "aria-controls": "rm-form-cred-alpha-1234",
          "aria-label": "Remove passkey YubiKey 5C",
        },
        "Remove",
      );
      assert.doesNotMatch(body, /id="rm-form-/);
    }
  });
});

describe("machines route accessibility", () => {
  it("renders Machines table with sr-only caption and column scopes", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [
            {
              id: "7",
              name: "ci-server",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 16,
              memoryMib: 32768,
              diskFreeMib: "204800",
              capabilities: ["nix"],
              labels: ["ci-server"],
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

    const tables = extractElements(body, "table");
    assert.equal(tables.length, 1);
    assertAccessibleTable(tables[0], "Machines", [
      "Machine",
      "Status",
      "Capacity",
      "Labels",
      { label: "Heartbeat", align: "right" },
      { label: "Actions", align: "right" },
    ]);
    assertSingleButton(
      tables[0],
      {
        "aria-label": "Show details for ci-server",
        "aria-expanded": "false",
        "aria-controls": "details-row-7",
      },
      "Details",
    );
    assertSingleButton(tables[0], { "aria-label": "Pause ci-server" }, "Pause");
    assertSingleButton(tables[0], { "aria-label": "Drain ci-server" }, "Drain");
    assertSingleButton(
      tables[0],
      { "aria-label": "Edit ci-server", "aria-expanded": "false" },
      "Edit",
    );
    assertSingleButton(tables[0], { "aria-label": "Revoke ci-server" }, "Revoke");
  });

  it("exposes machine-specific labels for Undrain, Drain confirm, and Revoke confirm", () => {
    const worker = {
      id: "7",
      name: "builder-3",
      status: "online",
      os: "linux",
      arch: "x86_64",
      cpuCores: 16,
      memoryMib: 32768,
      diskFreeMib: "204800",
      capabilities: ["nix"],
      labels: ["builder"],
      maxConcurrency: 4,
      paused: false,
      acceptingWork: true,
      lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
      revokedAt: null,
    };

    const drainingHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [{ ...worker, status: "draining", acceptingWork: false }],
        },
      },
    }).body;
    assertSingleButton(drainingHtml, { "aria-label": "Undrain builder-3" }, "Undrain");

    const confirmDrainHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: false, edit: null, drain: "7", revoke: null },
          workers: [worker],
        },
      },
    }).body;
    assertSingleButton(
      confirmDrainHtml,
      { id: "confirm-drain-7", "aria-label": "Confirm drain builder-3" },
      "Confirm drain",
    );
    assertSingleButton(confirmDrainHtml, { "aria-label": "Cancel drain builder-3" }, "Cancel");

    const confirmRevokeHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: false, edit: null, drain: null, revoke: "7" },
          workers: [worker],
        },
      },
    }).body;
    assertSingleButton(
      confirmRevokeHtml,
      { id: "confirm-revoke-7", "aria-label": "Confirm revoke builder-3" },
      "Confirm revoke",
    );
    assertSingleButton(confirmRevokeHtml, { "aria-label": "Cancel revoke builder-3" }, "Cancel");
  });
});

describe("runs route accessibility", () => {
  it("renders Runs table with sr-only caption and column scopes", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          problem: null,
          show: 50,
          paging: { state: "complete" },
          projectSummaries: { 1: { slug: "garimpo", mode: "gate" } },
          projects: [],
          filters: { projectId: null, state: null },
          runs: [
            {
              id: "42",
              state: "succeeded",
              projectId: "1",
              refName: "refs/heads/main",
              headSha: "0123456789abcdef0123456789abcdef01234567",
              trigger: "manual",
              priority: "normal",
              priorityReason: "default",
              actor: "lorenzolfm",
              createdAt: "2026-12-13T15:00:00.000Z",
              startedAt: "2026-12-13T15:00:05.000Z",
              finishedAt: "2026-12-13T15:01:05.000Z",
            },
          ],
        },
      },
    });

    const tables = extractElements(body, "table");
    assert.equal(tables.length, 1);
    assertAccessibleTable(tables[0], "Runs", [
      "run",
      "state",
      "priority",
      "project",
      "ref",
      "commit",
      "trigger",
      "created",
      "held",
      "waited",
      "ran",
      { label: "actions", align: "right" },
    ]);
  });
});

describe("projects route accessibility", () => {
  it("renders one Run… dialog trigger per project and keeps the local mode fieldset", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          undeclaredState: { kind: "listed", repos: [] },
          projects: [
            {
              id: "1",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              githubRepoId: "1001",
              visibility: "public",
              defaultBranch: "main",
              mode: "gate",
              labels: ["nix"],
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
              visibility: "public",
              defaultBranch: "main",
              mode: "gate",
              labels: [],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: false,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: null,
            },
          ],
        },
        form: null,
      },
    });

    assertSingleButton(body, { "aria-label": "Run garimpo", "aria-haspopup": "dialog" }, "Run…");
    assertSingleButton(body, { "aria-label": "Run elo", "aria-haspopup": "dialog" }, "Run…");
    const fieldsets = extractElements(body, "fieldset");
    assert.equal(fieldsets.length, 1, "expected only the local project mode fieldset");
    assert.match(fieldsets[0], /<legend[^>]*>Mode<\/legend>/);
  });
});
