<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLSelectAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLSelectAttributes, "size" | "class" | "value"> {
    value?: string;
    size?: "sm" | "md";
    class?: string;
    children: Snippet;
  }

  let {
    value = $bindable(),
    size = "md",
    class: className = "",
    children,
    ...rest
  }: Props = $props();

  const sizeClasses = {
    sm: "px-2.5 py-1.5 text-xs",
    md: "px-3 py-2 text-sm",
  } as const;
</script>

<select
  bind:value
  {...rest}
  class={[
    "w-full rounded-control border border-border-default bg-canvas text-fg-primary",
    "transition-colors focus:border-accent disabled:cursor-not-allowed disabled:opacity-60",
    sizeClasses[size],
    className,
  ]}
>
  {@render children()}
</select>
