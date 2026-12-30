<script lang="ts">
  import TextInput from "$lib/components/ui/TextInput.svelte";

  interface Props {
    label?: string;
    ariaLabel?: string;
    value: number;
    min?: number;
    max?: number;
    step?: string;
    class?: string;
    wrapperClass?: string;
    oncommit: (value: number) => void;
  }

  let {
    label,
    ariaLabel,
    value,
    min,
    max,
    step = "any",
    class: className = "",
    wrapperClass = "",
    oncommit,
  }: Props = $props();

  let typed = $state<{ value: number | undefined } | null>(null);

  function commit() {
    const wanted = typed?.value ?? value;
    typed = null;
    oncommit(Math.min(max ?? wanted, Math.max(min ?? wanted, wanted)));
  }
</script>

<TextInput
  type="number"
  {label}
  {min}
  {max}
  {step}
  {wrapperClass}
  size="sm"
  class={className}
  aria-label={ariaLabel}
  onchange={commit}
  bind:value={() => (typed ? typed.value : value), (next) => (typed = { value: next ?? undefined })}
/>
