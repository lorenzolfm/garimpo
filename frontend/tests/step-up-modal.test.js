import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let StepUpModal;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  StepUpModal = (await vite.ssrLoadModule("/src/lib/components/StepUpModal.svelte")).default;
});

after(async () => {
  if (vite) {
    await vite.close();
  }
});

const BUTTONS_MAX = 16;

/**
 * Parse a whitespace-separated HTML class attribute into an exact token set.
 * @param {string} classAttribute
 * @param {string} label
 * @returns {Set<string>}
 */
function parseClassTokens(classAttribute, label) {
  assert.equal(typeof classAttribute, "string", `${label}: classAttribute must be a string`);
  assert.ok(label.trim().length > 0, "label must be non-empty");
  const tokens = new Set(classAttribute.trim().split(/\s+/).filter(Boolean));
  assert.ok(tokens.size > 0, `${label}: expected at least one CSS class token`);
  return tokens;
}

/**
 * Extract the exact CSS class token set from a single HTML opening tag.
 * @param {string} openingTag
 * @param {string} label
 * @returns {Set<string>}
 */
function extractTagClasses(openingTag, label) {
  assert.ok(
    openingTag.startsWith("<") && openingTag.endsWith(">"),
    `${label}: expected a single HTML opening tag`,
  );
  const classMatch = openingTag.match(/\bclass="([^"]*)"/);
  assert.ok(classMatch !== null, `${label}: missing class attribute on ${openingTag}`);
  return parseClassTokens(classMatch[1], label);
}

/**
 * Assert that every expected CSS class appears as an exact token.
 * @param {Set<string>} tokens
 * @param {readonly string[]} expectedClasses
 * @param {string} label
 */
function assertHasClasses(tokens, expectedClasses, label) {
  assert.ok(tokens instanceof Set, `${label}: tokens must be a Set`);
  assert.ok(expectedClasses.length > 0, `${label}: expectedClasses must be non-empty`);
  for (const className of expectedClasses) {
    assert.ok(
      tokens.has(className),
      `${label}: missing exact class "${className}" in [${[...tokens].join(" ")}]`,
    );
  }
}

/**
 * Assert that none of the forbidden CSS classes appear as exact tokens.
 * @param {Set<string>} tokens
 * @param {readonly string[]} forbiddenClasses
 * @param {string} label
 */
function assertLacksClasses(tokens, forbiddenClasses, label) {
  assert.ok(tokens instanceof Set, `${label}: tokens must be a Set`);
  assert.ok(forbiddenClasses.length > 0, `${label}: forbiddenClasses must be non-empty`);
  for (const className of forbiddenClasses) {
    assert.ok(
      !tokens.has(className),
      `${label}: unexpected class "${className}" in [${[...tokens].join(" ")}]`,
    );
  }
}

/**
 * Find the single `<button>` element in `html` whose visible text matches `expectedText`
 * and return its opening tag.
 * @param {string} html
 * @param {string} expectedText
 * @param {string} label
 * @returns {string}
 */
