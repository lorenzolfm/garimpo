import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";

export const STATUS_DOT_CLASSES: Readonly<Record<StatusTone, string>> = {
  ok: "bg-status-ok-dot",
  error: "bg-status-error-dot",
  warning: "bg-status-warning-dot",
  info: "bg-status-info-dot",
  neutral: "bg-status-neutral-dot",
};

export const STATUS_TEXT_CLASSES: Readonly<Record<StatusTone, string>> = {
  ok: "text-status-ok-text",
  error: "text-status-error-text",
  warning: "text-status-warning-text",
  info: "text-status-info-text",
  neutral: "text-fg-muted",
};
