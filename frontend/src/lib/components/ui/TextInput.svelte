<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLInputAttributes, "size" | "class" | "value"> {
    size?: "md" | "sm";
    type?: "text" | "password" | "email" | "search" | "tel" | "url";
    mono?: boolean;
    value?: string;
    defaultValue?: string;
    class?: string;
  }

  let {
    size = "md",
    mono = false,
    type = "text",
    defaultValue,
    value = $bindable(defaultValue),
    class: className = "",
    ...rest
  }: Props = $props();

  const sizeClasses = {
    md: "px-3 py-2 text-sm",
    sm: "px-2.5 py-1.5 text-xs",
  } as const;
</script>

<input
  {type}
  {defaultValue}
  bind:value
  class={[
    "w-full rounded-control border border-zinc-700 bg-zinc-950 text-zinc-100",
    "placeholder:text-fg-muted transition-[border-color] focus:border-amber-400",
    sizeClasses[size],
    mono && "font-mono",
    className,
  ]}
  {...rest}
/>
