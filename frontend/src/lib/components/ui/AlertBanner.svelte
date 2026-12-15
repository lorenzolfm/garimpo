<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  export type AlertTone = "error" | "warning" | "info";

  interface Props extends HTMLAttributes<HTMLDivElement> {
    tone?: AlertTone;
    title?: string;
    message?: string;
    compact?: boolean;
    class?: string;
    children?: Snippet;
    actions?: Snippet;
  }

  let {
    tone = "error",
    title,
    message,
    compact = false,
    class: className = "",
    children,
    actions,
    ...rest
  }: Props = $props();

  const containerTones: Record<AlertTone, string> = {
    error: "border-status-error-border bg-status-error-bg text-status-error-text",
    warning: "border-amber-500/35 bg-amber-950/35 text-amber-200",
    info: "border-border-default bg-surface-elevated text-fg-secondary",
  };

  const titleTones: Record<AlertTone, string> = {
    error: "text-rose-100",
    warning: "text-amber-100",
    info: "text-fg-primary",
  };

  const iconTones: Record<AlertTone, string> = {
    error: "text-rose-300",
    warning: "text-amber-300",
    info: "text-zinc-400",
  };

  const WARNING_ICON_PATH =
    "M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 " + "1.71-3L13.71 3.86a2 2 0 0 0-3.42 0Z";
</script>

<div
  {...rest}
  role={tone === "info" ? "status" : "alert"}
  class={[
    "flex flex-col gap-3 rounded-lg border sm:flex-row sm:items-start sm:justify-between",
    compact ? "px-3.5 py-2.5 text-xs" : "px-4 py-3 text-sm",
    containerTones[tone],
    className,
  ]}
>
  <div class="flex min-w-0 items-start gap-2.5">
    <svg
      aria-hidden="true"
      class={["mt-0.5 h-4 w-4 shrink-0", iconTones[tone]]}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.75"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      {#if tone === "warning"}
        <path d={WARNING_ICON_PATH} />
        <line x1="12" x2="12" y1="9" y2="13" />
        <line x1="12" x2="12.01" y1="17" y2="17" />
      {:else}
        <circle cx="12" cy="12" r="10" />
        <line x1="12" x2="12" y1="8" y2="12" />
        <line x1="12" x2="12.01" y1="16" y2="16" />
      {/if}
    </svg>
    <div class="min-w-0 space-y-0.5 leading-relaxed">
      {#if title}
        <p class={["font-medium", titleTones[tone]]}>{title}</p>
      {/if}
      {#if children}
        <div>{@render children()}</div>
      {:else if message}
        <p>{message}</p>
      {/if}
    </div>
  </div>
  {#if actions}
    <div class="shrink-0 self-start sm:self-center">
      {@render actions()}
    </div>
  {/if}
</div>
