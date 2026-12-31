<script module lang="ts">
  import { assertInvariant } from "$lib/invariant";
  import type { ClassValue } from "svelte/elements";

  export type ButtonVariant =
    "primary" | "secondary" | "danger" | "destructive" | "success" | "warning" | "plain";

  export type ButtonSize = "sm" | "md";

  const CLASS_VALUE_NODES_MAX = 64;
  const SM_MIN_HEIGHT_TOKEN = /^!?sm:min-h-/;
  const TALL_MIN_HEIGHT_TOKEN = /^!?min-h-(?:1[1-9]|[2-9]\d)!?$/;
  const TEN_MIN_HEIGHT_TOKEN = /^!?min-h-10!?$/;

  const sizeDesktopMinHeightClasses: Readonly<Record<ButtonSize, string>> = {
    sm: "sm:min-h-9",
    md: "sm:min-h-10",
  };

  function resolveDesktopMinHeightClass(
    buttonSize: ButtonSize,
    value: ClassValue,
  ): string | undefined {
    assertInvariant(
      Object.hasOwn(sizeDesktopMinHeightClasses, buttonSize),
      `unknown Button size ${String(buttonSize)}`,
    );
    let hasSmMinHeight = false;
    let hasTallMinHeight = false;
    let hasTenMinHeight = false;

    const stack: ClassValue[] = [value];
    let visitedNodes = 0;
    while (stack.length > 0) {
      assertInvariant(
        visitedNodes < CLASS_VALUE_NODES_MAX,
        `Button class value exceeded ${CLASS_VALUE_NODES_MAX} nodes`,
      );
      visitedNodes += 1;
      const current = stack.pop();
      if (!current) {
        continue;
      }
      if (typeof current === "string") {
        const trimmed = current.trim();
        if (trimmed.length === 0) {
          continue;
        }
        for (const token of trimmed.split(/\s+/)) {
          if (SM_MIN_HEIGHT_TOKEN.test(token)) {
            hasSmMinHeight = true;
          } else if (TALL_MIN_HEIGHT_TOKEN.test(token)) {
            hasTallMinHeight = true;
          } else if (TEN_MIN_HEIGHT_TOKEN.test(token)) {
            hasTenMinHeight = true;
          }
        }
      } else if (Array.isArray(current)) {
        assertInvariant(
          visitedNodes + stack.length + current.length <= CLASS_VALUE_NODES_MAX,
          `Button class value exceeded ${CLASS_VALUE_NODES_MAX} nodes`,
        );
        for (let index = 0; index < current.length; index += 1) {
          stack.push(current[index]);
        }
      } else if (typeof current === "object") {
        const entries = Object.entries(current);
        assertInvariant(
          visitedNodes + stack.length + entries.length <= CLASS_VALUE_NODES_MAX,
          `Button class value exceeded ${CLASS_VALUE_NODES_MAX} nodes`,
        );
        for (const [key, enabled] of entries) {
          if (enabled) {
            stack.push(key);
          }
        }
      }
    }

    if (hasSmMinHeight || hasTallMinHeight) {
      return undefined;
    }
    if (buttonSize === "sm" && hasTenMinHeight) {
      return sizeDesktopMinHeightClasses.md;
    }
    return sizeDesktopMinHeightClasses[buttonSize];
  }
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
    sm: "min-h-11 px-3.5 py-1.5 text-xs",
    md: "min-h-11 px-4 py-2.5 text-sm",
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
    const desktopMinHeightClass = resolveDesktopMinHeightClass(size, className);
    return [
      "inline-flex items-center justify-center rounded-control transition-colors",
      "disabled:cursor-not-allowed disabled:opacity-50",
      variantClasses[variant],
      sizeBaseClasses[size],
      desktopMinHeightClass,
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
