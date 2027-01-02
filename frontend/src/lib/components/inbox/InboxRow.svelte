<script lang="ts">
  import { enhance, type SubmitFunction } from "$app/forms";
  import { SvelteSet } from "svelte/reactivity";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StateIcon from "$lib/components/ui/StateIcon.svelte";
  import {
    INBOX_GRADES,
    INBOX_KINDS,
    activityText,
    ageText,
    itemHref,
    labelIn,
    openForText,
    placeText,
    startHref,
    stateText,
    type InboxMemberView,
    type InboxRowView,
  } from "$lib/inbox";
  import { assertInvariant } from "$lib/invariant";
  import GradeLabel from "./GradeLabel.svelte";
  import InboxIcon from "./InboxIcon.svelte";

  interface Props {
    row: InboxRowView;
    now: number;
    gradeAction: string;
    isPinned?: boolean;
    open?: boolean;
  }

  let { row, now, gradeAction, isPinned = false, open = $bindable(false) }: Props = $props();

  const uid = $props.id();
  const pendingGrades = new SvelteSet<string>();

  function memberKey(item: InboxMemberView): string {
    return `${item.kind}:${item.id}`;
  }

  function submittingGrade(getKey: () => string): SubmitFunction {
    return ({ cancel }) => {
      const key = getKey();
      if (pendingGrades.has(key)) {
        cancel();
        return;
      }
      pendingGrades.add(key);
      return async ({ update }) => {
        try {
          await update({ reset: false });
        } finally {
          assertInvariant(
            pendingGrades.has(key),
            `submittingGrade must own pending state for ${key}`,
          );
          pendingGrades.delete(key);
        }
      };
    };
  }

  const head = $derived(row.members[0]);
  const start = $derived(startHref(head));
  const fix = $derived(row.recommendedFix ?? head.recommendedFix);
  const place = $derived(placeText(row));
  const kindLabel = $derived(labelIn(INBOX_KINDS, head.kind));
  const primaryChip = $derived(place || kindLabel);
  const titleClass =
    "block w-full py-2.5 text-left text-sm font-medium text-fg-primary " +
    "underline-offset-2 hover:underline sm:py-0 sm:leading-5";
  const clamp = "line-clamp-2 sm:block sm:truncate";
</script>

{#snippet stateIcon(item: InboxMemberView)}
  <span title={stateText(item)} class="inline-flex shrink-0 items-center">
    <StateIcon state={item.state} class="h-4 w-4" />
    <span class="sr-only">{stateText(item)}.</span>
  </span>
{/snippet}

{#snippet details(item: InboxMemberView, index: number)}
  {@const isGrading = pendingGrades.has(memberKey(item))}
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
          class="ml-1 inline-flex min-h-11 items-center text-fg-primary underline underline-offset-2
                 hover:decoration-2 sm:min-h-7"
          href={item.issueUrl}
          target="_blank"
          rel="noopener noreferrer"
        >
          Open the issue<span class="sr-only">{" (opens in new tab)"}</span>
        </a>
      {/if}
    </dd>
    {#if item.stoppedAt}
      <dt class="text-fg-muted">Stopped</dt>
      <dd><RelativeTime iso={item.stoppedAt} {now} text={activityText} /></dd>
    {/if}
    <dt class="text-fg-muted">{labelIn(INBOX_GRADES, item.grade)} because</dt>
    <dd class="wrap-anywhere">{item.reason}</dd>
    <dt class="text-fg-muted">Found by</dt>
    <dd class="wrap-anywhere">
      {labelIn(INBOX_KINDS, item.kind)}
      {#if item.projectSlug}
        on <span class="font-mono text-xs">{item.projectSlug}</span>
      {/if}
    </dd>
    {#if fix}
      <dt class="text-fg-muted">Fix</dt>
      <dd class="wrap-anywhere">{fix}</dd>
    {/if}
  </dl>
  <form
    method="POST"
    action={gradeAction}
    use:enhance={submittingGrade(() => memberKey(item))}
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
    <Button
      type="submit"
      variant="secondary"
      size="sm"
      class="min-h-11 sm:min-h-8"
      disabled={isGrading}
    >
      Change grade
    </Button>
  </form>
{/snippet}

<li data-inbox-row class="group/row border-t border-border-subtle first:border-t-0">
  <div
    class="flex flex-wrap items-center gap-x-2.5 px-3.5 py-0.5 hover:bg-surface-subtle
           sm:min-h-10 sm:flex-nowrap sm:py-0"
  >
    {@render stateIcon(head)}
    <div class="min-w-0 flex-1">
      <a data-row href={itemHref(head)} title={row.title} class={titleClass}>
        <span class={clamp}>{row.title}</span>
      </a>
    </div>
    <span
      class="order-last flex basis-full flex-wrap items-center gap-2 pb-2 pl-6 text-xs
             text-fg-secondary sm:order-none sm:basis-auto sm:flex-nowrap sm:pb-0 sm:pl-0"
    >
      {#if place}
        <span class="sr-only">{kindLabel}</span>
      {/if}
      <span
        class="rounded-control border border-border-subtle bg-surface-subtle px-1.5 py-0.5
               font-mono text-[11px] wrap-anywhere text-fg-secondary sm:max-w-32 sm:truncate"
      >
        {primaryChip}
      </span>
      <span class="inline-flex shrink-0 sm:w-18">
        <GradeLabel grade={row.grade} reason={row.reason} />
      </span>
      {#if row.startedAt}
        <span
          class={[
            "font-mono text-xs whitespace-nowrap text-fg-muted",
            isPinned ? "sm:w-32" : "sm:w-12 sm:text-right",
          ]}
        >
          {#if isPinned}
            open for <RelativeTime iso={row.startedAt} {now} text={openForText} />
          {:else}
            <span class="sr-only">Age</span>
            <RelativeTime iso={row.startedAt} {now} text={ageText} />
          {/if}
        </span>
      {/if}
    </span>
    <span class="flex shrink-0 items-center empty:hidden sm:w-14 sm:justify-end sm:empty:block">
      {#if start}
        <Button
          href={start}
          variant="primary"
          size="sm"
          aria-label={`Start: ${row.title}`}
          class={[
            "min-h-11 px-3 py-0 text-xs transition-opacity sm:min-h-6 sm:px-2.5 sm:py-0",
            "opacity-0 group-focus-within/row:opacity-100 group-hover/row:opacity-100",
            "[@media(hover:none)]:opacity-100",
          ]}
        >
          Start
        </Button>
      {/if}
    </span>
    <Button
      variant="plain"
      aria-label={`Details: ${row.title}`}
      aria-expanded={open}
      aria-controls={open ? uid : undefined}
      onclick={() => (open = !open)}
      class="-mr-1.5 inline-flex min-h-11 min-w-11 items-center justify-center rounded-control
             text-fg-secondary hover:text-fg-primary sm:min-h-7 sm:min-w-7"
    >
      <InboxIcon name="expand" class={open ? "h-4 w-4 rotate-180" : "h-4 w-4"} />
    </Button>
  </div>

  {#if open}
    <div
      id={uid}
      class="space-y-3 border-t border-border-subtle bg-surface-subtle px-4 py-3 sm:pl-10"
    >
      {@render details(head, 0)}
    </div>
  {/if}
</li>
