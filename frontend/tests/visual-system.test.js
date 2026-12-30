import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {typeof import("../src/lib/visual-system")} */
let visualSystem;
/** @type {import("svelte").Component<any>} */
let StateIcon;
/** @type {import("svelte").Component<any>} */
let InboxIcon;
/** @type {import("svelte").Component<any>} */
let PageHeader;
/** @type {import("svelte").Component<any>} */
let SectionHeading;
/** @type {import("svelte").Component<any>} */
let Skeleton;
/** @type {import("svelte").Component<any>} */
let InboxRow;
/** @type {import("svelte").Component<any>} */
let StatusBadge;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  visualSystem = /** @type {typeof visualSystem} */ (
    await vite.ssrLoadModule("/src/lib/visual-system.ts")
  );
  StateIcon = (await vite.ssrLoadModule("/src/lib/components/ui/StateIcon.svelte")).default;
  InboxIcon = (await vite.ssrLoadModule("/src/lib/components/inbox/InboxIcon.svelte")).default;
  PageHeader = (await vite.ssrLoadModule("/src/lib/components/ui/PageHeader.svelte")).default;
  SectionHeading = (await vite.ssrLoadModule("/src/lib/components/ui/SectionHeading.svelte"))
    .default;
  Skeleton = (await vite.ssrLoadModule("/src/lib/components/ui/Skeleton.svelte")).default;
  InboxRow = (await vite.ssrLoadModule("/src/lib/components/inbox/InboxRow.svelte")).default;
  StatusBadge = (await vite.ssrLoadModule("/src/lib/components/ui/StatusBadge.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("visual-system constants", () => {
  it("exports density, skeleton delay, accent owner, and lifecycle helpers", () => {
    assert.equal(visualSystem.COMPACT_ROW_MAX_HEIGHT_PX, 40);
    assert.equal(visualSystem.SKELETON_DELAY_MS, 200);
    assert.ok(
      visualSystem.PRIMARY_ACTION_RULE.allowedSources.includes("lib/components/ui/Button.svelte"),
    );
    assert.ok(
      visualSystem.PRIMARY_ACTION_RULE.allowedSources.includes("lib/components/BrandMark.svelte"),
    );
    assert.equal(visualSystem.isLifecycleState("suggested"), true);
    assert.equal(visualSystem.isLifecycleState("in-progress"), true);
    assert.equal(visualSystem.isLifecycleState("running"), true);
    assert.equal(visualSystem.isLifecycleState("expand"), false);
    assert.equal(visualSystem.runLifecycleState("succeeded"), "succeeded");
    assert.equal(visualSystem.runLifecycleState("failed"), "failed");
    assert.equal(visualSystem.runLifecycleState("running"), "running");
    assert.equal(visualSystem.runLifecycleState("queued"), "queued");
    assert.equal(visualSystem.runLifecycleState("stopping"), "stopping");
    assert.equal(visualSystem.runLifecycleState("incomplete"), "incomplete");
    assert.equal(visualSystem.runLifecycleState("unknown_state"), null);
    assert.throws(
      () => visualSystem.lifecycleVisual(/** @type {any} */ ("unknown_state")),
      /unknown LifecycleState/,
    );
  });
});

describe("StateIcon and InboxIcon delegation", () => {
  const familyStates = ["suggested", "in-progress", "ready-for-review", "done", "failed"];
  const inboxStates = [
    "suggested",
    "in-progress",
    "filed",
    "snoozed",
    "muted",
    "fixed",
    "dismissed",
    "stopped",
  ];

  it("renders distinct semantic SVGs across the five lifecycle families", () => {
    const rendered = new Map();
    for (const state of familyStates) {
      const { body } = render(StateIcon, { props: { state } });
      assert.match(body, /<svg\b[^>]*aria-hidden="true"/, `${state} should hide decorative SVG`);
      assert.match(body, /text-(?:status-|fg-)/, `${state} should apply a semantic color token`);
      rendered.set(state, body);
    }
    assert.equal(new Set(rendered.values()).size, familyStates.length);
  });

  it("exposes label or title without hiding titled SVGs and rejects invalid props", () => {
    const { body } = render(StateIcon, { props: { state: "failed", label: "Failed run" } });
    assert.match(body, /role="img"/);
    assert.match(body, /aria-label="Failed run"/);
    assert.doesNotMatch(body, /aria-hidden="true"/);

    const titled = render(StateIcon, { props: { state: "stopping", title: "Stopping job" } });
    assert.match(titled.body, /<title>Stopping job<\/title>/);
    assert.match(titled.body, /role="img"/);
    assert.doesNotMatch(titled.body, /aria-hidden="true"/);

    assert.throws(
      () => render(StateIcon, { props: { state: "unknown_state" } }).body,
      /unknown LifecycleState/,
    );
    assert.throws(
      () => render(StateIcon, { props: { state: "failed", label: "   " } }).body,
      /label must be non-empty/,
    );
    assert.throws(
      () => render(StateIcon, { props: { state: "failed", title: "   " } }).body,
      /title must be non-empty/,
    );
    assert.throws(
      () =>
        render(StatusBadge, { props: { tone: "ok", label: "Ok", state: "unknown_state" } }).body,
      /unknown LifecycleState/,
    );
  });

  it("delegates lifecycle states in InboxIcon to StateIcon", () => {
    for (const state of inboxStates) {
      const { body: fromInbox } = render(InboxIcon, { props: { name: state, class: "h-4 w-4" } });
      assert.match(
        fromInbox,
        new RegExp(`data-state-icon="${state}"`),
        `InboxIcon(${state}) should delegate to StateIcon`,
      );
    }
    const { body: expand } = render(InboxIcon, { props: { name: "expand" } });
    assert.match(expand, /<svg\b/);
  });
});

