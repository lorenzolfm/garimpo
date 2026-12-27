import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let StepUpModal;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  StepUpModal = (await vite.ssrLoadModule("/src/lib/components/StepUpModal.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("StepUpModal layout and reflow", () => {
  it("caps dialog height with pinned header, scrollable body, and pinned footer", () => {
    const { body } = render(StepUpModal, {
      props: {
        open: true,
        title: "Confirm Permission Revocation for Production Infrastructure Administrators",
        description:
          "Verify your identity to revoke this active permission immediately across all nodes.",
        summaryItems: [
          {
            label: "Target Admin",
            value: "0195c4e2-7b1a-7d3e-9f20-4c8b1a92e601",
            mono: true,
          },
          { label: "Permission", value: "Toggle background crons" },
          {
            label: "Expiry",
            value: "7d",
            timestamp: "2026-12-20T07:00:00.000Z",
          },
        ],
        confirmLabel: "Revoke permission",
        confirmTone: "danger",
        passkeyEnrollment: "registered",
        totpEnabled: true,
        initialMethod: "password",
        onConfirm: async () => {},
        onClose: () => {},
      },
    });

    const backdropMatch = body.match(/<div[^>]*role="presentation"[^>]*>/);
    assert.ok(backdropMatch, "renders centered backdrop");
    assert.match(backdropMatch[0], /\bp-4\b/);

    const dialogMatch = body.match(/<div[^>]*role="dialog"[^>]*>/);
    assert.ok(dialogMatch, "renders dialog container");
    assert.match(dialogMatch[0], /\bflex\b/);
    assert.match(dialogMatch[0], /\bmax-h-\[calc\(100dvh-2rem\)\]/);
    assert.match(dialogMatch[0], /\bflex-col\b/);
    assert.match(dialogMatch[0], /\boverflow-hidden\b/);
    assert.doesNotMatch(dialogMatch[0], /\bp-6\b/);

    const headerMatch = body.match(
      /<div[^>]*class="[^"]*border-b border-border-subtle[^"]*"[^>]*>([\s\S]*?)<form\b/,
    );
    assert.ok(headerMatch, "renders header before form");
    assert.match(headerMatch[0], /\bshrink-0\b/);
    assert.match(headerMatch[0], /\bpx-6\b/);
    assert.match(headerMatch[0], /\bpt-5\b/);
    assert.match(headerMatch[0], /\bpb-4\b/);
    assert.match(headerMatch[1], /<div class="min-w-0">\s*<h2\b/);
    assert.match(
      headerMatch[1],
      /<button[^>]*\bshrink-0\b[^>]*>(?:<!--.*?-->|\s)*Close(?:<!--.*?-->|\s)*<\/button>/,
    );

    const formMatch = body.match(/<form[^>]*class="([^"]*)"[^>]*>([\s\S]*?)<\/form>/);
    assert.ok(formMatch, "renders form inside dialog");
    assert.match(formMatch[1], /\bflex\b/);
    assert.match(formMatch[1], /\bmin-h-0\b/);
    assert.match(formMatch[1], /\bflex-1\b/);
    assert.match(formMatch[1], /\bflex-col\b/);

    const formInner = formMatch[2];
    const scrollAndFooterRe = new RegExp(
      '<div[^>]*class="([^"]*overflow-y-auto[^"]*)"[^>]*>([\\s\\S]*?)' +
        '<div[^>]*class="([^"]*border-t border-border-subtle[^"]*)"[^>]*>([\\s\\S]*)$',
    );
    const scrollBodyMatch = formInner.match(scrollAndFooterRe);
    assert.ok(scrollBodyMatch, "renders scrollable body followed by pinned footer inside form");

    const [, scrollClasses, scrollContent, footerClasses, footerContent] = scrollBodyMatch;
    assert.match(scrollClasses, /\bmin-h-0\b/);
    assert.match(scrollClasses, /\bflex-1\b/);
    assert.match(scrollClasses, /\bspace-y-4\b/);
    assert.match(scrollClasses, /\boverflow-y-auto\b/);
    assert.match(scrollClasses, /\bpx-6\b/);
    assert.match(scrollClasses, /\bpy-4\b/);

    assert.match(scrollContent, /<dl\b/);
    assert.match(scrollContent, /\bbreak-all\b/);
    assert.match(scrollContent, /0195c4e2-7b1a-7d3e-9f20-4c8b1a92e601/);
    assert.match(scrollContent, /Toggle background crons/);
    assert.match(scrollContent, /Step-Up Verification/);
    assert.match(scrollContent, /Current Password/);
    assert.match(scrollContent, /Second Factor/);
    assert.match(scrollContent, /6-Digit TOTP Code/);

    assert.match(footerClasses, /\bflex\b/);
    assert.match(footerClasses, /\bshrink-0\b/);
    assert.match(footerClasses, /\bjustify-end\b/);
    assert.match(footerClasses, /\bbg-surface-subtle\/60\b/);
    assert.match(footerClasses, /\bpx-6\b/);
    assert.match(footerClasses, /\bpy-4\b/);
    assert.match(footerContent, /Cancel/);
    assert.match(footerContent, /Revoke permission/);
  });

  it("renders nothing when closed", () => {
    const { body } = render(StepUpModal, {
      props: {
        open: false,
        title: "Confirm Permission Revocation",
        confirmLabel: "Revoke permission",
        passkeyEnrollment: "registered",
        totpEnabled: true,
        onConfirm: async () => {},
        onClose: () => {},
      },
    });
    assert.doesNotMatch(body, /role="dialog"/);
  });
});
