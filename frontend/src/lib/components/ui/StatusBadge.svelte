<script lang="ts">
  import { STATUS_DOT_CLASSES, STATUS_SURFACE_CLASSES } from "$lib/status-tone-classes";
  import { isLifecycleState, type LifecycleState } from "$lib/visual-system";
  import StateIcon from "./StateIcon.svelte";

  export type StatusTone = "ok" | "error" | "warning" | "info" | "neutral";
  export type StatusSize = "sm" | "md";

  interface StatusSizeStyle {
    readonly container: string;
    readonly dot: string;
    readonly icon: string;
    readonly label: string;
  }

  interface Props {
    tone: StatusTone;
    label: string;
    state?: LifecycleState;
    pulse?: boolean;
    live?: boolean;
    size?: StatusSize;
    title?: string;
  }

  let { tone, label, state, pulse = false, live = true, size = "md", title }: Props = $props();

  const sizeStyles: Record<StatusSize, StatusSizeStyle> = {
    sm: {
      container: "gap-1.5 px-2.5 py-0.5",
      dot: "h-1.5 w-1.5",
      icon: "h-3.5 w-3.5",
      label: "font-mono text-xs font-medium tracking-tight",
    },
    md: {
      container: "gap-2 px-3 py-1",
      dot: "h-2 w-2",
      icon: "h-3.5 w-3.5",
      label: "font-mono text-xs font-medium tracking-tight",
    },
  };

  const resolved = $derived.by(() => {
    if (label.trim().length === 0) {
      throw new Error("Invariant violation: StatusBadge label must be non-empty");
    }
    if (!Object.hasOwn(STATUS_SURFACE_CLASSES, tone)) {
      throw new Error(`Invariant violation: unknown StatusTone ${String(tone)}`);
    }
    const sizeStyle = sizeStyles[size];
    if (sizeStyle === undefined) {
      throw new Error(`Invariant violation: unknown StatusSize ${String(size)}`);
    }
    if (state !== undefined && !isLifecycleState(state)) {
      throw new Error(`Invariant violation: unknown LifecycleState ${String(state)}`);
    }
    return {
      surfaceClass: STATUS_SURFACE_CLASSES[tone],
      dotClass: STATUS_DOT_CLASSES[tone],
      sizeStyle,
    };
  });
</script>

<span
  role={live ? "status" : undefined}
  {title}
  class={[
    "inline-flex items-center rounded-full border whitespace-nowrap tabular-nums",
    resolved.sizeStyle.container,
    resolved.surfaceClass,
  ]}
>
  {#if state !== undefined}
    <StateIcon
      {state}
      colored={false}
      class={[resolved.sizeStyle.icon, pulse && "motion-safe:animate-pulse"]}
    />
  {:else}
    <span
      aria-hidden="true"
      class={[
        "shrink-0 rounded-full",
        resolved.sizeStyle.dot,
        resolved.dotClass,
        pulse && "motion-safe:animate-pulse",
      ]}
    ></span>
  {/if}
  <span class={resolved.sizeStyle.label}>{label}</span>
</span>
