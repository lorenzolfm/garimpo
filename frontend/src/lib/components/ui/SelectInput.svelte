<script lang="ts" generics="T extends string = string">
  import type { Snippet } from "svelte";
  import type { HTMLSelectAttributes } from "svelte/elements";
  import FormControlWrapper from "./FormControlWrapper.svelte";
  import {
    resolveControlHeightClasses,
    resolveFormControlSize,
    type FormControlSize,
  } from "./form-control";

  interface Props extends Omit<HTMLSelectAttributes, "id" | "size" | "class" | "value"> {
    id?: string;
    size?: FormControlSize;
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
    md: "select-chevron-3 py-2.5 text-sm",
    sm: "select-chevron-2.5 py-1.5 text-xs",
  } as const satisfies Record<FormControlSize, string>;

  const sizeClass = $derived(sizeClasses[resolveFormControlSize(size)]);
  const heightClasses = $derived(resolveControlHeightClasses(size, className));
</script>

<FormControlWrapper {id} {label} {size} {wrapperClass}>
  <select
    {id}
    bind:this={element}
    bind:value
    class={[
      "w-full rounded-control border border-border-control bg-canvas font-sans",
      "text-ellipsis text-fg-primary transition-colors focus:border-fg-primary",
      "disabled:cursor-not-allowed disabled:opacity-60",
      sizeClass,
      heightClasses,
      className,
    ]}
    {...rest}
  >
    {@render children()}
  </select>
</FormControlWrapper>
