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

export const STATUS_SURFACE_CLASSES: Readonly<Record<StatusTone, string>> = {
  ok: "border-status-ok-border bg-status-ok-bg text-status-ok-text",
  error: "border-status-error-border bg-status-error-bg text-status-error-text",
  warning: "border-status-warning-border bg-status-warning-bg text-status-warning-text",
  info: "border-status-info-border bg-status-info-bg text-status-info-text",
  neutral: "border-status-neutral-border bg-status-neutral-bg text-status-neutral-text",
};
