<script lang="ts">
  import type { Snippet } from "svelte";
  import type { ClassValue, HTMLInputAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLInputAttributes, "type" | "class"> {
    type?: "radio" | "checkbox";
    name: string;
    value?: string;
    checked?: boolean;
    class?: ClassValue;
    children: Snippet;
  }

  let {
    type = "radio",
    name,
    value,
    checked = false,
    class: className = "",
    children,
    ...rest
  }: Props = $props();
</script>

<label
  class={[
    "inline-flex min-h-10 cursor-pointer items-center justify-center gap-2 rounded-control border",
    "px-3 text-xs font-medium transition-colors",
    "focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-accent",
    checked
      ? "border-accent/60 bg-accent/15 text-accent-hover"
      : "border-border-default bg-surface-elevated text-fg-secondary " +
        "hover:border-border-strong hover:text-fg-primary",
    className,
  ]}
>
  <input {type} {name} {value} {checked} {...rest} class="sr-only" />
  {@render children()}
</label>
