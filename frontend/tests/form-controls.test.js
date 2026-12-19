import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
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
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  loginPage = (await vite.ssrLoadModule("/src/routes/login/+page.svelte")).default;
  passwordPage = (await vite.ssrLoadModule("/src/routes/admin/password/+page.svelte")).default;
  totpPage = (await vite.ssrLoadModule("/src/routes/admin/totp/+page.svelte")).default;
  passkeysPage = (await vite.ssrLoadModule("/src/routes/admin/passkeys/+page.svelte")).default;
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

/** @param {string} body @param {"input" | "select"} tag @param {string} id */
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

  it("renders the input default until a value is supplied", async () => {
    const { default: TextInput } = await vite.ssrLoadModule(
      "/src/lib/components/ui/TextInput.svelte",
    );
    const props = { id: "branch", defaultValue: "main" };
    const initial = render(TextInput, { props });
    assert.match(findControl(initial.body, "input", "branch"), /value="main"/);
    const edited = render(TextInput, { props: { ...props, value: "" } });
    assert.match(findControl(edited.body, "input", "branch"), /value=""/);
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
    assert.match(body, /<label for="run-branch-1"/);
    const branch = findControl(body, "input", "run-branch-1");
    assert.match(branch, /name="branch"/);
    assert.match(branch, /value="main"/);
    assert.match(branch, /font-mono/);
    assert.match(body, /<label for="run-sha-1"/);
    const sha = findControl(body, "input", "run-sha-1");
    assert.match(sha, /name="sha"/);
    assert.match(sha, /pattern="\[0-9a-fA-F\]\{40\}"/);
    assert.match(body, /<label for="project-slug"/);
    assert.match(findControl(body, "input", "project-slug"), /name="slug"/);
    assert.match(body, /<label for="project-owner"/);
    assert.match(body, /<label for="project-repo"/);
    assert.match(body, /<label for="project-repo-id"/);
    assert.match(body, /<label for="project-installation-id"/);
  });
});
