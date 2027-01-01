import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import { assertInvariant } from "$lib/invariant";

export type WebhookDeliveryStatusName =
  | "accepted"
  | "deduplicated"
  | "duplicate"
  | "ignored"
  | "rejected"
  | "bad_request"
  | "invalid_signature"
  | "unknown";

export interface WebhookDeliveryView {
  deliveryId: string;
  eventName: string;
  receivedAt: string | null;
  status: WebhookDeliveryStatusName;
  reason: string | null;
  httpStatus: number | null;
  projectId: string | null;
  githubRepoId: string | null;
  action: string | null;
  refName: string | null;
  headSha: string | null;
  actor: string | null;
  runId: string | null;
  deduplicatedRunId: string | null;
  jobId: string | null;
  replayedFromDeliveryId: string | null;
  payloadAvailable: boolean;
  payloadExpired: boolean;
  payloadBytes: number | null;
  payloadExpiresAt: string | null;
}

export interface WebhookDeliveryDetailView {
  delivery: WebhookDeliveryView;
  payloadJson: string | null;
}

export type WebhookDeliveriesLoadState =
  | {
      kind: "loaded";
      deliveries: WebhookDeliveryView[];
      nextBeforeDeliveryId: string | null;
    }
  | {
      kind: "error";
      problem: string;
    };

export const WEBHOOK_STATUS_OPTIONS: ReadonlyArray<{
  value: WebhookDeliveryStatusName;
  label: string;
}> = [
  { value: "accepted", label: "Accepted" },
  { value: "deduplicated", label: "Deduplicated" },
  { value: "duplicate", label: "Duplicate" },
  { value: "ignored", label: "Ignored" },
  { value: "rejected", label: "Rejected" },
  { value: "bad_request", label: "Bad request" },
  { value: "invalid_signature", label: "Invalid signature" },
];

export const WEBHOOK_EVENT_OPTIONS: ReadonlyArray<string> = [
  "push",
  "pull_request",
  "check_run",
  "check_suite",
  "ping",
];

export function resolveWebhookEventOptions(selectedEvent: string | null): ReadonlyArray<string> {
  if (selectedEvent === null) {
    return WEBHOOK_EVENT_OPTIONS;
  }
  assertInvariant(
    parseWebhookEventFilter(selectedEvent) === selectedEvent,
    `selected webhook event must be a parsed filter: ${JSON.stringify(selectedEvent)}`,
  );
  if (WEBHOOK_EVENT_OPTIONS.includes(selectedEvent)) {
    return WEBHOOK_EVENT_OPTIONS;
  }
  return [...WEBHOOK_EVENT_OPTIONS, selectedEvent];
}

const VALID_STATUS_SET = new Set<string>(WEBHOOK_STATUS_OPTIONS.map((o) => o.value));

export function parseWebhookStatusFilter(raw: string | null): WebhookDeliveryStatusName | null {
  const trimmed = raw?.trim().toLowerCase() ?? "";
  if (!trimmed || !VALID_STATUS_SET.has(trimmed)) {
    return null;
  }
  return trimmed as WebhookDeliveryStatusName;
}

export function parseWebhookEventFilter(raw: string | null): string | null {
  const trimmed = raw?.trim() ?? "";
  if (!trimmed || trimmed.length > 64) {
    return null;
  }
  return trimmed;
}

export function parseWebhookCursor(raw: string | null): string | null {
  const trimmed = raw?.trim() ?? "";
  if (!trimmed || trimmed.length > 128) {
    return null;
  }
  return trimmed;
}

export function webhookPageHref(
  basePath: string,
  filters: { status: string | null; event: string | null; before: string | null },
): string {
  const params = new URLSearchParams();
  if (filters.status) {
    params.set("status", filters.status);
  }
  if (filters.event) {
    params.set("event", filters.event);
  }
  if (filters.before) {
    params.set("before", filters.before);
  }
  const query = params.toString();
  return query ? `${basePath}?${query}` : basePath;
}

export function webhookStatusMeta(status: WebhookDeliveryStatusName): {
  label: string;
  tone: StatusTone;
} {
  switch (status) {
    case "accepted":
      return { label: "accepted", tone: "ok" };
    case "deduplicated":
      return { label: "deduplicated", tone: "info" };
    case "duplicate":
      return { label: "duplicate", tone: "neutral" };
    case "ignored":
      return { label: "ignored", tone: "warning" };
    case "rejected":
      return { label: "rejected", tone: "error" };
    case "bad_request":
      return { label: "bad request", tone: "error" };
    case "invalid_signature":
      return { label: "invalid signature", tone: "error" };
    case "unknown":
      return { label: "recorded", tone: "neutral" };
  }
}

export function formatWebhookPayload(raw: string | null): string | null {
  if (raw === null) {
    return null;
  }
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}

export function formatPayloadBytes(bytes: number | null): string {
  if (bytes === null || bytes < 0) {
    return "—";
  }
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KiB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

const PAYLOAD_EXPIRED_REASON = "Stored payload expired: the newest 500 are kept, for up to 7 days.";

export const PAYLOAD_MISSING_REASON = "No raw payload is stored for this delivery.";

export function inspectDisabledReason(delivery: WebhookDeliveryView): string | null {
  if (delivery.payloadAvailable) {
    return null;
  }
  if (delivery.payloadExpired) {
    return PAYLOAD_EXPIRED_REASON;
  }
  return PAYLOAD_MISSING_REASON;
}

export function replayDisabledReason(delivery: WebhookDeliveryView): string | null {
  if (delivery.status === "invalid_signature") {
    return "Unverified payloads are never stored and cannot be replayed.";
  }
  if (delivery.payloadExpired) {
    return PAYLOAD_EXPIRED_REASON;
  }
  if (!delivery.payloadAvailable) {
    return "Payload is not available for replay.";
  }
  return null;
}

export function shortSha(sha: string | null): string | null {
  if (!sha) {
    return null;
  }
  return sha.length > 8 ? sha.slice(0, 8) : sha;
}