describe("PageHeader", () => {
  it("renders a single-line header bar without SurfaceCard and supports inline slots", () => {
    const search = createRawSnippet(() => ({ render: () => '<input type="search" />' }));
    const filters = createRawSnippet(() => ({
      render: () => "<select><option>All</option></select>",
    }));
    const actions = createRawSnippet(() => ({ render: () => "<button>Check now</button>" }));
    const status = createRawSnippet(() => ({ render: () => "<span>3 open</span>" }));

    const { body } = render(PageHeader, {
      props: { title: "Inbox", search, filters, actions, status },
    });
    assert.match(body, /<section\b[^>]*aria-labelledby="page-title"/);
    assert.doesNotMatch(body, /rounded-card[^>]*bg-surface\b/);
    assert.match(body, /<h1[^>]*>Inbox<\/h1>/);
    assert.match(body, /type="search"/);
    assert.match(body, /<select>/);
    assert.match(body, /Check now/);
    assert.match(body, /3 open/);
    assert.match(body, /<div[^>]*class="[^"]*\bjustify-start\b[^"]*\bsm:justify-end\b[^"]*"[^>]*>/);
    assert.doesNotMatch(body, /class="[^"]*(?<!sm:)justify-end\b[^"]*"/);
    assert.throws(() => render(PageHeader, { props: { title: "   " } }).body, /title must be/);
    assert.throws(
      () => render(PageHeader, { props: { title: "Inbox", titleId: " " } }).body,
      /titleId must be/,
    );
  });
});

describe("SectionHeading", () => {
  it("applies HEADING_CLASSES.sectionTitle instead of hardcoded heading sizes", () => {
    const escapedSectionTitle = visualSystem.HEADING_CLASSES.sectionTitle.replace(
      /[.*+?^${}()|[\]\\]/g,
      "\\$&",
    );
    const { body } = render(SectionHeading, { props: { title: "Background crons" } });
    assert.match(
      body,
      new RegExp(
        `<h2[^>]*class="${escapedSectionTitle}"[^>]*>` +
          `\\s*Background crons(?:<!---->)?\\s*<\\/h2>`,
      ),
    );
    assert.doesNotMatch(body, /\btext-lg\b/);

    const sub = render(SectionHeading, {
      props: { title: "Worker setup platforms", level: "h3", id: "worker-platforms" },
    });
    assert.match(
      sub.body,
      new RegExp(
        `<h3[^>]*id="worker-platforms"[^>]*class="${escapedSectionTitle}"` +
          `[^>]*>\\s*Worker setup platforms(?:<!---->)?\\s*<\\/h3>`,
      ),
    );

    assert.throws(
      () => render(SectionHeading, { props: { title: "   " } }).body,
      /SectionHeading title must be non-empty/,
    );
    assert.throws(
      () => render(SectionHeading, { props: { title: "Valid", id: "   " } }).body,
      /SectionHeading id must be non-empty/,
    );
    assert.throws(
      () => render(SectionHeading, { props: { title: "Valid", level: "h1" } }).body,
      /unexpected SectionHeading level/,
    );
  });
});

