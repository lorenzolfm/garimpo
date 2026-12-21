<script lang="ts">
  import type { Snippet } from "svelte";
  import type { ClassValue, HTMLInputAttributes } from "svelte/elements";

  export type ChoiceInputLayout = "pill" | "card";
  export type ChoiceInputTone = "accent" | "info";

  interface Props extends Omit<HTMLInputAttributes, "type" | "class"> {
    type?: "radio" | "checkbox";
    name: string;
    value?: string;
    checked?: boolean;
    layout?: ChoiceInputLayout;
    tone?: ChoiceInputTone;
    class?: ClassValue;
    children: Snippet;
  }

  let {
    type = "radio",
    name,
    value,
    checked = false,
    layout = "pill",
    tone = "accent",
    disabled = false,
    class: className = "",
    children,
    ...rest
  }: Props = $props();

  const layoutClasses = $derived(
    layout === "card"
      ? [
          "flex flex-col rounded-card border p-3.5 text-left transition-colors",
          "focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-accent",
          disabled ? "cursor-default" : "cursor-pointer",
          checked && !disabled
            ? tone === "info"
              ? "border-status-info-border bg-status-info-bg"
              : "border-accent/70 bg-accent/10"
            : "border-border-subtle bg-canvas " +
              (disabled ? "" : "hover:border-border-default hover:bg-surface-subtle"),
        ]
      : [
          "inline-flex min-h-10 cursor-pointer items-center justify-center gap-2 rounded-control",
          "border px-3 text-xs font-medium transition-colors",
          "focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-accent",
          checked
            ? "border-accent/60 bg-accent/15 text-accent-hover"
            : "border-border-default bg-surface-elevated text-fg-secondary " +
              "hover:border-border-strong hover:text-fg-primary",
        ],
  );
</script>

<label class={[layoutClasses, className]}>
  <input {type} {name} {value} {checked} {disabled} {...rest} class="sr-only" />
  {@render children()}
</label>
