<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";

  export type ButtonVariant = "primary" | "secondary" | "destructive" | "success";

  interface Props extends Omit<HTMLButtonAttributes, "class"> {
    variant?: ButtonVariant;
    size?: "sm" | "md";
    fullWidth?: boolean;
    href?: string;
    class?: string;
    children: Snippet;
  }

  let {
    variant = "primary",
    size = "md",
    fullWidth = false,
    href,
    type = "button",
    class: className = "",
    children,
    ...rest
  }: Props = $props();

  const variantClasses: Record<ButtonVariant, string> = {
    primary:
      "border border-transparent bg-accent font-semibold text-canvas shadow-sm " +
      "hover:bg-accent-hover",
    secondary:
      "border border-border-default bg-surface-subtle font-medium text-fg-primary " +
      "hover:border-border-strong hover:bg-surface-elevated",
    destructive:
      "border border-status-error-border bg-status-error-bg font-medium text-status-error-text " +
      "hover:border-status-error-dot/60",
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

{#if href}
  <a {href} class={baseClasses}>
    {@render children()}
  </a>
{:else}
  <button {type} class={baseClasses} {...rest}>
    {@render children()}
  </button>
{/if}
