<script lang="ts">
  import ItemDetail from "$lib/components/inbox/ItemDetail.svelte";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
</script>

{#key `${data.item.member.kind}:${data.item.member.id}`}
  <ItemDetail
    item={data.item}
    now={data.now}
    preloadedPanels={data.preloadedPanels}
    problem={form && "problem" in form ? form.problem : undefined}
    message={form && "message" in form ? form.message : undefined}
  />
{/key}
