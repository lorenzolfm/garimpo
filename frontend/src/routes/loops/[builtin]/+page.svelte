<script lang="ts">
  import { goto } from "$app/navigation";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import InboxRow from "$lib/components/inbox/InboxRow.svelte";
  import Learning from "$lib/components/inbox/Learning.svelte";
  import SweepPlan from "$lib/components/inbox/SweepPlan.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { CHECKED_SOURCES, INBOX_TRAYS, type InboxTrayName } from "$lib/inbox";
  import { builtinLoopHref } from "$lib/loops-home";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();

  const inbox = $derived(data.inbox.data);
  const checks = $derived(data.checks.data);
  const status = $derived(data.status?.data ?? null);
  const learning = $derived(data.learning?.data ?? null);
  const isReliability = $derived(data.builtin.slug === "reliability");

  const tabs = $derived(
    isReliability
      ? ([
          { id: "items", label: "Items" },
          { id: "sweeps", label: "Sweeps & budgets" },
          { id: "learning", label: "Learning" },
        ] as const)
      : ([
          { id: "items", label: "Items" },
          { id: "checks", label: "Checks" },
        ] as const),
  );

  const visibleRows = $derived.by(() => {
    if (!inbox) {
      return [];
    }
    const rows = [
      ...inbox.actNow,
      ...inbox.groups.flatMap((group) => group.rows),
      ...inbox.stopped,
    ];
    const seen = new Set<string>();
    return rows.filter((row) => {
      const key = `${row.members[0].kind}:${row.members[0].id}`;
      if (seen.has(key)) {
        return false;
      }
      seen.add(key);
      return true;
    });
  });

  const relevantChecks = $derived.by(() => {
    if (!checks) {
      return [];
    }
    const wanted = isReliability ? "sentinel" : "insights";
    return CHECKED_SOURCES.filter((source) => source.id === wanted).map((source) => ({
      source,
      check: checks.find((found) => found.source === source.id) ?? null,
    }));
  });

  function tabHref(nextTab: string): string {
    return builtinLoopHref(data.builtin.slug, {
      project: data.query.project,
      tab: nextTab,
      tray: nextTab === "items" ? data.query.tray : null,
      state: nextTab === "items" ? data.query.state : null,
    });
  }

  function trayHref(nextTray: InboxTrayName): string {
    return builtinLoopHref(data.builtin.slug, {
      project: data.query.project,
      tab: "items",
      tray: nextTray,
    });
  }

  function selectProject(nextProject: string) {
    void goto(
      builtinLoopHref(data.builtin.slug, {
        project: nextProject || null,
        tab: data.tab,
        tray: data.tab === "items" ? data.query.tray : null,
      }),
    );
  }
</script>

