<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import Learning from "$lib/components/inbox/Learning.svelte";
  import SweepPlan from "$lib/components/inbox/SweepPlan.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { CHECKED_SOURCES } from "$lib/inbox";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();

  const checks = $derived(data.checks.data);
  const status = $derived(data.status.data);
  const learning = $derived(data.learning.data);
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
</script>

{#snippet used(name: string, count: number, most: number)}
  <div>
    <dt class="text-sm text-fg-secondary">{name}</dt>
    <dd class="font-mono text-xl">{count} of {most}</dd>
  </div>
{/snippet}

<div class="space-y-6">
  <a href="/inbox" class={["inline-flex min-h-11 items-center sm:min-h-0", link]}>← Inbox</a>
  <PageHeader title="Checks">
    How garimpo looks for problems, how much Sentinel may suggest, and what it learned from your
    answers. The problems themselves are in the inbox.
  </PageHeader>

  {#if form?.problem}
    <AlertBanner>{form.problem}</AlertBanner>
  {:else if form?.decided}
    <AlertBanner tone="ok">
      <span class="capitalize">{form.decided.status}</span>: {form.decided.title}.
      {form.decided.status === "rejected" ? "" : "It counts from the next sweep."}
    </AlertBanner>
  {/if}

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

  <SurfaceCard as="section" ariaLabelledby="sentinel" class="space-y-5">
    <h2 id="sentinel" class="text-lg font-semibold">Sentinel</h2>
    {#if status}
      {#if status.pause}
        <AlertBanner tone="warning">
          Sentinel was paused <RelativeTime iso={status.pause.at} />: {status.pause.reason}. It
          sweeps, suggests and files nothing until somebody runs
          <code>garimpo admin sentinel resume</code>.
        </AlertBanner>
      {/if}
      {#if status.budget}
        {@const budget = status.budget}
        <div class="space-y-3">
          <h3 class="font-medium">Suggestions it made</h3>
          <dl class="grid grid-cols-2 gap-4 sm:grid-cols-4">
            {@render used("This hour", budget.lastHour, budget.perHour)}
            {@render used("Today", budget.lastDay, budget.perDay)}
            {@render used("Critical, this hour", budget.criticalLastHour, budget.perHour)}
            {@render used("Critical, today", budget.criticalLastDay, budget.perDay)}
          </dl>
          <p class="max-w-3xl text-sm text-fg-secondary">
            The most urgent problems come first. A Critical one waits only when other Critical ones
            used up the limit.
          </p>
        </div>
      {:else}
        <p class="max-w-3xl text-sm text-fg-secondary">
          Sentinel isn't set up on this server yet. It still runs the checks of each project and
          reads its test results, but it can't file issues.
        </p>
      {/if}
      <div class="space-y-3">
        <h3 class="font-medium">Plan of the last sweep</h3>
        {#if status.lastSweep}
          <SweepPlan report={status.lastSweep} />
        {:else}
          <p class="text-sm text-fg-secondary">No sweep yet.</p>
        {/if}
      </div>
    {:else}
      <AlertBanner>{data.status.problem}</AlertBanner>
    {/if}
  </SurfaceCard>

  <section id="learning" aria-labelledby="learning-title" class="scroll-mt-20 space-y-4">
    <div class="space-y-1">
      <h2 id="learning-title" class="text-lg font-semibold">Learning</h2>
      <p class="text-sm text-fg-secondary">
        Sentinel suggests changes to itself. Nothing changes until you accept it, and you can revert
        it.
      </p>
    </div>
    {#if learning}
      <Learning {learning} />
    {:else}
      <AlertBanner>{data.learning.problem}</AlertBanner>
    {/if}
  </section>
</div>
