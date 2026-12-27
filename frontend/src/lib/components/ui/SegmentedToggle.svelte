<script module lang="ts">
  export interface SegmentedToggleOption<T extends string = string> {
    readonly value: T;
    readonly label: string;
    readonly title?: string;
    readonly disabled?: boolean;
  }

  export type SegmentedToggleTone = "strong" | "neutral";
  export type SegmentedToggleLayout = "grid" | "wrap";
</script>

<script lang="ts" generics="T extends string = string">
  interface Props {
    label: string;
    hideLabel?: boolean;
    options: readonly SegmentedToggleOption<T>[];
    value: T;
    onchange?: (value: T) => void;
    disabled?: boolean;
    tone?: SegmentedToggleTone;
    layout?: SegmentedToggleLayout;
    id?: string;
    class?: string;
  }

  const uid = $props.id();

  let {
    label,
    hideLabel = false,
    options,
    value = $bindable(),
    onchange,
    disabled = false,
    tone = "neutral",
    layout = "grid",
    id = uid,
    class: className = "",
  }: Props = $props();

  const labelId = $derived(`${id}-label`);

  const gridColumnClasses: Record<number, string> = {
    2: "grid-cols-2",
    3: "grid-cols-3",
    4: "grid-cols-4",
    5: "grid-cols-5",
  };

  const activeToneClasses: Record<SegmentedToggleTone, string> = {
    strong: "border border-transparent bg-fg-primary font-semibold text-canvas",
    neutral: "border border-border-control bg-surface-elevated font-medium text-fg-primary",
  };

  function assertNeverLayout(value: never): never {
    throw new Error(`Invariant violation: unknown SegmentedToggleLayout ${String(value)}`);
  }

  function resolveLayout(value: SegmentedToggleLayout): SegmentedToggleLayout {
    switch (value) {
      case "grid":
      case "wrap":
        return value;
      default:
        return assertNeverLayout(value);
    }
  }

  const resolved = $derived.by(() => {
    if (label.trim().length === 0) {
      throw new Error("Invariant violation: SegmentedToggle label must be non-empty");
    }
    if (options.length < 2) {
      throw new Error("Invariant violation: SegmentedToggle requires at least two options");
    }
    const activeClass = activeToneClasses[tone];
    if (activeClass === undefined) {
      throw new Error(`Invariant violation: unknown SegmentedToggleTone ${String(tone)}`);
    }
    const resolvedLayout = resolveLayout(layout);
    const groupLayoutClass =
      resolvedLayout === "wrap"
        ? "flex flex-wrap"
        : `grid ${gridColumnClasses[options.length] ?? "grid-cols-2"}`;
    return { activeClass, groupLayoutClass };
  });

  function selectOption(option: SegmentedToggleOption<T>) {
    if (disabled || option.disabled) {
      return;
    }
    value = option.value;
    onchange?.(option.value);
  }
</script>

<div class={[hideLabel ? "inline-flex max-w-full" : "flex flex-col gap-1.5", className]}>
  <span
    id={labelId}
    class={hideLabel
      ? "sr-only"
      : "block font-mono text-[11px] font-medium uppercase tracking-wider text-fg-secondary"}
  >
    {label}
  </span>
  <div
    role="group"
    aria-labelledby={labelId}
    class={[
      "gap-1 rounded-control border border-border-control bg-canvas p-1",
      resolved.groupLayoutClass,
    ]}
  >
    {#each options as option (option.value)}
      {@const isSelected = !option.disabled && value === option.value}
      <button
        type="button"
        title={option.title}
        aria-pressed={isSelected}
        disabled={disabled || option.disabled}
        onclick={() => selectOption(option)}
        class={[
          "rounded-sm px-2 py-1.5 text-xs transition-colors",
          "disabled:cursor-not-allowed disabled:opacity-50",
          isSelected
            ? resolved.activeClass
            : "border border-transparent font-medium text-fg-secondary hover:text-fg-primary",
        ]}
      >
        {option.label}
      </button>
    {/each}
  </div>
</div>
