<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLInputAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLInputAttributes, "size" | "class" | "value"> {
    label?: string;
    labelContent?: Snippet;
    value?: string;
    size?: "sm" | "md";
    mono?: boolean;
    class?: string;
    wrapperClass?: string;
  }

  let {
    id,
    label,
    labelContent,
    value = $bindable(),
    size = "md",
    mono = false,
    class: className = "",
    wrapperClass = "",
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
  {#if labelContent}
    <label for={id} class={labelClasses[size]}>
      {@render labelContent()}
    </label>
  {:else if label}
    <label for={id} class={labelClasses[size]}>
      {label}
    </label>
  {/if}
  <input
    {id}
    bind:value
    class={[
      "w-full rounded-control border border-border-default bg-canvas text-fg-primary",
      "placeholder:text-fg-muted transition-colors focus:border-accent/60",
      "disabled:cursor-not-allowed disabled:opacity-60",
      sizeClasses[size],
      mono && "font-mono",
      className,
    ]}
    {...rest}
  />
</div>
