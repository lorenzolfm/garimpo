import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {import("svelte").Component<any>} */
let FormControlWrapper;
/** @type {import("svelte").Component<any>} */
let FormField;
/** @type {import("svelte").Component<any>} */
let TextInput;
/** @type {import("svelte").Component<any>} */
let TextareaInput;
/** @type {import("svelte").Component<any>} */
let SelectInput;
/** @type {import("svelte").Component<any>} */
let ChoiceInput;
/** @type {import("svelte").Component<any>} */
let CheckboxInput;
/** @type {import("svelte").Component<any>} */
let SecondFactorFields;
/** @type {typeof import("../src/lib/components/second-factor-fields")} */
let secondFactorFieldsLib;
/** @type {import("svelte").Component<any>} */
let loginPage;
/** @type {import("svelte").Component<any>} */
let passwordPage;
/** @type {import("svelte").Component<any>} */
let totpPage;
/** @type {import("svelte").Component<any>} */
let passkeysPage;
/** @type {import("svelte").Component<any>} */
let projectsPage;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  FormControlWrapper = (
    await vite.ssrLoadModule("/src/lib/components/ui/FormControlWrapper.svelte")
  ).default;
  FormField = (await vite.ssrLoadModule("/src/lib/components/ui/FormField.svelte")).default;
  TextInput = (await vite.ssrLoadModule("/src/lib/components/ui/TextInput.svelte")).default;
  TextareaInput = (await vite.ssrLoadModule("/src/lib/components/ui/TextareaInput.svelte")).default;
  SelectInput = (await vite.ssrLoadModule("/src/lib/components/ui/SelectInput.svelte")).default;
  ChoiceInput = (await vite.ssrLoadModule("/src/lib/components/ui/ChoiceInput.svelte")).default;
  CheckboxInput = (await vite.ssrLoadModule("/src/lib/components/ui/CheckboxInput.svelte")).default;
  SecondFactorFields = (await vite.ssrLoadModule("/src/lib/components/SecondFactorFields.svelte"))
    .default;
  secondFactorFieldsLib = /** @type {typeof secondFactorFieldsLib} */ (
    await vite.ssrLoadModule("/src/lib/components/second-factor-fields.ts")
  );
  loginPage = (await vite.ssrLoadModule("/src/routes/login/+page.svelte")).default;
  passwordPage = (await vite.ssrLoadModule("/src/routes/admin/password/+page.svelte")).default;
  totpPage = (await vite.ssrLoadModule("/src/routes/admin/totp/+page.svelte")).default;
  passkeysPage = (await vite.ssrLoadModule("/src/routes/admin/passkeys/+page.svelte")).default;
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

/** @param {string} body @param {"input" | "select" | "textarea"} tag @param {string} id */
function findControl(body, tag, id) {
  const re = new RegExp(`<${tag}[^>]*\\bid="${id}"[^>]*>`);
  const match = body.match(re);
  assert.ok(match, `expected <${tag} id="${id}"> to be rendered`);
  return match[0];
}

