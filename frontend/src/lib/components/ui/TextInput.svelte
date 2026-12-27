<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLInputAttributes } from "svelte/elements";

  type InputValue =
    | { type: "number"; value?: number; defaultValue?: number }
    | {
        type?:
          | "text"
          | "password"
          | "email"
          | "search"
          | "tel"
          | "url"
          | "datetime-local"
          | "date"
          | "time";
        value?: string;
        defaultValue?: string;
      };

  type Props = Omit<HTMLInputAttributes, "size" | "class" | keyof InputValue> &
    InputValue & {
      label?: string | Snippet;
      element?: HTMLInputElement;
      size?: "sm" | "md";
      mono?: boolean;
      class?: string;
      wrapperClass?: string;
    };

  const controlId = $props.id();
  let {
    id = controlId,
    label,
    type = "text",
    defaultValue,
    value = $bindable(defaultValue),
    element = $bindable(),
    size = "md",
    mono = false,
    class: className = "",
    wrapperClass = "",
    ...rest
  }: Props = $props();

  const sizeClasses = {
    sm: "px-2.5 py-1.5 text-xs",
    md: "px-3.5 py-2.5 text-sm",
  } as const;

  const labelClasses = {
    sm: "block text-[11px] font-medium text-fg-secondary",
    md: "block text-[11px] font-semibold uppercase tracking-wider text-fg-secondary",
  } as const;
</script>

{#snippet inputControl()}
  <input
    bind:this={element}
    {id}
    {...rest}
    {type}
    {defaultValue}
    bind:value
    class={[
      "w-full rounded-control border border-border-control bg-canvas text-fg-primary",
      "placeholder:text-fg-muted transition-colors focus:border-fg-primary",
      "disabled:cursor-not-allowed disabled:opacity-60",
      sizeClasses[size],
      mono && "font-mono",
      className,
    ]}
  />
{/snippet}

{#if label || wrapperClass}
  <div class={["space-y-1.5", wrapperClass]}>
    {#if label}
      <label for={id} class={labelClasses[size]}>
        {#if typeof label === "string"}
          {label}
        {:else}
          {@render label()}
        {/if}
      </label>
    {/if}
    {@render inputControl()}
  </div>
{:else}
  {@render inputControl()}
{/if}
