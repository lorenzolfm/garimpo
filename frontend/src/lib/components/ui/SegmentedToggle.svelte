<script module lang="ts">
  import { assertInvariant } from "$lib/invariant";

  export interface SegmentedToggleOption<T extends string = string> {
    readonly value: T;
    readonly label: string;
    readonly title?: string;
    readonly disabled?: boolean;
  }

  export type SegmentedToggleTone = "strong" | "neutral";
  export type SegmentedToggleLayout = "grid" | "wrap";
  type SegmentedToggleNavigationKey = "ArrowRight" | "ArrowLeft" | "Home" | "End";

  export const SEGMENTED_TOGGLE_OPTIONS_MAX = 64;

  function parseNavigationKey(key: string): SegmentedToggleNavigationKey | null {
    switch (key) {
      case "ArrowRight":
      case "ArrowLeft":
      case "Home":
      case "End":
        return key;
      default:
        return null;
    }
  }

  function assertNeverNavigationKey(key: never): never {
    throw new Error(`Invariant violation: unknown SegmentedToggleNavigationKey ${String(key)}`);
  }

  function findNextEnabledOptionIndex<T extends string>(
    options: readonly SegmentedToggleOption<T>[],
    index: number,
    navigationKey: SegmentedToggleNavigationKey,
  ): number | null {
    const count = options.length;
    assertInvariant(count >= 2, "SegmentedToggle requires at least two options");
    assertInvariant(
      count <= SEGMENTED_TOGGLE_OPTIONS_MAX,
      `SegmentedToggle supports at most ${SEGMENTED_TOGGLE_OPTIONS_MAX} options`,
    );
    switch (navigationKey) {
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
        return assertNeverNavigationKey(navigationKey);
    }
  }

  export function nextEnabledOptionIndex<T extends string = string>(
    options: readonly SegmentedToggleOption<T>[],
    index: number,
    key: string,
  ): number | null {
    const count = options.length;
    assertInvariant(count >= 2, "SegmentedToggle requires at least two options");
    assertInvariant(
      count <= SEGMENTED_TOGGLE_OPTIONS_MAX,
      `SegmentedToggle supports at most ${SEGMENTED_TOGGLE_OPTIONS_MAX} options`,
    );
    assertInvariant(Number.isInteger(index), "option index out of bounds: must be an integer");
    assertInvariant(index >= 0, "option index out of bounds: must be non-negative");
    assertInvariant(index < count, "option index out of bounds: exceeds option count");

    const navigationKey = parseNavigationKey(key);
    if (navigationKey === null) {
      return null;
    }

    const nextIndex = findNextEnabledOptionIndex(options, index, navigationKey);
    if (nextIndex !== null) {
      assertInvariant(Number.isInteger(nextIndex), "resolved option index must be an integer");
      assertInvariant(nextIndex >= 0, "resolved option index must be non-negative");
      assertInvariant(nextIndex < count, "resolved option index must be within bounds");
      assertInvariant(!options[nextIndex].disabled, "resolved option must be enabled");
    }
    return nextIndex;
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

  let optionElements: Array<HTMLButtonElement | null | undefined> = [];

  const labelId = $derived(`${id}-label`);
  const hintId = $derived(`${id}-hint`);

  function assertNeverTone(value: never): never {
    throw new Error(`Invariant violation: unknown SegmentedToggleTone ${String(value)}`);
  }

  function resolveToneClass(value: SegmentedToggleTone): string {
    switch (value) {
      case "strong":
        return "border border-transparent bg-fg-primary font-semibold text-canvas";
      case "neutral":
        return "border border-border-control bg-surface-elevated font-medium text-fg-primary";
      default:
        return assertNeverTone(value);
    }
  }

  function assertNeverLayout(value: never): never {
    throw new Error(`Invariant violation: unknown SegmentedToggleLayout ${String(value)}`);
  }

  function resolveGroupLayoutClass(value: SegmentedToggleLayout, optionCount: number): string {
    assertInvariant(optionCount >= 2, "SegmentedToggle requires at least two options");
    assertInvariant(
      optionCount <= SEGMENTED_TOGGLE_OPTIONS_MAX,
      `SegmentedToggle supports at most ${SEGMENTED_TOGGLE_OPTIONS_MAX} options`,
    );
    switch (value) {
      case "wrap":
        return "flex flex-wrap";
      case "grid":
        switch (optionCount) {
          case 2:
            return "grid grid-cols-2";
          case 3:
            return "grid grid-cols-2 sm:grid-cols-3";
          case 4:
            return "grid grid-cols-2 sm:grid-cols-4";
          case 5:
            return "grid grid-cols-2 sm:grid-cols-5";
          default:
            return "flex flex-wrap";
        }
      default:
        return assertNeverLayout(value);
    }
  }

  function resolveFocusableIndex(
    optionList: readonly SegmentedToggleOption<T>[],
    selectedValue: T,
    groupDisabled: boolean,
  ): number | null {
    assertInvariant(optionList.length >= 2, "SegmentedToggle requires at least two options");
    assertInvariant(
      optionList.length <= SEGMENTED_TOGGLE_OPTIONS_MAX,
      `SegmentedToggle supports at most ${SEGMENTED_TOGGLE_OPTIONS_MAX} options`,
    );
    if (groupDisabled) {
      return null;
    }
    let firstEnabledIndex: number | null = null;
    for (let index = 0; index < optionList.length; index += 1) {
      const option = optionList[index];
      if (!option.disabled) {
        if (option.value === selectedValue) {
          return index;
        }
        if (firstEnabledIndex === null) {
          firstEnabledIndex = index;
        }
      }
    }
    return firstEnabledIndex;
  }

  const resolved = $derived.by(() => {
    assertInvariant(label.trim().length > 0, "SegmentedToggle label must be non-empty");
    assertInvariant(id.trim().length > 0, "SegmentedToggle id must be non-empty");
    assertInvariant(options.length >= 2, "SegmentedToggle requires at least two options");
    assertInvariant(
      options.length <= SEGMENTED_TOGGLE_OPTIONS_MAX,
      `SegmentedToggle supports at most ${SEGMENTED_TOGGLE_OPTIONS_MAX} options`,
    );

    const seenValues = new Set<T>();
    const disabledHints: string[] = [];
    for (const option of options) {
      const trimmedLabel = option.label.trim();
      assertInvariant(trimmedLabel.length > 0, "SegmentedToggle option label must be non-empty");
      assertInvariant(
        !seenValues.has(option.value),
        `SegmentedToggle option value must be unique: ${String(option.value)}`,
      );
      seenValues.add(option.value);
      const reason = option.title?.trim();
      if (option.disabled && reason) {
        disabledHints.push(`${trimmedLabel}: ${reason}`);
      }
    }
    assertInvariant(
      disabledHints.length <= options.length,
      "disabled hints cannot exceed option count",
    );

    const activeClass = resolveToneClass(tone);
    const groupLayoutClass = resolveGroupLayoutClass(layout, options.length);
    const focusableIndex = resolveFocusableIndex(options, value, disabled);
    if (focusableIndex !== null) {
      assertInvariant(!disabled, "disabled group cannot expose a focusable option");
      assertInvariant(!options[focusableIndex].disabled, "focusable option cannot be disabled");
    }

    return { activeClass, groupLayoutClass, focusableIndex, disabledHints };
  });

  function selectOption(option: SegmentedToggleOption<T>) {
    if (disabled || option.disabled || value === option.value) {
      return;
    }
    value = option.value;
    onchange?.(option.value);
  }

  function focusEnabledOption(targetValue: T) {
    if (disabled) {
      return;
    }
    assertInvariant(
      options.length <= SEGMENTED_TOGGLE_OPTIONS_MAX,
      `SegmentedToggle supports at most ${SEGMENTED_TOGGLE_OPTIONS_MAX} options`,
    );
    const targetIndex = options.findIndex(
      (option) => !option.disabled && option.value === targetValue,
    );
    if (targetIndex < 0) {
      return;
    }
    const targetElement = optionElements[targetIndex];
    if (targetElement && targetElement.isConnected && !targetElement.disabled) {
      targetElement.focus();
    }
  }

  function handleKeydown(event: KeyboardEvent, currentIndex: number) {
    if (
      disabled ||
      event.defaultPrevented ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      event.isComposing
    ) {
      return;
    }
    const nextIndex = nextEnabledOptionIndex(options, currentIndex, event.key);
    if (nextIndex === null) {
      return;
    }
    event.preventDefault();
    const nextOption = options[nextIndex];
    assertInvariant(nextOption !== undefined, "resolved option must exist");
    assertInvariant(!nextOption.disabled, "resolved option must be enabled");
    const nextValue = nextOption.value;
    selectOption(nextOption);
    if (nextIndex !== currentIndex) {
      void tick().then(() => {
        focusEnabledOption(nextValue);
      });
    }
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
        onkeydown={(event) => handleKeydown(event, index)}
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
