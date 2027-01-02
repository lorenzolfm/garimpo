import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import test, { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { createTestViteServer } from "./vite-server.js";
import {
  editorSubmitLabel,
  firstInvalidNotificationControlId,
  firstNotificationFieldError,
  formatSubscribedEvents,
  parseChannelKind,
  parseTriggerEvents,
  resolveNotificationPanelState,
  shouldDismissNotificationPanelOnKeydown,
  validateChannelName,
  validateOptionalBranchPattern,
  validateOptionalSigningSecret,
  validateTelegramBotToken,
  validateTelegramChatId,
  validateWebhookUrl,
} from "../src/lib/notifications.ts";

test("validateChannelName trims valid names and rejects empty or control chars", () => {
  assert.deepEqual(validateChannelName("  release-alerts  "), {
    ok: true,
    value: "release-alerts",
  });
  assert.equal(validateChannelName("   ").ok, false);
  assert.equal(validateChannelName("bad\nname").ok, false);
  assert.equal(validateChannelName("é".repeat(80)).ok, true);
  assert.equal(validateChannelName("é".repeat(81)).ok, false);
});

test("validateTelegramBotToken validates BotFather token shape", () => {
  assert.equal(validateTelegramBotToken("123456789:AAH1234567890_abcdef-12345").ok, true);
  assert.equal(validateTelegramBotToken("not-a-token").ok, false);
  assert.equal(validateTelegramBotToken("abc:AAH1234567890_abcdef").ok, false);
});

test("validateTelegramChatId accepts numeric chat IDs and @channels", () => {
  assert.deepEqual(validateTelegramChatId("-1001234567890"), {
    ok: true,
    value: "-1001234567890",
  });
  assert.deepEqual(validateTelegramChatId("@garimpo_alerts"), {
    ok: true,
    value: "@garimpo_alerts",
  });
  assert.equal(validateTelegramChatId("invalid chat").ok, false);
  assert.equal(validateTelegramChatId("1".repeat(21)).ok, false);
  assert.equal(validateTelegramChatId(`@${"a".repeat(33)}`).ok, false);
});

test("validateWebhookUrl enforces HTTPS and rejects localhost or embedded creds", () => {
  assert.deepEqual(validateWebhookUrl("https://hooks.example.com/ci"), {
    ok: true,
    value: "https://hooks.example.com/ci",
  });
  assert.equal(validateWebhookUrl("http://hooks.example.com/ci").ok, false);
  assert.equal(validateWebhookUrl("https://localhost/hook").ok, false);
  assert.equal(validateWebhookUrl("https://user:pass@hooks.example.com/ci").ok, false);
  assert.equal(validateWebhookUrl("https://hooks.example.com/ci#frag").ok, false);
});

test("validateOptionalBranchPattern and signing secret helpers", () => {
  assert.deepEqual(validateOptionalBranchPattern(""), { ok: true, value: null });
  assert.deepEqual(validateOptionalBranchPattern("refs/heads/main"), {
    ok: true,
    value: "refs/heads/main",
  });
  assert.equal(validateOptionalBranchPattern("main").ok, false);
  assert.deepEqual(validateOptionalSigningSecret(""), { ok: true, value: null });
  assert.equal(validateOptionalSigningSecret("secret").ok, true);
});

test("parseChannelKind, parseTriggerEvents, and formatSubscribedEvents", () => {
  assert.equal(parseChannelKind("telegram"), "telegram");
  assert.equal(parseChannelKind("webhook"), "webhook");
  assert.equal(parseChannelKind("slack"), null);
  assert.deepEqual(parseTriggerEvents(["push", "idle", "schedule", "push", "unknown"]), [
    "push",
    "schedule",
    "idle",
  ]);
  assert.deepEqual(
    formatSubscribedEvents({
      id: "1",
      projectId: "1",
      name: "alerts",
      kind: "telegram",
      targetPreview: "telegram:chat=-1001",
      telegramChatId: "-1001",
      hasSigningSecret: false,
      enabled: true,
      notifyOnFailure: true,
      notifyOnRecovery: false,
      notifyOnFuzzCrash: true,
      branchPattern: null,
      triggerEvents: [],
      lastDeliveryAt: null,
      lastDeliveryStatus: null,
      lastDeliveryHttpStatus: null,
      lastDeliveryError: null,
      createdAt: "2026-12-18T00:00:00Z",
      updatedAt: "2026-12-18T00:00:00Z",
    }),
    ["Run failed", "Fuzz crash"],
  );
});

test("shouldDismissNotificationPanelOnKeydown scopes Escape by panelMode and guards", () => {
  const plainEscape = {
    key: "Escape",
    altKey: false,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    isComposing: false,
    defaultPrevented: false,
  };
  const createContext = {
    panelMode: /** @type {const} */ ("create"),
    hasPendingAction: false,
    hasExternalOpenDialog: false,
  };
  const deleteBaseContext = {
    panelMode: /** @type {const} */ ("delete"),
    hasPendingAction: false,
    hasExternalOpenDialog: false,
  };

  assert.equal(shouldDismissNotificationPanelOnKeydown(plainEscape, createContext), true);
  assert.equal(
    shouldDismissNotificationPanelOnKeydown(plainEscape, {
      ...createContext,
      panelMode: "edit",
    }),
    true,
  );
  assert.equal(
    shouldDismissNotificationPanelOnKeydown(plainEscape, {
      ...createContext,
      panelMode: "closed",
    }),
    false,
  );
  assert.equal(
    shouldDismissNotificationPanelOnKeydown(plainEscape, {
      ...deleteBaseContext,
      focusInsideDeleteControls: false,
    }),
    false,
  );
  assert.equal(
    shouldDismissNotificationPanelOnKeydown(plainEscape, {
      ...deleteBaseContext,
      focusInsideDeleteControls: true,
    }),
    true,
  );
  assert.equal(
    shouldDismissNotificationPanelOnKeydown(plainEscape, {
      ...createContext,
      hasPendingAction: true,
    }),
    false,
  );
  assert.equal(
    shouldDismissNotificationPanelOnKeydown(plainEscape, {
      ...deleteBaseContext,
      focusInsideDeleteControls: true,
      hasPendingAction: true,
    }),
    false,
  );
  assert.equal(
    shouldDismissNotificationPanelOnKeydown(plainEscape, {
      ...createContext,
      hasExternalOpenDialog: true,
    }),
    false,
  );
  assert.equal(
    shouldDismissNotificationPanelOnKeydown({ ...plainEscape, key: "Enter" }, createContext),
    false,
  );
  assert.equal(
    shouldDismissNotificationPanelOnKeydown({ ...plainEscape, isComposing: true }, createContext),
    false,
  );
  assert.equal(
    shouldDismissNotificationPanelOnKeydown(
      { ...plainEscape, defaultPrevented: true },
      createContext,
    ),
    false,
  );
  for (const modifier of /** @type {const} */ (["altKey", "ctrlKey", "metaKey", "shiftKey"])) {
    assert.equal(
      shouldDismissNotificationPanelOnKeydown({ ...plainEscape, [modifier]: true }, createContext),
      false,
    );
  }
  assert.throws(
    () =>
      shouldDismissNotificationPanelOnKeydown(
        /** @type {any} */ ({ ...plainEscape, key: null }),
        createContext,
      ),
    /Invariant violation/,
  );
  assert.throws(
    () =>
      shouldDismissNotificationPanelOnKeydown(
        plainEscape,
        /** @type {any} */ ({ ...createContext, panelMode: "unknown" }),
      ),
    /Invariant violation/,
  );
  assert.throws(
    () =>
      shouldDismissNotificationPanelOnKeydown(
        plainEscape,
        /** @type {any} */ ({ ...deleteBaseContext, focusInsideDeleteControls: "yes" }),
      ),
    /Invariant violation/,
  );
});

test("resolveNotificationPanelState scopes local panels by project and drops ghost deletes", () => {
  const closed = /** @type {const} */ ({ mode: "closed" });
  const createDraft = /** @type {const} */ ({ mode: "create" });
  const editDraft = /** @type {const} */ ({ mode: "edit", channelId: "21" });
  const deleteDraft = /** @type {const} */ ({ mode: "delete", channelId: "21" });

  assert.deepEqual(
    resolveNotificationPanelState({ projectId: "7", panel: editDraft }, closed, "7", ["21", "22"]),
    editDraft,
  );
  assert.deepEqual(
    resolveNotificationPanelState({ projectId: "7", panel: createDraft }, closed, "8", [
      "21",
      "22",
    ]),
    closed,
  );
  assert.deepEqual(resolveNotificationPanelState(null, editDraft, "7", ["21", "22"]), editDraft);
  assert.deepEqual(
    resolveNotificationPanelState({ projectId: "7", panel: deleteDraft }, closed, "7", [
      "21",
      "22",
    ]),
    deleteDraft,
  );
  assert.deepEqual(
    resolveNotificationPanelState({ projectId: "7", panel: deleteDraft }, closed, "7", ["22"]),
    closed,
  );
  assert.deepEqual(
    resolveNotificationPanelState({ projectId: "7", panel: deleteDraft }, closed, "7", []),
    closed,
  );
  assert.throws(
    () => resolveNotificationPanelState(null, closed, "", ["21"]),
    /Invariant violation/,
  );
  assert.throws(
    () =>
      resolveNotificationPanelState({ projectId: " ", panel: createDraft }, closed, "7", ["21"]),
    /Invariant violation/,
  );
  assert.throws(
    () =>
      resolveNotificationPanelState({ projectId: "7", panel: deleteDraft }, closed, "7", [
        "21",
        " ",
      ]),
    /Invariant violation/,
  );
  assert.throws(
    () =>
      resolveNotificationPanelState(null, /** @type {any} */ ({ mode: "unknown" }), "7", ["21"]),
    /Invariant violation/,
  );
});

test("editorSubmitLabel maps editor mode and typed pending action exhaustively", () => {
  assert.equal(editorSubmitLabel("create", null), "Create channel");
  assert.equal(editorSubmitLabel("create", { kind: "create" }), "Creating...");
  assert.equal(editorSubmitLabel("create", { kind: "test", channelId: "21" }), "Create channel");
  assert.equal(editorSubmitLabel("edit", null), "Save changes");
  assert.equal(editorSubmitLabel("edit", { kind: "edit" }), "Saving...");
  assert.equal(editorSubmitLabel("edit", { kind: "delete", channelId: "21" }), "Save changes");
  assert.throws(
    () => editorSubmitLabel(/** @type {any} */ ("closed"), null),
    /Invariant violation/,
  );
  assert.throws(
    () => editorSubmitLabel("edit", /** @type {any} */ ({ kind: "update" })),
    /Invariant violation/,
  );
});

test("firstInvalidNotificationControlId and firstNotificationFieldError stay aligned", () => {
  assert.equal(
    firstInvalidNotificationControlId({ branchPattern: "bad", name: "req" }, "telegram"),
    "notify-name",
  );
  assert.equal(
    firstNotificationFieldError({ branchPattern: "bad", name: "req" }, "telegram"),
    "req",
  );
  assert.equal(
    firstInvalidNotificationControlId(
      { telegramChatId: "bad", telegramBotToken: "bad token" },
      "telegram",
    ),
    "notify-telegram-token",
  );
  assert.equal(
    firstNotificationFieldError(
      { telegramChatId: "bad", telegramBotToken: "bad token" },
      "telegram",
    ),
    "bad token",
  );
  assert.equal(
    firstInvalidNotificationControlId({ events: "pick one", telegramChatId: "bad" }, "telegram"),
    "notify-telegram-chat-id",
  );
  assert.equal(
    firstNotificationFieldError({ events: "pick one", telegramChatId: "bad" }, "telegram"),
    "bad",
  );
  assert.equal(
    firstInvalidNotificationControlId({ signingSecret: "too long", webhookUrl: "bad" }, "webhook"),
    "notify-webhook-url",
  );
  assert.equal(
    firstNotificationFieldError({ signingSecret: "too long", webhookUrl: "bad" }, "webhook"),
    "bad",
  );
  assert.equal(
    firstInvalidNotificationControlId({ events: "pick one", signingSecret: "too long" }, "webhook"),
    "notify-signing-secret",
  );
  assert.equal(
    firstNotificationFieldError({ events: "pick one", signingSecret: "too long" }, "webhook"),
    "too long",
  );
  assert.equal(
    firstInvalidNotificationControlId({ branchPattern: "bad", events: "pick one" }, "webhook"),
    "notify-event-failure",
  );
  assert.equal(
    firstNotificationFieldError({ branchPattern: "bad", events: "pick one" }, "webhook"),
    "pick one",
  );
  assert.equal(
    firstInvalidNotificationControlId({ branchPattern: "bad" }, "webhook"),
    "notify-branch-pattern",
  );
  assert.equal(firstNotificationFieldError({ branchPattern: "bad" }, "webhook"), "bad");
  assert.equal(firstInvalidNotificationControlId(undefined, "telegram"), null);
  assert.equal(firstNotificationFieldError(undefined, "telegram"), undefined);
  assert.equal(firstInvalidNotificationControlId({}, "webhook"), null);
  assert.equal(firstNotificationFieldError({}, "webhook"), undefined);

  assert.throws(
    () => firstInvalidNotificationControlId({ name: "   " }, "telegram"),
    /fieldErrors\.name must be a non-empty string/,
  );
  assert.throws(
    () => firstNotificationFieldError(/** @type {any} */ ({ unknownField: "bad" }), "webhook"),
    /unknown NotificationFieldName: unknownField/,
  );
});

describe("/projects/[slug]/notifications route", () => {
  const token = "test-admin-token";
  const slug = "demo";
  const projectPublicId = "019c1234-5678-7abc-8def-bbbbbbbbbbbb";
  const rpc = new Server();
  /** @type {import("vite").ViteDevServer} */
  let vite;
  /** @type {import("node:http").Server} */
  let http;
  /** @type {string} */
  let origin;
  /** @type {any[]} */
  let storedChannels = [];
  /** @type {string | null} */
  let listProblem = null;
  /** @type {Error | null} */
  let createError = null;
  /** @type {Error | null} */
  let updateError = null;
  /** @type {any} */
  let createRequest = null;
  /** @type {any} */
  let updateRequest = null;
  /** @type {typeof import("../src/routes/projects/[slug]/notifications/+page.server")} */
  let notificationsRoute;

  /**
   * @param {import("@protobuf-ts/runtime-rpc").ServiceType} service
   * @param {Record<string, (call: any, reply?: any) => any>} handlers
   */
  function register(service, handlers) {
    /** @type {import("@grpc/grpc-js").ServiceDefinition} */
    const definition = {};
    /** @type {import("@grpc/grpc-js").UntypedServiceImplementation} */
    const implementation = {};
    for (const method of service.methods) {
      const handle = handlers[method.name];
      if (!handle) continue;
      Object.assign(definition, {
        [method.name]: {
          path: `/${service.typeName}/${method.name}`,
          requestStream: false,
          responseStream: false,
          requestDeserialize: (/** @type {Buffer} */ data) => method.I.fromBinary(data),
          responseSerialize: (/** @type {object} */ data) => Buffer.from(method.O.toBinary(data)),
        },
      });
      Object.assign(implementation, {
        [method.name]: (/** @type {any} */ call, /** @type {any} */ reply) => {
          try {
            reply(null, handle(call));
          } catch (error) {
            reply(/** @type {Error} */ (error));
          }
        },
      });
    }
    rpc.addService(definition, implementation);
  }

  function sampleProject() {
    return {
      id: 7n,
      publicId: projectPublicId,
      slug,
      githubOwner: "lorenzolfm",
      githubRepo: "demo",
      githubRepoId: 90256n,
      installationId: 42n,
      defaultBranch: "main",
      visibility: 2,
      trustedAuthorsOnly: false,
      trustedAuthors: [],
      allowForks: false,
      defaultLabels: ["builder"],
      enabled: true,
      createdAt: { seconds: 1_700_000_000n, nanos: 0 },
      updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
      managedInGit: true,
      mode: 1,
    };
  }

  before(async () => {
    const port = await new Promise((resolve, reject) => {
      rpc.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, bound) => {
        if (error) reject(error);
        else resolve(bound);
      });
    });
    process.env.GARIMPO_GRPC_URL = process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${port}`;
    vite = await createTestViteServer();
    const { AdminService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
    const { ControlService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
    const { ProjectsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/projects.ts");
    const { RunsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/runs.ts");

    register(AdminService, {
      WhoAmI: ({ metadata }) => {
        assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
        return { publicId: "admin" };
      },
    });

    register(ProjectsService, {
      GetProject: ({ request, metadata }) => {
        assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
        if (request.lookup.oneofKind !== "slug" || request.lookup.slug !== slug) {
          throw Object.assign(new Error("project not found"), { code: status.NOT_FOUND });
        }
        return { project: sampleProject(), targets: [] };
      },
    });

    register(RunsService, {
      GetProjectFuzzSummary: ({ request }) => {
        if (request.lookup.oneofKind !== "slug" || request.lookup.slug !== slug) {
          throw Object.assign(new Error("project not found"), { code: status.NOT_FOUND });
        }
        return {
          project: sampleProject(),
          fuzzTargetCount: 0,
          unacknowledgedCrashGroupCount: 0,
        };
      },
    });

    register(ControlService, {
      ListNotifyChannels: ({ metadata, request }) => {
        assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
        if (request.projectId !== 7n) {
          throw Object.assign(new Error("project not found"), { code: status.NOT_FOUND });
        }
        if (listProblem !== null) {
          throw Object.assign(new Error(listProblem), { code: status.UNAVAILABLE });
        }
        return { channels: storedChannels };
      },
      CreateNotifyChannel: ({ request }) => {
        if (createError !== null) {
          throw createError;
        }
        createRequest = request;
        return { channel: storedChannels[0] };
      },
      UpdateNotifyChannel: ({ request }) => {
        if (updateError !== null) {
          throw updateError;
        }
        updateRequest = request;
        return { channel: storedChannels[0] };
      },
    });

    const { controlSession } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const route = /** @type {typeof notificationsRoute} */ (
      await vite.ssrLoadModule("/src/routes/projects/[slug]/notifications/+page.server.ts")
    );
    notificationsRoute = {
      ...route,
      actions: {
        ...route.actions,
        create: (event) => controlSession.run(token, route.actions.create, event),
        update: (event) => controlSession.run(token, route.actions.update, event),
      },
    };

    http = createHttpServer(vite.middlewares);
    http.listen(0, "127.0.0.1");
    await once(http, "listening");
    const address = /** @type {import("node:net").AddressInfo} */ (http.address());
    origin = `http://127.0.0.1:${address.port}`;
  });

  beforeEach(() => {
    listProblem = null;
    createError = null;
    updateError = null;
    createRequest = null;
    updateRequest = null;
    storedChannels = [
      {
        id: 21n,
        projectId: 7n,
        name: "release-alerts",
        kind: 1,
        targetPreview: "chat -10018492014",
        telegramChatId: "-10018492014",
        hasSigningSecret: false,
        enabled: true,
        notifyOnFailure: true,
        notifyOnRecovery: true,
        notifyOnFuzzCrash: false,
        branchPattern: "refs/heads/main",
        triggerEvents: [],
        lastDeliveryAt: { seconds: 1_700_050_000n, nanos: 0 },
        lastDeliveryStatus: 1,
        lastDeliveryHttpStatus: 200,
        createdAt: { seconds: 1_700_000_000n, nanos: 0 },
        updatedAt: { seconds: 1_700_050_000n, nanos: 0 },
      },
      {
        id: 22n,
        projectId: 7n,
        name: "ops-pager",
        kind: 2,
        targetPreview: "hooks.example.com/...",
        hasSigningSecret: true,
        enabled: true,
        notifyOnFailure: true,
        notifyOnRecovery: false,
        notifyOnFuzzCrash: true,
        triggerEvents: [],
        lastDeliveryAt: { seconds: 1_700_060_000n, nanos: 0 },
        lastDeliveryStatus: 2,
        lastDeliveryHttpStatus: 502,
        lastDeliveryError: "bad gateway",
        createdAt: { seconds: 1_700_001_000n, nanos: 0 },
        updatedAt: { seconds: 1_700_060_000n, nanos: 0 },
      },
    ];
  });

  after(async () => {
    http?.closeAllConnections();
    http?.close();
    await vite?.close();
    rpc.forceShutdown();
  });

  it("renders collapsed plain-language disclosure and per-channel ARIA attributes", async () => {
    const response = await fetch(`${origin}/projects/${slug}/notifications`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(response.status, 200);
    const html = await response.text();

    assert.match(html, /<details(?![^>]*\bopen\b)[^>]*>/);
    assert.match(html, /<summary[^>]*\bmin-h-11\b[^>]*\bsm:min-h-9\b/);
    assert.match(html, /<svg[^>]*aria-hidden="true"[^>]*>[\s\S]*M6 9l6 6 6-6/);
    assert.match(html, /Delivery security and retry behavior/);
    assert.equal(html.toLowerCase().includes("transactional outbox"), false);

    assert.match(
      html,
      /id="test-channel-21"[^>]*aria-label="Send test notification to release-alerts"/,
    );
    assert.match(html, /id="edit-channel-21"[^>]*aria-label="Edit channel release-alerts"/);
    assert.match(
      html,
      new RegExp(
        'id="delete-channel-trigger-21"[^>]*aria-expanded="false"' +
          '[^>]*aria-controls="delete-channel-21"' +
          '[^>]*aria-label="Delete channel release-alerts"',
      ),
    );
    assert.match(html, /id="test-channel-22"[^>]*aria-label="Send test notification to ops-pager"/);
    assert.match(html, /id="edit-channel-22"[^>]*aria-label="Edit channel ops-pager"/);
    assert.match(
      html,
      new RegExp(
        'id="delete-channel-trigger-22"[^>]*aria-expanded="false"' +
          '[^>]*aria-controls="delete-channel-22"' +
          '[^>]*aria-label="Delete channel ops-pager"',
      ),
    );

    assert.equal(html.includes('role="status"'), false);
    const errorParagraph = html.match(/<p[^>]*>\s*bad gateway\s*<\/p>/)?.[0] ?? "";
    assert.match(errorParagraph, /\bwhitespace-normal\b/);
    assert.match(errorParagraph, /\bbreak-words\b/);
    assert.equal(/\btruncate\b/.test(errorParagraph), false);
    assert.equal(/\btitle=/.test(errorParagraph), false);
  });

  it("renders empty-state Add channel button when no channels exist", async () => {
    storedChannels = [];
    const response = await fetch(`${origin}/projects/${slug}/notifications`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(response.status, 200);
    const html = await response.text();

    assert.match(html, /No notification channels configured/);
    const addChannelButtons =
      html.match(/>\s*(?:<!--[^>]*-->\s*)*Add channel\s*(?:<!--[^>]*-->\s*)*<\/button>/g) ?? [];
    assert.equal(addChannelButtons.length, 2);
  });

  it("keeps a rejected create draft in an editor that clears the sticky header", async () => {
    const botToken = "123456789:AAH1234567890_abcdef-12345";
    const response = await fetch(`${origin}/projects/${slug}/notifications?/create`, {
      method: "POST",
      headers: { cookie: `garimpo_session=${token}`, origin, accept: "text/html" },
      body: new URLSearchParams({
        projectId: "7",
        kind: "telegram",
        name: "draft-alerts",
        telegramBotToken: botToken,
        telegramChatId: "-1001",
        branchPattern: "main",
        notifyOnFailure: "on",
      }),
    });
    assert.equal(response.status, 400);
    const html = await response.text();

    const editor = html.match(/<section[^>]*\bid="channel-editor"[^>]*>/)?.[0] ?? "";
    assert.match(editor, /class="[^"]*\bscroll-mt-20\b/);
    assert.match(html, /Branch pattern must start with refs\/heads\/ or refs\/tags\//);
    assert.match(html, /<input[^>]*id="notify-name"[^>]*value="draft-alerts"/);
    assert.equal(html.includes(botToken), false);

    assert.match(html, /<fieldset[^>]*>\s*<legend[^>]*>\s*Event subscriptions\s*<\/legend>/);
    assert.match(
      html,
      new RegExp(
        '<fieldset[^>]*aria-describedby="notify-trigger-events-hint"[^>]*>' +
          "\\s*<legend[^>]*>\\s*Trigger filter \\(optional\\)\\s*</legend>",
      ),
    );
    assert.match(html, /<p[^>]*id="notify-trigger-events-hint"[^>]*>/);
    assert.match(
      html,
      /<input[^>]*id="notify-telegram-token"[^>]*aria-describedby="notify-telegram-token-hint"/,
    );
    assert.match(html, /<p[^>]*id="notify-telegram-token-hint"[^>]*>/);
    assert.match(
      html,
      /<input[^>]*id="notify-telegram-chat-id"[^>]*aria-describedby="notify-telegram-chat-id-hint"/,
    );
    assert.match(html, /<p[^>]*id="notify-telegram-chat-id-hint"[^>]*>/);
    assert.match(
      html,
      new RegExp(
        '<input[^>]*id="notify-branch-pattern"[^>]*aria-invalid="true"' +
          '[^>]*aria-describedby="notify-branch-pattern-error notify-branch-pattern-hint"',
      ),
    );
    assert.match(html, /<p id="notify-branch-pattern-error"[^>]*>/);
    assert.match(html, /<p[^>]*id="notify-branch-pattern-hint"[^>]*>/);
  });

  it("links webhook editor field hints with aria-describedby on rejected draft", async () => {
    const response = await fetch(`${origin}/projects/${slug}/notifications?/create`, {
      method: "POST",
      headers: { cookie: `garimpo_session=${token}`, origin, accept: "text/html" },
      body: new URLSearchParams({
        projectId: "7",
        kind: "webhook",
        name: "draft-webhook",
        webhookUrl: "https://hooks.example.com/ci",
        branchPattern: "main",
        notifyOnFailure: "on",
      }),
    });
    assert.equal(response.status, 400);
    const html = await response.text();

    assert.match(
      html,
      /<input[^>]*id="notify-webhook-url"[^>]*aria-describedby="notify-webhook-url-hint"/,
    );
    assert.match(html, /<p[^>]*id="notify-webhook-url-hint"[^>]*>/);
    assert.match(
      html,
      /<input[^>]*id="notify-signing-secret"[^>]*aria-describedby="notify-signing-secret-hint"/,
    );
    assert.match(html, /<p[^>]*id="notify-signing-secret-hint"[^>]*>/);
  });

  it("links edit editor fieldsets and field hints on rejected update draft", async () => {
    const response = await fetch(`${origin}/projects/${slug}/notifications?/update`, {
      method: "POST",
      headers: { cookie: `garimpo_session=${token}`, origin, accept: "text/html" },
      body: new URLSearchParams({
        projectId: "7",
        channelId: "22",
        kind: "webhook",
        name: "ops-pager",
        branchPattern: "main",
        notifyOnFailure: "on",
      }),
    });
    assert.equal(response.status, 400);
    const html = await response.text();

    assert.match(html, /Edit channel ops-pager/);
    assert.match(html, /<fieldset[^>]*>\s*<legend[^>]*>\s*Event subscriptions\s*<\/legend>/);
    assert.match(
      html,
      new RegExp(
        '<fieldset[^>]*aria-describedby="notify-trigger-events-hint"[^>]*>' +
          "\\s*<legend[^>]*>\\s*Trigger filter \\(optional\\)\\s*</legend>",
      ),
    );
    assert.match(
      html,
      /<input[^>]*id="notify-webhook-url"[^>]*aria-describedby="notify-webhook-url-hint"/,
    );
    assert.match(html, /<p[^>]*id="notify-webhook-url-hint"[^>]*>/);
    assert.match(
      html,
      /<input[^>]*id="notify-signing-secret"[^>]*aria-describedby="notify-signing-secret-hint"/,
    );
    assert.match(html, /<p[^>]*id="notify-signing-secret-hint"[^>]*>/);
    assert.match(
      html,
      new RegExp(
        '<input[^>]*id="notify-branch-pattern"[^>]*aria-invalid="true"' +
          '[^>]*aria-describedby="notify-branch-pattern-error notify-branch-pattern-hint"',
      ),
    );
    assert.match(html, /<p id="notify-branch-pattern-error"[^>]*>/);
    assert.match(html, /<p[^>]*id="notify-branch-pattern-hint"[^>]*>/);
  });

  it("does not offer the empty state when channels fail to load", async () => {
    listProblem = "channel store offline";
    const response = await fetch(`${origin}/projects/${slug}/notifications`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(response.status, 200);
    const html = await response.text();

    assert.match(html, /role="alert"/);
    assert.equal(html.includes("No notification channels configured"), false);
  });

  it("validates shared channel fields and redacts secrets on create and update", async () => {
    const locals = {
      session: {
        status: "authenticated",
        publicId: "0195a100-0000-7000-8000-000000000001",
        totpEnabled: false,
        token,
      },
    };
    const botToken = "123456789:AAH1234567890_abcdef-12345";
    const secret = "top-secret-signing-value";

    /** @param {Record<string, string>} fields */
    function formRequest(fields) {
      return new Request(`https://garimpo.local/projects/${slug}/notifications`, {
        method: "POST",
        body: new URLSearchParams(fields),
      });
    }

    const badKindCreate = await notificationsRoute.actions.create(
      /** @type {any} */ ({
        locals,
        params: { slug },
        request: formRequest({ projectId: "7", kind: "slack" }),
      }),
    );
    assert.equal(/** @type {any} */ (badKindCreate).status, 400);
    assert.deepEqual(/** @type {any} */ (badKindCreate).data, {
      intent: "error",
      problem: "Invalid channel kind.",
    });

    const badKindUpdate = await notificationsRoute.actions.update(
      /** @type {any} */ ({
        locals,
        params: { slug },
        request: formRequest({ projectId: "7", channelId: "21", kind: "slack" }),
      }),
    );
    assert.equal(/** @type {any} */ (badKindUpdate).status, 400);
    assert.deepEqual(/** @type {any} */ (badKindUpdate).data, {
      intent: "error",
      problem: "Invalid channel kind.",
    });

    const noEventsCreate = await notificationsRoute.actions.create(
      /** @type {any} */ ({
        locals,
        params: { slug },
        request: formRequest({
          projectId: "7",
          kind: "telegram",
          name: "alerts",
          telegramBotToken: botToken,
          telegramChatId: "-1001",
          signingSecret: secret,
        }),
      }),
    );
    assert.equal(/** @type {any} */ (noEventsCreate).status, 400);
    assert.equal(
      /** @type {any} */ (noEventsCreate).data.problem,
      "Select at least one notification event.",
    );
    assert.deepEqual(/** @type {any} */ (noEventsCreate).data.fieldErrors, {
      events: "Select at least one notification event.",
    });
    assert.equal(/** @type {any} */ (noEventsCreate).data.intent, "create");
    assert.equal("telegramBotToken" in /** @type {any} */ (noEventsCreate).data, false);
    assert.equal("signingSecret" in /** @type {any} */ (noEventsCreate).data, false);

    const noEventsUpdate = await notificationsRoute.actions.update(
      /** @type {any} */ ({
        locals,
        params: { slug },
        request: formRequest({
          projectId: "7",
          channelId: "21",
          kind: "webhook",
          name: "ops-pager",
          signingSecret: secret,
        }),
      }),
    );
    assert.equal(/** @type {any} */ (noEventsUpdate).status, 400);
    assert.equal(
      /** @type {any} */ (noEventsUpdate).data.problem,
      "Select at least one notification event.",
    );
    assert.deepEqual(/** @type {any} */ (noEventsUpdate).data.fieldErrors, {
      events: "Select at least one notification event.",
    });
    assert.equal(/** @type {any} */ (noEventsUpdate).data.intent, "update");
    assert.equal(/** @type {any} */ (noEventsUpdate).data.channelId, "21");
    assert.equal("telegramBotToken" in /** @type {any} */ (noEventsUpdate).data, false);
    assert.equal("signingSecret" in /** @type {any} */ (noEventsUpdate).data, false);
  });

  it("sends validated channel settings on create and update", async () => {
    const { RunTriggerEvent } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    const { CreateNotifyChannelRequest, UpdateNotifyChannelRequest } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/control.ts",
    );
    const locals = {
      session: {
        status: "authenticated",
        publicId: "0195a100-0000-7000-8000-000000000001",
        totpEnabled: false,
        token,
      },
    };
    const settings = {
      name: "ops-pager",
      enabled: true,
      notifyOnFailure: false,
      notifyOnRecovery: true,
      notifyOnFuzzCrash: false,
      branchPattern: "refs/heads/main",
      triggerEvents: [RunTriggerEvent.PUSH, RunTriggerEvent.MANUAL],
    };

    /** @param {Record<string, string>} fields */
    function formRequest(fields) {
      const body = new URLSearchParams({
        projectId: "7",
        name: "  ops-pager  ",
        branchPattern: " refs/heads/main ",
        enabled: "on",
        notifyOnRecovery: "on",
        ...fields,
      });
      body.append("triggerEvents", "push");
      body.append("triggerEvents", "manual");
      return new Request(`https://garimpo.local/projects/${slug}/notifications`, {
        method: "POST",
        body,
      });
    }

    const created = await notificationsRoute.actions.create(
      /** @type {any} */ ({
        locals,
        params: { slug },
        request: formRequest({
          kind: "telegram",
          telegramBotToken: "123456789:AAH1234567890_abcdef-12345",
          telegramChatId: " -1001 ",
        }),
      }),
    );
    assert.equal(/** @type {any} */ (created).saved, true);
    assert.deepEqual(
      createRequest,
      CreateNotifyChannelRequest.create({
        ...settings,
        projectId: 7n,
        target: {
          oneofKind: "telegram",
          telegram: { botToken: "123456789:AAH1234567890_abcdef-12345", chatId: "-1001" },
        },
      }),
    );

    const updated = await notificationsRoute.actions.update(
      /** @type {any} */ ({
        locals,
        params: { slug },
        request: formRequest({
          channelId: "21",
          kind: "webhook",
          rotateTarget: " https://hooks.example.com/ci ",
          clearSigningSecret: "on",
        }),
      }),
    );
    assert.equal(/** @type {any} */ (updated).saved, true);
    assert.deepEqual(
      updateRequest,
      UpdateNotifyChannelRequest.create({
        ...settings,
        projectId: 7n,
        channelId: 21n,
        rotateTarget: "https://hooks.example.com/ci",
        clearSigningSecret: true,
      }),
    );
  });

  it("preserves create and update gRPC error mapping and ALREADY_EXISTS copy", async () => {
    const locals = {
      session: {
        status: "authenticated",
        publicId: "0195a100-0000-7000-8000-000000000001",
        totpEnabled: false,
        token,
      },
    };
    const validCreate = () =>
      new Request(`https://garimpo.local/projects/${slug}/notifications`, {
        method: "POST",
        body: new URLSearchParams({
          projectId: "7",
          kind: "webhook",
          name: "ops-pager",
          webhookUrl: "https://hooks.example.com/ci",
          notifyOnFailure: "on",
        }),
      });
    const validUpdate = () =>
      new Request(`https://garimpo.local/projects/${slug}/notifications`, {
        method: "POST",
        body: new URLSearchParams({
          projectId: "7",
          channelId: "21",
          kind: "webhook",
          name: "ops-pager",
          notifyOnFailure: "on",
        }),
      });

    createError = Object.assign(new Error("duplicate"), { code: status.ALREADY_EXISTS });
    const createDup = await notificationsRoute.actions.create(
      /** @type {any} */ ({ locals, params: { slug }, request: validCreate() }),
    );
    assert.equal(/** @type {any} */ (createDup).status, 409);
    assert.equal(
      /** @type {any} */ (createDup).data.problem,
      "A channel with this name already exists.",
    );
    assert.deepEqual(/** @type {any} */ (createDup).data.fieldErrors, {
      name: "A channel with this name already exists.",
    });

    createError = Object.assign(new Error("limit"), { code: status.RESOURCE_EXHAUSTED });
    const createLimit = await notificationsRoute.actions.create(
      /** @type {any} */ ({ locals, params: { slug }, request: validCreate() }),
    );
    assert.equal(/** @type {any} */ (createLimit).status, 409);
    assert.match(/** @type {any} */ (createLimit).data.problem, /maximum of/);
    assert.equal("fieldErrors" in /** @type {any} */ (createLimit).data, false);

    createError = Object.assign(new Error("bad field"), { code: status.INVALID_ARGUMENT });
    const createInvalid = await notificationsRoute.actions.create(
      /** @type {any} */ ({ locals, params: { slug }, request: validCreate() }),
    );
    assert.equal(/** @type {any} */ (createInvalid).status, 400);

    createError = Object.assign(new Error("offline"), { code: status.UNAVAILABLE });
    const createUnavailable = await notificationsRoute.actions.create(
      /** @type {any} */ ({ locals, params: { slug }, request: validCreate() }),
    );
    assert.equal(/** @type {any} */ (createUnavailable).status, 502);

    updateError = Object.assign(new Error("duplicate"), { code: status.ALREADY_EXISTS });
    const updateDup = await notificationsRoute.actions.update(
      /** @type {any} */ ({ locals, params: { slug }, request: validUpdate() }),
    );
    assert.equal(/** @type {any} */ (updateDup).status, 409);
    assert.equal(
      /** @type {any} */ (updateDup).data.problem,
      "Another channel already uses that name.",
    );
    assert.deepEqual(/** @type {any} */ (updateDup).data.fieldErrors, {
      name: "Another channel already uses that name.",
    });

    updateError = Object.assign(new Error("missing"), { code: status.NOT_FOUND });
    const updateMissing = await notificationsRoute.actions.update(
      /** @type {any} */ ({ locals, params: { slug }, request: validUpdate() }),
    );
    assert.equal(/** @type {any} */ (updateMissing).status, 404);
    assert.deepEqual(/** @type {any} */ (updateMissing).data, {
      intent: "error",
      problem: "Channel not found or deleted.",
    });

    updateError = Object.assign(new Error("bad field"), { code: status.INVALID_ARGUMENT });
    const updateInvalid = await notificationsRoute.actions.update(
      /** @type {any} */ ({ locals, params: { slug }, request: validUpdate() }),
    );
    assert.equal(/** @type {any} */ (updateInvalid).status, 400);

    updateError = Object.assign(new Error("offline"), { code: status.UNAVAILABLE });
    const updateUnavailable = await notificationsRoute.actions.update(
      /** @type {any} */ ({ locals, params: { slug }, request: validUpdate() }),
    );
    assert.equal(/** @type {any} */ (updateUnavailable).status, 502);
  });

  it("orders delete focus recovery candidates for notification channels", async () => {
    const { captureDeleteFocusNeighbors, deleteFocusCandidateIds } =
      await vite.ssrLoadModule("/src/lib/list-focus.ts");

    const middle = captureDeleteFocusNeighbors(["21", "22", "23"], "22");
    assert.deepEqual(middle, { deletingId: "22", nextId: "23", prevId: "21" });
    assert.deepEqual(deleteFocusCandidateIds(middle, "deleted", "21"), ["23", "21"]);
    assert.deepEqual(deleteFocusCandidateIds(middle, "retained", "21"), ["22", "23", "21"]);

    const first = captureDeleteFocusNeighbors(["21", "22"], "21");
    assert.deepEqual(first, { deletingId: "21", nextId: "22", prevId: null });
    assert.deepEqual(deleteFocusCandidateIds(first, "deleted", "22"), ["22"]);
    assert.deepEqual(deleteFocusCandidateIds(first, "retained", "21"), ["21", "22"]);

    const last = captureDeleteFocusNeighbors(["21", "22"], "22");
    assert.deepEqual(last, { deletingId: "22", nextId: null, prevId: "21" });
    assert.deepEqual(deleteFocusCandidateIds(last, "deleted", "21"), ["21"]);
    assert.deepEqual(deleteFocusCandidateIds(last, "retained", "21"), ["22", "21"]);

    const sole = captureDeleteFocusNeighbors(["21"], "21");
    assert.deepEqual(sole, { deletingId: "21", nextId: null, prevId: null });
    assert.deepEqual(deleteFocusCandidateIds(sole, "deleted", null), []);
    assert.deepEqual(deleteFocusCandidateIds(sole, "retained", "21"), ["21"]);
  });

  it("marks event fieldset invalid on missing events and links Add channel at limit", async () => {
    const missingEventsRes = await fetch(`${origin}/projects/${slug}/notifications?/create`, {
      method: "POST",
      headers: { cookie: `garimpo_session=${token}`, origin, accept: "text/html" },
      body: new URLSearchParams({
        projectId: "7",
        kind: "telegram",
        name: "draft-alerts",
        telegramBotToken: "123456789:AAH1234567890_abcdef-12345",
        telegramChatId: "-1001",
      }),
    });
    assert.equal(missingEventsRes.status, 400);
    const missingEventsHtml = await missingEventsRes.text();
    assert.match(
      missingEventsHtml,
      /<fieldset[^>]*id="notify-events"[^>]*aria-describedby="notify-events-error"/,
    );
    assert.doesNotMatch(missingEventsHtml, /<fieldset[^>]*id="notify-events"[^>]*aria-invalid=/);
    assert.match(
      missingEventsHtml,
      new RegExp(
        '<input[^>]*id="notify-event-failure"[^>]*aria-invalid="true"' +
          '[^>]*aria-describedby="notify-events-error"',
      ),
    );
    assert.match(
      missingEventsHtml,
      /<p id="notify-events-error"[^>]*>Select at least one notification event\.<\/p>/,
    );

    storedChannels = Array.from({ length: 20 }, (_, index) => ({
      ...storedChannels[0],
      id: BigInt(100 + index),
      name: `channel-${index}`,
    }));
    const limitRes = await fetch(`${origin}/projects/${slug}/notifications`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(limitRes.status, 200);
    const limitHtml = await limitRes.text();
    assert.match(limitHtml, /id="notifications-limit-banner"/);
    assert.match(
      limitHtml,
      new RegExp(
        "<button(?=\\s)(?=[^>]*\\bdisabled\\b)" +
          '(?=[^>]*aria-describedby="notifications-limit-banner")' +
          "[^>]*>[\\s\\S]*?Add channel[\\s\\S]*?</button>",
      ),
    );
  });
});