describe("Skeleton", () => {
  it("hides visual placeholder blocks before the 200ms delay while announcing status", () => {
    const content = createRawSnippet(() => ({ render: () => "<p>Existing rows</p>" }));
    const { body } = render(Skeleton, {
      props: { variant: "row", count: 4, label: "Loading inbox…", children: content },
    });
    assert.match(body, /role="status"/);
    assert.match(body, /class="sr-only">Loading inbox…<\/span>/);
    assert.doesNotMatch(body, /animate-pulse/);
    assert.match(body, /Existing rows/);

    const idle = render(Skeleton, {
      props: { active: false, label: "Loading inbox…", children: content },
    });
    assert.match(idle.body, /<span role="status" class="sr-only"><\/span>/);
    assert.match(idle.body, /Existing rows/);
  });

  it("renders motion-safe animated placeholders immediately when delayMs is 0", () => {
    const content = createRawSnippet(() => ({ render: () => "<p>Stale content</p>" }));
    const { body } = render(Skeleton, {
      props: {
        variant: "card",
        count: 3,
        delayMs: 0,
        label: "Loading briefing…",
        children: content,
      },
    });
    assert.match(body, /motion-safe:animate-pulse/);
    assert.match(body, /aria-hidden="true"/);
    assert.doesNotMatch(body, /Stale content/);
  });

  it("rejects out-of-range counts, invalid delays, blank labels, and unknown variants", () => {
    for (const count of [0, -1, 1.5, Number.NaN, visualSystem.SKELETON_COUNT_MAX + 1]) {
      assert.throws(() => render(Skeleton, { props: { count } }).body, /Skeleton count/);
    }
    for (const delayMs of [-1, Number.NaN, Number.POSITIVE_INFINITY, 999_999]) {
      assert.throws(() => render(Skeleton, { props: { delayMs } }).body, /Skeleton delayMs/);
    }
    assert.throws(() => render(Skeleton, { props: { label: "   " } }).body, /Skeleton label/);
    assert.throws(
      () => render(Skeleton, { props: { variant: "unknown" } }).body,
      /unexpected SkeletonVariant/,
    );
  });
});

describe("InboxRow compact layout and expandable details", () => {
  const sampleRow = {
    title: "Disk usage at 94% on media",
    grade: "high",
    reason: "Disk is almost full",
    problems: 1,
    sharesCause: false,
    isEvent: false,
    startedAt: "2023-11-14T20:00:00.000Z",
    recommendedFix: "Prune old container images",
    note: "Started right after backup job ran.",
    members: [
      {
        kind: "finding",
        id: "a".repeat(64),
        title: "Disk usage at 94% on media",
        state: "suggested",
        grade: "high",
        ruledGrade: "high",
        chosenGrade: null,
        reason: "Disk is almost full",
        subject: "media",
        projectSlug: null,
        loopName: null,
        comebacks: 0,
        changedAt: "2023-11-14T21:00:00.000Z",
        stoppedAt: null,
        issueUrl: null,
        recommendedFix: "Prune old container images",
      },
    ],
  };

  it("renders a 40px collapsed desktop row with primary Start button and hides fix/note", () => {
    const { body } = render(InboxRow, {
      props: {
        row: sampleRow,
        now: Date.parse("2023-11-14T22:13:20.000Z"),
        gradeAction: "?/grade",
      },
    });
    assert.match(body, /sm:min-h-10/);
    assert.match(body, /bg-accent\b/);
    assert.match(body, /aria-label="Start: Disk usage at 94% on media"/);
    assert.doesNotMatch(body, /Prune old container images/);
    assert.doesNotMatch(body, /Started right after backup job ran/);
  });

  it("reveals recommended fix and correlation note inside the expanded details panel", () => {
    const { body } = render(InboxRow, {
      props: {
        row: sampleRow,
        now: Date.parse("2023-11-14T22:13:20.000Z"),
        gradeAction: "?/grade",
        open: true,
      },
    });
    assert.match(body, /<dt[^>]*>Fix<\/dt>/);
    assert.match(body, /Prune old container images/);
    assert.match(body, /Started right after backup job ran\./);

    const multiMemberRow = {
      ...sampleRow,
      recommendedFix: null,
      members: [
        sampleRow.members[0],
        {
          ...sampleRow.members[0],
          kind: "insight",
          id: "12",
          title: "Clean the disk",
          recommendedFix: null,
        },
      ],
    };
    const multi = render(InboxRow, {
      props: {
        row: multiMemberRow,
        now: Date.parse("2023-11-14T22:13:20.000Z"),
        gradeAction: "?/grade",
        open: true,
      },
    });
    assert.equal(multi.body.match(/Prune old container images/g)?.length, 1);
  });
});
