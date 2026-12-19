import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {Record<string, any>} */
let webhooks;

before(async () => {
  vite = await createServer({
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
  });
  webhooks = await vite.ssrLoadModule("/src/lib/webhooks.ts");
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
