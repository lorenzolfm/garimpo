<script lang="ts" generics="T extends string = string">
  import type { Snippet } from "svelte";
  import type { HTMLSelectAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLSelectAttributes, "size" | "class" | "value"> {
    size?: "md" | "sm";
    multiple?: false;
    value?: T;
    defaultValue?: T;
    element?: HTMLSelectElement;
    label?: string | Snippet;
    wrapperClass?: string;
    class?: string;
    children: Snippet;
  }

  const controlId = $props.id();
  let {
    id = controlId,
    label,
    size = "md",
    value = $bindable(),
    element = $bindable(),
    wrapperClass = "",
    class: className = "",
    children,
    ...rest
  }: Props = $props();

  const sizeClasses = {
    md: "select-chevron-3 py-2 text-sm",
    sm: "select-chevron-2.5 py-1.5 text-xs",
  } as const;

  const labelClasses = {
    sm: "block text-[11px] font-medium text-fg-secondary",
    md: "block text-[11px] font-semibold uppercase tracking-wider text-fg-secondary",
  } as const;
</script>

{#snippet selectControl()}
  <select
    {id}
    bind:this={element}
    bind:value
    class={[
      "w-full rounded-control border border-border-control bg-canvas font-sans",
      "text-ellipsis text-fg-primary transition-colors focus:border-fg-primary",
      "disabled:cursor-not-allowed disabled:opacity-60",
      sizeClasses[size],
      className,
    ]}
    {...rest}
  >
    {@render children()}
  </select>
{/snippet}

{#if label || wrapperClass}
  <div class={["space-y-1.5", wrapperClass]}>
    {#if label}
      <label for={id} class={labelClasses[size]}>
        {#if typeof label === "string"}
          {label}
        {:else}
          {@render label()}
        {/if}
      </label>
    {/if}
    {@render selectControl()}
  </div>
{:else}
  {@render selectControl()}
{/if}
