import type { InboxStateName } from "$lib/inbox";
import { assertInvariant } from "$lib/invariant";
import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";

export const COMPACT_ROW_MAX_HEIGHT_PX = 40;
export const SKELETON_DELAY_MS = 200;
export const SKELETON_DELAY_MS_MAX = 10_000;
export const SKELETON_COUNT_MAX = 32;
export const VISUAL_VIEWPORTS = [
  { name: "desktop-1280", width: 1280, height: 771 },
  { name: "desktop-1440", width: 1440, height: 900 },
] as const;

assertInvariant(COMPACT_ROW_MAX_HEIGHT_PX > 0, "COMPACT_ROW_MAX_HEIGHT_PX must be positive");
assertInvariant(
  SKELETON_DELAY_MS >= 0 && SKELETON_DELAY_MS <= SKELETON_DELAY_MS_MAX,
  "SKELETON_DELAY_MS must be within [0, SKELETON_DELAY_MS_MAX]",
);
assertInvariant(SKELETON_COUNT_MAX > 0, "SKELETON_COUNT_MAX must be positive");
assertInvariant(VISUAL_VIEWPORTS.length > 0, "VISUAL_VIEWPORTS must not be empty");

export const PRIMARY_ACTION_RULE = {
  buttonVariant: "primary" as const,
  allowedSources: [
    "lib/components/BrandMark.svelte",
    "lib/components/ui/Button.svelte",
    "routes/+error.svelte",
  ] as const,
};

export const SURFACE_TOKENS = {
  canvas: "var(--color-canvas)",
  surface: "var(--color-surface)",
  header: "var(--color-surface-header)",
  elevated: "var(--color-surface-elevated)",
  subtle: "var(--color-surface-subtle)",
} as const;

export const BORDER_TOKENS = {
  subtle: "var(--color-border-subtle)",
  default: "var(--color-border-default)",
  strong: "var(--color-border-strong)",
  control: "var(--color-border-control)",
} as const;

export const FOREGROUND_TOKENS = {
  primary: "var(--color-fg-primary)",
  secondary: "var(--color-fg-secondary)",
  muted: "var(--color-fg-muted)",
} as const;

export const HEADING_CLASSES = {
  pageTitle: "text-[22px] leading-7 font-semibold tracking-tight text-fg-primary",
  sectionTitle: "text-sm font-semibold tracking-tight text-fg-primary",
  eyebrow: "font-mono text-[11px] font-medium tracking-wider text-fg-muted uppercase",
} as const;

export type ExtraLifecycleState =
  | "done"
  | "failed"
  | "running"
  | "leased"
  | "queued"
  | "pending"
  | "waiting"
  | "succeeded"
  | "cancelled"
  | "preempted"
  | "skipped"
  | "crashed"
  | "timed_out"
  | "worker_lost"
  | "stopping"
  | "incomplete"
  | "active"
  | "scheduled"
  | "online"
  | "offline"
  | "ok"
  | "error";

export type LifecycleState = InboxStateName | ExtraLifecycleState;

export type LifecycleFamily = "suggested" | "in-progress" | "ready-for-review" | "done" | "failed";

export interface LifecycleVisual {
  readonly family: LifecycleFamily;
  readonly tone: StatusTone;
  readonly textClass: string;
  readonly label: string;
}

const TONE_TEXT_CLASS: Record<StatusTone, string> = {
  ok: "text-status-ok-text",
  error: "text-status-error-text",
  warning: "text-status-warning-text",
  info: "text-status-info-text",
  neutral: "text-fg-secondary",
};

function visual(family: LifecycleFamily, tone: StatusTone, label: string): LifecycleVisual {
  return { family, tone, textClass: TONE_TEXT_CLASS[tone], label };
}

export const LIFECYCLE_VISUALS: Readonly<Record<LifecycleState, LifecycleVisual>> = {
  suggested: visual("suggested", "warning", "Suggested"),
  held: visual("suggested", "warning", "Held"),
  reflect: visual("suggested", "warning", "Did it work?"),
  "cant-tell": visual("suggested", "warning", "Can't tell if it's fixed"),
  queued: visual("suggested", "warning", "Queued"),
  pending: visual("suggested", "warning", "Pending"),
  waiting: visual("suggested", "warning", "Waiting"),

  "in-progress": visual("in-progress", "info", "In progress"),
  filing: visual("in-progress", "info", "Being filed"),
  filed: visual("in-progress", "info", "Issue open"),
  measuring: visual("in-progress", "info", "Measuring the fix"),
  verifying: visual("in-progress", "info", "Verifying"),
  running: visual("in-progress", "info", "Running"),
  leased: visual("in-progress", "info", "Leased"),
  stopping: visual("in-progress", "info", "Stopping"),
  active: visual("in-progress", "info", "Active"),

  "ready-for-review": visual("ready-for-review", "ok", "Ready for review"),
  fixed: visual("ready-for-review", "ok", "Fixed"),
  succeeded: visual("ready-for-review", "ok", "Succeeded"),
  online: visual("ready-for-review", "ok", "Online"),
  ok: visual("ready-for-review", "ok", "Healthy"),

  done: visual("done", "neutral", "Done"),
  closed: visual("done", "neutral", "Closed"),
  resolved: visual("done", "neutral", "Resolved"),
  dismissed: visual("done", "neutral", "Dismissed"),
  snoozed: visual("done", "neutral", "Snoozed"),
  muted: visual("done", "neutral", "Muted"),
  stopped: visual("done", "neutral", "Stopped by itself"),
  cancelled: visual("done", "neutral", "Cancelled"),
  preempted: visual("done", "neutral", "Preempted"),
  skipped: visual("done", "neutral", "Skipped"),
  scheduled: visual("done", "neutral", "Scheduled"),
  offline: visual("done", "neutral", "Offline"),

  failed: visual("failed", "error", "Failed"),
  "got-worse": visual("failed", "error", "Got worse"),
  "not-fixed": visual("failed", "error", "Not fixed"),
  "check-now": visual("failed", "error", "Check now"),
  crashed: visual("failed", "error", "Crashed"),
  timed_out: visual("failed", "error", "Timed out"),
  worker_lost: visual("failed", "error", "Worker lost"),
  incomplete: visual("failed", "error", "Incomplete"),
  error: visual("failed", "error", "Error"),
};

export function isLifecycleState(value: string): value is LifecycleState {
  assertInvariant(typeof value === "string", "lifecycle state must be a string");
  return Object.hasOwn(LIFECYCLE_VISUALS, value);
}

export function lifecycleVisual(state: LifecycleState): LifecycleVisual {
  assertInvariant(isLifecycleState(state), `unknown LifecycleState ${String(state)}`);
  return LIFECYCLE_VISUALS[state];
}

export function lifecycleTone(state: LifecycleState): StatusTone {
  return lifecycleVisual(state).tone;
}

export function runLifecycleState(state: string): LifecycleState | null {
  assertInvariant(typeof state === "string", "run lifecycle state must be a string");
  return isLifecycleState(state) ? state : null;
}
