<script lang="ts">
  import type { Snippet } from "svelte";
  import type { ClassValue, HTMLAnchorAttributes, HTMLButtonAttributes } from "svelte/elements";

  export type ButtonVariant =
    "primary" | "secondary" | "danger" | "destructive" | "success" | "warning" | "plain";

  interface CommonProps {
    variant?: ButtonVariant;
    size?: "sm" | "md";
    fullWidth?: boolean;
    class?: ClassValue;
  }

  type Content = { children: Snippet } | { children?: never; "aria-label": string };

  type Props = CommonProps &
    Content &
    (
      | (Omit<HTMLButtonAttributes, keyof CommonProps> & {
          href?: never;
          element?: HTMLButtonElement;
        })
      | (Omit<HTMLAnchorAttributes, keyof CommonProps> & {
          href: string;
          disabled?: never;
          element?: HTMLAnchorElement;
        })
    );

  let {
    variant = "primary",
    size = "md",
    fullWidth = false,
    element = $bindable(),
    class: className = "",
    children,
    ...rest
  }: Props = $props();

  const destructiveClasses =
    "border border-status-error-dot bg-status-error-bg font-medium text-status-error-text " +
    "hover:border-status-error-text";

  const variantClasses: Record<Exclude<ButtonVariant, "plain">, string> = {
    primary:
      "border border-accent-border bg-accent font-semibold text-accent-text " +
      "hover:bg-accent-hover",
    secondary:
      "border border-border-control bg-surface-subtle font-medium text-fg-primary " +
      "hover:border-fg-secondary hover:bg-surface-elevated",
    danger: destructiveClasses,
    destructive: destructiveClasses,
    success:
      "border border-status-ok-dot bg-status-ok-bg font-medium text-status-ok-text " +
      "hover:border-status-ok-text",
    warning:
      "border border-status-warning-dot bg-status-warning-bg font-medium " +
      "text-status-warning-text hover:border-status-warning-text hover:bg-surface-elevated",
  };

  const sizeClasses = {
    sm: "min-h-11 sm:min-h-9 px-3.5 py-1.5 text-xs",
    md: "min-h-11 sm:min-h-10 px-4 py-2.5 text-sm",
  } as const;

  const baseClasses = $derived(
    variant === "plain"
      ? [
          "transition-colors disabled:cursor-not-allowed disabled:opacity-50",
          fullWidth && "w-full",
          className,
        ]
      : [
          "inline-flex items-center justify-center rounded-control transition-colors",
          "disabled:cursor-not-allowed disabled:opacity-50",
          variantClasses[variant],
          sizeClasses[size],
          fullWidth && "w-full",
          className,
        ],
  );
</script>

{#if rest.href !== undefined}
  <a bind:this={element} {...rest} class={baseClasses}>
    {@render children?.()}
  </a>
{:else}
  <button bind:this={element} type={rest.type ?? "button"} {...rest} class={baseClasses}>
    {@render children?.()}
  </button>
{/if}
