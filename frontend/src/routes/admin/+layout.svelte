<script lang="ts">
  import { page } from "$app/state";
  import AdminSubNav, { adminSections } from "$lib/components/ui/AdminSubNav.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import type { LayoutProps } from "./$types";

  let { data, children }: LayoutProps = $props();

  const currentSection = $derived(
    adminSections.find((section) => section.href === page.route.id) ?? adminSections[0],
  );
  const showSubNav = $derived(data.admin?.status === "authenticated");
</script>

<div class="space-y-6">
  <PageHeader title={currentSection.title}>
    {currentSection.description}
    {#snippet status()}
      {#if showSubNav}
        <AdminSubNav current={currentSection.href} />
      {/if}
    {/snippet}
  </PageHeader>

  {@render children()}
</div>
