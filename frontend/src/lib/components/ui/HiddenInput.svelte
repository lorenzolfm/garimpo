<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLInputAttributes, "type" | "name" | "value"> {
    name: string;
    value: string;
  }

  let { name, value, ...rest }: Props = $props();
</script>

<input {...rest} type="hidden" {name} {value} />
