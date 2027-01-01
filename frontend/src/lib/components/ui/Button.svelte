<script module lang="ts">
  import { assertInvariant } from "$lib/invariant";
  import type { ClassValue } from "svelte/elements";
  import { resolveControlHeightClasses, type FormControlSize } from "./form-control";

  export type ButtonVariant =
    "primary" | "secondary" | "danger" | "destructive" | "success" | "warning" | "plain";

  export type ButtonSize = FormControlSize;
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAnchorAttributes, HTMLButtonAttributes } from "svelte/elements";

  interface CommonProps {
    variant?: ButtonVariant;
    size?: ButtonSize;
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

  const sizeBaseClasses: Readonly<Record<ButtonSize, string>> = {
    sm: "px-3.5 py-1.5 text-xs",
    md: "px-4 py-2.5 text-sm",
  };

  const baseClasses = $derived.by(() => {
    if (variant === "plain") {
      return [
        "transition-colors disabled:cursor-not-allowed disabled:opacity-50",
        fullWidth && "w-full",
        className,
      ];
    }
    assertInvariant(
      Object.hasOwn(variantClasses, variant),
      `unknown Button variant ${String(variant)}`,
    );
    assertInvariant(Object.hasOwn(sizeBaseClasses, size), `unknown Button size ${String(size)}`);
    return [
      "inline-flex items-center justify-center rounded-control transition-colors",
      "disabled:cursor-not-allowed disabled:opacity-50",
      variantClasses[variant],
      sizeBaseClasses[size],
      resolveControlHeightClasses(size, className),
      fullWidth && "w-full",
      className,
    ];
  });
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
