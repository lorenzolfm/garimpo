<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAnchorAttributes, HTMLButtonAttributes } from "svelte/elements";

  export type ButtonVariant = "primary" | "secondary" | "danger" | "destructive" | "success";

  interface CommonProps {
    variant?: ButtonVariant;
    size?: "sm" | "md";
    fullWidth?: boolean;
    class?: string;
    children: Snippet;
  }

  type Props = CommonProps &
    (
      | (Omit<HTMLButtonAttributes, keyof CommonProps> & { href?: never })
      | (Omit<HTMLAnchorAttributes, keyof CommonProps> & { href: string; disabled?: never })
    );

  let {
    variant = "primary",
    size = "md",
    fullWidth = false,
    class: className = "",
    children,
    ...rest
  }: Props = $props();

  const destructiveClasses =
    "border border-status-error-border bg-status-error-bg font-medium text-status-error-text " +
    "hover:border-status-error-dot/60";

  const variantClasses: Record<ButtonVariant, string> = {
    primary:
      "border border-transparent bg-accent font-semibold text-canvas " + "hover:bg-accent-hover",
    secondary:
      "border border-border-default bg-surface-subtle font-medium text-fg-primary " +
      "hover:border-border-strong hover:bg-surface-elevated",
    danger: destructiveClasses,
    destructive: destructiveClasses,
    success:
      "border border-status-ok-border bg-status-ok-bg font-medium text-status-ok-text " +
      "hover:border-status-ok-dot/60",
  };

  const sizeClasses = {
    sm: "px-3.5 py-1.5 text-xs",
    md: "px-4 py-2.5 text-sm",
  } as const;

  const baseClasses = $derived([
    "inline-flex items-center justify-center rounded-control transition-colors",
    "disabled:cursor-not-allowed disabled:opacity-50",
    variantClasses[variant],
    sizeClasses[size],
    fullWidth && "w-full",
    className,
  ]);
</script>

{#if rest.href !== undefined}
  <a {...rest} class={baseClasses}>
    {@render children()}
  </a>
{:else}
  <button {...rest} type={rest.type ?? "button"} class={baseClasses}>
    {@render children()}
  </button>
{/if}
