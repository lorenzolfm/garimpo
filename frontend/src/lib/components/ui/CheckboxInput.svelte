<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";
  import { assertInvariant } from "$lib/invariant";
  import { resolveControlHeightClasses } from "./form-control";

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

  const resolved = $derived.by(() => {
    assertInvariant(
      typeof id === "string" && id.trim().length > 0,
      "CheckboxInput id must be non-empty",
    );
    assertInvariant(
      typeof label === "string" && label.trim().length > 0,
      "CheckboxInput label must be non-empty",
    );
    assertInvariant(
      description === undefined || description === null || typeof description === "string",
      "CheckboxInput description must be a string when provided",
    );
    assertInvariant(typeof className === "string", "CheckboxInput class must be a string");
    return {
      id,
      label,
      description: description && description.trim().length > 0 ? description : null,
      heightClasses: resolveControlHeightClasses("sm", className),
      className,
    };
  });
</script>

<label
  for={resolved.id}
  class={[
    "flex cursor-pointer gap-2.5 rounded-control border border-border-subtle",
    resolved.description === null ? "items-center" : "items-start",
    "bg-surface-subtle/60 px-3 py-2 text-xs transition-colors",
    resolved.heightClasses,
    "has-[:enabled]:hover:border-border-default",
    "has-[input[aria-invalid=true]]:border-status-error-dot",
    "has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-60",
    resolved.className,
  ]}
>
  <input
    id={resolved.id}
    type="checkbox"
    {...rest}
    bind:checked
    class={[
      resolved.description !== null && "mt-0.5",
      "h-4 w-4 shrink-0 rounded border border-border-control bg-canvas accent-fg-primary",
      "disabled:cursor-not-allowed",
    ]}
  />
  <span class="min-w-0 space-y-0.5">
    <span class="block font-medium text-fg-primary">{resolved.label}</span>
    {#if resolved.description !== null}
      <span class="block text-fg-secondary">{resolved.description}</span>
    {/if}
  </span>
</label>
