<script lang="ts">
  import { enhance } from "$app/forms";
  import { goto } from "$app/navigation";
  import { navigating } from "$app/state";
  import CheckNow from "$lib/components/inbox/CheckNow.svelte";
  import FailingSources from "$lib/components/inbox/FailingSources.svelte";
  import InboxCard from "$lib/components/inbox/InboxCard.svelte";
  import InboxIcon from "$lib/components/inbox/InboxIcon.svelte";
  import InboxRow from "$lib/components/inbox/InboxRow.svelte";
  import StoppedGroup from "$lib/components/inbox/StoppedGroup.svelte";
  import {
    AlertBanner,
    Button,
    HiddenInput,
    PageHeader,
    SelectInput,
    SurfaceCard,
    TextInput,
    type AlertTone,
  } from "$lib/components/ui";
  import {
    CHECKED_SOURCES,
    CHECKS_HREF,
    INBOX_GRADES,
    INBOX_GROUPINGS,
    INBOX_KINDS,
    INBOX_STATES,
    INBOX_TRAYS,
    ROWS_PER_PAGE,
    SEARCH_MAX_LENGTH,
    inboxHref,
    isFiltered,
    labelIn,
    nextRowIndex,
    parseInboxQuery,
    problemsIn,
    rowKey,
    type CheckResultView,
    type CheckedSourceName,
  } from "$lib/inbox";
  import { hasExternalOpenDialog, isEditableTarget } from "$lib/keyboard-shortcuts";
  import { onMount } from "svelte";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();

  const CHECK_TONES: Record<CheckResultView["outcome"], AlertTone> = {
    worked: "ok",
    skipped: "status",
    failed: "error",
  };
  const CHECK_TITLES: Record<CheckResultView["outcome"], (source: CheckedSourceName) => string> = {
    worked: (source) => `${labelIn(CHECKED_SOURCES, source)} checked`,
    skipped: (source) => `${labelIn(CHECKED_SOURCES, source)} skipped`,
    failed: (source) => `${labelIn(CHECKED_SOURCES, source)} failed`,
  };
  const COLLAPSED_KEY = "inbox-collapsed";
  const CLOCK_MS = 30_000;

  let main = $state<HTMLDivElement>();
  let filters = $state<HTMLFormElement>();
  let clock = $state(0);
  let collapsed = $state<string[]>([]);

  const now = $derived(Math.max(data.now, clock));
  const query = $derived(data.query);
  const trayCounts = $derived(
    isFiltered(query) || !data.summary ? data.counts : data.summary.counts,
  );
  const activeTrayCount = $derived(
    data.summary ? data.summary.counts[query.tray] : data.counts[query.tray],
  );
  const isLoading = $derived(navigating.to?.route.id === "/inbox");
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
  const here = $derived(inboxHref(query, { group: query.group, skip: query.skip }));
  const actionQuery = $derived(here.includes("?") ? `&${here.split("?")[1]}` : "");
  const gradeAction = $derived(`?/grade${actionQuery}`);
  const states = $derived(INBOX_STATES.filter(({ tray }) => tray === query.tray));
  const projects = $derived(
    query.project === null || data.projectSlugs.includes(query.project)
      ? data.projectSlugs
      : [query.project, ...data.projectSlugs],
  );
  const missing = $derived(
    INBOX_KINDS.filter(({ id }) => data.missing.includes(id)).map(({ plural }) => plural),
  );
  const findingsMissing = $derived(data.missing.includes("finding"));
  const pinned = $derived(problemsIn(data.actNow));
  const openGroup = $derived(query.group === null ? null : (data.groups[0] ?? null));

  onMount(() => {
    clock = Date.now();
    const timer = setInterval(() => (clock = Date.now()), CLOCK_MS);
    try {
      const stored: unknown = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]");
      if (Array.isArray(stored)) {
        collapsed = stored.filter((key) => typeof key === "string");
      }
    } catch (caught) {
      console.error("Reading the collapsed groups failed:", caught);
    }
    return () => clearInterval(timer);
  });

  function remember(key: string, isOpen: boolean) {
    if (isOpen !== collapsed.includes(key)) {
      return;
    }
    collapsed = isOpen ? collapsed.filter((other) => other !== key) : [...collapsed, key];
    try {
      localStorage.setItem(COLLAPSED_KEY, JSON.stringify(collapsed));
    } catch (caught) {
      console.error("Remembering the collapsed groups failed:", caught);
    }
  }

  function applyFilters(event: SubmitEvent) {
    event.preventDefault();
    if (!filters) {
      return;
    }
    const params = new URLSearchParams();
    for (const [name, value] of new FormData(filters)) {
      params.set(name, String(value));
    }
    void goto(inboxHref(parseInboxQuery(params), { group: query.group }), {
      reset: false,
    });
  }

  function handleKeydown(event: KeyboardEvent) {
    if (
      event.defaultPrevented ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      isEditableTarget(event.target) ||
      hasExternalOpenDialog(document, null)
    ) {
      return;
    }
    if (event.key === "/") {
      event.preventDefault();
      filters?.querySelector<HTMLInputElement>("input[type=search]")?.focus();
      return;
    }
    const rows = Array.from(main?.querySelectorAll<HTMLElement>("[data-row]") ?? []).filter(
      (row) => row.getClientRects().length > 0,
    );
    const current = rows.findIndex((row) => row === document.activeElement);
    const next = nextRowIndex(event.key, current, rows.length);
    if (next !== null) {
      event.preventDefault();
      rows[next].focus();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div bind:this={main} class="space-y-6">
  <PageHeader title="Inbox">
    What garimpo found, the most urgent first. You start every change.
    {#snippet status()}
      <CheckNow checks={data.checks} {now} action={`?/check${actionQuery}`} />
    {/snippet}
  </PageHeader>

  <FailingSources checks={data.checks} />

  {#if missing.length > 0}
    <AlertBanner tone="warning" title={`${missing.join(" and ")} didn't load`}>
      Everything else is here. Reload the page to try again.
    </AlertBanner>
  {/if}
  {#if data.isCut}
    <AlertBanner tone="status">
      There are more items than the inbox reads, so the oldest are left out.
    </AlertBanner>
  {/if}
  {#if form && "error" in form && form.error}
    <AlertBanner tone="error">{form.error}</AlertBanner>
  {:else if form && "regraded" in form && form.regraded}
    <AlertBanner tone="ok">{form.regraded}</AlertBanner>
  {:else if form && "checked" in form && form.checked}
    {#each form.checked as { source, outcome, text } (source)}
      <AlertBanner tone={CHECK_TONES[outcome]} title={CHECK_TITLES[outcome](source)}>
        <p class="wrap-anywhere">{text}</p>
      </AlertBanner>
    {/each}
  {/if}

  <section aria-labelledby="act-now" class="space-y-2">
    {#if data.actNow.length > 0}
      <h2
        id="act-now"
        class="flex items-center gap-2 text-base font-semibold text-status-error-text"
      >
        <InboxIcon name="critical" class="h-5 w-5" />
        Act now
        <span class="font-mono text-sm">{data.actNowTotal}</span>
      </h2>
      <ul
        aria-labelledby="act-now"
        class="surface-card rounded-card border border-status-error-border"
      >
        {#each data.actNow as row (rowKey(row))}
          <InboxRow {row} {now} {gradeAction} isPinned />
        {/each}
      </ul>
      {#if data.actNowTotal > pinned}
        <p class="text-sm text-fg-secondary">
          Only the {pinned} that have been open for longest are here.
        </p>
      {/if}
    {:else}
      <h2 id="act-now" class="sr-only">Act now</h2>
      {#if !findingsMissing && !data.sentinelPaused}
        <p class="text-sm text-fg-secondary">
          {activeTrayCount === 0 ? "Nothing to act on now." : "Nothing critical."}
        </p>
      {/if}
    {/if}
    {#if findingsMissing}
      <p class="text-sm text-fg-secondary">
        Sentinel findings didn't load, so something urgent may be missing here.
      </p>
    {:else if data.sentinelPaused}
      <p class="text-sm text-fg-secondary">
        <a class={link} href={CHECKS_HREF}>Sentinel is paused</a>, so a new problem doesn't show
        here.
      </p>
    {/if}
  </section>

  <nav aria-label="Inbox trays" class="flex flex-wrap gap-2">
    {#each INBOX_TRAYS as tray (tray.id)}
      <a
        href={inboxHref(query, { tray: tray.id, state: null })}
        aria-current={tray.id === query.tray ? "page" : undefined}
        class="inline-flex min-h-11 items-center gap-2 rounded-control border border-border-control
               bg-surface-subtle px-4 text-sm font-medium text-fg-secondary transition-colors
               hover:border-fg-secondary hover:text-fg-primary aria-[current=page]:border-fg-primary
               aria-[current=page]:font-semibold aria-[current=page]:text-fg-primary"
      >
        {tray.label}
        <span class="font-mono text-xs">{trayCounts[tray.id]}</span>
      </a>
    {/each}
  </nav>

  <div class="flex flex-col gap-3 lg:flex-row lg:items-end lg:justify-between">
    <form
      bind:this={filters}
      method="GET"
      action="/inbox"
      role="search"
      aria-label="Inbox"
      onsubmit={applyFilters}
      class="grid flex-1 grid-cols-2 gap-2 sm:grid-cols-[minmax(12rem,1fr)_repeat(4,auto)_auto]"
    >
      <HiddenInput name="tray" value={query.tray} />
      <TextInput
        type="search"
        name="q"
        size="sm"
        aria-label="Search the inbox"
        placeholder="Search titles, projects, loops…"
        maxlength={SEARCH_MAX_LENGTH}
        value={query.search}
        wrapperClass="col-span-2 sm:col-span-1"
        class="min-h-11 sm:min-h-9"
      />
      {#snippet filter(
        name: "project" | "kind" | "grade" | "state",
        any: string,
        choices: readonly { id: string; label: string }[],
      )}
        <SelectInput
          {name}
          size="sm"
          aria-label={`Filter by ${name}`}
          value={query[name] ?? ""}
          onchange={() => filters?.requestSubmit()}
          class="min-h-11 sm:min-h-9"
        >
          <option value="">{any}</option>
          {#each choices as choice (choice.id)}
            <option value={choice.id}>{choice.label}</option>
          {/each}
        </SelectInput>
      {/snippet}
      {@render filter(
        "project",
        "Every project",
        projects.map((slug) => ({ id: slug, label: slug })),
      )}
      {@render filter("kind", "Every kind", INBOX_KINDS)}
      {@render filter("grade", "Every grade", INBOX_GRADES)}
      {@render filter("state", "Every state", states)}
      <Button
        type="submit"
        variant="secondary"
        size="sm"
        class="col-span-2 min-h-11 sm:col-span-1 sm:min-h-9"
      >
        Search
      </Button>
    </form>
    <form
      method="POST"
      action={`?/group${actionQuery}`}
      use:enhance
      role="group"
      aria-label="Group by"
      class="flex items-center gap-1 text-xs text-fg-secondary"
    >
      <span aria-hidden="true" class="mr-1">Group by</span>
      {#each INBOX_GROUPINGS as grouping (grouping.id)}
        <Button
          type="submit"
          name="by"
          value={grouping.id}
          variant="plain"
          aria-pressed={grouping.id === data.grouping}
          class="min-h-11 rounded-control border border-transparent px-3 font-medium
                 hover:text-fg-primary aria-pressed:border-border-control
                 aria-pressed:bg-surface-elevated aria-pressed:text-fg-primary sm:min-h-9"
        >
          {grouping.label}
        </Button>
      {/each}
    </form>
  </div>

  <p role="status" class={isLoading ? "text-sm text-fg-secondary" : "sr-only"}>
    {isLoading ? "Loading the inbox…" : ""}
  </p>

  <div aria-busy={isLoading} class={["space-y-4 transition-opacity", isLoading && "opacity-60"]}>
    {#if query.group !== null}
      <p class="text-sm"><a class={link} href={inboxHref(query)}>← Every group</a></p>
    {/if}
    {#if data.groups.length > 0}
      {#each data.groups as group (group.key)}
        <InboxCard
          {group}
          {now}
          {gradeAction}
          showAllHref={query.group === null ? inboxHref(query, { group: group.key }) : null}
          isOpen={query.group !== null || !collapsed.includes(group.key)}
          ontoggle={(isOpen) => query.group === null && remember(group.key, isOpen)}
        />
      {/each}
      {#if openGroup && openGroup.rowsTotal > 0}
        {@const first = query.skip + 1}
        {@const last = query.skip + openGroup.rows.length}
        <nav aria-label="Pages of the group" class="flex flex-wrap items-center gap-4 text-sm">
          {#if query.skip > 0}
            <a
              class={link}
              href={inboxHref(query, {
                group: query.group,
                skip: Math.max(0, query.skip - ROWS_PER_PAGE),
              })}>Previous</a
            >
          {/if}
          <span class="text-fg-secondary">
            {openGroup.rows.length > 0 ? `${first}–${last}` : "None"} of {openGroup.rowsTotal}
          </span>
          {#if last < openGroup.rowsTotal && openGroup.rows.length > 0}
            <a class={link} href={inboxHref(query, { group: query.group, skip: last })}>Next</a>
          {/if}
        </nav>
      {/if}
      <p class="hidden text-xs text-fg-secondary sm:block">
        <kbd class="font-mono">j</kbd> and <kbd class="font-mono">k</kbd> move,
        <kbd class="font-mono">Enter</kbd> opens, <kbd class="font-mono">/</kbd> searches,
        <kbd class="font-mono">?</kbd> lists every shortcut.
      </p>
    {:else}
      <SurfaceCard as="section" ariaLabelledby="empty-inbox" class="space-y-2">
        <h2 id="empty-inbox" class="text-lg font-semibold">
          {#if isFiltered(query) || query.group !== null}
            {data.stopped.length > 0 ? "Nothing that needs you matches" : "Nothing matches"}
          {:else if missing.length > 0}
            Nothing from the sources that loaded
          {:else if query.tray === "needs-you"}
            {data.actNow.length > 0 ? "Nothing else needs you" : "Nothing needs you"}
          {:else if query.tray === "in-flight"}
            {data.actNow.length > 0 ? "Nothing else is in flight" : "Nothing is in flight"}
          {:else if query.tray === "snoozed"}
            Nothing is snoozed
          {:else}
            Nothing is done yet
          {/if}
        </h2>
        <p class="text-sm text-fg-secondary">
          {#if isFiltered(query) || query.group !== null}
            <a class={link} href={inboxHref(parseInboxQuery(new URLSearchParams()))}>
              Clear the search and the filters
            </a>
            to see everything that needs you.
          {:else if missing.length > 0}
            {missing.join(" and ")} may have more. Reload the page to try again.
          {:else if query.tray === "needs-you"}
            Sentinel, CI insights and loops put what they find here. Open a
            <a class={link} href="/projects">project</a> and its Loops tab to add a loop.
          {:else if query.tray === "in-flight"}
            An item comes here when its issue is filed, and leaves when its pull request is ready.
          {:else if query.tray === "snoozed"}
            A finding that you snooze waits here until its time is up.
          {:else}
            What was fixed, dismissed or muted ends here. You can unmute a finding on its page.
          {/if}
        </p>
      </SurfaceCard>
    {/if}
    {#if data.stopped.length > 0}
      <StoppedGroup
        rows={data.stopped}
        total={data.stoppedTotal}
        {now}
        allHref={inboxHref(query, { tray: "done", state: "stopped" })}
      />
    {/if}
  </div>
</div>
