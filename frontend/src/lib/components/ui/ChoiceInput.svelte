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
          "flex cursor-pointer flex-col rounded-card border p-3.5 text-left transition-colors",
          "has-[:focus-visible]:focus-ring",
          "has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-60",
          checked
            ? tone === "info"
              ? "border-status-info-dot bg-status-info-bg"
              : "border-fg-primary bg-surface-elevated"
            : "border-border-control bg-canvas " +
              "has-[:enabled]:hover:border-fg-secondary has-[:enabled]:hover:bg-surface-subtle",
        ]
      : [
          "inline-flex min-h-10 cursor-pointer items-center justify-center gap-2 rounded-control",
          "border px-3 text-xs font-medium transition-colors",
          "has-[:focus-visible]:focus-ring",
          "has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-60",
          checked
            ? "border-fg-primary bg-surface-elevated font-semibold text-fg-primary"
            : "border-border-control bg-surface-elevated text-fg-secondary " +
              "has-[:enabled]:hover:border-fg-secondary has-[:enabled]:hover:text-fg-primary",
        ],
  );
</script>

<label class={[layoutClasses, className]}>
  <input {type} {name} {value} {checked} {disabled} {...rest} class="sr-only" />
  {@render children()}
</label>