{#snippet used(name: string, count: number, most: number)}
  <div>
    <dt class="text-sm text-fg-secondary">{name}</dt>
    <dd class="font-mono text-xl">{count} of {most}</dd>
  </div>
{/snippet}

<div class="space-y-6">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <a
      href="/loops"
      class="inline-flex min-h-11 items-center text-sm text-fg-primary underline underline-offset-2
             hover:decoration-2 sm:min-h-0"
    >
      ← Loops
    </a>
    {#if inbox && inbox.projectSlugs.length > 0}
      <div class="min-w-44">
        <SelectInput
          aria-label="Filter by project"
          value={data.query.project ?? ""}
          onchange={(event) => selectProject(event.currentTarget.value)}
        >
          <option value="">All projects</option>
          {#each inbox.projectSlugs as slug (slug)}
            <option value={slug}>{slug}</option>
          {/each}
        </SelectInput>
      </div>
    {/if}
  </div>

  <div class="space-y-2">
    <div class="flex flex-wrap items-center gap-2.5">
      <PageHeader title={data.builtin.name}>{data.builtin.description}</PageHeader>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <span
        class="rounded-control border border-border-default bg-surface-subtle px-2 py-0.5 font-mono
               text-xs font-medium text-fg-secondary"
      >
        Built-in loop
      </span>
      {#if data.query.project}
        <span
          class="rounded-control border border-border-default bg-surface px-2 py-0.5 font-mono
                 text-xs text-fg-primary"
        >
          {data.query.project}
        </span>
      {:else}
        <span class="font-mono text-xs text-fg-muted">All projects</span>
      {/if}
    </div>
  </div>

  <nav
    aria-label="Built-in loop views"
    class="flex flex-wrap items-center gap-1 border-b border-border-subtle"
  >
    {#each tabs as item (item.id)}
      {@const active = data.tab === item.id}
      <a
        href={tabHref(item.id)}
        aria-current={active ? "page" : undefined}
        class={[
          "relative inline-flex min-h-11 items-center px-3 py-2 text-sm font-medium",
          "transition-colors",
          active
            ? "text-fg-primary after:absolute after:inset-x-2 after:bottom-0 after:h-0.5 " +
              "after:rounded-full after:bg-fg-primary"
            : "text-fg-secondary hover:text-fg-primary",
        ]}
      >
        {item.label}
      </a>
    {/each}
  </nav>

  {#if form?.problem}
    <AlertBanner>{form.problem}</AlertBanner>
  {:else if form?.decided}
    <AlertBanner tone="ok">
      <span class="capitalize">{form.decided.status}</span>: {form.decided.title}.
      {form.decided.status === "rejected" ? "" : "It counts from the next sweep."}
    </AlertBanner>
  {/if}

  {#if data.tab === "items"}
    {#if inbox}
      <div class="flex flex-wrap items-center gap-2">
        {#each INBOX_TRAYS as tray (tray.id)}
          {@const active = data.query.tray === tray.id}
          {@const count = inbox.counts[tray.id]}
          <a
            href={trayHref(tray.id)}
            aria-current={active ? "page" : undefined}
            class={[
              "inline-flex items-center gap-2 rounded-control border px-3 py-1.5 text-sm",
              "font-medium transition-colors",
              active
                ? "border-border-strong bg-surface-elevated text-fg-primary"
                : "border-border-default bg-surface text-fg-secondary hover:text-fg-primary",
            ]}
          >
            <span>{tray.label}</span>
            <span class="font-mono text-xs tabular-nums text-fg-muted">{count}</span>
          </a>
        {/each}
      </div>

      {#if inbox.sentinelPaused && isReliability}
        <AlertBanner tone="warning">
          Sentinel is paused. It sweeps, suggests, and files nothing until resumed.
        </AlertBanner>
      {/if}

      {#if visibleRows.length === 0}
        <SurfaceCard as="section" class="py-10 text-center">
          <p class="text-sm font-medium text-fg-primary">Nothing in this tray.</p>
          <p class="mt-1 text-sm text-fg-secondary">
            {data.query.project
              ? `No ${data.builtin.name.toLowerCase()} items for ${data.query.project} right now.`
              : `No ${data.builtin.name.toLowerCase()} items right now.`}
          </p>
        </SurfaceCard>
      {:else}
        <SurfaceCard as="section" padding="none">
          <ul class="divide-y divide-border-subtle">
            {#each visibleRows as row (`${row.members[0].kind}:${row.members[0].id}`)}
              <InboxRow {row} now={data.now} gradeAction="?/grade" />
            {/each}
          </ul>
        </SurfaceCard>
      {/if}
    {:else}
      <AlertBanner>{data.inbox.problem}</AlertBanner>
    {/if}
  {:else if data.tab === "sweeps" && isReliability}
    <SurfaceCard as="section" ariaLabelledby="last-checks" class="space-y-4">
      <h2 id="last-checks" class="text-lg font-semibold">Last checks</h2>
      {#if checks}
        <ul class="divide-y divide-border-subtle text-sm">
          {#each relevantChecks as { source, check } (source.id)}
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
                  It started to fail <RelativeTime iso={check.failure.since} />: {check.failure
                    .error}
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
      <h2 id="sentinel" class="text-lg font-semibold">Sentinel sweeps and budgets</h2>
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
              The most urgent problems come first. A Critical one waits only when other Critical
              ones used up the limit.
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
      {:else if data.status?.problem}
        <AlertBanner>{data.status.problem}</AlertBanner>
      {/if}
    </SurfaceCard>
  {:else if data.tab === "learning" && isReliability}
    <section id="learning" aria-labelledby="learning-title" class="scroll-mt-20 space-y-4">
      <div class="space-y-1">
        <h2 id="learning-title" class="text-lg font-semibold">Learning</h2>
        <p class="text-sm text-fg-secondary">
          Sentinel suggests changes to itself. Nothing changes until you accept it, and you can
          revert it.
        </p>
      </div>
      {#if learning}
        <Learning {learning} />
      {:else if data.learning?.problem}
        <AlertBanner>{data.learning.problem}</AlertBanner>
      {/if}
    </section>
  {:else if data.tab === "checks" && !isReliability}
    <SurfaceCard as="section" ariaLabelledby="ci-checks" class="space-y-4">
      <h2 id="ci-checks" class="text-lg font-semibold">CI insights check status</h2>
      {#if checks}
        <ul class="divide-y divide-border-subtle text-sm">
          {#each relevantChecks as { source, check } (source.id)}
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
                  It started to fail <RelativeTime iso={check.failure.since} />: {check.failure
                    .error}
                </span>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <AlertBanner>{data.checks.problem}</AlertBanner>
      {/if}
    </SurfaceCard>
  {/if}
</div>
