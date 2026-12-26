<script lang="ts">
  import type { Snippet } from "svelte";
  import type { ClassValue, HTMLInputAttributes } from "svelte/elements";

  export type ChoiceInputTone = "strong" | "info";

  type LayoutProps = { layout?: "pill"; tone?: never } | { layout: "card"; tone?: ChoiceInputTone };

  type Props = Omit<HTMLInputAttributes, "type" | "class"> & {
    type?: "radio" | "checkbox";
    name: string;
    value?: string;
    checked?: boolean;
    class?: ClassValue;
    children: Snippet;
  } & LayoutProps;

  let {
    type = "radio",
    name,
    value,
    checked = false,
    layout = "pill",
    tone = "strong",
    disabled = false,
    class: className = "",
    children,
    ...rest
  }: Props = $props();

  const layoutClasses = $derived(
    layout === "card"
      ? [
          "flex flex-col rounded-card border p-3.5 text-left transition-colors",
          "focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-fg-primary",
          disabled ? "cursor-default" : "cursor-pointer",
          checked && !disabled
            ? tone === "info"
              ? "border-status-info-border bg-status-info-bg"
              : "border-fg-primary bg-surface-elevated"
            : "border-border-subtle bg-canvas " +
              (disabled ? "" : "hover:border-border-default hover:bg-surface-subtle"),
        ]
      : [
          "inline-flex min-h-10 cursor-pointer items-center justify-center gap-2 rounded-control",
          "border px-3 text-xs font-medium transition-colors",
          "focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-fg-primary",
          checked
            ? "border-fg-primary bg-surface-elevated font-semibold text-fg-primary"
            : "border-border-control bg-surface-elevated text-fg-secondary " +
              "hover:border-fg-secondary hover:text-fg-primary",
        ],
  );
</script>

<label class={[layoutClasses, className]}>
  <input {type} {name} {value} {checked} {disabled} {...rest} class="sr-only" />
  {@render children()}
</label>
