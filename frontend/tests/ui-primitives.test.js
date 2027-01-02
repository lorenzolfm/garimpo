import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs").stateTone} */
let stateTone;
/** @type {import("svelte").Component<any>} */
let AdminSubNav;
/** @type {readonly { readonly href: string; readonly label: string }[]} */
let adminSections;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ stateTone } = await vite.ssrLoadModule("/src/lib/runs.ts"));
  const adminSubNavModule = await vite.ssrLoadModule("/src/lib/components/ui/AdminSubNav.svelte");
  AdminSubNav = adminSubNavModule.default;
  adminSections = adminSubNavModule.adminSections;
});

after(async () => {
  await vite.close();
});

describe("stateTone", () => {
  it("maps run and job states to semantic StatusTone values", () => {
    assert.equal(stateTone("succeeded"), "ok");
    assert.equal(stateTone("failed"), "error");
    assert.equal(stateTone("crashed"), "error");
    assert.equal(stateTone("timed_out"), "error");
    assert.equal(stateTone("worker_lost"), "error");
    assert.equal(stateTone("cancelled"), "neutral");
    assert.equal(stateTone("preempted"), "neutral");
    assert.equal(stateTone("skipped"), "neutral");
    assert.equal(stateTone("running"), "info");
    assert.equal(stateTone("leased"), "info");
    assert.equal(stateTone("queued"), "warning");
  });
});

describe("AdminSubNav", () => {
  it("renders all five admin links and marks the active section with aria-current", () => {
    const { body } = render(AdminSubNav, { props: { current: "/admin/totp" } });
    assert.match(body, /aria-label="Admin sections"/);
    assert.match(body, /<a[^>]*href="\/admin\/totp"[^>]*aria-current="page"/);
    assert.doesNotMatch(body, /<a[^>]*href="\/admin"[^>]*aria-current="page"/);
    assert.match(body, /Overview/);
    assert.match(body, /Password/);
    assert.match(body, /TOTP 2FA/);
    assert.match(body, /Passkeys/);
    assert.match(body, /Permissions/);
  });

  it("enforces 44px mobile touch targets and compact desktop height on section links", () => {
    const { body } = render(AdminSubNav, { props: { current: "/admin" } });
    const links = body.match(/<a\b[^>]*>/g) ?? [];
    assert.equal(links.length, adminSections.length);
    for (const link of links) {
      assert.match(link, /\binline-flex\b/);
      assert.match(link, /\bitems-center\b/);
      assert.match(link, /\bmin-h-11\b/);
      assert.match(link, /\bsm:min-h-9\b/);
    }
    assert.throws(
      () => render(AdminSubNav, { props: { current: "/admin/unknown" } }).body,
      /unknown AdminSubNav section/,
    );
  });
});

describe("DisclosureCard", () => {
  it("renders collapsed native details with 44px mobile summary and chevron", async () => {
    const { default: DisclosureCard } = await vite.ssrLoadModule(
      "/src/lib/components/ui/DisclosureCard.svelte",
    );
    const { createRawSnippet } = await vite.ssrLoadModule("svelte");
    const children = createRawSnippet(() => ({ render: () => "<p>Guidance body</p>" }));

    const collapsed = render(DisclosureCard, {
      props: {
        title: "Security guidance",
        summary: "Encrypted at rest",
        children,
      },
    });
    assert.match(collapsed.body, /<details(?![^>]*\bopen\b)[^>]*>/);
    assert.match(collapsed.body, /<summary[^>]*\bmin-h-11\b[^>]*\bsm:min-h-9\b[^>]*\brounded-card/);
    assert.match(collapsed.body, /Security guidance/);
    assert.match(collapsed.body, /Encrypted at rest/);
    assert.match(collapsed.body, /<svg\b[\s\S]*?aria-hidden="true"[^>]*>[\s\S]*?M6 9l6 6 6-6/);
    assert.match(collapsed.body, /in-\[details\[open\]>summary\]:rotate-180/);
    assert.match(collapsed.body, /Guidance body/);

    const expanded = render(DisclosureCard, {
      props: { title: "Expanded guidance", id: "guidance-card", open: true, children },
    });
    assert.match(expanded.body, /<details[^>]*id="guidance-card"[^>]*\bopen\b[^>]*>/);

    assert.throws(
      () => render(DisclosureCard, { props: { title: "   ", children } }).body,
      /DisclosureCard title must be non-empty/,
    );
    assert.throws(
      () => render(DisclosureCard, { props: { title: "Guidance", summary: "   ", children } }).body,
      /DisclosureCard summary must be non-empty when provided/,
    );
    assert.throws(
      () => render(DisclosureCard, { props: { title: "Guidance", id: "bad id", children } }).body,
      /DisclosureCard id must be non-empty without whitespace/,
    );
    assert.throws(
      () => render(DisclosureCard, { props: { title: "Guidance", open: "yes", children } }).body,
      /DisclosureCard open must be a boolean/,
    );
  });
});

