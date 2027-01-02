<script lang="ts">
  import { enhance, type SubmitFunction } from "$app/forms";
  import { tick } from "svelte";
  import InlineCode from "$lib/components/InlineCode.svelte";
  import MarkdownSummary from "$lib/components/MarkdownSummary.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import {
    focusConnectedElement,
    focusSolutionEditor,
    hasTitle,
    isDocumentFocusLost,
    promptText,
    solutionHeading,
    solutionLetter,
    tagView,
    type ReadyView,
    type SolutionView,
    type TagName,
  } from "$lib/inbox-item";
  import { assertInvariant } from "$lib/invariant";
  import { type PlanEdit } from "$lib/fix-check";
  import { ISSUE_TITLE_MAX_LENGTH } from "$lib/solutions";
  import InboxIcon from "./InboxIcon.svelte";

  export interface PromptDraft {
    title: string;
    body: string;
  }

  interface Props {
    solution: SolutionView;
    index: number;
    count: number;
    isRecommended: boolean;
    ready: ReadyView | null;
    draft: PromptDraft;
    isEdited: boolean;
    isChosen: boolean;
    isPending: boolean;
    plan: PlanEdit | null;
    onedit: (change: Partial<PromptDraft>) => void;
    onreset: () => void;
    onstart: SubmitFunction;
  }

  let {
    solution,
    index,
    count,
    isRecommended,
    ready,
    draft,
    isEdited,
    isChosen,
    isPending,
    plan,
    onedit,
    onreset,
    onstart,
  }: Props = $props();

  const TAG_NAMES = ["impact", "scope", "risk"] satisfies TagName[];

  const uid = $props.id();
  const editorId = `${uid}-editor`;
  let isEditing = $state(false);
  let focusGeneration = 0;
  let editButton = $state<HTMLButtonElement>();
  let titleInput = $state<HTMLInputElement>();
  let bodyInput = $state<HTMLTextAreaElement>();
  const sentPlan = $derived(plan === null ? null : JSON.stringify(plan));
  const letter = $derived(solutionLetter(index));
  const isRated = $derived(isRecommended);
  const withTitle = $derived(hasTitle(ready));
  const body = $derived(draft.body);
  const prompt = $derived(promptText(draft.title, body, withTitle));
  const tags = $derived(
    TAG_NAMES.filter((tag) => isRated || solution[tag].level !== null).map((tag) => ({
      tag,
      note: solution[tag].note,
      ...tagView(tag, solution[tag].level),
    })),
  );
  const notes = $derived(tags.filter(({ note }) => note !== ""));

  async function toggleEditing(): Promise<void> {
    const next = !isEditing;
    focusGeneration += 1;
    const generation = focusGeneration;
    assertInvariant(generation > 0, "focus generation must stay positive");
    isEditing = next;
    await tick();
    if (focusGeneration !== generation || isEditing !== next) {
      return;
    }
    if (next) {
      focusSolutionEditor(withTitle, titleInput, bodyInput);
    } else {
      focusConnectedElement(editButton, "solution edit button");
    }
  }

  async function resetEdits(): Promise<void> {
    focusGeneration += 1;
    const generation = focusGeneration;
    assertInvariant(generation > 0, "focus generation must stay positive");
    onreset();
    await tick();
    if (focusGeneration !== generation) {
      return;
    }
    if (!isDocumentFocusLost(typeof document === "undefined" ? undefined : document)) {
      return;
    }
    if (isEditing && focusSolutionEditor(withTitle, titleInput, bodyInput)) {
      return;
    }
    focusConnectedElement(editButton, "solution edit button");
  }
</script>

<article
  id={`solution-${index + 1}`}
  tabindex="-1"
  aria-labelledby={`${uid}-title`}
  class={[
    "surface-card min-w-0 scroll-mt-20 space-y-4 rounded-card border p-5 sm:p-6",
    index === 0 && isRecommended ? "border-fg-primary" : "border-border-subtle",
  ]}
