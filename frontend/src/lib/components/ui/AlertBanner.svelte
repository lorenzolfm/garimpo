<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  export type AlertTone = "error" | "status" | "warning" | "ok";

  interface Props extends Omit<HTMLAttributes<HTMLDivElement>, "role" | "class" | "children"> {
    tone?: AlertTone;
    role?: "alert" | "status";
    class?: string;
    children: Snippet;
    action?: Snippet;
  }

  let { tone = "error", role, class: className = "", children, action, ...rest }: Props = $props();

  const resolvedRole = $derived(role ?? (tone === "error" ? "alert" : "status"));

  const toneClasses: Record<AlertTone, string> = {
    error: "border-status-error-border bg-status-error-bg text-status-error-text",
    status: "border-status-neutral-border bg-status-neutral-bg text-status-neutral-text",
    warning: "border-amber-500/40 bg-amber-950/40 text-amber-200",
    ok: "border-status-ok-border bg-status-ok-bg text-status-ok-text",
  };
</script>

<div
  {...rest}
  role={resolvedRole}
  class={[
    "rounded-lg border px-4 py-3 text-sm",
    toneClasses[tone],
    action && "flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between",
    className,
  ]}
>
  {#if action}
    <div class="min-w-0">
      {@render children()}
    </div>
    <div class="shrink-0 self-start sm:self-auto">
      {@render action()}
    </div>
  {:else}
    {@render children()}
  {/if}
</div>
