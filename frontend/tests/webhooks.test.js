import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {Record<string, any>} */
let webhooks;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {import("svelte").Component<any>} */
let AdminLayout;
/** @type {import("svelte").Component<any>} */
let AdminWebhooksPage;
/** @type {import("svelte").Component<any>} */
let WebhookDeliveryTable;

before(async () => {
  vite = await createServer({
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
  });
  webhooks = await vite.ssrLoadModule("/src/lib/webhooks.ts");
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  AdminLayout = (await vite.ssrLoadModule("/src/routes/admin/+layout.svelte")).default;
  AdminWebhooksPage = (await vite.ssrLoadModule("/src/routes/admin/webhooks/+page.svelte")).default;
  WebhookDeliveryTable = (
    await vite.ssrLoadModule("/src/lib/components/WebhookDeliveryTable.svelte")
  ).default;
});

after(async () => {
  await vite?.close();
});

describe("webhook delivery helpers", () => {
  it("parses valid status filters and ignores invalid values", () => {
    assert.equal(webhooks.parseWebhookStatusFilter("accepted"), "accepted");
    assert.equal(webhooks.parseWebhookStatusFilter(" INVALID_SIGNATURE "), "invalid_signature");
    assert.equal(webhooks.parseWebhookStatusFilter("bogus"), null);
    assert.equal(webhooks.parseWebhookStatusFilter(""), null);
    assert.equal(webhooks.parseWebhookStatusFilter(null), null);
  });

  it("parses event filters within bounds", () => {
    assert.equal(webhooks.parseWebhookEventFilter(" push "), "push");
    assert.equal(webhooks.parseWebhookEventFilter("pull_request"), "pull_request");
    assert.equal(webhooks.parseWebhookEventFilter("   "), null);
    assert.equal(webhooks.parseWebhookEventFilter("x".repeat(65)), null);
  });

  it("keeps the active filters in page links and bounds the cursor", () => {
    assert.equal(webhooks.parseWebhookCursor(" replay-1 "), "replay-1");
    assert.equal(webhooks.parseWebhookCursor(""), null);
    assert.equal(webhooks.parseWebhookCursor("x".repeat(129)), null);
    assert.equal(
      webhooks.webhookPageHref("/admin/webhooks", {
        status: "rejected",
        event: "push",
        before: "a&b",
      }),
      "/admin/webhooks?status=rejected&event=push&before=a%26b",
    );
    assert.equal(
      webhooks.webhookPageHref("/admin/webhooks", { status: null, event: null, before: null }),
      "/admin/webhooks",
    );
  });

  it("maps every webhook delivery status to a badge label and tone", () => {
    assert.deepEqual(webhooks.webhookStatusMeta("accepted"), { label: "accepted", tone: "ok" });
    assert.deepEqual(webhooks.webhookStatusMeta("deduplicated"), {
      label: "deduplicated",
      tone: "info",
    });
    assert.deepEqual(webhooks.webhookStatusMeta("duplicate"), {
      label: "duplicate",
      tone: "neutral",
    });
    assert.deepEqual(webhooks.webhookStatusMeta("ignored"), {
      label: "ignored",
      tone: "warning",
    });
    assert.deepEqual(webhooks.webhookStatusMeta("rejected"), {
      label: "rejected",
      tone: "error",
    });
    assert.deepEqual(webhooks.webhookStatusMeta("bad_request"), {
      label: "bad request",
      tone: "error",
    });
    assert.deepEqual(webhooks.webhookStatusMeta("invalid_signature"), {
      label: "invalid signature",
      tone: "error",
    });
  });

  it("pretty-prints valid JSON payloads and falls back safely for malformed bodies", () => {
    assert.equal(webhooks.formatWebhookPayload(null), null);
    assert.equal(
      webhooks.formatWebhookPayload('{"ref":"refs/heads/main"}'),
      '{\n  "ref": "refs/heads/main"\n}',
    );
    assert.equal(webhooks.formatWebhookPayload("{not-json"), "{not-json");
  });

  it("formats payload sizes and computes replay disabled reasons", () => {
    assert.equal(webhooks.formatPayloadBytes(null), "—");
    assert.equal(webhooks.formatPayloadBytes(512), "512 B");
    assert.equal(webhooks.formatPayloadBytes(2048), "2.0 KiB");
    assert.equal(webhooks.formatPayloadBytes(1024 * 1024), "1.00 MiB");

    const base = {
      deliveryId: "d-1",
      eventName: "push",
      receivedAt: null,
      status: "accepted",
      reason: null,
      httpStatus: 202,
      projectId: "1",
      githubRepoId: "100",
      action: null,
      refName: "refs/heads/main",
      headSha: "abcdef1234567890",
      actor: "lorenzolfm",
      runId: "10",
      deduplicatedRunId: null,
      jobId: "20",
      replayedFromDeliveryId: null,
      payloadAvailable: true,
      payloadExpired: false,
      payloadBytes: 120,
      payloadExpiresAt: null,
    };

    assert.equal(webhooks.replayDisabledReason(base), null);
    assert.match(
      webhooks.replayDisabledReason({
        ...base,
        status: "invalid_signature",
        payloadAvailable: false,
      }),
      /Unverified payloads are never stored/,
    );
    assert.match(
      webhooks.replayDisabledReason({ ...base, payloadAvailable: false, payloadExpired: true }),
      /expired/,
    );
    assert.equal(webhooks.shortSha(base.headSha), "abcdef12");
  });
});

