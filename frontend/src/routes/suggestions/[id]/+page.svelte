<script lang="ts">
  import SuggestionDetail from "$lib/components/loops/SuggestionDetail.svelte";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
</script>

{#key data.detail.item.suggestion.publicId}
  <SuggestionDetail
    detail={data.detail}
    problem={form && "problem" in form ? form.problem : undefined}
    message={form && "message" in form ? form.message : undefined}
  />
{/key}
