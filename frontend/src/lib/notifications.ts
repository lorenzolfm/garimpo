import { assertInvariant, assertNever } from "./invariant.ts";

export const NOTIFICATION_CHANNELS_PER_PROJECT_MAX = 20;
export const CHANNEL_NAME_MAX_LENGTH = 80;
export const WEBHOOK_URL_MAX_BYTES = 2048;
export const TELEGRAM_BOT_TOKEN_MAX_BYTES = 256;
export const SIGNING_SECRET_MAX_BYTES = 4096;

export type NotificationChannelKindView = "telegram" | "webhook";
export type NotificationEditorMode = "create" | "edit";
export type NotificationPendingAction =
  | { kind: "create" }
  | { kind: "edit" }
  | { kind: "test"; channelId: string }
  | { kind: "delete"; channelId: string };
export type NotificationDeliveryStatusView = "succeeded" | "failed";
export type TriggerEventFilterView = "push" | "pull_request" | "schedule" | "idle" | "manual";

export const TRIGGER_EVENT_OPTIONS: readonly {
  value: TriggerEventFilterView;
  label: string;
}[] = [
  { value: "push", label: "Push" },
  { value: "pull_request", label: "Pull request" },
  { value: "schedule", label: "Schedule" },
  { value: "idle", label: "Idle" },
  { value: "manual", label: "Manual" },
];

export interface ProjectNotificationChannelView {
  id: string;
  projectId: string;
  name: string;
  kind: NotificationChannelKindView;
  targetPreview: string;
  telegramChatId: string | null;
  hasSigningSecret: boolean;
  enabled: boolean;
  notifyOnFailure: boolean;
  notifyOnRecovery: boolean;
  notifyOnFuzzCrash: boolean;
  branchPattern: string | null;
  triggerEvents: TriggerEventFilterView[];
  lastDeliveryAt: string | null;
  lastDeliveryStatus: NotificationDeliveryStatusView | null;
  lastDeliveryHttpStatus: number | null;
  lastDeliveryError: string | null;
  createdAt: string;
  updatedAt: string;
}

export type NotificationsLoadState =
  | { kind: "loaded"; channels: ProjectNotificationChannelView[] }
  | { kind: "error"; problem: string };

export interface TestDeliveryView {
  delivered: boolean;
  httpStatus: number | null;
  error: string | null;
}

export type ValidationResult<T> = { ok: true; value: T } | { ok: false; error: string };

const utf8 = new TextEncoder();

export function parseChannelKind(
  value: FormDataEntryValue | null,
): NotificationChannelKindView | null {
  if (value === "telegram" || value === "webhook") {
    return value;
  }
  return null;
}

export function validateChannelName(raw: string): ValidationResult<string> {
  const value = raw.trim();
  if (value.length === 0) {
    return { ok: false, error: "Channel name is required." };
  }
  if ([...value].length > CHANNEL_NAME_MAX_LENGTH) {
    return {
      ok: false,
      error: `Channel name must be at most ${CHANNEL_NAME_MAX_LENGTH} characters.`,
    };
  }
  if ([...value].some((ch) => ch.charCodeAt(0) < 0x20 || ch.charCodeAt(0) === 0x7f)) {
    return { ok: false, error: "Channel name cannot contain control characters." };
  }
  return { ok: true, value };
}

export function validateTelegramBotToken(raw: string): ValidationResult<string> {
  const value = raw.trim();
  if (value.length === 0) {
    return { ok: false, error: "Telegram bot token is required." };
  }
  if (utf8.encode(value).length > TELEGRAM_BOT_TOKEN_MAX_BYTES) {
    return { ok: false, error: "Telegram bot token is too long." };
  }
  const parts = value.split(":");
  if (parts.length !== 2) {
    return { ok: false, error: "Telegram bot token must have the format <bot_id>:<secret>." };
  }
  const [botId, secret] = parts;
  if (!/^\d{1,20}$/.test(botId) || !/^[A-Za-z0-9_-]{16,}$/.test(secret)) {
    return { ok: false, error: "Telegram bot token format is invalid." };
  }
  return { ok: true, value };
}

export function validateTelegramChatId(raw: string): ValidationResult<string> {
  const value = raw.trim();
  if (value.length === 0) {
    return { ok: false, error: "Telegram chat ID is required." };
  }
  if (!/^-?\d{1,20}$/.test(value) && !/^@[A-Za-z0-9_]{5,32}$/.test(value)) {
    return {
      ok: false,
      error: "Telegram chat ID must be a numeric chat ID (e.g. -1001234567890) or @channel.",
    };
  }
  return { ok: true, value };
}