describe("native control semantics", () => {
  it("forwards link attributes and preserves native button behavior", async () => {
    const { default: Button } = await vite.ssrLoadModule("/src/lib/components/ui/Button.svelte");
    const { createRawSnippet } = await vite.ssrLoadModule("svelte");
    const children = createRawSnippet(() => ({ render: () => "<span>Open</span>" }));
    const link = render(Button, {
      props: { href: "", "aria-label": "Open page", target: "_blank", rel: "noreferrer", children },
    });
    assert.match(link.body, /<a\b[^>]*href=""/);
    assert.match(link.body, /aria-label="Open page"/);
    assert.match(link.body, /target="_blank"/);
    assert.match(link.body, /rel="noreferrer"/);
    const action = render(Button, { props: { children } });
    assert.match(action.body, /<button\b[^>]*type="button"/);
    const submit = render(Button, { props: { type: "submit", disabled: true, children } });
    assert.match(submit.body, /<button\b[^>]*type="submit"/);
    assert.match(submit.body, / disabled(?: |>|=)/);
    assert.match(action.body, /\bmin-h-11\b/);
    assert.match(action.body, /\bsm:min-h-10\b/);
    const compact = render(Button, { props: { size: "sm", variant: "secondary", children } });
    assert.match(compact.body, /\bmin-h-11\b/);
    assert.match(compact.body, /\bsm:min-h-9\b/);
    const compactLink = render(Button, {
      props: { href: "/admin", size: "sm", variant: "secondary", children },
    });
    assert.match(compactLink.body, /<a\b[^>]*class="[^"]*\bmin-h-11\b[^"]*\bsm:min-h-9\b[^"]*"/);

    const desktopCompact = render(Button, {
      props: {
        size: "sm",
        variant: "primary",
        class: ["min-h-11 px-3 py-0 sm:min-h-6", "opacity-0"],
        children,
      },
    });
    assert.match(desktopCompact.body, /\bmin-h-11\b/);
    assert.match(desktopCompact.body, /\bsm:min-h-6\b/);
    assert.doesNotMatch(desktopCompact.body, /\bsm:min-h-9\b/);

    const alwaysTouch = render(Button, {
      props: {
        size: "md",
        variant: "secondary",
        class: "min-h-11 min-w-11 shrink-0",
        children,
      },
    });
    assert.match(alwaysTouch.body, /\bmin-h-11\b/);
    assert.doesNotMatch(alwaysTouch.body, /\bsm:min-h-10\b/);

    const smallWithTen = render(Button, {
      props: { size: "sm", variant: "secondary", class: "min-h-10", children },
    });
    assert.match(smallWithTen.body, /\bmin-h-11\b/);
    assert.match(smallWithTen.body, /\bsm:min-h-10\b/);
    assert.doesNotMatch(smallWithTen.body, /\bsm:min-h-9\b/);

    const legacySmall = render(Button, {
      props: { size: "sm", variant: "secondary", class: "min-h-9", children },
    });
    assert.match(legacySmall.body, /\bmin-h-11\b/);
    assert.match(legacySmall.body, /\bsm:min-h-9\b/);

    assert.throws(
      () => render(Button, { props: { variant: "toString", children } }).body,
      /unknown Button variant/,
    );
    assert.throws(
      () => render(Button, { props: { size: "xl", children } }).body,
      /unknown Button size/,
    );
  });

  it("renders TabList with 44px mobile targets and sr-only warning labels", async () => {
    const { default: TabList, TAB_LIST_ITEMS_MAX } = await vite.ssrLoadModule(
      "/src/lib/components/ui/TabList.svelte",
    );
    const { body } = render(TabList, {
      props: {
        label: "Worker setup platforms",
        value: "linux",
        items: [
          { id: "linux", label: "Linux" },
          { id: "darwin", label: "macOS", warning: true },
          {
            id: "container",
            label: "Container",
            warning: true,
            warningLabel: "  needs extra setup  ",
          },
        ],
      },
    });
    const tabs = body.match(/<button\b[^>]*role="tab"[^>]*>[\s\S]*?<\/button>/g) ?? [];
    assert.equal(tabs.length, 3);
    for (const tab of tabs) {
      assert.match(tab, /\bmin-h-11\b/);
      assert.match(tab, /\bsm:min-h-9\b/);
    }
    assert.doesNotMatch(tabs[0], /bg-status-warning-dot/);
    assert.doesNotMatch(tabs[0], /\bsr-only\b/);
    assert.match(tabs[1], /<span[^>]*aria-hidden="true"[^>]*bg-status-warning-dot/);
    assert.match(tabs[1], /<span[^>]*class="[^"]*\bsr-only\b[^"]*"[^>]*>\s*\(warning\)\s*<\/span>/);
    assert.match(tabs[2], /<span[^>]*aria-hidden="true"[^>]*bg-status-warning-dot/);
    assert.match(
      tabs[2],
      /<span[^>]*class="[^"]*\bsr-only\b[^"]*"[^>]*>\s*\(needs extra setup\)\s*<\/span>/,
    );

    assert.throws(
      () =>
        render(TabList, {
          props: {
            label: "Worker setup platforms",
            value: "linux",
            items: [
              { id: "linux", label: "Linux" },
              { id: "darwin", label: "macOS", warning: true, warningLabel: "   " },
            ],
          },
        }).body,
      /warningLabel must be non-empty/,
    );
    assert.throws(
      () =>
        render(TabList, {
          props: {
            label: "Worker setup platforms",
            value: "linux",
            items: [
              { id: "linux", label: "Linux" },
              { id: "darwin", label: "macOS", warningLabel: "needs extra setup" },
            ],
          },
        }).body,
      /warningLabel requires warning: true/,
    );
    assert.throws(
      () =>
        render(TabList, {
          props: {
            label: "Worker setup platforms",
            value: "linux",
            items: [
              { id: "linux", label: "Linux" },
              { id: "darwin", label: "macOS", warning: false, warningLabel: "needs extra setup" },
            ],
          },
        }).body,
      /warningLabel requires warning: true/,
    );
    assert.throws(
      () =>
        render(TabList, {
          props: {
            label: "Too many tabs",
            value: "tab-0",
            items: Array.from({ length: TAB_LIST_ITEMS_MAX + 1 }, (_, i) => ({
              id: `tab-${i}`,
              label: `Tab ${i}`,
            })),
          },
        }).body,
      /supports at most/,
    );
  });

  it("associates labels with controls when the caller omits the id", async () => {
    const { createRawSnippet } = await vite.ssrLoadModule("svelte");
    const { default: TextInput } = await vite.ssrLoadModule(
      "/src/lib/components/ui/TextInput.svelte",
    );
    const { default: SelectInput } = await vite.ssrLoadModule(
      "/src/lib/components/ui/SelectInput.svelte",
    );
    const { default: TextareaInput } = await vite.ssrLoadModule(
      "/src/lib/components/ui/TextareaInput.svelte",
    );
    const { default: HiddenInput } = await vite.ssrLoadModule(
      "/src/lib/components/ui/HiddenInput.svelte",
    );
    const input = render(TextInput, { props: { label: "Name" } });
    const select = render(SelectInput, {
      props: {
        label: "State",
        children: createRawSnippet(() => ({ render: () => "<option>Ready</option>" })),
      },
    });
    const textarea = render(TextareaInput, { props: { label: "Secret value", mono: true } });
    const hidden = render(HiddenInput, { props: { name: "projectId", value: "42" } });
    const datetime = render(TextInput, {
      props: { label: "Custom expiry", type: "datetime-local", value: "2026-12-20T12:00" },
    });
    assert.match(input.body, /<label for="([^"]+)"[^>]*>.*Name.*<\/label>.*<input\b[^>]*id="\1"/s);
    assert.match(
      select.body,
      /<label for="([^"]+)"[^>]*>.*State.*<\/label>.*<select\b[^>]*id="\1"/s,
    );
    assert.match(
      textarea.body,
      /<label for="([^"]+)"[^>]*>.*Secret value.*<\/label>.*<textarea\b[^>]*id="\1"/s,
    );
    assert.match(hidden.body, /<input\b[^>]*type="hidden"[^>]*name="projectId"[^>]*value="42"/);
    assert.match(
      datetime.body,
      new RegExp(
        '<label for="([^"]+)"[^>]*>.*Custom expiry.*</label>' +
          '.*<input\\b[^>]*id="\\1"[^>]*type="datetime-local"',
        "s",
      ),
    );

    const unlabeledSelect = render(SelectInput, {
      props: {
        name: "mode",
        children: createRawSnippet(() => ({ render: () => "<option>Gate</option>" })),
      },
    });
    assert.match(unlabeledSelect.body, /<select\b[^>]*name="mode"/);
    assert.doesNotMatch(unlabeledSelect.body, /<label\b/);
    assert.doesNotMatch(unlabeledSelect.body, /<div\b/);

    const { default: ChoiceInput } = await vite.ssrLoadModule(
      "/src/lib/components/ui/ChoiceInput.svelte",
    );
    const cardChoice = render(ChoiceInput, {
      props: {
        layout: "card",
        tone: "info",
        name: "mode",
        value: "shadow",
        checked: true,
        children: createRawSnippet(() => ({ render: () => "<span>Shadow</span>" })),
      },
    });
    assert.match(cardChoice.body, /border-status-info-dot/);
    assert.match(cardChoice.body, /<input\b[^>]*type="radio"[^>]*name="mode"[^>]*value="shadow"/);
  });

  it("renders SegmentedToggle with role=group, aria-labelledby, and aria-pressed", async () => {
    const { default: SegmentedToggle } = await vite.ssrLoadModule(
      "/src/lib/components/ui/SegmentedToggle.svelte",
    );
    const { body } = render(SegmentedToggle, {
      props: {
        id: "expiry-group",
        label: "Expiry",
        tone: "strong",
        value: "7d",
        options: [
          { value: "never", label: "Never" },
          { value: "7d", label: "7d" },
          { value: "custom", label: "Custom" },
        ],
      },
    });
    assert.match(body, /<span[^>]*id="expiry-group-label"[^>]*>\s*Expiry\s*<\/span>/);
    assert.match(body, /<div[^>]*role="group"[^>]*aria-labelledby="expiry-group-label"/);
    assert.match(body, /<button[^>]*aria-pressed="false"[^>]*>\s*Never\s*<\/button>/);
    assert.match(body, /<button[^>]*aria-pressed="true"[^>]*>\s*7d\s*<\/button>/);
    assert.match(body, /<button[^>]*aria-pressed="false"[^>]*>\s*Custom\s*<\/button>/);
    assert.throws(
      () =>
        render(SegmentedToggle, {
          props: {
            label: " ",
            value: "a",
            options: [
              { value: "a", label: "A" },
              { value: "b", label: "B" },
            ],
          },
        }).body,
      /label must be non-empty/,
    );
    assert.throws(
      () =>
        render(SegmentedToggle, {
          props: { label: "Only one", value: "a", options: [{ value: "a", label: "A" }] },
        }).body,
      /at least two options/,
    );
    const disabledActive = render(SegmentedToggle, {
      props: {
        id: "disabled-group",
        label: "Disabled",
        value: "a",
        options: [
          { value: "a", label: "A", disabled: true },
          { value: "b", label: "B", disabled: true },
        ],
      },
    });
    assert.match(
      disabledActive.body,
      /<button[^>]*aria-pressed="false"[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*A\s*<\/button>/,
    );
    assert.match(
      disabledActive.body,
      /<button[^>]*aria-pressed="false"[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*B\s*<\/button>/,
    );

    const wrapped = render(SegmentedToggle, {
      props: {
        id: "wrap-group",
        label: "Priority",
        hideLabel: true,
        layout: "wrap",
        value: "all",
        options: [
          { value: "all", label: "All priorities" },
          { value: "configured", label: "Configured priority" },
          { value: "core", label: "Core" },
        ],
      },
    });
    assert.match(wrapped.body, /role="group"[^>]*class="[^"]*\bflex\b[^"]*\bflex-wrap\b[^"]*"/);
    assert.doesNotMatch(wrapped.body, /\bgrid-cols-\d+\b/);
    assert.throws(
      () =>
        render(SegmentedToggle, {
          props: {
            label: "Invalid layout",
            layout: "stack",
            value: "a",
            options: [
              { value: "a", label: "A" },
              { value: "b", label: "B" },
            ],
          },
        }).body,
      /unknown SegmentedToggleLayout/,
    );
  });

  it("computes nextEnabledOptionIndex while skipping disabled options", async () => {
    const { nextEnabledOptionIndex, SEGMENTED_TOGGLE_OPTIONS_MAX } =
      /** @type {typeof import("../src/lib/components/ui/SegmentedToggle.svelte")} */ (
        await vite.ssrLoadModule("/src/lib/components/ui/SegmentedToggle.svelte")
      );

    const allEnabled = [
      { value: "a", label: "A" },
      { value: "b", label: "B" },
      { value: "c", label: "C" },
    ];
    assert.equal(nextEnabledOptionIndex(allEnabled, 0, "ArrowRight"), 1);
    assert.equal(nextEnabledOptionIndex(allEnabled, 2, "ArrowRight"), 0);
    assert.equal(nextEnabledOptionIndex(allEnabled, 0, "ArrowLeft"), 2);
    assert.equal(nextEnabledOptionIndex(allEnabled, 2, "Home"), 0);
    assert.equal(nextEnabledOptionIndex(allEnabled, 0, "End"), 2);
    assert.equal(nextEnabledOptionIndex(allEnabled, 0, "Enter"), null);

    const withDisabled = [
      { value: "a", label: "A", disabled: true },
      { value: "b", label: "B" },
      { value: "c", label: "C", disabled: true },
      { value: "d", label: "D" },
      { value: "e", label: "E", disabled: true },
    ];
    assert.equal(nextEnabledOptionIndex(withDisabled, 1, "ArrowRight"), 3);
    assert.equal(nextEnabledOptionIndex(withDisabled, 3, "ArrowRight"), 1);
    assert.equal(nextEnabledOptionIndex(withDisabled, 3, "ArrowLeft"), 1);
    assert.equal(nextEnabledOptionIndex(withDisabled, 1, "ArrowLeft"), 3);
    assert.equal(nextEnabledOptionIndex(withDisabled, 3, "Home"), 1);
    assert.equal(nextEnabledOptionIndex(withDisabled, 1, "End"), 3);

    const singleEnabled = [
      { value: "fixed", label: "Fixed slots" },
      { value: "budget", label: "Budget leasing", disabled: true },
    ];
    assert.equal(nextEnabledOptionIndex(singleEnabled, 0, "ArrowRight"), 0);
    assert.equal(nextEnabledOptionIndex(singleEnabled, 0, "ArrowLeft"), 0);
    assert.equal(nextEnabledOptionIndex(singleEnabled, 0, "Home"), 0);
    assert.equal(nextEnabledOptionIndex(singleEnabled, 0, "End"), 0);

    const allDisabled = [
      { value: "a", label: "A", disabled: true },
      { value: "b", label: "B", disabled: true },
    ];
    assert.equal(nextEnabledOptionIndex(allDisabled, 0, "ArrowRight"), null);
    assert.equal(nextEnabledOptionIndex(allDisabled, 0, "ArrowLeft"), null);
    assert.equal(nextEnabledOptionIndex(allDisabled, 0, "Home"), null);
    assert.equal(nextEnabledOptionIndex(allDisabled, 0, "End"), null);

    assert.throws(
      () => nextEnabledOptionIndex([{ value: "a", label: "A" }], 0, "ArrowRight"),
      /at least two options/,
    );
    const tooManyOptions = Array.from({ length: SEGMENTED_TOGGLE_OPTIONS_MAX + 1 }, (_, i) => ({
      value: `opt-${i}`,
      label: `Option ${i}`,
    }));
    assert.throws(
      () => nextEnabledOptionIndex(tooManyOptions, 0, "ArrowRight"),
      /supports at most/,
    );
    assert.throws(
      () => nextEnabledOptionIndex(allEnabled, 3, "ArrowRight"),
      /option index out of bounds/,
    );
    assert.throws(
      () => nextEnabledOptionIndex(allEnabled, -1, "ArrowLeft"),
      /option index out of bounds/,
    );
    assert.throws(
      () => nextEnabledOptionIndex(allEnabled, 1.5, "ArrowRight"),
      /option index out of bounds/,
    );
    assert.throws(
      () => nextEnabledOptionIndex(allEnabled, Number.NaN, "ArrowRight"),
      /option index out of bounds/,
    );
  });

  it("applies roving tabindex, touch sizing, responsive grids, and disabled hints", async () => {
    const { default: SegmentedToggle, SEGMENTED_TOGGLE_OPTIONS_MAX } = await vite.ssrLoadModule(
      "/src/lib/components/ui/SegmentedToggle.svelte",
    );

    const fiveOptions = render(SegmentedToggle, {
      props: {
        id: "expiry-five",
        label: "Expiry",
        tone: "strong",
        value: "7d",
        options: [
          { value: "never", label: "Never" },
          { value: "24h", label: "24h" },
          { value: "7d", label: "7d" },
          { value: "30d", label: "30d" },
          { value: "custom", label: "Custom" },
        ],
      },
    });
    assert.match(
      fiveOptions.body,
      /role="group"[^>]*class="[^"]*\bgrid\b[^"]*\bgrid-cols-2\b[^"]*\bsm:grid-cols-5\b[^"]*"/,
    );
    assert.equal(fiveOptions.body.match(/tabindex="0"/g)?.length, 1);
    assert.equal(fiveOptions.body.match(/tabindex="-1"/g)?.length, 4);
    assert.match(
      fiveOptions.body,
      new RegExp(
        '<button[^>]*aria-pressed="true"[^>]*tabindex="0"[^>]*class="[^"]*' +
          "\\bmin-h-11\\b[^\"']*\\bsm:min-h-9\\b[^\"']*\\bpx-3\\b[^\"']*\\bpy-2\\b" +
          '[^"]*\\btext-xs\\b[^"]*"[^>]*>\\s*7d\\s*<\\/button>',
      ),
    );
    assert.doesNotMatch(fiveOptions.body, /aria-describedby=/);

    const threeOptions = render(SegmentedToggle, {
      props: {
        id: "three-grid",
        label: "Three",
        value: "a",
        options: [
          { value: "a", label: "A" },
          { value: "b", label: "B" },
          { value: "c", label: "C" },
        ],
      },
    });
    assert.match(
      threeOptions.body,
      /role="group"[^>]*class="[^"]*\bgrid\b[^"]*\bgrid-cols-2\b[^"]*\bsm:grid-cols-3\b[^"]*"/,
    );

    const fourOptions = render(SegmentedToggle, {
      props: {
        id: "four-grid",
        label: "Four",
        value: "a",
        options: [
          { value: "a", label: "A" },
          { value: "b", label: "B" },
          { value: "c", label: "C" },
          { value: "d", label: "D" },
        ],
      },
    });
    assert.match(
      fourOptions.body,
      /role="group"[^>]*class="[^"]*\bgrid\b[^"]*\bgrid-cols-2\b[^"]*\bsm:grid-cols-4\b[^"]*"/,
    );

    const sixOptions = render(SegmentedToggle, {
      props: {
        id: "six-grid",
        label: "Six",
        value: "a",
        options: [
          { value: "a", label: "A" },
          { value: "b", label: "B" },
          { value: "c", label: "C" },
          { value: "d", label: "D" },
          { value: "e", label: "E" },
          { value: "f", label: "F" },
        ],
      },
    });
    assert.match(sixOptions.body, /role="group"[^>]*class="[^"]*\bflex\b[^"]*\bflex-wrap\b[^"]*"/);
    assert.doesNotMatch(sixOptions.body, /\bgrid-cols-\d+\b/);

    const selectedDisabled = render(SegmentedToggle, {
      props: {
        id: "fallback-focus",
        label: "Scheduling mode",
        hideLabel: true,
        value: "budget",
        options: [
          { value: "fixed", label: "Fixed slots" },
          {
            value: "budget",
            label: "Budget leasing",
            disabled: true,
            title: "Deploy workers cannot use budget leasing",
          },
        ],
      },
    });
    assert.match(
      selectedDisabled.body,
      /<button[^>]*aria-pressed="false"[^>]*tabindex="0"[^>]*>\s*Fixed slots\s*<\/button>/,
    );
    assert.match(
      selectedDisabled.body,
      new RegExp(
        '<button[^>]*aria-pressed="false"[^>]*tabindex="-1"[^>]*' +
          'disabled(?:="")?[\\s>][^>]*>\\s*Budget leasing\\s*<\\/button>',
      ),
    );
    assert.match(
      selectedDisabled.body,
      new RegExp(
        '<div[^>]*role="group"[^>]*aria-labelledby="fallback-focus-label"[^>]*' +
          'aria-describedby="fallback-focus-hint"',
      ),
    );
    assert.match(
      selectedDisabled.body,
      new RegExp(
        '<p[^>]*id="fallback-focus-hint"[^>]*>\\s*' +
          "Budget leasing: Deploy workers cannot use budget leasing\\s*<\\/p>",
      ),
    );

    const multipleHints = render(SegmentedToggle, {
      props: {
        id: "multi-hints",
        label: "Mode",
        disabled: true,
        value: "a",
        options: [
          { value: "a", label: "Alpha" },
          { value: "b", label: " Beta ", disabled: true, title: "Requires GPU" },
          { value: "c", label: "Gamma", disabled: true, title: "Not supported" },
        ],
      },
    });
    assert.match(
      multipleHints.body,
      /<p[^>]*id="multi-hints-hint"[^>]*>\s*Beta: Requires GPU · Gamma: Not supported\s*<\/p>/,
    );

    const groupDisabled = render(SegmentedToggle, {
      props: {
        id: "all-group-disabled",
        label: "Locked",
        disabled: true,
        value: "a",
        options: [
          { value: "a", label: "A", title: "Enabled option tooltip" },
          { value: "b", label: "B", disabled: true, title: "   " },
        ],
      },
    });
    assert.equal(groupDisabled.body.match(/tabindex="0"/g), null);
    assert.equal(groupDisabled.body.match(/tabindex="-1"/g)?.length, 2);
    assert.doesNotMatch(groupDisabled.body, /aria-describedby=/);
    assert.doesNotMatch(groupDisabled.body, /id="all-group-disabled-hint"/);

    assert.throws(
      () =>
        render(SegmentedToggle, {
          props: {
            id: "   ",
            label: "Blank ID",
            value: "a",
            options: [
              { value: "a", label: "A" },
              { value: "b", label: "B" },
            ],
          },
        }).body,
      /id must be non-empty/,
    );
    assert.throws(
      () =>
        render(SegmentedToggle, {
          props: {
            label: "Blank option",
            value: "a",
            options: [
              { value: "a", label: "A" },
              { value: "b", label: "   " },
            ],
          },
        }).body,
      /option label must be non-empty/,
    );
    assert.throws(
      () =>
        render(SegmentedToggle, {
          props: {
            label: "Duplicate values",
            value: "a",
            options: [
              { value: "a", label: "First" },
              { value: "a", label: "Second" },
            ],
          },
        }).body,
      /option value must be unique/,
    );
    assert.throws(
      () =>
        render(SegmentedToggle, {
          props: {
            label: "Prototype tone",
            tone: "toString",
            value: "a",
            options: [
              { value: "a", label: "A" },
              { value: "b", label: "B" },
            ],
          },
        }).body,
      /unknown SegmentedToggleTone/,
    );
    assert.throws(
      () =>
        render(SegmentedToggle, {
          props: {
            label: "Too many",
            value: "opt-0",
            options: Array.from({ length: SEGMENTED_TOGGLE_OPTIONS_MAX + 1 }, (_, i) => ({
              value: `opt-${i}`,
              label: `Option ${i}`,
            })),
          },
        }).body,
      /supports at most/,
    );
  });
});
