import assert from "node:assert/strict";
import test from "node:test";
import {
  formatSubscribedEvents,
  parseChannelKind,
  parseTriggerEvents,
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
