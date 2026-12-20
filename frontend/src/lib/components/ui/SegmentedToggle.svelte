<script module lang="ts">
  export interface SegmentedToggleOption<T extends string = string> {
    readonly value: T;
    readonly label: string;
    readonly title?: string;
    readonly disabled?: boolean;
  }

  export type SegmentedToggleTone = "accent" | "neutral";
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
    accent: "border border-transparent bg-accent font-semibold text-canvas",
    neutral: "border border-border-strong bg-surface-elevated font-medium text-fg-primary",
  };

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
    const gridClass = gridColumnClasses[options.length] ?? "grid-cols-2";
    return { activeClass, gridClass };
  });

  function selectOption(option: SegmentedToggleOption<T>) {
    if (disabled || option.disabled) {
      return;
    }
    value = option.value;
    onchange?.(option.value);
  }
</script>

<div class={[hideLabel ? "inline-flex" : "flex flex-col gap-1.5", className]}>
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
      "grid gap-1 rounded-control border border-border-default bg-canvas p-1",
      resolved.gridClass,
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
