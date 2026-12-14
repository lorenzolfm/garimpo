<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLSelectAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLSelectAttributes, "size" | "class" | "value"> {
    label?: string;
    value?: string;
    size?: "sm" | "md";
    class?: string;
    wrapperClass?: string;
    children: Snippet;
  }

  let {
    id,
    label,
    value = $bindable(),
    size = "md",
    class: className = "",
    wrapperClass = "",
    children,
    ...rest
  }: Props = $props();

  const sizeClasses = {
    sm: "px-2.5 py-1.5 text-xs",
    md: "px-3.5 py-2.5 text-sm",
  } as const;

  const labelClasses = {
    sm: "block text-[11px] font-medium text-fg-secondary",
    md: "block text-[11px] font-semibold uppercase tracking-wider text-fg-secondary",
  } as const;
</script>

<div class={["space-y-1.5", wrapperClass]}>
  {#if label}
    <label for={id} class={labelClasses[size]}>
      {label}
    </label>
  {/if}
  <select
    {id}
    bind:value
    class={[
      "w-full rounded-control border border-border-default bg-canvas text-fg-primary",
      "transition-colors focus:border-accent/60 disabled:cursor-not-allowed disabled:opacity-60",
      sizeClasses[size],
      className,
    ]}
    {...rest}
  >
    {@render children()}
  </select>
</div>
