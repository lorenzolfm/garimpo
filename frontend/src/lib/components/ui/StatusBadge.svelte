<script lang="ts">
  export type StatusTone = "ok" | "error" | "neutral";

  interface Props {
    tone: StatusTone;
    label: string;
    pulse?: boolean;
  }

  let { tone, label, pulse = false }: Props = $props();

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
</script>

<div
  role="status"
  class="inline-flex items-center gap-2.5 rounded-full border px-3.5 py-1.5 {containerTones[tone]}"
>
  <span
    aria-hidden="true"
    class={["h-2 w-2 shrink-0 rounded-full", dotTones[tone], pulse && "animate-pulse"]}
  ></span>
  <span class="font-mono text-xs font-medium tracking-tight">{label}</span>
</div>
