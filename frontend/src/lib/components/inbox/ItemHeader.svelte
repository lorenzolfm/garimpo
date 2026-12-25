<script lang="ts">
  import { enhance } from "$app/forms";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import {
    Button,
    ChoiceInput,
    HiddenInput,
    SelectInput,
    StatusBadge,
    SurfaceCard,
    TextInput,
  } from "$lib/components/ui";
  import {
    COMEBACKS_WINDOW,
    INBOX_GRADES,
    INBOX_KINDS,
    activityText,
    comebacksText,
    itemHref,
    labelIn,
    placeText,
    stateText,
  } from "$lib/inbox";
  import {
    ARCHIVE_NOTE_MAX_LENGTH,
    ARCHIVE_REASONS,
    canArchive,
    canSnooze,
    type ArchiveReasonName,
    type ItemView,
    type NeighbourView,
  } from "$lib/inbox-item";
  import { SNOOZE_LENGTHS } from "$lib/sentinel";
  import GradeLabel from "./GradeLabel.svelte";

  interface Props {
    item: ItemView;
    now: number;
    onsource: (id: string) => void;
  }

  let { item, now, onsource }: Props = $props();

  const uid = $props.id();
  let isArchiving = $state(false);
  let isPending = $state(false);
  let reason = $state<ArchiveReasonName | null>(null);

  const member = $derived(item.member);
  const place = $derived(
    placeText({ ...member, sharesCause: false, startedAt: null, problems: 1, members: [member] }),
  );
  const sources = $derived(new Map(item.sources.map((source) => [source.id, source])));
  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";
  const arrow =
    "inline-flex min-h-11 min-w-11 items-center justify-center rounded-control border " +
    "border-border-default text-fg-secondary sm:min-h-9 sm:min-w-9";

  function submitting() {
    isPending = true;
    return async ({ update }: { update: (options: { reset: boolean }) => Promise<void> }) => {
      try {
        await update({ reset: false });
        isArchiving = false;
      } finally {
        isPending = false;
      }
    };
  }
</script>