describe("webhook admin shell and delivery table", () => {
  const sampleDelivery = {
    deliveryId: "del_9f4a2c18",
    eventName: "push",
    receivedAt: "2026-12-19T18:42:10Z",
    status: "accepted",
    reason: null,
    httpStatus: 202,
    projectId: "1",
    githubRepoId: "100",
    action: null,
    refName: "refs/heads/main",
    headSha: "c53ca1459876543210fedcba0987654321abcdef",
    actor: "octocat",
    runId: "1042",
    deduplicatedRunId: null,
    jobId: null,
    replayedFromDeliveryId: null,
    payloadAvailable: true,
    payloadExpired: false,
    payloadBytes: 256,
    payloadExpiresAt: "2026-12-26T18:42:10Z",
  };

  it("renders one PageHeader and one AdminSubNav on /admin/webhooks", () => {
    const pageHtml = render(AdminWebhooksPage, {
      props: {
        data: {
          deliveriesState: { kind: "loaded", deliveries: [], nextBeforeDeliveryId: null },
          selectedStatus: null,
          selectedEvent: null,
          beforeDeliveryId: null,
        },
        form: null,
      },
    }).body;

    const children = createRawSnippet(() => ({ render: () => `<div>${pageHtml}</div>` }));
    const { body } = render(AdminLayout, {
      props: {
        data: { admin: { status: "authenticated" } },
        children,
      },
      context: new Map([["__request__", { page: { route: { id: "/admin/webhooks" } } }]]),
    });

    assert.equal((body.match(/<h1\b/g) ?? []).length, 1);
    assert.equal((body.match(/\bid="page-title"/g) ?? []).length, 1);
    assert.equal((body.match(/aria-label="Admin sections"/g) ?? []).length, 1);
    assert.match(body, /Unverified request bodies are never persisted\./);
  });

  it("renders single-layer padding, elevated payload, Hide payload, and secondary Replay", () => {
    const emptyHtml = render(WebhookDeliveryTable, {
      props: {
        mode: "unmatched",
        basePath: "/admin/webhooks",
        deliveriesState: { kind: "loaded", deliveries: [], nextBeforeDeliveryId: null },
        selectedStatus: null,
        selectedEvent: null,
        beforeDeliveryId: null,
        form: null,
      },
    }).body;

    assert.match(emptyHtml, /px-5 py-4 sm:px-6 sm:py-5/);
    assert.match(emptyHtml, /px-7 py-8 sm:px-9 sm:py-9/);
    assert.doesNotMatch(emptyHtml, /\bp-4\b/);
    assert.doesNotMatch(emptyHtml, /\bp-8\b/);

    const inspectedHtml = render(WebhookDeliveryTable, {
      props: {
        mode: "project",
        basePath: "/projects/demo/webhooks",
        deliveriesState: {
          kind: "loaded",
          deliveries: [sampleDelivery],
          nextBeforeDeliveryId: null,
        },
        selectedStatus: null,
        selectedEvent: null,
        beforeDeliveryId: null,
        form: {
          intent: "inspect",
          inspected: {
            delivery: sampleDelivery,
            payloadJson: '{"ref":"refs/heads/main"}',
          },
        },
      },
    }).body;

    assert.doesNotMatch(inspectedHtml, /\bp-4\b/);
    assert.doesNotMatch(inspectedHtml, /bg-surface-card/);
    assert.match(inspectedHtml, /<pre[^>]*bg-surface-elevated/);
    assert.match(inspectedHtml, /Refresh payload/);
    assert.match(inspectedHtml, /Hide payload/);
    assert.match(inspectedHtml, /Copy ID/);
    assert.match(inspectedHtml, /Copy JSON/);
    assert.doesNotMatch(inspectedHtml, /action="\?\/replay"/);
    const replayButtonPattern = new RegExp(
      `<button[^>]*type="button"[^>]*id="replay-webhook-del_9f4a2c18"` +
        `[^>]*bg-surface-subtle[^>]*>(?:<!---->|\\s)*Replay(?:<!---->|\\s)*</button>`,
    );
    assert.match(inspectedHtml, replayButtonPattern);
  });
});
