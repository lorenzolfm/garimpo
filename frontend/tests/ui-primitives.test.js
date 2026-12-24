import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs").stateTone} */
let stateTone;
/** @type {import("svelte").Component<any>} */
let AdminSubNav;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ stateTone } = await vite.ssrLoadModule("/src/lib/runs.ts"));
  AdminSubNav = (await vite.ssrLoadModule("/src/lib/components/ui/AdminSubNav.svelte")).default;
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
    assert.match(cardChoice.body, /border-status-info-border/);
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
        tone: "accent",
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
});
