<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  export type AlertTone = "error" | "status" | "warning" | "ok";
  export type AlertRole = "alert" | "status";

  interface Props extends Omit<
    HTMLAttributes<HTMLDivElement>,
    "role" | "aria-live" | "class" | "children" | "title"
  > {
    tone?: AlertTone;
    title?: string;
    role?: AlertRole;
    class?: string;
    children: Snippet;
    action?: Snippet;
  }

  let {
    tone = "error",
    title,
    role,
    class: className = "",
    children,
    action,
    ...rest
  }: Props = $props();

  const toneClasses: Record<AlertTone, string> = {
    error: "border-status-error-border bg-status-error-bg text-status-error-text",
    status: "border-status-neutral-border bg-status-neutral-bg text-status-neutral-text",
    warning: "border-status-warning-border bg-status-warning-bg text-status-warning-text",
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
    "rounded-control border px-4 py-3 text-sm",
    resolved.toneClass,
    action && "flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between",
    className,
  ]}
>
  {#if action}
    <div class="min-w-0">
      {#if title}
        <p class="font-semibold text-fg-primary">{title}</p>
        <div class="mt-1">
          {@render children()}
        </div>
      {:else}
        {@render children()}
      {/if}
    </div>
    <div class="shrink-0 self-start sm:self-auto">
      {@render action()}
    </div>
  {:else if title}
    <p class="font-semibold text-fg-primary">{title}</p>
    <div class="mt-1">
      {@render children()}
    </div>
  {:else}
    {@render children()}
  {/if}
</div>
