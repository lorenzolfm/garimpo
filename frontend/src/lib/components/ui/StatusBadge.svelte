<script lang="ts">
  export type StatusTone = "ok" | "error" | "neutral";
  export type StatusSize = "sm" | "md";

  interface Props {
    tone: StatusTone;
    label: string;
    pulse?: boolean;
    live?: boolean;
    size?: StatusSize;
  }

  let { tone, label, pulse = false, live = true, size = "md" }: Props = $props();

  const containerTones: Record<StatusTone, string> = {
    ok: "border-status-ok-border bg-status-ok-bg text-status-ok-text",
    error: "border-status-error-border bg-status-error-bg text-status-error-text",
    neutral: "border-status-neutral-border bg-status-neutral-bg text-status-neutral-text",
  };

  const dotTones: Record<StatusTone, string> = {
    ok: "bg-status-ok-dot",
    error: "bg-status-error-dot",
    neutral: "bg-status-neutral-dot",
  };

  const containerSizes: Record<StatusSize, string> = {
    sm: "gap-1.5 px-2.5 py-0.5",
    md: "gap-2.5 px-3.5 py-1.5",
  };

  const dotSizes: Record<StatusSize, string> = {
    sm: "h-1.5 w-1.5",
    md: "h-2 w-2",
  };

  const labelSizes: Record<StatusSize, string> = {
    sm: "font-mono text-xs",
    md: "font-mono text-xs font-medium tracking-tight",
  };
</script>

<div
  role={live ? "status" : undefined}
  class={[
    "inline-flex items-center rounded-full border",
    containerSizes[size],
    containerTones[tone],
  ]}
>
  <span
    aria-hidden="true"
    class={["shrink-0 rounded-full", dotSizes[size], dotTones[tone], pulse && "animate-pulse"]}
  ></span>
  <span class={labelSizes[size]}>{label}</span>
</div>