{#snippet neighbour(found: NeighbourView | null, name: string, sign: string, key: string)}
  {#if found}
    <a
      href={itemHref(found)}
      aria-label={`${name}: ${found.title}`}
      title={`${name} (${key}): ${found.title}`}
      class={[arrow, "hover:border-border-strong hover:text-fg-primary"]}
    >
      <span aria-hidden="true">{sign}</span>
    </a>
  {:else}
    <span aria-hidden="true" class={[arrow, "opacity-40"]}>{sign}</span>
  {/if}
{/snippet}

<SurfaceCard as="section" ariaLabelledby="page-title" class="space-y-5">
  <div class="flex items-center justify-between gap-3">
    <nav aria-label="Breadcrumb" class="min-w-0">
      <ol class="flex flex-wrap items-center gap-2 text-xs text-fg-secondary">
        <li><a class={link} href="/inbox">Inbox</a></li>
        <li aria-hidden="true">/</li>
        <li class="wrap-anywhere">{item.goal}</li>
        <li aria-hidden="true">/</li>
        <li aria-current="page">{labelIn(INBOX_KINDS, member.kind)}</li>
      </ol>
    </nav>
    <div class="flex shrink-0 gap-2">
      {@render neighbour(item.previous, "Previous item", "←", "k")}
      {@render neighbour(item.next, "Next item", "→", "j")}
    </div>
  </div>

  <div class="flex flex-wrap items-center gap-x-3 gap-y-2 text-xs text-fg-secondary">
    <GradeLabel grade={member.grade} reason={member.reason} />
    <span class="rounded-full border border-border-default px-2.5 py-0.5">{item.goal}</span>
    <StatusBadge tone="neutral" label={stateText(member)} size="sm" live={false} />
    {#if place}<span class="font-mono wrap-anywhere">{place}</span>{/if}
    {#if member.startedAt}
      <span>Issued <Timestamp iso={member.startedAt} /></span>
    {/if}
    {#if member.changedAt}
      <span>last activity <RelativeTime iso={member.changedAt} {now} text={activityText} /></span>
    {/if}
    {#if member.stoppedAt}
      <span>stopped <RelativeTime iso={member.stoppedAt} {now} text={activityText} /></span>
    {/if}
    {#if member.comebacks > 0}
      <span>{comebacksText(member.comebacks)} {COMEBACKS_WINDOW}</span>
    {/if}
  </div>

  <div class="space-y-3">
    <h1
      id="page-title"
      class="text-xl font-semibold tracking-tight wrap-anywhere text-fg-primary sm:text-2xl"
    >
      {member.title}
    </h1>
    <div class="max-w-3xl space-y-2 leading-relaxed">
      {#each item.claims as claim}
        <p class="whitespace-pre-wrap wrap-anywhere">
          {claim.text}
          {#each claim.sourceIds as id (id)}
            {@const source = sources.get(id)}
            {#if source}
              <Button
                variant="plain"
                aria-label={`Source: ${source.label}`}
                onclick={() => onsource(id)}
                class="ml-1 inline-flex min-h-6 items-center rounded-full border
                       border-border-default px-2 align-baseline text-xs text-accent
                       hover:border-accent"
              >
                {source.label}
              </Button>
            {/if}
          {/each}
        </p>
      {/each}
    </div>
    <p class="text-sm text-fg-secondary">
      {labelIn(INBOX_GRADES, member.grade)} because {member.reason}
    </p>
  </div>

  <div class="flex flex-wrap items-center gap-2 sm:justify-end">
    {#if canArchive(member)}
      <Button
        variant="secondary"
        size="sm"
        class="min-h-11 sm:min-h-9"
        aria-expanded={isArchiving}
        aria-controls={isArchiving ? `${uid}-archive` : undefined}
        onclick={() => (isArchiving = !isArchiving)}
      >
        Archive
      </Button>
    {/if}
    <form method="POST" action="?/heart" use:enhance={submitting}>
      <HiddenInput name="hearted" value={item.isHearted ? "0" : "1"} />
      <Button
        type="submit"
        variant="secondary"
        size="sm"
        class="min-h-11 sm:min-h-9"
        disabled={isPending}
        aria-pressed={item.isHearted}
      >
        <span aria-hidden="true" class="mr-1.5">{item.isHearted ? "♥" : "♡"}</span>
        Useful
      </Button>
    </form>
    {#if item.canUnmute}
      <form method="POST" action="?/unmute" use:enhance={submitting}>
        <Button
          type="submit"
          variant="secondary"
          size="sm"
          class="min-h-11 sm:min-h-9"
          disabled={isPending}
        >
          Unmute
        </Button>
      </form>
    {/if}
    {#if canSnooze(member)}
      <form
        method="POST"
        action="?/snooze"
        use:enhance={submitting}
        class="flex items-center gap-2"
      >
        <label for={`${uid}-hours`} class="sr-only">Snooze for</label>
        <SelectInput id={`${uid}-hours`} name="hours" size="sm" class="min-h-11 !w-auto sm:min-h-9">
          {#each SNOOZE_LENGTHS as [hours, label] (hours)}
            <option value={hours}>{label}</option>
          {/each}
        </SelectInput>
        <Button
          type="submit"
          variant="secondary"
          size="sm"
          class="min-h-11 sm:min-h-9"
          disabled={isPending}
        >
          Snooze
        </Button>
      </form>
    {/if}
  </div>

  {#if isArchiving}
    <form
      id={`${uid}-archive`}
      method="POST"
      action="?/archive"
      use:enhance={submitting}
      class="space-y-4 rounded-control border border-border-subtle bg-surface-subtle p-4"
    >
      <fieldset class="space-y-2">
        <legend class="text-sm font-medium">Why? garimpo learns from this.</legend>
        <div class="grid gap-2 sm:grid-cols-3">
          {#each ARCHIVE_REASONS as choice (choice.id)}
            <ChoiceInput
              layout="card"
              name="reason"
              value={choice.id}
              required
              checked={reason === choice.id}
              onchange={() => (reason = choice.id)}
            >
              <span class="font-medium">{choice.label}</span>
              <span class="text-xs text-fg-secondary">{choice.meaning}</span>
            </ChoiceInput>
          {/each}
        </div>
      </fieldset>
      <TextInput
        name="note"
        label="More (optional)"
        maxlength={ARCHIVE_NOTE_MAX_LENGTH}
        autocomplete="off"
      />
      <div class="flex flex-wrap gap-2">
        <Button type="submit" size="sm" class="min-h-11 sm:min-h-9" disabled={isPending}>
          {isPending ? "Archiving…" : "Archive it"}
        </Button>
        <Button
          variant="secondary"
          size="sm"
          class="min-h-11 sm:min-h-9"
          onclick={() => (isArchiving = false)}
        >
          Cancel
        </Button>
      </div>
    </form>
  {/if}
</SurfaceCard>