export function validateWebhookUrl(raw: string): ValidationResult<string> {
  const value = raw.trim();
  if (value.length === 0) {
    return { ok: false, error: "Webhook URL is required." };
  }
  if (utf8.encode(value).length > WEBHOOK_URL_MAX_BYTES) {
    return { ok: false, error: "Webhook URL exceeds the 2,048-byte limit." };
  }
  let parsed: URL;
  try {
    parsed = new URL(value);
  } catch {
    return { ok: false, error: "Webhook URL is not a valid URL." };
  }
  if (parsed.protocol !== "https:") {
    return { ok: false, error: "Webhook URL must use HTTPS." };
  }
  if (parsed.username !== "" || parsed.password !== "") {
    return { ok: false, error: "Webhook URL must not include embedded credentials." };
  }
  if (parsed.hash !== "") {
    return { ok: false, error: "Webhook URL must not include a fragment." };
  }
  const host = parsed.hostname.toLowerCase();
  if (host === "localhost" || host.endsWith(".localhost") || host.endsWith(".local")) {
    return { ok: false, error: "Webhook host cannot target localhost or local domains." };
  }
  return { ok: true, value };
}

export function validateOptionalSigningSecret(raw: string): ValidationResult<Uint8Array | null> {
  if (raw.length === 0) {
    return { ok: true, value: null };
  }
  const encoded = utf8.encode(raw);
  if (encoded.length > SIGNING_SECRET_MAX_BYTES) {
    return { ok: false, error: "Signing secret exceeds the 4,096-byte limit." };
  }
  return { ok: true, value: encoded };
}

export function validateOptionalBranchPattern(raw: string): ValidationResult<string | null> {
  const value = raw.trim();
  if (value.length === 0) {
    return { ok: true, value: null };
  }
  if (!value.startsWith("refs/heads/") && !value.startsWith("refs/tags/")) {
    return {
      ok: false,
      error: "Branch pattern must start with refs/heads/ or refs/tags/.",
    };
  }
  if (value.length > 256 || /\s/.test(value)) {
    return { ok: false, error: "Branch pattern must be at most 256 non-whitespace characters." };
  }
  return { ok: true, value };
}

export function parseTriggerEvents(entries: FormDataEntryValue[]): TriggerEventFilterView[] {
  return TRIGGER_EVENT_OPTIONS.map((option) => option.value).filter((value) =>
    entries.includes(value),
  );
}

export interface NotificationEscapeKeyEvent {
  readonly key: string;
  readonly altKey: boolean;
  readonly ctrlKey: boolean;
  readonly metaKey: boolean;
  readonly shiftKey: boolean;
  readonly isComposing: boolean;
  readonly defaultPrevented: boolean;
}

export interface NotificationEscapeDismissContext {
  readonly panelOpen: boolean;
  readonly hasPendingAction: boolean;
  readonly hasExternalOpenDialog: boolean;
}

export function shouldDismissNotificationPanelOnKeydown(
  event: NotificationEscapeKeyEvent,
  context: NotificationEscapeDismissContext,
): boolean {
  assertInvariant(typeof event.key === "string", "keydown event.key must be a string");
  assertInvariant(
    typeof context.panelOpen === "boolean",
    "escape dismiss context.panelOpen must be a boolean",
  );
  assertInvariant(
    typeof context.hasPendingAction === "boolean",
    "escape dismiss context.hasPendingAction must be a boolean",
  );
  assertInvariant(
    typeof context.hasExternalOpenDialog === "boolean",
    "escape dismiss context.hasExternalOpenDialog must be a boolean",
  );

  if (!context.panelOpen) {
    return false;
  }
  if (context.hasPendingAction || context.hasExternalOpenDialog) {
    return false;
  }
  if (event.key !== "Escape") {
    return false;
  }
  if (event.isComposing || event.defaultPrevented) {
    return false;
  }
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
    return false;
  }
  return true;
}

export function editorSubmitLabel(
  mode: NotificationEditorMode,
  pending: NotificationPendingAction | null,
): string {
  assertInvariant(
    mode === "create" || mode === "edit",
    `unknown notification editor mode: ${String(mode)}`,
  );
  if (pending !== null) {
    assertInvariant(
      pending.kind === "create" ||
        pending.kind === "edit" ||
        pending.kind === "test" ||
        pending.kind === "delete",
      `unknown notification pending action: ${String((pending as { kind?: unknown }).kind)}`,
    );
  }
  switch (mode) {
    case "edit":
      return pending?.kind === "edit" ? "Saving..." : "Save changes";
    case "create":
      return pending?.kind === "create" ? "Creating..." : "Create channel";
    default:
      return assertNever(mode, "NotificationEditorMode");
  }
}

export function formatSubscribedEvents(channel: ProjectNotificationChannelView): string[] {
  const labels: string[] = [];
  if (channel.notifyOnFailure) labels.push("Run failed");
  if (channel.notifyOnRecovery) labels.push("Run recovered");
  if (channel.notifyOnFuzzCrash) labels.push("Fuzz crash");
  return labels;
}
