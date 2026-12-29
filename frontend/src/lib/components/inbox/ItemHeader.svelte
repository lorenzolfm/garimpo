<script lang="ts">
  import { enhance, type SubmitFunction } from "$app/forms";
  import { tick } from "svelte";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import ChoiceInput from "$lib/components/ui/ChoiceInput.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import {
    COMEBACKS_WINDOW,
    INBOX_GRADES,
    INBOX_KINDS,
    comebacksText,
    itemHref,
    labelIn,
    placeText,
    stateText,
  } from "$lib/inbox";
  import {
    ARCHIVE_NOTE_MAX_LENGTH,
    ARCHIVE_REASONS,
    archiveAfterSubmit,
    canArchive,
    canSnooze,
    restoreArchiveTriggerFocus,
    shouldDismissArchiveOnKey,
    type ArchiveReasonName,
    type HeaderPendingAction,
    type ItemView,
    type NeighbourView,
  } from "$lib/inbox-item";
  import { assertInvariant } from "$lib/invariant";
  import { SNOOZE_LENGTHS } from "$lib/sentinel";
  import GradeLabel from "./GradeLabel.svelte";
  import ItemAnswers from "./ItemAnswers.svelte";

  interface Props {
    item: ItemView;
    now: number;
    onsource: (id: string) => void;
    onsolution: (index: number) => void;
  }

  let { item, now, onsource, onsolution }: Props = $props();

  const uid = $props.id();
  let isArchiving = $state(false);
  let pending = $state<HeaderPendingAction>("none");
  let reason = $state<ArchiveReasonName | null>(null);
  let note = $state("");
  let archiveButton = $state<HTMLButtonElement>();

  const member = $derived(item.member);
  const isArchiveAvailable = $derived(canArchive(member));
  const isArchiveOpen = $derived(isArchiveAvailable && isArchiving);
  const isPending = $derived(pending !== "none");
  const isArchivingPending = $derived(pending === "archive");
  const place = $derived(placeText({ members: [member] }));
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
  const arrow =
    "inline-flex min-h-11 min-w-11 items-center justify-center rounded-control border " +
    "border-border-control text-fg-secondary sm:min-h-9 sm:min-w-9";

  $effect(() => {
    if (!isArchiveAvailable && pending !== "archive" && isArchiving) {
      isArchiving = false;
    }
  });

  const submittingAction: SubmitFunction = ({ cancel }) => {
    if (isPending) {
      cancel();
      return;
    }
    pending = "action";
    return async ({ update }) => {
      try {
        await update({ reset: false });
      } finally {
        assertInvariant(pending === "action", "submittingAction must own pending state");
        pending = "none";
      }
    };
  };

  const submittingArchive: SubmitFunction = ({ cancel }) => {
    if (isPending || !isArchiveOpen) {
      cancel();
      return;
    }
    pending = "archive";
    return async ({ result, update }) => {
      let shouldRestoreFocus = false;
      try {
        await update({ reset: false });
        assertInvariant(isArchiving, "archive disclosure must stay open during submission");
        const next = archiveAfterSubmit({ isOpen: isArchiving, reason, note }, result.type);
        isArchiving = next.isOpen;
        reason = next.reason;
        note = next.note;
        shouldRestoreFocus = result.type === "success";
      } finally {
        assertInvariant(pending === "archive", "submittingArchive must own pending state");
        pending = "none";
      }
      if (shouldRestoreFocus) {
        await tick();
        if (
          !isArchiveOpen &&
          (typeof document === "undefined" ||
            document.activeElement === null ||
            document.activeElement === document.body)
        ) {
          restoreArchiveTriggerFocus(archiveButton);
        }
      }
    };
  };

  function toggleArchive() {
    if (isPending || !isArchiveAvailable) {
      return;
    }
    isArchiving = !isArchiving;
  }

  async function closeArchiveAndRestoreFocus() {
    if (isPending || !isArchiveOpen) {
      return;
    }
    isArchiving = false;
    await tick();
    if (!isArchiveOpen) {
      restoreArchiveTriggerFocus(archiveButton);
    }
  }

  function handleArchiveKeydown(event: KeyboardEvent) {
    if (!shouldDismissArchiveOnKey(event, isArchiveOpen, pending)) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    void closeArchiveAndRestoreFocus();
  }
</script>

{#snippet neighbour(found: NeighbourView | null, name: string, sign: string, key: string)}
  {#if found}
    <a
      href={itemHref(found)}
      aria-label={`${name}: ${found.title}`}
      title={`${name} (${key}): ${found.title}`}
      class={[arrow, "hover:border-fg-secondary hover:text-fg-primary"]}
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
      <span>found <RelativeTime iso={member.startedAt} {now} /></span>
    {/if}
    {#if member.changedAt}
      <span>last activity <RelativeTime iso={member.changedAt} {now} /></span>
    {/if}
    {#if member.stoppedAt}
      <span>stopped <RelativeTime iso={member.stoppedAt} {now} /></span>
    {/if}
    {#if member.comebacks > 0}
      <span>{comebacksText(member.comebacks)} {COMEBACKS_WINDOW}</span>
    {/if}
  </div>

  <div class="space-y-4">
    <h1
      id="page-title"
      class="text-xl font-semibold tracking-tight wrap-anywhere text-fg-primary sm:text-2xl"
    >
      {member.title}
    </h1>
    <ItemAnswers {item} {onsource} {onsolution} />
    {#if member.reason !== item.whyItMatters}
      <p class="text-sm text-fg-secondary">
        {labelIn(INBOX_GRADES, member.grade)} priority: {member.reason}
      </p>
    {/if}
  </div>

  <div class="flex flex-wrap items-center gap-2 sm:justify-end">
    {#if isArchiveAvailable}
      <Button
        bind:element={archiveButton}
        variant="secondary"
        size="sm"
        class="min-h-11 sm:min-h-9"
        disabled={isPending}
        aria-expanded={isArchiveOpen}
        aria-controls={isArchiveOpen ? `${uid}-archive` : undefined}
        onclick={toggleArchive}
        onkeydown={handleArchiveKeydown}
      >
        Archive
      </Button>
    {/if}
    <form method="POST" action="?/heart" use:enhance={submittingAction}>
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
      <form method="POST" action="?/unmute" use:enhance={submittingAction}>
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
        use:enhance={submittingAction}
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

  {#if isArchiveOpen}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <form
      id={`${uid}-archive`}
      method="POST"
      action="?/archive"
      use:enhance={submittingArchive}
      onkeydown={handleArchiveKeydown}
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
        bind:value={note}
        maxlength={ARCHIVE_NOTE_MAX_LENGTH}
        autocomplete="off"
      />
      <div class="flex flex-wrap gap-2">
        <Button type="submit" size="sm" class="min-h-11 sm:min-h-9" disabled={isPending}>
          {isArchivingPending ? "Archiving…" : "Archive it"}
        </Button>
        <Button
          variant="secondary"
          size="sm"
          class="min-h-11 sm:min-h-9"
          disabled={isPending}
          onclick={() => void closeArchiveAndRestoreFocus()}
        >
          Cancel
        </Button>
      </div>
    </form>
  {/if}
</SurfaceCard>
