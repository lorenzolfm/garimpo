<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLInputAttributes, "type" | "class" | "checked"> {
    label: string;
    description?: string | null;
    checked?: boolean;
    class?: string;
  }

  const controlId = $props.id();
  let {
    id = controlId,
    label,
    description,
    checked = $bindable(false),
    class: className = "",
    ...rest
  }: Props = $props();
</script>

<label
  for={id}
  class={[
    "flex cursor-pointer items-start gap-2.5 rounded-control border border-border-subtle",
    "bg-surface-subtle/60 px-3 py-2 text-xs transition-colors",
    "has-[:enabled]:hover:border-border-default",
    "has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-60",
    className,
  ]}
>
  <input
    {id}
    type="checkbox"
    {...rest}
    bind:checked
    class="mt-0.5 h-4 w-4 shrink-0 rounded border border-border-control bg-canvas accent-fg-primary
           disabled:cursor-not-allowed"
  />
  <span class="min-w-0 space-y-0.5">
    <span class="block font-medium text-fg-primary">{label}</span>
    {#if description}
      <span class="block text-fg-secondary">{description}</span>
    {/if}
  </span>
</label>