>
  <div class="space-y-2">
    <p class="flex flex-wrap items-center gap-2 text-xs font-semibold text-fg-secondary">
      <span
        aria-hidden="true"
        class="inline-flex h-6 w-6 items-center justify-center rounded-full border
               border-border-strong font-mono">{letter}</span
      >
      {solutionHeading(index, count, isRecommended)}
      {#if isChosen}<StatusBadge tone="ok" label="Started" size="sm" live={false} />{/if}
    </p>
    <h3 id={`${uid}-title`} class="text-lg font-semibold wrap-anywhere">{solution.title}</h3>
    <p class="max-w-3xl text-sm whitespace-pre-wrap wrap-anywhere">
      <InlineCode text={solution.summary} />
    </p>
  </div>

  {#if tags.length > 0}
    <div class="flex flex-wrap gap-2">
      {#each tags as { tag, tone, label } (tag)}
        <StatusBadge {tone} {label} size="sm" live={false} />
      {/each}
    </div>
  {/if}
  {#if notes.length > 0}
    <dl class="grid gap-x-4 gap-y-1 text-sm sm:grid-cols-[4rem_1fr]">
      {#each notes as { tag, note } (tag)}
        <dt class="text-fg-muted capitalize">{tag}</dt>
        <dd class="whitespace-pre-wrap wrap-anywhere"><InlineCode text={note} /></dd>
      {/each}
    </dl>
  {/if}

  <form method="POST" action="?/start" use:enhance={onstart} class="space-y-3">
    <HiddenInput name="option" value={String(solution.option)} />
    <HiddenInput name="solution" value={solution.title} />
    {#if sentPlan !== null}<HiddenInput name="plan" value={sentPlan} />{/if}
    {#if isEditing}
      <div id={editorId} class="space-y-3">
        {#if withTitle}
          <TextInput
            bind:element={titleInput}
            name="title"
            label="Issue title"
            required
            maxlength={ISSUE_TITLE_MAX_LENGTH}
            bind:value={() => draft.title, (title) => onedit({ title })}
          />
        {:else}
          <HiddenInput name="title" value={draft.title} />
        {/if}
        <TextareaInput
          bind:element={bodyInput}
          name="body"
          label="Prompt"
          required
          rows={18}
          mono
          bind:value={() => draft.body, (next) => onedit({ body: next })}
        />
      </div>
    {:else}
      <HiddenInput name="title" value={draft.title} />
      <HiddenInput name="body" value={draft.body} />
      <details class="group/brief rounded-control border border-border-subtle">
        <summary
          class="flex min-h-11 cursor-pointer items-center px-3 text-sm font-medium text-fg-primary
                 underline-offset-2 hover:underline sm:min-h-9"
        >
          <InboxIcon
            name="expand"
            class="mr-2 h-4 w-4 transition-transform group-open/brief:rotate-180"
          />
          <span class="group-open/brief:hidden">Show the full brief</span>
          <span class="hidden group-open/brief:inline">Hide the full brief</span>
          <span class="sr-only">of solution {letter}</span>
        </summary>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div
          tabindex="0"
          role="region"
          aria-label={`Prompt of solution ${letter}`}
          class="max-h-128 space-y-3 overflow-auto border-t border-border-subtle p-4 wrap-anywhere"
        >
          {#if withTitle}<p class="font-medium">{draft.title}</p>{/if}
          <MarkdownSummary content={body} embedded />
        </div>
      </details>
    {/if}
    <div class="flex flex-wrap items-center gap-2">
      <Button
        bind:element={editButton}
        variant="secondary"
        size="sm"
        class="min-h-11 sm:min-h-9"
        aria-expanded={isEditing}
        aria-controls={isEditing ? editorId : undefined}
        aria-label={`${isEditing ? "Close the editor" : "Edit the prompt"} of solution ${letter}`}
        onclick={() => void toggleEditing()}
      >
        {isEditing ? "Done" : "Edit"}
      </Button>
      <CopyButton
        value={prompt}
        label="Copy"
        statusMessage="Prompt copied to clipboard"
        ariaLabels={{
          idle: `Copy the prompt of solution ${letter}`,
          copied: "Copied",
          failed: "Copy failed",
        }}
      />
      {#if isEdited}
        <Button
          variant="secondary"
          size="sm"
          class="min-h-11 sm:min-h-9"
          onclick={() => void resetEdits()}
        >
          Undo my edits
        </Button>
      {/if}
      {#if ready}
        <Button
          type="submit"
          size="sm"
          class="ml-auto min-h-11 sm:min-h-9"
          disabled={isPending}
          aria-label={`Start solution ${letter}: ${solution.title}`}
        >
          {isPending ? "Starting…" : "Start"}
        </Button>
      {/if}
    </div>
  </form>
</article>