function findSingleButtonOpenTag(html, expectedText, label) {
  assert.ok(html.length > 0, `${label}: html must be non-empty`);
  assert.ok(expectedText.trim().length > 0, `${label}: expectedText must be non-empty`);

  const matches = [...html.matchAll(/(<button\b[^>]*>)([\s\S]*?)<\/button>/g)];
  assert.ok(
    matches.length <= BUTTONS_MAX,
    `${label}: button count ${matches.length} exceeded ${BUTTONS_MAX}`,
  );

  const matchingTags = matches
    .filter(([, , innerHtml]) => {
      const visibleText = innerHtml
        .replace(/<!--[\s\S]*?-->/g, "")
        .replace(/<[^>]+>/g, "")
        .replace(/\s+/g, " ")
        .trim();
      return visibleText === expectedText;
    })
    .map(([, openTag]) => openTag);

  assert.equal(
    matchingTags.length,
    1,
    `${label}: expected 1 button with text "${expectedText}", found ${matchingTags.length}`,
  );
  return matchingTags[0];
}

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
    assert.ok(backdropMatch !== null, "renders centered backdrop");
    assertHasClasses(
      extractTagClasses(backdropMatch[0], "backdrop"),
      ["fixed", "inset-0", "flex", "items-center", "justify-center", "p-4"],
      "backdrop",
    );

    const dialogMatch = body.match(/<div[^>]*role="dialog"[^>]*>/);
    assert.ok(dialogMatch !== null, "renders dialog container");
    const dialogClasses = extractTagClasses(dialogMatch[0], "dialog");
    assertHasClasses(
      dialogClasses,
      [
        "surface-card",
        "flex",
        "max-h-[calc(100dvh-2rem)]",
        "w-full",
        "max-w-md",
        "flex-col",
        "overflow-hidden",
      ],
      "dialog",
    );
    assertLacksClasses(dialogClasses, ["p-6"], "dialog");

    const headerRegex = new RegExp(
      '(<div[^>]*class="[^"]*border-b border-border-subtle[^"]*"[^>]*>)' +
        '([\\s\\S]*?)<div[^>]*class="[^"]*overflow-y-auto[^"]*"[^>]*>',
    );
    const headerMatch = body.match(headerRegex);
    assert.ok(headerMatch !== null, "renders header before scrollable body");
    const [, headerOpenTag, headerInner] = headerMatch;
    assertHasClasses(
      extractTagClasses(headerOpenTag, "header"),
      [
        "flex",
        "shrink-0",
        "items-start",
        "justify-between",
        "border-b",
        "border-border-subtle",
        "px-6",
        "pt-5",
        "pb-4",
      ],
      "header",
    );
    assert.match(headerInner, /<div class="min-w-0">\s*<h2\b/);

    const closeButtonOpenTag = findSingleButtonOpenTag(headerInner, "×", "header");
    assert.match(closeButtonOpenTag, /\btype="button"/);
    assert.match(closeButtonOpenTag, /\baria-label="Close modal"/);
    assertHasClasses(
      extractTagClasses(closeButtonOpenTag, "close button"),
      ["min-h-11", "min-w-11", "shrink-0"],
      "close button",
    );
    assert.match(headerInner, /<span[^>]*aria-hidden="true"[^>]*>×<\/span>/);

    const scrollAndFooterPattern = new RegExp(
      '(<div[^>]*class="[^"]*overflow-y-auto[^"]*"[^>]*>)([\\s\\S]*?)' +
        '(<div[^>]*class="[^"]*border-t border-border-subtle[^"]*"[^>]*>)([\\s\\S]*)$',
    );
    const scrollBodyMatch = body.match(scrollAndFooterPattern);
    assert.ok(scrollBodyMatch !== null, "renders scrollable body followed by pinned split footer");

    const [, scrollOpenTag, scrollContent, footerOpenTag, footerContent] = scrollBodyMatch;
    assertHasClasses(
      extractTagClasses(scrollOpenTag, "scroll body"),
      ["min-h-0", "flex-1", "overflow-y-auto", "px-6", "py-4"],
      "scroll body",
    );

    const formMatch = scrollContent.match(/(<form[^>]*>)([\s\S]*?)<\/form>/);
    assert.ok(formMatch !== null, "renders form inside scrollable body");
    const [, formOpenTag] = formMatch;
    const formIdMatch = formOpenTag.match(/\bid="([^"]+)"/);
    assert.ok(formIdMatch !== null, "form has an id for footer submit association");

    assert.match(scrollContent, /<dl\b/);
    assert.match(scrollContent, /\bbreak-all\b/);
    assert.match(scrollContent, /0195c4e2-7b1a-7d3e-9f20-4c8b1a92e601/);
    assert.match(scrollContent, /Toggle background crons/);
    assert.match(scrollContent, /Step-Up Verification/);
    assert.match(scrollContent, /Current Password/);
    assert.match(scrollContent, /Second Factor/);
    assert.match(scrollContent, /6-Digit TOTP Code/);

    assertHasClasses(
      extractTagClasses(footerOpenTag, "footer"),
      [
        "flex",
        "shrink-0",
        "items-center",
        "justify-between",
        "border-t",
        "border-border-subtle",
        "bg-surface-subtle/60",
        "px-6",
        "py-4",
      ],
      "footer",
    );

    const cancelButtonOpenTag = findSingleButtonOpenTag(footerContent, "Cancel", "footer");
    assert.match(cancelButtonOpenTag, /\btype="button"/);
    assertHasClasses(
      extractTagClasses(cancelButtonOpenTag, "cancel button"),
      ["min-h-11"],
      "cancel button",
    );

    const confirmButtonOpenTag = findSingleButtonOpenTag(
      footerContent,
      "Revoke permission",
      "footer",
    );
    assert.match(confirmButtonOpenTag, /\btype="submit"/);
    assert.match(confirmButtonOpenTag, new RegExp(`\\bform="${formIdMatch[1]}"`));
    assertHasClasses(
      extractTagClasses(confirmButtonOpenTag, "confirm button"),
      ["min-h-11"],
      "confirm button",
    );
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
    assert.doesNotMatch(body, /role="presentation"/);
    assert.doesNotMatch(body, /role="dialog"/);
    assert.doesNotMatch(body, /<form\b/);
  });
});
