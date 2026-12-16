<script lang="ts" generics="T extends string = string">
  import type { Snippet } from "svelte";
  import type { HTMLSelectAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLSelectAttributes, "size" | "class" | "value"> {
    size?: "md" | "sm";
    multiple?: false;
    value?: T;
    defaultValue?: T;
    class?: string;
    children: Snippet;
  }

  let {
    size = "md",
    value = $bindable(),
    class: className = "",
    children,
    ...rest
  }: Props = $props();

  const sizeClasses = {
    md: "px-3 py-2 text-sm",
    sm: "px-2.5 py-1.5 text-xs",
  } as const;
</script>

<select
  bind:value
  class={[
    "w-full rounded-control border border-zinc-700 bg-zinc-950 text-zinc-100",
    "transition-[border-color] focus:border-amber-400",
    sizeClasses[size],
    className,
  ]}
  {...rest}
>
  {@render children()}
</select>
