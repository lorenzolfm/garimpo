<script lang="ts">
  import InsightDetail from "$lib/components/analyses/InsightDetail.svelte";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
</script>

{#key data.detail.insight.publicId}
  <InsightDetail
    detail={data.detail}
    problem={form && "problem" in form ? form.problem : undefined}
    message={form && "message" in form ? form.message : undefined}
  />
{/key}
