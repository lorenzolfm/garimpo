import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {Record<string, any>} */
let webhooks;
/** @type {typeof import("../src/lib/server/webhooks")} */
let serverWebhooks;
/** @type {typeof import("../src/lib/server/grpc")} */
let grpc;
/** @type {typeof import("../src/routes/admin/webhooks/+page.server")} */
let adminWebhooksRoute;
/** @type {typeof import("../src/routes/projects/[slug]/webhooks/+page.server")} */
let projectWebhooksRoute;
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
/** @type {typeof import("../src/lib/components/WebhookDeliveryTable.svelte")} */
let webhookDeliveryTableModule;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  webhooks = await vite.ssrLoadModule("/src/lib/webhooks.ts");
  serverWebhooks = /** @type {typeof serverWebhooks} */ (
    await vite.ssrLoadModule("/src/lib/server/webhooks.ts")
  );
  grpc = /** @type {typeof grpc} */ (await vite.ssrLoadModule("/src/lib/server/grpc.ts"));
  adminWebhooksRoute = /** @type {typeof adminWebhooksRoute} */ (
    await vite.ssrLoadModule("/src/routes/admin/webhooks/+page.server.ts")
  );
  projectWebhooksRoute = /** @type {typeof projectWebhooksRoute} */ (
    await vite.ssrLoadModule("/src/routes/projects/[slug]/webhooks/+page.server.ts")
  );
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  AdminLayout = (await vite.ssrLoadModule("/src/routes/admin/+layout.svelte")).default;
  AdminWebhooksPage = (await vite.ssrLoadModule("/src/routes/admin/webhooks/+page.svelte")).default;
  webhookDeliveryTableModule = /** @type {typeof webhookDeliveryTableModule} */ (
    await vite.ssrLoadModule("/src/lib/components/WebhookDeliveryTable.svelte")
  );
  WebhookDeliveryTable = webhookDeliveryTableModule.default;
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

  it("resolves webhook event options without duplicating presets", () => {
    assert.deepEqual(webhooks.resolveWebhookEventOptions(null), webhooks.WEBHOOK_EVENT_OPTIONS);
    assert.deepEqual(webhooks.resolveWebhookEventOptions("push"), webhooks.WEBHOOK_EVENT_OPTIONS);
    assert.deepEqual(webhooks.resolveWebhookEventOptions("workflow_run"), [
      ...webhooks.WEBHOOK_EVENT_OPTIONS,
      "workflow_run",
    ]);
    assert.throws(() => webhooks.resolveWebhookEventOptions(" workflow_run "), /parsed filter/);
    assert.throws(() => webhooks.resolveWebhookEventOptions(""), /parsed filter/);
  });

  it("blocks inspection only when no payload is stored", () => {
    const stored = { status: "accepted", payloadAvailable: true, payloadExpired: false };
    assert.equal(webhooks.inspectDisabledReason(stored), null);
    assert.equal(
      webhooks.inspectDisabledReason({ ...stored, payloadAvailable: false, payloadExpired: true }),
      "Stored payload expired: the newest 500 are kept, for up to 7 days.",
    );
    assert.equal(
      webhooks.inspectDisabledReason({ ...stored, payloadAvailable: false }),
      webhooks.PAYLOAD_MISSING_REASON,
    );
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

  it("renders focusable payload region, disclosure attributes, and per-row aria-labels", () => {
    const secondDelivery = {
      ...sampleDelivery,
      deliveryId: "del_7b3e1a09",
      eventName: "pull_request",
      runId: null,
    };

    const html = render(WebhookDeliveryTable, {
      props: {
        mode: "project",
        basePath: "/projects/demo/webhooks",
        deliveriesState: {
          kind: "loaded",
          deliveries: [sampleDelivery, secondDelivery],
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

    const panelId = webhookDeliveryTableModule.payloadPanelId(sampleDelivery.deliveryId);
    const viewerId = webhookDeliveryTableModule.payloadViewerId(sampleDelivery.deliveryId);
    const hideId = webhookDeliveryTableModule.hidePayloadId(sampleDelivery.deliveryId);

    assert.match(html, new RegExp(`<div[^>]*id="${panelId}"`));
    assert.match(
      html,
      new RegExp(
        `<pre[^>]*id="${viewerId}"[^>]*tabindex="0"[^>]*role="region"` +
          `[^>]*aria-label="Raw webhook payload for delivery ${sampleDelivery.deliveryId}"`,
      ),
    );

    const inspectedInspectTag = html.match(
      new RegExp(`<button[^>]*id="inspect-webhook-${sampleDelivery.deliveryId}"[^>]*>`),
    )?.[0];
    assert.ok(inspectedInspectTag, "expected inspect button for inspected delivery");
    assert.match(inspectedInspectTag, /aria-expanded="true"/);
    assert.match(inspectedInspectTag, new RegExp(`aria-controls="${panelId}"`));
    assert.match(
      inspectedInspectTag,
      new RegExp(`aria-label="Refresh payload for delivery ${sampleDelivery.deliveryId}"`),
    );

    const uninspectedInspectTag = html.match(
      new RegExp(`<button[^>]*id="inspect-webhook-${secondDelivery.deliveryId}"[^>]*>`),
    )?.[0];
    assert.ok(uninspectedInspectTag, "expected inspect button for uninspected delivery");
    assert.match(uninspectedInspectTag, /aria-expanded="false"/);
    assert.doesNotMatch(uninspectedInspectTag, /\baria-controls=/);
    assert.match(
      uninspectedInspectTag,
      new RegExp(`aria-label="Inspect payload for delivery ${secondDelivery.deliveryId}"`),
    );

    const inspectedReplayTag = html.match(
      new RegExp(`<button[^>]*id="replay-webhook-${sampleDelivery.deliveryId}"[^>]*>`),
    )?.[0];
    assert.ok(inspectedReplayTag, "expected replay button for first delivery");
    assert.match(
      inspectedReplayTag,
      new RegExp(`aria-label="Replay delivery ${sampleDelivery.deliveryId}"`),
    );

    const secondReplayTag = html.match(
      new RegExp(`<button[^>]*id="replay-webhook-${secondDelivery.deliveryId}"[^>]*>`),
    )?.[0];
    assert.ok(secondReplayTag, "expected replay button for second delivery");
    assert.match(
      secondReplayTag,
      new RegExp(`aria-label="Replay delivery ${secondDelivery.deliveryId}"`),
    );

    const hideTag = html.match(new RegExp(`<button[^>]*id="${hideId}"[^>]*>`))?.[0];
    assert.ok(hideTag, "expected hide payload button for inspected delivery");
    assert.match(
      hideTag,
      new RegExp(`aria-label="Hide payload for delivery ${sampleDelivery.deliveryId}"`),
    );

    assert.match(
      html,
      new RegExp(`aria-label="Copy JSON payload for delivery ${sampleDelivery.deliveryId}"`),
    );

    const expiredDelivery = {
      ...sampleDelivery,
      deliveryId: "del_expired_1",
      payloadAvailable: false,
      payloadExpired: true,
    };
    const expiredHtml = render(WebhookDeliveryTable, {
      props: {
        mode: "project",
        basePath: "/projects/demo/webhooks",
        deliveriesState: {
          kind: "loaded",
          deliveries: [expiredDelivery],
          nextBeforeDeliveryId: null,
        },
        selectedStatus: null,
        selectedEvent: null,
        beforeDeliveryId: null,
        form: {
          intent: "inspect",
          inspected: {
            delivery: expiredDelivery,
            payloadJson: null,
          },
        },
      },
    }).body;

    assert.doesNotMatch(expiredHtml, /<pre\b/);
    assert.match(
      expiredHtml,
      new RegExp(
        `<button[^>]*id="${webhookDeliveryTableModule.hidePayloadId(expiredDelivery.deliveryId)}"` +
          `[^>]*aria-label="Hide payload for delivery ${expiredDelivery.deliveryId}"`,
      ),
    );
  });

  it("wraps long identifiers, preserves custom events, and disables missing inspect", () => {
    const unavailableDelivery = {
      ...sampleDelivery,
      deliveryId: "12345678-1234-5678-9abc-1234567890ab",
      replayedFromDeliveryId: "abcdef01-2345-6789-abcd-ef0123456789",
      refName: "refs/heads/feature/very-long-branch-name-that-must-wrap-on-mobile",
      reason: "Rejected because repository_identifier_without_spaces_exceeds_viewport",
      payloadAvailable: false,
      payloadExpired: true,
    };

    const html = render(WebhookDeliveryTable, {
      props: {
        mode: "project",
        basePath: "/projects/demo/webhooks",
        deliveriesState: {
          kind: "loaded",
          deliveries: [sampleDelivery, unavailableDelivery],
          nextBeforeDeliveryId: null,
        },
        selectedStatus: null,
        selectedEvent: "workflow_run",
        beforeDeliveryId: null,
        form: {
          intent: "replay",
          replayed: unavailableDelivery,
          replayedSourceId: "abcdef01-2345-6789-abcd-ef0123456789",
        },
      },
    }).body;

    assert.match(
      html,
      new RegExp(
        `<label[^>]*for="webhook-status-filter"[^>]*text-\\[11px\\]` +
          `[^>]*group-focus-within:text-fg-primary[^>]*>(?:<!--.*?-->|\\s)*Outcome`,
      ),
    );
    assert.match(
      html,
      new RegExp(
        `<label[^>]*for="webhook-event-filter"[^>]*text-\\[11px\\]` +
          `[^>]*group-focus-within:text-fg-primary[^>]*>(?:<!--.*?-->|\\s)*Event`,
      ),
    );

    const eventSelectMatch = html.match(
      /<select[^>]*id="webhook-event-filter"[^>]*>[\s\S]*?<\/select>/,
    );
    assert.ok(eventSelectMatch, "expected event filter select");
    assert.match(
      eventSelectMatch[0],
      /<option[^>]*value="workflow_run"[^>]*>workflow_run<\/option>/,
    );

    const presetHtml = render(WebhookDeliveryTable, {
      props: {
        mode: "project",
        basePath: "/projects/demo/webhooks",
        deliveriesState: { kind: "loaded", deliveries: [], nextBeforeDeliveryId: null },
        selectedStatus: null,
        selectedEvent: "push",
        beforeDeliveryId: null,
        form: null,
      },
    }).body;
    const presetEventSelect = presetHtml.match(
      /<select[^>]*id="webhook-event-filter"[^>]*>[\s\S]*?<\/select>/,
    )?.[0];
    assert.ok(presetEventSelect, "expected preset event filter select");
    assert.equal((presetEventSelect.match(/value="push"/g) ?? []).length, 1);

    assert.match(
      html,
      /<code[^>]*max-w-full[^>]*break-all[^>]*>abcdef01-2345-6789-abcd-ef0123456789<\/code>/,
    );
    assert.match(
      html,
      /<code[^>]*max-w-full[^>]*break-all[^>]*>12345678-1234-5678-9abc-1234567890ab<\/code>/,
    );
    assert.match(
      html,
      new RegExp(
        `<span[^>]*max-w-full[^>]*break-all[^>]*>\\s*` +
          `replayed from abcdef01-2345-6789-abcd-ef0123456789\\s*</span>`,
      ),
    );
    assert.match(
      html,
      new RegExp(
        `<span[^>]*inline-flex[^>]*max-w-full[^>]*flex-wrap[^>]*>\\s*` +
          `<span[^>]*break-all[^>]*>12345678-1234-5678-9abc-1234567890ab</span>`,
      ),
    );
    assert.match(
      html,
      new RegExp(
        `<span[^>]*max-w-full[^>]*break-all[^>]*>` +
          `refs/heads/feature/very-long-branch-name-that-must-wrap-on-mobile</span>`,
      ),
    );
    assert.match(
      html,
      new RegExp(
        `<p[^>]*break-words[^>]*>` +
          `Rejected because repository_identifier_without_spaces_exceeds_viewport</p>`,
      ),
    );

    const enabledInspectTag = html.match(
      new RegExp(`<button[^>]*id="inspect-webhook-${sampleDelivery.deliveryId}"[^>]*>`),
    )?.[0];
    assert.ok(enabledInspectTag, "expected inspect button for available payload");
    assert.doesNotMatch(enabledInspectTag, /\sdisabled(?=[\s=>])/);
    assert.match(enabledInspectTag, /title="Inspect stored webhook payload"/);

    const disabledInspectTag = html.match(
      new RegExp(`<button[^>]*id="inspect-webhook-${unavailableDelivery.deliveryId}"[^>]*>`),
    )?.[0];
    assert.ok(disabledInspectTag, "expected inspect button for unavailable payload");
    assert.match(disabledInspectTag, /\sdisabled(?=[\s=>])/);
    assert.match(
      disabledInspectTag,
      /title="Stored payload expired: the newest 500 are kept, for up to 7 days\."/,
    );
  });

  it("prioritizes replay confirmation over payload panel on Escape and manages focus", () => {
    const {
      shouldHandleWebhookEscapeKeydown,
      resolveEscapeAction,
      focusPayloadPanel,
      focusInspectTrigger,
      focusReplayCancel,
      focusReplayTrigger,
      payloadViewerId,
      hidePayloadId,
      inspectTriggerId,
      replayCancelId,
      replayTriggerId,
    } = webhookDeliveryTableModule;

    const plainEscape = {
      key: "Escape",
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      shiftKey: false,
      isComposing: false,
      defaultPrevented: false,
    };
    assert.equal(shouldHandleWebhookEscapeKeydown(plainEscape, false), true);
    assert.equal(shouldHandleWebhookEscapeKeydown(plainEscape, true), false);
    assert.equal(
      shouldHandleWebhookEscapeKeydown({ ...plainEscape, isComposing: true }, false),
      false,
    );
    assert.equal(
      shouldHandleWebhookEscapeKeydown({ ...plainEscape, defaultPrevented: true }, false),
      false,
    );
    assert.equal(shouldHandleWebhookEscapeKeydown({ ...plainEscape, ctrlKey: true }, false), false);
    assert.equal(shouldHandleWebhookEscapeKeydown({ ...plainEscape, key: "Enter" }, false), false);

    assert.deepEqual(resolveEscapeAction({ phase: "confirming", deliveryId: "del_2" }, "del_1"), {
      kind: "cancel-replay",
      deliveryId: "del_2",
    });
    assert.deepEqual(resolveEscapeAction({ phase: "idle" }, "del_1"), {
      kind: "hide-payload",
      deliveryId: "del_1",
    });
    assert.deepEqual(resolveEscapeAction({ phase: "submitting", deliveryId: "del_2" }, "del_1"), {
      kind: "hide-payload",
      deliveryId: "del_1",
    });
    assert.equal(resolveEscapeAction({ phase: "idle" }, null), null);

    /** @type {string[]} */
    const focused = [];
    /** @param {string[]} ids */
    function fakeRoot(ids) {
      const available = new Set(ids);
      return {
        /** @param {string} id */
        getElementById(id) {
          if (!available.has(id)) {
            return null;
          }
          return {
            focus() {
              focused.push(id);
            },
          };
        },
      };
    }

    const withPreTarget = focusPayloadPanel(
      "del_1",
      fakeRoot([payloadViewerId("del_1"), hidePayloadId("del_1")]),
    );
    assert.equal(withPreTarget, payloadViewerId("del_1"));

    const withoutPreTarget = focusPayloadPanel("del_1", fakeRoot([hidePayloadId("del_1")]));
    assert.equal(withoutPreTarget, hidePayloadId("del_1"));

    assert.equal(focusPayloadPanel("del_1", null), null);

    const restoredTarget = focusInspectTrigger("del_1", fakeRoot([inspectTriggerId("del_1")]));
    assert.equal(restoredTarget, inspectTriggerId("del_1"));

    const replayCancelTarget = focusReplayCancel("del_1", fakeRoot([replayCancelId("del_1")]));
    assert.equal(replayCancelTarget, replayCancelId("del_1"));

    const replayTriggerTarget = focusReplayTrigger("del_1", fakeRoot([replayTriggerId("del_1")]));
    assert.equal(replayTriggerTarget, replayTriggerId("del_1"));

    assert.deepEqual(focused, [
      payloadViewerId("del_1"),
      hidePayloadId("del_1"),
      inspectTriggerId("del_1"),
      replayCancelId("del_1"),
      replayTriggerId("del_1"),
    ]);
  });

  it("tracks concurrent inspect submissions independently and enforces invariants", () => {
    const {
      createInspectSubmissionState,
      beginInspectSubmission,
      finishInspectSubmission,
      cancelActiveInspectForDelivery,
      clearActiveInspectSubmission,
      isDeliveryInspecting,
      isLatestInspectSubmission,
      inspectTriggerId,
    } = webhookDeliveryTableModule;

    let state = createInspectSubmissionState();
    assert.equal(isDeliveryInspecting(state, "del_1"), false);
    assert.equal(isDeliveryInspecting(state, "del_2"), false);

    const first = beginInspectSubmission(state, "del_1");
    state = first.state;
    assert.equal(isDeliveryInspecting(state, "del_1"), true);
    assert.equal(isDeliveryInspecting(state, "del_2"), false);
    assert.equal(isLatestInspectSubmission(state, first.token), true);

    assert.throws(() => beginInspectSubmission(state, "del_1"), /already pending/);

    const second = beginInspectSubmission(state, "del_2");
    state = second.state;
    assert.equal(isDeliveryInspecting(state, "del_1"), true);
    assert.equal(isDeliveryInspecting(state, "del_2"), true);
    assert.equal(isLatestInspectSubmission(state, first.token), false);
    assert.equal(isLatestInspectSubmission(state, second.token), true);

    assert.throws(() => finishInspectSubmission(state, "del_1", second.token), /expected pending/);

    state = finishInspectSubmission(state, "del_1", first.token);
    assert.equal(isDeliveryInspecting(state, "del_1"), false);
    assert.equal(isDeliveryInspecting(state, "del_2"), true);
    assert.equal(isLatestInspectSubmission(state, first.token), false);
    assert.equal(isLatestInspectSubmission(state, second.token), true);

    state = cancelActiveInspectForDelivery(state, "del_1");
    assert.equal(isLatestInspectSubmission(state, second.token), true);

    state = cancelActiveInspectForDelivery(state, "del_2");
    assert.equal(isLatestInspectSubmission(state, second.token), false);

    state = finishInspectSubmission(state, "del_2", second.token);
    assert.equal(isDeliveryInspecting(state, "del_1"), false);
    assert.equal(isDeliveryInspecting(state, "del_2"), false);

    const third = beginInspectSubmission(state, "del_3");
    state = clearActiveInspectSubmission(third.state);
    assert.equal(isDeliveryInspecting(state, "del_3"), true);
    assert.equal(isLatestInspectSubmission(state, third.token), false);
    state = finishInspectSubmission(state, "del_3", third.token);
    assert.equal(isDeliveryInspecting(state, "del_3"), false);

    assert.throws(() => inspectTriggerId(""), /non-empty/);
    assert.throws(() => inspectTriggerId("del 1"), /whitespace/);
  });

  it("enforces legal replay state transitions without clobbering submissions", () => {
    const {
      IDLE_REPLAY_STATE,
      openReplayConfirmation,
      cancelReplayConfirmation,
      beginReplaySubmission,
      finishReplaySubmission,
    } = webhookDeliveryTableModule;

    let state = IDLE_REPLAY_STATE;
    assert.equal(beginReplaySubmission(state, "del_1"), null);

    state = openReplayConfirmation(state, "del_1");
    assert.deepEqual(state, { phase: "confirming", deliveryId: "del_1" });

    assert.equal(beginReplaySubmission(state, "del_2"), null);
    assert.deepEqual(cancelReplayConfirmation(state, "del_2"), {
      phase: "confirming",
      deliveryId: "del_1",
    });

    const submitting = beginReplaySubmission(state, "del_1");
    assert.deepEqual(submitting, { phase: "submitting", deliveryId: "del_1" });
    assert.ok(submitting);

    assert.equal(openReplayConfirmation(submitting, "del_2"), submitting);
    assert.equal(cancelReplayConfirmation(submitting, "del_1"), submitting);
    assert.equal(beginReplaySubmission(submitting, "del_1"), null);
    assert.throws(() => finishReplaySubmission(submitting, "del_2"), /cannot finish replay/);

    state = finishReplaySubmission(submitting, "del_1");
    assert.deepEqual(state, IDLE_REPLAY_STATE);
  });
});

describe("shared webhook server helpers and route actions", () => {
  const authedLocals = {
    session: {
      status: "authenticated",
      publicId: "0195a100-0000-7000-8000-000000000001",
      totpEnabled: false,
      token: "valid-token",
    },
  };

  /** @param {Record<string, string>} fields */
  function formRequest(fields) {
    return new Request("https://garimpo.local/admin/webhooks", {
      method: "POST",
      body: new URLSearchParams(fields),
    });
  }

  function protoDelivery(id = "del_1") {
    return {
      deliveryId: id,
      eventName: "push",
      receivedAt: { seconds: 1_700_000_000n, nanos: 0 },
      status: 1,
      httpStatus: 202,
      payloadAvailable: true,
      payloadExpired: false,
    };
  }

  it("parses webhook delivery query filters from URLSearchParams", () => {
    assert.deepEqual(
      serverWebhooks.parseWebhookDeliveryFilters(
        new URLSearchParams("status=REJECTED&event=%20push%20&before=%20cur-9%20"),
      ),
      {
        selectedStatus: "rejected",
        selectedEvent: "push",
        beforeDeliveryId: "cur-9",
      },
    );
    assert.deepEqual(
      serverWebhooks.parseWebhookDeliveryFilters(new URLSearchParams("status=bad&event=&before=")),
      {
        selectedStatus: null,
        selectedEvent: null,
        beforeDeliveryId: null,
      },
    );
  });

  it("loads webhook deliveries state and honors onNotFound callback", async () => {
    const loaded = await serverWebhooks.loadWebhookDeliveriesState(async () => ({
      deliveries: [],
      nextBeforeDeliveryId: "del_next",
    }));
    assert.deepEqual(loaded, {
      kind: "loaded",
      deliveries: [],
      nextBeforeDeliveryId: "del_next",
    });

    const notFoundErr = Object.assign(new Error("missing"), {
      code: grpc.GrpcStatus.NOT_FOUND,
      details: "missing",
    });
    const fallbackError = await serverWebhooks.loadWebhookDeliveriesState(async () => {
      throw notFoundErr;
    });
    assert.equal(fallbackError.kind, "error");

    const sentinel = new Error("project-404");
    await assert.rejects(
      serverWebhooks.loadWebhookDeliveriesState(
        async () => {
          throw notFoundErr;
        },
        {
          onNotFound: () => {
            throw sentinel;
          },
        },
      ),
      sentinel,
    );

    const unavailable = await serverWebhooks.loadWebhookDeliveriesState(
      async () => {
        throw Object.assign(new Error("offline"), {
          code: grpc.GrpcStatus.UNAVAILABLE,
          details: "offline",
        });
      },
      {
        onNotFound: () => {
          throw sentinel;
        },
      },
    );
    assert.equal(unavailable.kind, "error");
  });

  it("shares inspect and replay actions across admin and project webhook routes", async (t) => {
    assert.equal(adminWebhooksRoute.actions, serverWebhooks.webhookDeliveryActions);
    assert.equal(projectWebhooksRoute.actions, serverWebhooks.webhookDeliveryActions);

    const missingInspect = await serverWebhooks.webhookDeliveryActions.inspect(
      /** @type {any} */ ({ locals: authedLocals, request: formRequest({ deliveryId: "   " }) }),
    );
    assert.equal(/** @type {any} */ (missingInspect).status, 400);
    assert.deepEqual(/** @type {any} */ (missingInspect).data, {
      intent: "error",
      problem: "Missing webhook delivery ID.",
    });

    const missingReplay = await serverWebhooks.webhookDeliveryActions.replay(
      /** @type {any} */ ({ locals: authedLocals, request: formRequest({}) }),
    );
    assert.equal(/** @type {any} */ (missingReplay).status, 400);
    assert.deepEqual(/** @type {any} */ (missingReplay).data, {
      intent: "error",
      problem: "Missing webhook delivery ID.",
    });

    const client = grpc.control();
    /** @type {any} */
    let inspectBehavior = () => ({ delivery: protoDelivery("del_1"), payloadJson: "{}" });
    /** @type {any} */
    let replayBehavior = () => ({ delivery: protoDelivery("del_2") });

    t.mock.method(client, "getWebhookDelivery", (/** @type {unknown[]} */ ...args) => {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      try {
        reply(null, inspectBehavior());
      } catch (caught) {
        reply(caught);
      }
    });
    t.mock.method(client, "replayWebhookDelivery", (/** @type {unknown[]} */ ...args) => {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      try {
        reply(null, replayBehavior());
      } catch (caught) {
        reply(caught);
      }
    });

    const inspected = await serverWebhooks.webhookDeliveryActions.inspect(
      /** @type {any} */ ({
        locals: authedLocals,
        request: formRequest({ deliveryId: " del_1 " }),
      }),
    );
    assert.equal(/** @type {any} */ (inspected).intent, "inspect");
    assert.equal(/** @type {any} */ (inspected).inspected.delivery.deliveryId, "del_1");

    inspectBehavior = () => {
      throw Object.assign(new Error("not found"), {
        code: grpc.GrpcStatus.NOT_FOUND,
        details: "not found",
      });
    };
    const inspectNotFound = await serverWebhooks.webhookDeliveryActions.inspect(
      /** @type {any} */ ({ locals: authedLocals, request: formRequest({ deliveryId: "del_1" }) }),
    );
    assert.equal(/** @type {any} */ (inspectNotFound).status, 404);

    inspectBehavior = () => {
      throw Object.assign(new Error("down"), {
        code: grpc.GrpcStatus.UNAVAILABLE,
        details: "down",
      });
    };
    const inspectUnavailable = await serverWebhooks.webhookDeliveryActions.inspect(
      /** @type {any} */ ({ locals: authedLocals, request: formRequest({ deliveryId: "del_1" }) }),
    );
    assert.equal(/** @type {any} */ (inspectUnavailable).status, 502);

    const replayed = await serverWebhooks.webhookDeliveryActions.replay(
      /** @type {any} */ ({ locals: authedLocals, request: formRequest({ deliveryId: "del_1" }) }),
    );
    assert.equal(/** @type {any} */ (replayed).intent, "replay");
    assert.equal(/** @type {any} */ (replayed).replayed.deliveryId, "del_2");
    assert.equal(/** @type {any} */ (replayed).replayedSourceId, "del_1");

    replayBehavior = () => {
      throw Object.assign(new Error("missing"), {
        code: grpc.GrpcStatus.NOT_FOUND,
        details: "missing",
      });
    };
    const replayNotFound = await serverWebhooks.webhookDeliveryActions.replay(
      /** @type {any} */ ({ locals: authedLocals, request: formRequest({ deliveryId: "del_1" }) }),
    );
    assert.equal(/** @type {any} */ (replayNotFound).status, 404);

    replayBehavior = () => {
      throw Object.assign(new Error("expired"), {
        code: grpc.GrpcStatus.FAILED_PRECONDITION,
        details: "expired",
      });
    };
    const replayConflict = await serverWebhooks.webhookDeliveryActions.replay(
      /** @type {any} */ ({ locals: authedLocals, request: formRequest({ deliveryId: "del_1" }) }),
    );
    assert.equal(/** @type {any} */ (replayConflict).status, 409);

    replayBehavior = () => {
      throw Object.assign(new Error("down"), {
        code: grpc.GrpcStatus.UNAVAILABLE,
        details: "down",
      });
    };
    const replayUnavailable = await serverWebhooks.webhookDeliveryActions.replay(
      /** @type {any} */ ({ locals: authedLocals, request: formRequest({ deliveryId: "del_1" }) }),
    );
    assert.equal(/** @type {any} */ (replayUnavailable).status, 502);
  });

  it("keeps project slug checks and 404 errors in the project webhooks route", async (t) => {
    const mismatch = await projectWebhooksRoute.load(
      /** @type {any} */ ({
        locals: authedLocals,
        params: { slug: "demo" },
        url: new URL("https://garimpo.local/projects/demo/webhooks"),
        parent: async () => ({ project: { id: "7", slug: "other" } }),
      }),
    );
    assert.ok(mismatch);
    assert.deepEqual(mismatch.deliveriesState, {
      kind: "error",
      problem: "Invalid project identifier.",
    });

    const client = grpc.control();
    t.mock.method(client, "listWebhookDeliveries", (/** @type {unknown[]} */ ...args) => {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      reply(
        Object.assign(new Error("missing"), {
          code: grpc.GrpcStatus.NOT_FOUND,
          details: "missing",
        }),
      );
    });

    await assert.rejects(
      async () => {
        await projectWebhooksRoute.load(
          /** @type {any} */ ({
            locals: authedLocals,
            params: { slug: "demo" },
            url: new URL("https://garimpo.local/projects/demo/webhooks"),
            parent: async () => ({ project: { id: "7", slug: "demo" } }),
          }),
        );
      },
      { status: 404, body: { status: 404, message: "No such project." } },
    );
  });
});
