<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLInputAttributes } from "svelte/elements";
  import FormControlWrapper from "./FormControlWrapper.svelte";
  import {
    resolveControlHeightClasses,
    resolveTextControlSizeClass,
    TEXT_CONTROL_BASE_CLASSES,
    type FormControlSize,
  } from "./form-control";

  type InputValue =
    | { type: "number"; value?: number; defaultValue?: number }
    | {
        type?:
          | "text"
          | "password"
          | "email"
          | "search"
          | "tel"
          | "url"
          | "datetime-local"
          | "date"
          | "time";
        value?: string;
        defaultValue?: string;
      };

  type Props = Omit<HTMLInputAttributes, "id" | "size" | "class" | keyof InputValue> &
    InputValue & {
      id?: string;
      label?: string | Snippet;
      element?: HTMLInputElement;
      size?: FormControlSize;
      mono?: boolean;
      class?: string;
      wrapperClass?: string;
    };

  const controlId = $props.id();
  let {
    id = controlId,
    label,
    type = "text",
    defaultValue,
    value = $bindable(defaultValue),
    element = $bindable(),
    size = "md",
    mono = false,
    class: className = "",
    wrapperClass = "",
    ...rest
  }: Props = $props();

  const sizeClass = $derived(resolveTextControlSizeClass(size));
  const heightClasses = $derived(resolveControlHeightClasses(size, className));
</script>

<FormControlWrapper {id} {label} {size} {wrapperClass}>
  <input
    bind:this={element}
    {id}
    {...rest}
    {type}
    {defaultValue}
    bind:value
    class={[TEXT_CONTROL_BASE_CLASSES, sizeClass, heightClasses, mono && "font-mono", className]}
  />
</FormControlWrapper>
