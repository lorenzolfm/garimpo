<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLTextareaAttributes } from "svelte/elements";
  import FormControlWrapper from "./FormControlWrapper.svelte";
  import {
    TEXT_CONTROL_BASE_CLASSES,
    TEXT_CONTROL_SIZE_CLASSES,
    type FormControlSize,
  } from "./form-control";

  interface Props extends Omit<HTMLTextareaAttributes, "class" | "value"> {
    label?: string | Snippet;
    value?: string;
    element?: HTMLTextAreaElement;
    size?: FormControlSize;
    mono?: boolean;
    class?: string;
    wrapperClass?: string;
  }

  const controlId = $props.id();
  let {
    id = controlId,
    label,
    value = $bindable(),
    element = $bindable(),
    size = "md",
    mono = false,
    class: className = "",
    wrapperClass = "",
    ...rest
  }: Props = $props();
</script>

<FormControlWrapper {id} {label} {size} {wrapperClass}>
  <textarea
    bind:this={element}
    {id}
    {...rest}
    bind:value
    class={[
      TEXT_CONTROL_BASE_CLASSES,
      TEXT_CONTROL_SIZE_CLASSES[size],
      mono && "font-mono",
      className,
    ]}
  ></textarea>
</FormControlWrapper>
