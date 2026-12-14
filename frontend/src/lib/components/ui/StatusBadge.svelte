<script lang="ts">
  export type StatusTone = "ok" | "error" | "warning" | "info" | "neutral";

  interface Props {
    tone: StatusTone;
    label: string;
    pulse?: boolean;
    size?: "sm" | "md";
    live?: boolean;
  }

  let { tone, label, pulse = false, size = "md", live = true }: Props = $props();

  const containerTones: Record<StatusTone, string> = {
    ok: "border-status-ok-border bg-status-ok-bg text-status-ok-text",
    error: "border-status-error-border bg-status-error-bg text-status-error-text",
    warning: "border-status-warning-border bg-status-warning-bg text-status-warning-text",
    info: "border-status-info-border bg-status-info-bg text-status-info-text",
    neutral: "border-status-neutral-border bg-status-neutral-bg text-status-neutral-text",
  };

  const dotTones: Record<StatusTone, string> = {
    ok: "bg-status-ok-dot",
    error: "bg-status-error-dot",
    warning: "bg-status-warning-dot",
    info: "bg-status-info-dot",
    neutral: "bg-status-neutral-dot",
  };

  const sizeClasses = {
    sm: "gap-1.5 px-2.5 py-0.5 text-xs",
    md: "gap-2.5 px-3.5 py-1.5 text-xs",
  } as const;

  const dotSizes = {
    sm: "h-1.5 w-1.5",
    md: "h-2 w-2",
  } as const;
</script>

<span
  role={live ? "status" : undefined}
  class={["inline-flex items-center rounded-full border", sizeClasses[size], containerTones[tone]]}
>
  <span
    aria-hidden="true"
    class={["shrink-0 rounded-full", dotSizes[size], dotTones[tone], pulse && "animate-pulse"]}
  ></span>
  <span class="font-mono font-medium tracking-tight">{label}</span>
</span>
