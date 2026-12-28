<script module lang="ts">
  export interface SegmentedToggleOption<T extends string = string> {
    readonly value: T;
    readonly label: string;
    readonly title?: string;
    readonly disabled?: boolean;
  }

  export type SegmentedToggleTone = "strong" | "neutral";
  export type SegmentedToggleLayout = "grid" | "wrap";

  export function nextEnabledOptionIndex<T extends string = string>(
    options: readonly SegmentedToggleOption<T>[],
    index: number,
    key: string,
  ): number | null {
    const count = options.length;
    if (count < 2) {
      throw new Error("Invariant violation: SegmentedToggle requires at least two options");
    }
    if (!Number.isInteger(index) || index < 0 || index >= count) {
      throw new Error("Invariant violation: option index out of bounds");
    }
    switch (key) {
      case "ArrowRight": {
        for (let step = 1; step <= count; step += 1) {
          const candidate = (index + step) % count;
          if (!options[candidate].disabled) {
            return candidate;
          }
        }
        return null;
      }
      case "ArrowLeft": {
        for (let step = 1; step <= count; step += 1) {
          const candidate = (index - step + count) % count;
          if (!options[candidate].disabled) {
            return candidate;
          }
        }
        return null;
      }
      case "Home": {
        for (let candidate = 0; candidate < count; candidate += 1) {
          if (!options[candidate].disabled) {
            return candidate;
          }
        }
        return null;
      }
      case "End": {
        for (let candidate = count - 1; candidate >= 0; candidate -= 1) {
          if (!options[candidate].disabled) {
            return candidate;
          }
        }
        return null;
      }
      default:
        return null;
    }
  }
</script>

<script lang="ts" generics="T extends string = string">
  import { tick } from "svelte";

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

  let optionElements: Array<HTMLButtonElement | undefined> = [];

  const labelId = $derived(`${id}-label`);
  const hintId = $derived(`${id}-hint`);

  const gridColumnClasses: Record<number, string> = {
    2: "grid-cols-2",
    3: "grid-cols-2 sm:grid-cols-3",
    4: "grid-cols-2 sm:grid-cols-4",
    5: "grid-cols-2 sm:grid-cols-5",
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
    const gridColumns = gridColumnClasses[options.length];
    const groupLayoutClass =
      resolvedLayout === "wrap" || gridColumns === undefined
        ? "flex flex-wrap"
        : `grid ${gridColumns}`;
    let focusableIndex = -1;
    if (!disabled) {
      const selectedIndex = options.findIndex(
        (option) => !option.disabled && option.value === value,
      );
      focusableIndex =
        selectedIndex >= 0 ? selectedIndex : options.findIndex((option) => !option.disabled);
    }
    const disabledHints: string[] = [];
    for (const option of options) {
      const reason = option.title?.trim();
      if (option.disabled && reason) {
        disabledHints.push(`${option.label}: ${reason}`);
      }
    }
    return { activeClass, groupLayoutClass, focusableIndex, disabledHints };
  });

  function selectOption(option: SegmentedToggleOption<T>) {
    if (disabled || option.disabled) {
      return;
    }
    value = option.value;
    onchange?.(option.value);
  }

  async function handleKeydown(event: KeyboardEvent, currentIndex: number) {
    if (disabled || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) {
      return;
    }
    const nextIndex = nextEnabledOptionIndex(options, currentIndex, event.key);
    if (nextIndex === null) {
      return;
    }
    event.preventDefault();
    selectOption(options[nextIndex]);
    await tick();
    optionElements[nextIndex]?.focus();
  }
</script>

<div
  class={[
    hideLabel ? "inline-flex max-w-full flex-col gap-1.5" : "flex flex-col gap-1.5",
    className,
  ]}
>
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
    aria-describedby={resolved.disabledHints.length > 0 ? hintId : undefined}
    class={[
      "gap-1 rounded-control border border-border-control bg-canvas p-1",
      resolved.groupLayoutClass,
    ]}
  >
    {#each options as option, index (option.value)}
      {@const isSelected = !option.disabled && value === option.value}
      <button
        bind:this={optionElements[index]}
        type="button"
        title={option.title}
        aria-pressed={isSelected}
        tabindex={index === resolved.focusableIndex ? 0 : -1}
        disabled={disabled || option.disabled}
        onclick={() => selectOption(option)}
        onkeydown={(event) => void handleKeydown(event, index)}
        class={[
          "min-h-11 sm:min-h-9 rounded-sm px-3 py-2 text-xs transition-colors",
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
  {#if resolved.disabledHints.length > 0}
    <p id={hintId} class="text-xs text-fg-secondary">
      {resolved.disabledHints.join(" · ")}
    </p>
  {/if}
</div>
