<script lang="ts">
  import type { Snippet } from "svelte";

  export type AlertTone = "error" | "success" | "warning" | "info";

  interface Props {
    tone: AlertTone;
    role?: "alert" | "status";
    title?: string;
    class?: string;
    children: Snippet;
  }

  let { tone, role, title, class: className = "", children }: Props = $props();

  const resolvedRole = $derived(role ?? (tone === "error" ? "alert" : "status"));

  const toneClasses: Record<AlertTone, string> = {
    error: "border-status-error-border bg-status-error-bg text-status-error-text",
    success: "border-status-ok-border bg-status-ok-bg text-status-ok-text",
    warning: "border-status-warning-border bg-status-warning-bg text-status-warning-text",
    info: "border-status-info-border bg-status-info-bg text-status-info-text",
  };
</script>

<div
  role={resolvedRole}
  class={["rounded-control border px-4 py-3 text-sm", toneClasses[tone], className]}
>
  {#if title}
    <p class="font-semibold text-fg-primary">{title}</p>
    <div class="mt-1">
      {@render children()}
    </div>
  {:else}
    {@render children()}
  {/if}
</div>
