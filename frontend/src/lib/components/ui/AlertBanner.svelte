<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  export type AlertTone = "error" | "status" | "warning" | "ok";
  export type AlertRole = "alert" | "status";

  interface Props extends Omit<
    HTMLAttributes<HTMLDivElement>,
    "role" | "aria-live" | "class" | "children"
  > {
    tone?: AlertTone;
    role?: AlertRole;
    class?: string;
    children: Snippet;
    action?: Snippet;
  }

  let { tone = "error", role, class: className = "", children, action, ...rest }: Props = $props();

  const toneClasses: Record<AlertTone, string> = {
    error: "border-status-error-border bg-status-error-bg text-status-error-text",
    status: "border-status-neutral-border bg-status-neutral-bg text-status-neutral-text",
    warning: "border-amber-500/40 bg-amber-950/40 text-amber-200",
    ok: "border-status-ok-border bg-status-ok-bg text-status-ok-text",
  };

  const resolved = $derived.by(() => {
    if (!Object.hasOwn(toneClasses, tone)) {
      throw new Error(`Invariant violation: unknown AlertTone ${String(tone)}`);
    }
    if (Object.hasOwn(rest, "aria-live")) {
      throw new Error("Invariant violation: AlertBanner manages live politeness via role");
    }
    const resolvedRole: AlertRole = role ?? (tone === "error" ? "alert" : "status");
    if (resolvedRole !== "alert" && resolvedRole !== "status") {
      throw new Error(`Invariant violation: unknown AlertRole ${String(resolvedRole)}`);
    }
    return {
      toneClass: toneClasses[tone],
      role: resolvedRole,
    };
  });
</script>

<div
  {...rest}
  role={resolved.role}
  class={[
    "rounded-lg border px-4 py-3 text-sm",
    resolved.toneClass,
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
