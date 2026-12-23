<script lang="ts" generics="T extends string = string">
  import type { ComponentProps, Snippet } from "svelte";
  import SelectField from "./SelectField.svelte";

  type Props = ComponentProps<typeof SelectField<T>> & {
    label?: string | Snippet;
    wrapperClass?: string;
  };

  const controlId = $props.id();
  let {
    id = controlId,
    label,
    value = $bindable(),
    size = "md",
    wrapperClass = "",
    ...rest
  }: Props = $props();

  const labelClasses = {
    sm: "block text-[11px] font-medium text-fg-secondary",
    md: "block text-[11px] font-semibold uppercase tracking-wider text-fg-secondary",
  } as const;
</script>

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
  <SelectField {id} {size} bind:value {...rest} />
</div>