describe("accessible form controls", () => {
  it("contains zero outline-none overrides anywhere in frontend/src", () => {
    const offenders = [];
    for (const entry of readdirSync("src", { recursive: true, withFileTypes: true })) {
      if (!entry.isFile()) continue;
      const file = join(entry.parentPath, entry.name);
      const content = readFileSync(file, "utf8");
      if (content.includes("outline-none")) {
        offenders.push(file);
      }
    }
    assert.deepEqual(offenders, []);
  });

  it("renders the input default until a value is supplied", () => {
    const props = { id: "branch", defaultValue: "main" };
    const initial = render(TextInput, { props });
    assert.match(findControl(initial.body, "input", "branch"), /value="main"/);
    const edited = render(TextInput, { props: { ...props, value: "" } });
    assert.match(findControl(edited.body, "input", "branch"), /value=""/);
  });

  it("keeps the select reset default separate from an unset binding", () => {
    const { body } = render(SelectInput, {
      props: {
        id: "branch",
        defaultValue: "main",
        get value() {
          return undefined;
        },
        set value(_value) {
          assert.fail("server rendering must not write the default into the binding");
        },
        children: createRawSnippet(() => ({
          render: () => '<option value="main">Main</option>',
        })),
      },
    });
    assert.doesNotMatch(findControl(body, "select", "branch"), /defaultvalue/i);
  });

  it("preserves caller heights without competing desktop defaults", () => {
    const children = createRawSnippet(() => ({ render: () => "<option>All</option>" }));
    const compact = render(SelectInput, {
      props: { id: "filter", size: "sm", class: "min-h-11 !w-auto sm:min-h-8", children },
    });
    const select = findControl(compact.body, "select", "filter");
    assert.match(select, /sm:min-h-8/);
    assert.doesNotMatch(select, /sm:min-h-(9|10)/);

    for (const className of ["min-h-11", "min-h-12.5", "min-h-100", "min-h-[64px]"]) {
      const { body } = render(TextInput, { props: { id: "query", class: className } });
      const input = findControl(body, "input", "query");
      assert.ok(input.includes(className));
      assert.doesNotMatch(input, /sm:min-h-/, className);
    }
    const promoted = render(CheckboxInput, { props: { label: "Include", class: "min-h-10" } });
    assert.match(promoted.body, /<label[^>]*min-h-11 sm:min-h-10/);
    assert.doesNotMatch(promoted.body, /sm:min-h-9/);
  });

  it("inspects only enabled pill classes and bounds nested class values", () => {
    const props = {
      name: "mode",
      children: createRawSnippet(() => ({ render: () => "<span>Fast</span>" })),
    };
    const pill = render(ChoiceInput, {
      props: { ...props, class: ["min-h-10", [{ "sm:!min-h-8": true, "min-h-12": false }]] },
    });
    assert.match(pill.body, /<label[^>]*min-h-11[^>]*sm:!min-h-8/);
    assert.doesNotMatch(pill.body, /sm:min-h-10|min-h-12/);

    const disabled = render(ChoiceInput, {
      props: { ...props, class: [{ "sm:min-h-8": false }, ["hover:min-h-12"]] },
    });
    assert.match(disabled.body, /<label[^>]*min-h-11 sm:min-h-10/);
    assert.doesNotMatch(disabled.body, /sm:min-h-8/);

    const withinLimit = render(ChoiceInput, { props: { ...props, class: Array(63).fill("") } });
    assert.match(withinLimit.body, /sm:min-h-10/);
    assert.throws(
      () => render(ChoiceInput, { props: { ...props, class: Array(64).fill("") } }).body,
      /exceeded 64 nodes/,
    );
    assert.throws(
      () => render(ChoiceInput, { props: { ...props, class: "min-h-9 ".repeat(65) } }).body,
      /Too many min-height utilities/,
    );
  });

  it("renders accessible native controls on /login without outline-none", () => {
    const { body } = render(loginPage, {
      props: {
        data: { pageTitle: "Sign In", next: "/admin" },
        form: { email: "admin@example.com", secondFactorKind: "totp", error: "Invalid code" },
      },
    });

    assert.doesNotMatch(body, /outline-none/);
    assert.match(body, /<label for="email"/);
    const email = findControl(body, "input", "email");
    assert.match(email, /name="email"/);
    assert.match(email, /type="email"/);
    assert.match(email, /value="admin@example\.com"/);
    assert.match(email, /autocomplete="username"/);
    assert.match(body, /<label for="password"/);
    const password = findControl(body, "input", "password");
    assert.match(password, /name="password"/);
    assert.match(password, /type="password"/);
    assert.match(password, /autocomplete="current-password"/);
    assert.match(password, /\brequired\b/);
    assert.match(body, /<label for="secondFactorKind"/);
    assert.match(findControl(body, "select", "secondFactorKind"), /name="secondFactorKind"/);
  });

  it("renders accessible native controls on /admin/password without outline-none", () => {
    const { body } = render(passwordPage, {
      props: {
        data: { pageTitle: "Change Password", mustChangePassword: false, totpEnabled: true },
        form: null,
      },
    });

    assert.doesNotMatch(body, /outline-none/);
    assert.match(body, /<label for="currentPassword"/);
    assert.match(findControl(body, "input", "currentPassword"), /name="currentPassword"/);
    const newPassword = findControl(body, "input", "newPassword");
    assert.match(newPassword, /name="newPassword"/);
    assert.match(newPassword, /minlength="15"/);
    const confirmPassword = findControl(body, "input", "confirmPassword");
    assert.match(confirmPassword, /name="confirmPassword"/);
    assert.match(confirmPassword, /minlength="15"/);
    assert.match(findControl(body, "select", "secondFactorKind"), /name="secondFactorKind"/);
  });

  it("renders accessible native controls on /admin/totp without outline-none", () => {
    const enroll = render(totpPage, {
      props: {
        data: { totpEnabled: false },
        form: { enrollment: { secret: "TEST", otpauthUri: "otpauth://totp/test" } },
      },
    });

    assert.doesNotMatch(enroll.body, /outline-none/);
    assert.match(enroll.body, /<label for="confirmPassword"/);
    assert.match(findControl(enroll.body, "input", "confirmPassword"), /name="password"/);
    assert.match(enroll.body, /<label for="totpCode"/);
    const code = findControl(enroll.body, "input", "totpCode");
    assert.match(code, /inputmode="numeric"/);
    assert.match(code, /autocomplete="one-time-code"/);

    const remove = render(totpPage, {
      props: {
        data: { totpEnabled: true },
        form: null,
      },
    });

    assert.doesNotMatch(remove.body, /outline-none/);
    assert.match(remove.body, /<label for="removePassword"/);
    assert.match(findControl(remove.body, "input", "removePassword"), /name="password"/);
    assert.match(
      findControl(remove.body, "select", "removeSecondFactorKind"),
      /name="secondFactorKind"/,
    );
    const removeCode = findControl(remove.body, "input", "removeSecondFactorCode");
    assert.match(removeCode, /name="secondFactorCode"/);
    assert.match(removeCode, /font-mono/);
    assert.match(removeCode, /inputmode="numeric"/);
    assert.match(removeCode, /autocomplete="one-time-code"/);
  });

  it("renders accessible native controls on /admin/passkeys without outline-none", () => {
    const { body } = render(passkeysPage, {
      props: {
        data: {
          pageTitle: "Passkeys",
          totpEnabled: true,
          passkeys: {
            ok: true,
            items: [
              {
                credentialId: "cred-1",
                name: "YubiKey 5C",
                addedAt: "2026-01-01T00:00:00Z",
              },
            ],
          },
        },
        form: { removeCredentialId: "cred-1", removeError: "Password is required." },
      },
    });

    assert.doesNotMatch(body, /outline-none/);
    assert.match(body, /<label for="rm-pwd-cred-1"/);
    const password = findControl(body, "input", "rm-pwd-cred-1");
    assert.match(password, /type="password"/);
    assert.match(password, /name="password"/);
    assert.match(password, /autocomplete="current-password"/);
    assert.match(body, /<label for="rm-sf-kind-cred-1"/);
    const factor = findControl(body, "select", "rm-sf-kind-cred-1");
    assert.match(factor, /name="secondFactorKind"/);
  });

  it("renders accessible compact mono controls on /projects without outline-none", () => {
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
              labels: ["nix"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: false,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: true,
            },
          ],
        },
        form: null,
      },
    });

    assert.doesNotMatch(body, /outline-none/);
    assert.doesNotMatch(body, /id="run-branch-1"/);
    assert.doesNotMatch(body, /id="run-sha-1"/);
    assert.match(body, /aria-label="Run garimpo"[^>]*>[\s\S]*Run…/);
    assert.match(body, /<label for="project-slug"/);
    assert.match(findControl(body, "input", "project-slug"), /name="slug"/);
    assert.match(body, /<label for="project-owner"/);
    assert.match(body, /<label for="project-repo"/);
    assert.match(body, /<label for="project-repo-id"/);
    assert.match(body, /<label for="project-installation-id"/);
  });

  it("renders shared wrapper, label, size, and mono variants across form controls", () => {
    const selectChildren = () =>
      createRawSnippet(() => ({ render: () => '<option value="a">Alpha</option>' }));
    const snippetLabel = () =>
      createRawSnippet(() => ({ render: () => '<span class="custom-label">Custom</span>' }));

    const controls = [
      {
        name: "TextInput",
        component: TextInput,
        tag: /** @type {const} */ ("input"),
        extraProps: () => ({}),
        mdSizeClass: "px-3.5 py-2.5 text-sm",
        smSizeClass: "px-2.5 py-1.5 text-xs",
        baseFocusClass: "focus:border-fg-primary",
        supportsMono: true,
      },
      {
        name: "TextareaInput",
        component: TextareaInput,
        tag: /** @type {const} */ ("textarea"),
        extraProps: () => ({}),
        mdSizeClass: "px-3.5 py-2.5 text-sm",
        smSizeClass: "px-2.5 py-1.5 text-xs",
        baseFocusClass: "focus:border-fg-primary",
        supportsMono: true,
      },
      {
        name: "SelectInput",
        component: SelectInput,
        tag: /** @type {const} */ ("select"),
        extraProps: () => ({ children: selectChildren() }),
        mdSizeClass: "select-chevron-3 py-2.5 text-sm",
        smSizeClass: "select-chevron-2.5 py-1.5 text-xs",
        baseFocusClass: "focus:border-fg-primary",
        supportsMono: false,
      },
    ];

    for (const entry of controls) {
      const bare = render(entry.component, {
        props: { ...entry.extraProps(), id: `${entry.name}-bare` },
      });
      assert.doesNotMatch(bare.body, /<div\b/, `${entry.name} bare control must not render a div`);
      assert.doesNotMatch(
        bare.body,
        /<label\b/,
        `${entry.name} bare control must not render label`,
      );
      const bareControl = findControl(bare.body, entry.tag, `${entry.name}-bare`);
      if (entry.tag !== "textarea") {
        assert.match(bareControl, /min-h-11 sm:min-h-10/);
      }
      assert.ok(bareControl.includes(entry.mdSizeClass), `${entry.name} default md size`);
      assert.ok(bareControl.includes("border-border-control"), `${entry.name} control border`);
      assert.ok(bareControl.includes(entry.baseFocusClass), `${entry.name} focus class`);

      const wrappedOnly = render(entry.component, {
        props: { ...entry.extraProps(), id: `${entry.name}-wrap`, wrapperClass: "mt-4" },
      });
      assert.match(wrappedOnly.body, /<div class="group space-y-1\.5 mt-4">/);
      assert.doesNotMatch(wrappedOnly.body, /<label\b/);
      findControl(wrappedOnly.body, entry.tag, `${entry.name}-wrap`);

      const stringLabelMd = render(entry.component, {
        props: { ...entry.extraProps(), label: "Field label" },
      });
      assert.match(stringLabelMd.body, /<div class="group space-y-1\.5">/);
      const labelForMatch = stringLabelMd.body.match(/<label for="([^"]+)" class="([^"]+)"/);
      assert.ok(labelForMatch, `${entry.name} renders label with auto-generated id`);
      const [, generatedId, mdLabelClass] = labelForMatch;
      assert.equal(
        mdLabelClass,
        "block text-xs font-medium uppercase tracking-wider text-fg-secondary transition-colors " +
          "group-focus-within:text-fg-primary",
      );
      assert.match(
        stringLabelMd.body,
        /<label[^>]*>(?:<!--[^>]*-->)*Field label(?:<!--[^>]*-->)*<\/label>/,
      );
      findControl(stringLabelMd.body, entry.tag, generatedId);

      const snippetLabelSm = render(entry.component, {
        props: {
          ...entry.extraProps(),
          id: `${entry.name}-sm`,
          label: snippetLabel(),
          size: "sm",
          wrapperClass: "col-span-2",
        },
      });
      assert.match(snippetLabelSm.body, /<div class="group space-y-1\.5 col-span-2">/);
      assert.match(
        snippetLabelSm.body,
        new RegExp(
          `<label for="${entry.name}-sm" ` +
            'class="block text-\\[11px\\] font-medium text-fg-secondary transition-colors ' +
            'group-focus-within:text-fg-primary">',
        ),
      );
      assert.match(snippetLabelSm.body, /<span class="custom-label">Custom<\/span>/);
      const smControl = findControl(snippetLabelSm.body, entry.tag, `${entry.name}-sm`);
      if (entry.tag !== "textarea") {
        assert.match(smControl, /min-h-11 sm:min-h-9/);
      }
      assert.ok(smControl.includes(entry.smSizeClass), `${entry.name} sm size`);

      if (entry.supportsMono) {
        const monoControl = render(entry.component, {
          props: { ...entry.extraProps(), id: `${entry.name}-mono`, mono: true },
        });
        assert.match(
          findControl(monoControl.body, entry.tag, `${entry.name}-mono`),
          /\bfont-mono\b/,
        );
        assert.doesNotMatch(bareControl, /\bfont-mono\b/);
      }

      const blankWrapper = render(entry.component, {
        props: { ...entry.extraProps(), id: `${entry.name}-blank-wrap`, wrapperClass: "   " },
      });
      assert.doesNotMatch(
        blankWrapper.body,
        /<div\b/,
        `${entry.name} whitespace-only wrapperClass must not render a div`,
      );
    }
  });

  it("rejects invalid size, empty label, and missing or blank id invariants", () => {
    const selectChildren = () =>
      createRawSnippet(() => ({ render: () => '<option value="a">Alpha</option>' }));
    const controlChild = () => createRawSnippet(() => ({ render: () => '<input id="wrapped" />' }));

    const controls = [
      { name: "TextInput", component: TextInput, extraProps: () => ({}) },
      { name: "TextareaInput", component: TextareaInput, extraProps: () => ({}) },
      {
        name: "SelectInput",
        component: SelectInput,
        extraProps: () => ({ children: selectChildren() }),
      },
    ];

    for (const entry of controls) {
      for (const badSize of ["lg", "toString", ""]) {
        assert.throws(
          () =>
            render(entry.component, {
              props: { ...entry.extraProps(), id: `${entry.name}-bad-size`, size: badSize },
            }).body,
          /unknown FormControlSize/,
          `${entry.name} must reject invalid size ${JSON.stringify(badSize)}`,
        );
      }

      for (const badLabel of ["", "   ", null]) {
        assert.throws(
          () =>
            render(entry.component, {
              props: { ...entry.extraProps(), id: `${entry.name}-bad-label`, label: badLabel },
            }).body,
          /FormControlWrapper label/,
          `${entry.name} must reject invalid label ${JSON.stringify(badLabel)}`,
        );
      }

      for (const badId of ["", "   ", null]) {
        assert.throws(
          () =>
            render(entry.component, {
              props: { ...entry.extraProps(), id: badId, label: "Valid label" },
            }).body,
          /FormControlWrapper id must be non-empty/,
          `${entry.name} must reject invalid id ${JSON.stringify(badId)}`,
        );
      }
    }

    assert.throws(
      () =>
        render(FormControlWrapper, {
          props: { label: "Orphan label", children: controlChild() },
        }).body,
      /FormControlWrapper id must be non-empty/,
    );
    assert.throws(
      () =>
        render(FormControlWrapper, {
          props: { id: "wrapped", wrapperClass: null, children: controlChild() },
        }).body,
      /FormControlWrapper wrapperClass must be a string/,
    );
  });

  it("renders SecondFactorFields allowNone, hiddenFallback, size, disabled, and hints", () => {
    const allowNoneIdle = render(SecondFactorFields, {
      props: {
        kindId: "sf-kind",
        codeId: "sf-code",
        kindName: "secondFactorKind",
        codeName: "secondFactorCode",
        allowNone: true,
        kind: "none",
      },
    });
    const idleSelect = findControl(allowNoneIdle.body, "select", "sf-kind");
    assert.match(idleSelect, /name="secondFactorKind"/);
    assert.match(allowNoneIdle.body, /<option value="none"[^>]*>None<\/option>/);
    assert.doesNotMatch(allowNoneIdle.body, /id="sf-code"/);

    const totp = render(SecondFactorFields, {
      props: {
        kindId: "sf-kind",
        codeId: "sf-code",
        kindName: "secondFactorKind",
        codeName: "secondFactorCode",
        allowNone: true,
        kind: "totp",
      },
    });
    const totpInput = findControl(totp.body, "input", "sf-code");
    assert.match(totpInput, /name="secondFactorCode"/);
    assert.match(totpInput, /font-mono/);
    assert.match(totpInput, /inputmode="numeric"/);
    assert.match(totpInput, /autocomplete="one-time-code"/);
    assert.match(totpInput, /placeholder="123456"/);

    const recovery = render(SecondFactorFields, {
      props: {
        kindId: "sf-kind",
        codeId: "sf-code",
        kindName: "secondFactorKind",
        codeName: "secondFactorCode",
        kind: "recovery",
      },
    });
    const recoveryInput = findControl(recovery.body, "input", "sf-code");
    assert.match(recoveryInput, /font-mono/);
    assert.match(recoveryInput, /inputmode="text"/);
    assert.match(recoveryInput, /autocomplete="off"/);
    assert.match(recoveryInput, /placeholder="XXXX-XXXX-XXXX-XXXX"/);
    assert.doesNotMatch(recovery.body, /<option value="none"/);

    const hiddenFallback = render(SecondFactorFields, {
      props: {
        enabled: false,
        hiddenFallback: true,
        kindId: "sf-kind",
        codeId: "sf-code",
        kindName: "secondFactorKind",
        codeName: "secondFactorCode",
      },
    });
    assert.match(
      hiddenFallback.body,
      /<input[^>]*type="hidden"[^>]*name="secondFactorKind"[^>]*value="none"/,
    );
    assert.doesNotMatch(hiddenFallback.body, /<select\b/);

    const disabledWithoutFallback = render(SecondFactorFields, {
      props: {
        enabled: false,
        kindId: "sf-kind",
        codeId: "sf-code",
      },
    });
    assert.doesNotMatch(disabledWithoutFallback.body, /<(input|select)\b/);

    const compactDisabled = render(SecondFactorFields, {
      props: {
        kindId: "sf-sm-kind",
        codeId: "sf-sm-code",
        layout: "grid",
        size: "sm",
        disabled: true,
        kind: "totp",
      },
    });
    assert.match(compactDisabled.body, /grid gap-3 sm:grid-cols-2/);
    const smSelect = findControl(compactDisabled.body, "select", "sf-sm-kind");
    assert.match(smSelect, /select-chevron-2\.5 py-1\.5 text-xs/);
    assert.match(smSelect, /\bdisabled\b/);
    const smInput = findControl(compactDisabled.body, "input", "sf-sm-code");
    assert.match(smInput, /px-2\.5 py-1\.5 text-xs/);
    assert.match(smInput, /\bdisabled\b/);

    const inlineLayout = render(SecondFactorFields, {
      props: {
        kindId: "sf-inline-kind",
        codeId: "sf-inline-code",
        layout: "inline",
        totpLabel: "6-Digit TOTP Code",
        kind: "totp",
      },
    });
    assert.doesNotMatch(inlineLayout.body, /border-t border-border-subtle/);
    assert.doesNotMatch(inlineLayout.body, /sm:grid-cols-2/);
    assert.match(inlineLayout.body, /<label for="sf-inline-kind"/);
    assert.match(
      inlineLayout.body,
      new RegExp(
        '<label for="sf-inline-code"[^>]*>(?:<!--[^>]*-->)*' +
          "6-Digit TOTP Code(?:<!--[^>]*-->)*</label>",
      ),
    );

    const allowNoneDefault = render(SecondFactorFields, {
      props: {
        kindId: "sf-default-kind",
        codeId: "sf-default-code",
        allowNone: true,
        noneOptionLabel: "No second factor",
      },
    });
    assert.match(allowNoneDefault.body, /<option value="none"[^>]*>No second factor<\/option>/);
    assert.doesNotMatch(allowNoneDefault.body, /id="sf-default-code"/);

    const controlledCode = render(SecondFactorFields, {
      props: {
        kindId: "sf-controlled-kind",
        codeId: "sf-controlled-code",
        kind: "totp",
        code: "654321",
      },
    });
    assert.match(findControl(controlledCode.body, "input", "sf-controlled-code"), /value="654321"/);
  });

  it("rejects illegal SecondFactorFields prop combinations and parses kinds safely", () => {
    assert.equal(secondFactorFieldsLib.parseSecondFactorKind("totp", false), "totp");
    assert.equal(secondFactorFieldsLib.parseSecondFactorKind("recovery", false), "recovery");
    assert.equal(secondFactorFieldsLib.parseSecondFactorKind("none", true), "none");
    assert.throws(
      () => secondFactorFieldsLib.parseSecondFactorKind("none", false),
      /kind "none" is not allowed when allowNone is false/,
    );
    assert.throws(
      () => secondFactorFieldsLib.parseSecondFactorKind("sms", true),
      /unknown kind: sms/,
    );

    const invalidCases = [
      {
        label: "kind none without allowNone",
        props: { kindId: "sf-kind", codeId: "sf-code", allowNone: false, kind: "none" },
        pattern: /kind "none" is not allowed when allowNone is false/,
      },
      {
        label: "unknown kind",
        props: { kindId: "sf-kind", codeId: "sf-code", kind: "sms" },
        pattern: /unknown kind: sms/,
      },
      {
        label: "null kind",
        props: { kindId: "sf-kind", codeId: "sf-code", kind: null },
        pattern: /kind must be a string/,
      },
      {
        label: "noneOptionLabel without allowNone",
        props: { kindId: "sf-kind", codeId: "sf-code", noneOptionLabel: "None" },
        pattern: /noneOptionLabel is only allowed when allowNone is true/,
      },
      {
        label: "hiddenFallback without form field names",
        props: {
          enabled: false,
          hiddenFallback: true,
          kindId: "sf-kind",
          codeId: "sf-code",
        },
        pattern: /hiddenFallback requires kindName and codeName/,
      },
      {
        label: "kindName without codeName",
        props: {
          kindId: "sf-kind",
          codeId: "sf-code",
          kindName: "secondFactorKind",
        },
        pattern: /kindName and codeName must both be provided or both omitted/,
      },
      {
        label: "codeName without kindName",
        props: {
          kindId: "sf-kind",
          codeId: "sf-code",
          codeName: "secondFactorCode",
        },
        pattern: /kindName and codeName must both be provided or both omitted/,
      },
      {
        label: "duplicate kindName and codeName",
        props: {
          kindId: "sf-kind",
          codeId: "sf-code",
          kindName: "secondFactor",
          codeName: "secondFactor",
        },
        pattern: /kindName and codeName must be distinct/,
      },
      {
        label: "duplicate kindId and codeId",
        props: { kindId: "same-id", codeId: "same-id" },
        pattern: /kindId and codeId must be distinct/,
      },
      {
        label: "whitespace kindId while disabled",
        props: { enabled: false, kindId: "bad id", codeId: "sf-code" },
        pattern: /kindId must not contain whitespace/,
      },
      {
        label: "invalid layout while disabled",
        props: { enabled: false, kindId: "sf-kind", codeId: "sf-code", layout: "horizontal" },
        pattern: /unexpected SecondFactorLayout: horizontal/,
      },
      {
        label: "invalid size while disabled",
        props: { enabled: false, kindId: "sf-kind", codeId: "sf-code", size: "lg" },
        pattern: /unknown FormControlSize lg/,
      },
      {
        label: "null size",
        props: { kindId: "sf-kind", codeId: "sf-code", size: null },
        pattern: /unknown FormControlSize null/,
      },
      {
        label: "blank kindLabel",
        props: { kindId: "sf-kind", codeId: "sf-code", kindLabel: "   " },
        pattern: /kindLabel must be non-empty/,
      },
      {
        label: "blank noneOptionLabel when allowNone",
        props: {
          kindId: "sf-kind",
          codeId: "sf-code",
          allowNone: true,
          noneOptionLabel: "   ",
        },
        pattern: /noneOptionLabel must be non-empty/,
      },
    ];

    for (const entry of invalidCases) {
      assert.throws(
        () => render(SecondFactorFields, { props: entry.props }).body,
        entry.pattern,
        `SecondFactorFields must reject ${entry.label}`,
      );
    }
  });

  it("renders identical FormControlWrapper and FormField labels across layouts and sizes", () => {
    const child = () => createRawSnippet(() => ({ render: () => '<input id="f-1" />' }));
    for (const size of /** @type {const} */ (["md", "sm"])) {
      const wrapperOut = render(FormControlWrapper, {
        props: { id: "f-1", label: "Method", size, children: child() },
      });
      const fieldOut = render(FormField, {
        props: { for: "f-1", label: "Method", density: size, children: child() },
      });
      const wrapperLabel = wrapperOut.body.match(/<label for="f-1" class="([^"]+)"/);
      const fieldLabel = fieldOut.body.match(/<label for="f-1" class="([^"]+)"/);
      assert.ok(wrapperLabel && fieldLabel, `expected label classes for size=${size}`);
      assert.equal(wrapperLabel[1], fieldLabel[1]);
      assert.match(wrapperLabel[1], /\bgroup-focus-within:text-fg-primary\b/);

      /** @type {Partial<Record<"inline" | "stacked" | "grid", string>>} */
      const classesByLayout = {};
      for (const layout of /** @type {const} */ (["inline", "stacked", "grid"])) {
        const out = render(SecondFactorFields, {
          props: {
            kindId: `sf-${layout}-${size}-kind`,
            codeId: `sf-${layout}-${size}-code`,
            layout,
            size,
            kind: "totp",
          },
        });
        const kindLabel = out.body.match(
          new RegExp(`<label for="sf-${layout}-${size}-kind" class="([^"]+)"`),
        );
        const codeLabel = out.body.match(
          new RegExp(`<label for="sf-${layout}-${size}-code" class="([^"]+)"`),
        );
        assert.ok(kindLabel && codeLabel, `expected labels in ${layout}/${size}`);
        assert.equal(kindLabel[1], codeLabel[1]);
        classesByLayout[layout] = kindLabel[1];
      }
      assert.equal(classesByLayout.inline, classesByLayout.stacked);
      assert.equal(classesByLayout.stacked, classesByLayout.grid);
    }
  });

  it("applies CSS :has() disabled and focus states on ChoiceInput and CheckboxInput", () => {
    /** @param {string} text */
    const labelText = (text) => createRawSnippet(() => ({ render: () => `<span>${text}</span>` }));

    const pillDisabled = render(ChoiceInput, {
      props: {
        name: "choice",
        value: "0",
        disabled: true,
        children: labelText("Choose"),
      },
    });
    assert.match(pillDisabled.body, /\bhas-\[:focus-visible\]:focus-ring\b/);
    assert.match(pillDisabled.body, /\bhas-\[:disabled\]:cursor-not-allowed\b/);
    assert.match(pillDisabled.body, /\bhas-\[:disabled\]:opacity-60\b/);
    assert.match(pillDisabled.body, /\bhas-\[:enabled\]:hover:border-fg-secondary\b/);
    assert.doesNotMatch(pillDisabled.body, /focus-within:outline-2/);

    const cardCheckedDisabled = render(ChoiceInput, {
      props: {
        layout: "card",
        tone: "strong",
        name: "mode",
        value: "seq",
        checked: true,
        disabled: true,
        children: labelText("Sequential"),
      },
    });
    assert.match(cardCheckedDisabled.body, /\bhas-\[:focus-visible\]:focus-ring\b/);
    assert.doesNotMatch(cardCheckedDisabled.body, /min-h-/);
    assert.match(cardCheckedDisabled.body, /\bhas-\[:disabled\]:cursor-not-allowed\b/);
    assert.match(cardCheckedDisabled.body, /\bhas-\[:disabled\]:opacity-60\b/);
    assert.match(cardCheckedDisabled.body, /\bborder-fg-primary bg-surface-elevated\b/);
    assert.doesNotMatch(cardCheckedDisabled.body, /focus-within:outline-2/);

    const cardInfoCheckedDisabled = render(ChoiceInput, {
      props: {
        layout: "card",
        tone: "info",
        name: "mode",
        value: "info",
        checked: true,
        disabled: true,
        children: labelText("Info"),
      },
    });
    assert.match(cardInfoCheckedDisabled.body, /\bborder-status-info-dot bg-status-info-bg\b/);

    const cardUnchecked = render(ChoiceInput, {
      props: {
        layout: "card",
        name: "mode",
        value: "par",
        checked: false,
        children: labelText("Parallel"),
      },
    });
    assert.match(cardUnchecked.body, /\bhas-\[:enabled\]:hover:border-fg-secondary\b/);
    assert.match(cardUnchecked.body, /\bhas-\[:enabled\]:hover:bg-surface-subtle\b/);

    const checkbox = render(CheckboxInput, {
      props: {
        id: "dry-run",
        label: "Dry run",
        description: "Validate without queuing",
      },
    });
    assert.match(checkbox.body, /\bhas-\[:disabled\]:cursor-not-allowed\b/);
    assert.match(checkbox.body, /<label[^>]*items-start[^>]*min-h-11 sm:min-h-9/);
    assert.match(findControl(checkbox.body, "input", "dry-run"), /mt-0\.5/);
    assert.match(checkbox.body, /\bhas-\[:disabled\]:opacity-60\b/);
    assert.match(checkbox.body, /\bhas-\[:enabled\]:hover:border-border-default\b/);
    assert.doesNotMatch(checkbox.body, /focus:ring-2/);

    const checkboxDisabled = render(CheckboxInput, {
      props: {
        id: "dry-run-disabled",
        label: "Dry run",
        description: "   ",
        disabled: true,
      },
    });
    const disabledCheckboxInput = findControl(checkboxDisabled.body, "input", "dry-run-disabled");
    assert.match(checkboxDisabled.body, /<label[^>]*items-center[^>]*min-h-11 sm:min-h-9/);
    assert.doesNotMatch(disabledCheckboxInput, /mt-0\.5/);
    assert.match(disabledCheckboxInput, /\bdisabled\b/);
    assert.doesNotMatch(disabledCheckboxInput, /\bdisabled:opacity-60\b/);
    assert.doesNotMatch(checkboxDisabled.body, /\btext-fg-secondary\b/);

    const appCss = readFileSync("src/app.css", "utf8");
    const focusRingUtility = appCss.match(/@utility focus-ring \{[\s\S]*?\n\}/);
    assert.ok(focusRingUtility, "expected @utility focus-ring in src/app.css");
    assert.match(focusRingUtility[0], /box-shadow: 0 0 0 2px var\(--color-canvas\)/);
    assert.match(
      focusRingUtility[0],
      /@media \(forced-colors: active\) \{[\s\S]*outline: 2px solid Highlight/,
    );
    assert.match(appCss, /:focus-visible \{\s*@apply focus-ring;\s*\}/);
  });

  it("rejects illegal FormField, ChoiceInput, and CheckboxInput prop invariants", () => {
    const child = () => createRawSnippet(() => ({ render: () => '<input id="f-1" />' }));
    /** @param {string} text */
    const labelText = (text) => createRawSnippet(() => ({ render: () => `<span>${text}</span>` }));

    for (const badDensity of ["lg", "toString", ""]) {
      assert.throws(
        () =>
          render(FormField, {
            props: { for: "f-1", label: "Method", density: badDensity, children: child() },
          }).body,
        /unknown FormControlSize/,
      );
    }
    for (const badFor of ["", "   ", null]) {
      assert.throws(
        () =>
          render(FormField, {
            props: { for: badFor, label: "Method", children: child() },
          }).body,
        /FormField for must be non-empty/,
      );
    }
    for (const badLabel of ["", "   ", null]) {
      assert.throws(
        () =>
          render(FormField, {
            props: { for: "f-1", label: badLabel, children: child() },
          }).body,
        /FormField label/,
      );
    }
    assert.throws(
      () =>
        render(FormField, {
          props: { for: "f-1", label: "Method", class: null, children: child() },
        }).body,
      /FormField class must be a string/,
    );

    assert.throws(
      () =>
        render(ChoiceInput, {
          props: { name: "mode", layout: "pill", tone: "info", children: labelText("X") },
        }).body,
      /ChoiceInput tone is only allowed when layout is "card"/,
    );
    assert.throws(
      () =>
        render(ChoiceInput, {
          props: { name: "mode", layout: "grid", children: labelText("X") },
        }).body,
      /unexpected ChoiceInputLayout: grid/,
    );
    assert.throws(
      () =>
        render(ChoiceInput, {
          props: { name: "mode", layout: "card", tone: "danger", children: labelText("X") },
        }).body,
      /unexpected ChoiceInputTone: danger/,
    );
    assert.throws(
      () =>
        render(ChoiceInput, {
          props: { name: "mode", type: "text", children: labelText("X") },
        }).body,
      /unexpected ChoiceInputType: text/,
    );
    for (const badName of ["", "   ", null]) {
      assert.throws(
        () =>
          render(ChoiceInput, {
            props: { name: badName, children: labelText("X") },
          }).body,
        /ChoiceInput name must be non-empty/,
      );
    }

    for (const badId of ["", "   ", null]) {
      assert.throws(
        () => render(CheckboxInput, { props: { id: badId, label: "Dry run" } }).body,
        /CheckboxInput id must be non-empty/,
      );
    }
    for (const badLabel of ["", "   ", null]) {
      assert.throws(
        () => render(CheckboxInput, { props: { label: badLabel } }).body,
        /CheckboxInput label must be non-empty/,
      );
    }
    assert.throws(
      () => render(CheckboxInput, { props: { label: "Dry run", class: null } }).body,
      /CheckboxInput class must be a string/,
    );

    const invalidCheckbox = render(CheckboxInput, {
      props: { id: "chk-err", label: "Run failed", "aria-invalid": "true" },
    });
    assert.match(
      invalidCheckbox.body,
      /has-\[input\[aria-invalid=true\]\]:border-status-error-dot/,
    );
    assert.match(findControl(invalidCheckbox.body, "input", "chk-err"), /aria-invalid="true"/);

    const invalidText = render(TextInput, {
      props: { id: "txt-err", "aria-invalid": "true" },
    });
    const invalidTextTag = findControl(invalidText.body, "input", "txt-err");
    assert.match(invalidTextTag, /aria-\[invalid=true\]:border-status-error-dot/);
    assert.match(invalidTextTag, /aria-\[invalid=true\]:focus:border-status-error-dot/);
  });

  it("joins ARIA IDs with bounds and rejects malformed or duplicate tokens", async () => {
    const { focusElementById, joinAriaIds } = await vite.ssrLoadModule(
      "/src/lib/components/ui/form-control.ts",
    );

    assert.equal(joinAriaIds(), undefined);
    assert.equal(joinAriaIds(false, null, undefined, ""), undefined);
    assert.equal(joinAriaIds("field-error", false, "field-hint"), "field-error field-hint");

    assert.throws(() => joinAriaIds("   "), /must not contain whitespace/);
    assert.throws(() => joinAriaIds("a b"), /must not contain whitespace/);
    assert.throws(() => joinAriaIds("dup", "dup"), /received duplicate id dup/);
    assert.throws(
      () => joinAriaIds(/** @type {any} */ (true)),
      /must be a string, false, null, or undefined/,
    );
    assert.throws(
      () => joinAriaIds(...Array.from({ length: 17 }, (_, i) => `id-${i}`)),
      /exceeding 16/,
    );

    assert.equal(focusElementById("nonexistent-id"), false);
    assert.throws(
      () => focusElementById("bad id"),
      /elementId must be non-empty without whitespace/,
    );

    const originalDocument = globalThis.document;
    const originalHTMLElement = globalThis.HTMLElement;
    try {
      class FakeElement {
        /** @param {boolean} disabled @param {boolean} matchesDisabled */
        constructor(disabled, matchesDisabled = false) {
          this.disabled = disabled;
          this.matchesDisabled = matchesDisabled;
          /** @type {Array<FocusOptions | undefined>} */
          this.focusCalls = [];
        }
        /** @param {string} selector */
        matches(selector) {
          return selector === ":disabled" && this.matchesDisabled;
        }
        /** @param {FocusOptions} [options] */
        focus(options) {
          this.focusCalls.push(options);
        }
      }
      const enabledEl = new FakeElement(false);
      const disabledPropEl = new FakeElement(true);
      const disabledFieldsetEl = new FakeElement(false, true);
      /** @type {Record<string, FakeElement>} */
      const elements = {
        enabled: enabledEl,
        "disabled-prop": disabledPropEl,
        "disabled-fieldset": disabledFieldsetEl,
      };
      globalThis.HTMLElement = /** @type {any} */ (FakeElement);
      globalThis.document = /** @type {any} */ ({
        /** @param {string} id */
        getElementById: (id) => elements[id] ?? null,
      });

      assert.equal(focusElementById("enabled"), true);
      assert.deepEqual(enabledEl.focusCalls, [undefined]);
      assert.equal(focusElementById("enabled", { preventScroll: true }), true);
      assert.deepEqual(enabledEl.focusCalls, [undefined, { preventScroll: true }]);
      assert.equal(focusElementById("disabled-prop"), false);
      assert.deepEqual(disabledPropEl.focusCalls, []);
      assert.equal(focusElementById("disabled-fieldset"), false);
      assert.deepEqual(disabledFieldsetEl.focusCalls, []);
      assert.equal(focusElementById("missing"), false);
    } finally {
      globalThis.document = originalDocument;
      globalThis.HTMLElement = originalHTMLElement;
    }
  });
});
