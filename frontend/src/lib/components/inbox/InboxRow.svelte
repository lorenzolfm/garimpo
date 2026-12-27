<script lang="ts">
  import { enhance } from "$app/forms";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import { Button, HiddenInput, SelectInput } from "$lib/components/ui";
  import {
    COMEBACKS_WINDOW,
    INBOX_GRADES,
    INBOX_KINDS,
    activityText,
    ageText,
    comebacksText,
    itemHref,
    labelIn,
    openForText,
    placeText,
    sinceText,
    startHref,
    stateText,
    type InboxMemberView,
    type InboxRowView,
  } from "$lib/inbox";
  import { EXACT_ZONE } from "$lib/format";
  import GradeLabel from "./GradeLabel.svelte";
  import InboxIcon from "./InboxIcon.svelte";

  interface Props {
    row: InboxRowView;
    now: number;
    gradeAction: string;
    isPinned?: boolean;
  }

  let { row, now, gradeAction, isPinned = false }: Props = $props();

  const uid = $props.id();
  let isOpen = $state(false);

  const head = $derived(row.members[0]);
  const start = $derived(row.sharesCause ? null : startHref(head));
  const fix = $derived(row.recommendedFix ?? (row.sharesCause ? null : head.recommendedFix));
  const since = $derived(
    row.startedAt && !row.isEvent ? ` ${sinceText(row.startedAt, now, EXACT_ZONE)}` : "",
  );
  const place = $derived(row.sharesCause ? "" : placeText(row));
  const title =
    "block w-full py-3 text-left text-sm font-medium text-fg-primary " +
    "underline-offset-2 hover:underline sm:py-2";
  const clamp = "line-clamp-2 sm:block sm:truncate";
  const startLink =
    "inline-flex min-h-11 items-center rounded-control border border-border-control px-3 " +
    "text-xs font-semibold text-fg-primary transition-opacity hover:border-fg-primary sm:min-h-8";
</script>

