<script lang="ts">
  import type { Snippet } from "svelte";
  import type { ClassValue, HTMLInputAttributes } from "svelte/elements";
  import { assertInvariant, assertNever } from "$lib/invariant";
  import { resolveControlHeightClasses } from "./form-control";

  export type ChoiceInputType = "radio" | "checkbox";
  export type ChoiceInputLayout = "pill" | "card";
  export type ChoiceInputTone = "strong" | "info";

  type LayoutProps = { layout?: "pill"; tone?: never } | { layout: "card"; tone?: ChoiceInputTone };

  type Props = Omit<HTMLInputAttributes, "type" | "class"> & {
    type?: ChoiceInputType;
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
    tone,
    class: className = "",
    children,
    ...rest
  }: Props = $props();

  const CARD_BASE_CLASSES = [
    "flex cursor-pointer flex-col rounded-card border p-3.5 text-left transition-colors",
    "has-[:focus-visible]:focus-ring",
    "has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-60",
  ] as const;

  const CARD_UNCHECKED_CLASS =
    "border-border-control bg-canvas " +
    "has-[:enabled]:hover:border-fg-secondary has-[:enabled]:hover:bg-surface-subtle";

  const CARD_CHECKED_TONE_CLASSES = {
    info: "border-status-info-dot bg-status-info-bg",
    strong: "border-fg-primary bg-surface-elevated",
  } as const satisfies Record<ChoiceInputTone, string>;

  const PILL_BASE_CLASSES = [
    "inline-flex cursor-pointer items-center justify-center gap-2 rounded-control",
    "border px-3 text-xs font-medium transition-colors",
    "has-[:focus-visible]:focus-ring",
    "has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-60",
  ] as const;

  const PILL_CHECKED_CLASS = "border-fg-primary bg-surface-elevated font-semibold text-fg-primary";

  const PILL_UNCHECKED_CLASS =
    "border-border-control bg-surface-elevated text-fg-secondary " +
    "has-[:enabled]:hover:border-fg-secondary has-[:enabled]:hover:text-fg-primary";

  function resolveChoiceInputType(rawType: ChoiceInputType): ChoiceInputType {
    switch (rawType) {
      case "radio":
      case "checkbox":
        return rawType;
      default:
        return assertNever(rawType, "ChoiceInputType");
    }
  }

  function resolveCardTone(rawTone: ChoiceInputTone): ChoiceInputTone {
    switch (rawTone) {
      case "strong":
      case "info":
        return rawTone;
      default:
        return assertNever(rawTone, "ChoiceInputTone");
    }
  }

  const resolved = $derived.by(() => {
    const validatedType = resolveChoiceInputType(type);
    assertInvariant(
      typeof name === "string" && name.trim().length > 0,
      "ChoiceInput name must be non-empty",
    );
    assertInvariant(typeof checked === "boolean", "ChoiceInput checked must be a boolean");

    switch (layout) {
      case "card": {
        const validatedTone = resolveCardTone(tone ?? "strong");
        const stateClass = checked
          ? CARD_CHECKED_TONE_CLASSES[validatedTone]
          : CARD_UNCHECKED_CLASS;
        return {
          type: validatedType,
          layoutClasses: [...CARD_BASE_CLASSES, stateClass],
        };
      }
      case "pill": {
        assertInvariant(
          tone === undefined,
          'ChoiceInput tone is only allowed when layout is "card"',
        );
        const stateClass = checked ? PILL_CHECKED_CLASS : PILL_UNCHECKED_CLASS;
        const heightClasses = resolveControlHeightClasses("md", className);
        return {
          type: validatedType,
          layoutClasses: [...PILL_BASE_CLASSES, heightClasses, stateClass],
        };
      }
      default:
        return assertNever(layout, "ChoiceInputLayout");
    }
  });
</script>

<label class={[resolved.layoutClasses, className]}>
  <input type={resolved.type} {name} {value} {checked} {...rest} class="sr-only" />
  {@render children()}
</label>
