<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { CHECKED_SOURCES } from "$lib/inbox";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();

  const checks = $derived(data.checks.data);
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
</script>

<div class="space-y-6">
  <a href="/inbox" class={["inline-flex min-h-11 items-center sm:min-h-0", link]}>← Inbox</a>
  <PageHeader title="Checks">When garimpo last checked CI insights.</PageHeader>

  <SurfaceCard as="section" ariaLabelledby="last-checks" class="space-y-4">
    <h2 id="last-checks" class="text-lg font-semibold">Last checks</h2>
    {#if checks}
      <ul class="divide-y divide-border-subtle text-sm">
        {#each CHECKED_SOURCES as source (source.id)}
          {@const check = checks.find((found) => found.source === source.id)}
          <li class="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2">
            <span class="w-24 shrink-0 font-medium">{source.label}</span>
            {#if check?.failure}
              <StatusBadge tone="error" label="Failing" size="sm" live={false} />
            {/if}
            <span class="text-fg-secondary">
              {#if check?.checkedAt}
                Last worked <RelativeTime iso={check.checkedAt} />
              {:else}
                Never worked yet
              {/if}
            </span>
            {#if check?.failure}
              <span class="basis-full wrap-anywhere">
                It started to fail <RelativeTime iso={check.failure.since} />: {check.failure.error}
              </span>
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <AlertBanner>{data.checks.problem}</AlertBanner>
    {/if}
  </SurfaceCard>
</div>