{#snippet stateIcon(item: InboxMemberView)}
  <span title={stateText(item)} class="shrink-0 text-fg-secondary">
    <InboxIcon name={item.state} />
    <span class="sr-only">{stateText(item)}.</span>
  </span>
{/snippet}

{#snippet details(item: InboxMemberView, index: number)}
  <dl class="grid gap-x-4 gap-y-1 text-sm sm:grid-cols-[7rem_1fr]">
    <dt class="text-fg-muted">State</dt>
    <dd class="wrap-anywhere">
      {stateText(item)}
      {#if item.changedAt}
        <span class="text-fg-muted">
          (last activity <RelativeTime iso={item.changedAt} {now} text={activityText} />)
        </span>
      {/if}
      {#if item.issueUrl}
        <a
          class="ml-1 text-fg-primary underline underline-offset-2 hover:decoration-2"
          href={item.issueUrl}
          rel="noopener noreferrer"
        >
          Open the issue
        </a>
      {/if}
    </dd>
    {#if item.stoppedAt}
      <dt class="text-fg-muted">Stopped</dt>
      <dd><RelativeTime iso={item.stoppedAt} {now} text={activityText} /></dd>
    {/if}
    {#if item.comebacks > 0}
      <dt class="text-fg-muted">Recurrence</dt>
      <dd>It {comebacksText(item.comebacks)} {COMEBACKS_WINDOW}</dd>
    {/if}
    <dt class="text-fg-muted">{labelIn(INBOX_GRADES, item.grade)} because</dt>
    <dd class="wrap-anywhere">{item.reason}</dd>
    <dt class="text-fg-muted">Found by</dt>
    <dd class="wrap-anywhere">
      {labelIn(INBOX_KINDS, item.kind)}
      {#if item.loopName}
        of the loop {item.loopName}
      {/if}
      {#if item.projectSlug ?? item.subject}
        on <span class="font-mono text-xs">{item.projectSlug ?? item.subject}</span>
      {/if}
    </dd>
    {#if row.members.length > 1 && item.recommendedFix}
      <dt class="text-fg-muted">Fix</dt>
      <dd class="wrap-anywhere">{item.recommendedFix}</dd>
    {/if}
  </dl>
  <form
    method="POST"
    action={gradeAction}
    use:enhance={() =>
      ({ update }) =>
        update({ reset: false })}
    class="flex flex-wrap items-center gap-2"
  >
    <HiddenInput name="kind" value={item.kind} />
    <HiddenInput name="id" value={item.id} />
    <label for={`${uid}-grade-${index}`} class="text-sm text-fg-muted">Grade</label>
    <SelectInput
      id={`${uid}-grade-${index}`}
      name="grade"
      size="sm"
      class="min-h-11 !w-auto sm:min-h-8"
      value={item.chosenGrade ?? "rules"}
    >
      <option value="rules">By the rules ({labelIn(INBOX_GRADES, item.ruledGrade)})</option>
      {#each INBOX_GRADES as grade (grade.id)}
        <option value={grade.id}>{grade.label}: {grade.meaning}</option>
      {/each}
    </SelectInput>
    <Button type="submit" variant="secondary" size="sm" class="min-h-11 sm:min-h-8">
      Change grade
    </Button>
  </form>
{/snippet}

<li class="group/row border-t border-border-subtle first:border-t-0">
  <div class="flex flex-wrap items-center gap-x-3 px-4 py-1 hover:bg-surface-subtle sm:flex-nowrap">
    {@render stateIcon(head)}
    <div class="min-w-0 flex-1">
      {#if row.sharesCause}
        <Button
          variant="plain"
          data-row
          aria-expanded={isOpen}
          aria-controls={isOpen ? uid : undefined}
          onclick={() => (isOpen = !isOpen)}
          class={title}
        >
          <span class={clamp}>
            {row.title}{since}
          </span>
        </Button>
      {:else}
        <a data-row href={itemHref(head)} title={row.title} class={title}>
          <span class={clamp}>{row.title}</span>
        </a>
      {/if}
      {#if fix}
        <p
          title={fix}
          class="-mt-2 line-clamp-2 pb-3 text-xs text-fg-secondary sm:-mt-1.5 sm:block sm:truncate
               sm:pb-2"
        >
          <span class="font-medium">Fix:</span>
          {fix}
        </p>
      {/if}
      {#if row.note}
        <p
          title={row.note}
          class={[
            "-mt-2 max-w-3xl pb-3 text-xs wrap-anywhere text-fg-secondary sm:-mt-1.5 sm:pb-2",
            !isOpen && "line-clamp-3",
          ]}
        >
          {row.note}
        </p>
      {/if}
    </div>
    <span
      class="order-last flex basis-full items-center gap-3 pb-2 pl-7 text-xs text-fg-secondary
             sm:order-none sm:basis-auto sm:pb-0 sm:pl-0"
    >
      {#if !row.sharesCause && head.comebacks > 0}
        <span class="whitespace-nowrap" title={COMEBACKS_WINDOW}>
          {comebacksText(head.comebacks)}
        </span>
      {/if}
      <span class="whitespace-nowrap sm:w-18">
        {row.problems > 1 ? `${row.problems} together` : labelIn(INBOX_KINDS, head.kind)}
      </span>
      <span class="max-w-32 truncate font-mono empty:hidden sm:w-28 sm:empty:block" title={place}
        >{place}</span
      >
      {#if row.startedAt}
        <span class={["whitespace-nowrap", isPinned ? "sm:w-34" : "sm:w-12"]}>
          {#if isPinned}
            open for <RelativeTime iso={row.startedAt} {now} text={openForText} />
          {:else}
            <span class="sr-only">Age</span>
            <RelativeTime iso={row.startedAt} {now} text={ageText} />
          {/if}
        </span>
      {/if}
      <span class="flex sm:w-18"><GradeLabel grade={row.grade} reason={row.reason} /></span>
    </span>
    <span class="flex empty:hidden sm:w-15 sm:justify-end sm:empty:block">
      {#if start}
        <a
          href={start}
          aria-label={`Start: ${row.title}`}
          class={[
            startLink,
            "opacity-0 group-focus-within/row:opacity-100 group-hover/row:opacity-100",
            "[@media(hover:none)]:opacity-100",
          ]}
        >
          Start
        </a>
      {/if}
    </span>
    <Button
      variant="plain"
      aria-label={`Details: ${row.title}`}
      aria-expanded={isOpen}
      aria-controls={isOpen ? uid : undefined}
      onclick={() => (isOpen = !isOpen)}
      class="-mr-2 inline-flex min-h-11 min-w-11 items-center justify-center rounded-control
             text-fg-secondary hover:text-fg-primary sm:min-h-8 sm:min-w-8"
    >
      <InboxIcon name="expand" class={isOpen ? "h-4 w-4 rotate-180" : "h-4 w-4"} />
    </Button>
  </div>

  {#if isOpen}
    <div id={uid} class="space-y-3 bg-surface-subtle px-4 py-3 sm:pl-11">
      {#if row.members.length === 1}
        {@render details(head, 0)}
      {:else}
        <ul aria-label="What this row holds" class="divide-y divide-border-subtle">
          {#each row.members as item, index (`${item.kind}:${item.id}`)}
            {@const memberStart = startHref(item)}
            <li class="space-y-3 py-3 first:pt-0 last:pb-0">
              <div class="flex items-center gap-3">
                {@render stateIcon(item)}
                <a
                  data-row
                  href={itemHref(item)}
                  class="min-w-0 flex-1 text-sm font-medium wrap-anywhere text-fg-primary
                         underline-offset-2 hover:underline"
                >
                  {item.title}
                </a>
                {#if memberStart}
                  <a href={memberStart} aria-label={`Start: ${item.title}`} class={startLink}>
                    Start
                  </a>
                {/if}
              </div>
              {@render details(item, index)}
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</li>
