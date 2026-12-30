<script lang="ts">
  import { enhance, type SubmitFunction } from "$app/forms";
  import InlineCode from "$lib/components/InlineCode.svelte";
  import MarkdownSummary from "$lib/components/MarkdownSummary.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CheckboxInput from "$lib/components/ui/CheckboxInput.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import {
    hasTitle,
    promptText,
    solutionHeading,
    solutionLetter,
    tagView,
    type ReadyView,
    type SolutionView,
    type SourceView,
    type TagName,
  } from "$lib/inbox-item";
  import { CHECK_SOURCES, limitText, type PlanEdit } from "$lib/fix-check";
  import { labelIn } from "$lib/inbox";
  import { ISSUE_TITLE_MAX_LENGTH } from "$lib/loops";
  import type { Snippet } from "svelte";
  import InboxIcon from "./InboxIcon.svelte";

  export interface PromptDraft {
    title: string;
    body: string;
  }

  export interface SolutionRunbook {
    readonly source: SourceView;
    readonly render: Snippet<[string]>;
  }

  interface Props {
    solution: SolutionView;
    runbook: SolutionRunbook | null;
    index: number;
    count: number;
    isRecommended: boolean;
    ready: ReadyView | null;
    draft: PromptDraft;
    isEdited: boolean;
    isChosen: boolean;
    isPending: boolean;
    version: string | null;
    problem: string | null;
    plan: PlanEdit | null;
    onedit: (change: Partial<PromptDraft>) => void;
    onreset: () => void;
    onstart: SubmitFunction;
    onselect: () => void;
  }

  let {
    solution,
    runbook,
    index,
    count,
    isRecommended,
    ready,
    draft,
    isEdited,
    isChosen,
    isPending,
    version,
    problem,
    plan,
    onedit,
    onreset,
    onstart,
    onselect,
  }: Props = $props();

  const TAG_NAMES = ["impact", "scope", "risk"] satisfies TagName[];

  const uid = $props.id();
  let isEditing = $state(false);
  let leftOut = $state<number[]>([]);

  const sentPlan = $derived(
    plan === null
      ? null
      : JSON.stringify({
          ...plan,
          added: [...plan.added, ...solution.checks.filter((_, at) => !leftOut.includes(at))],
        }),
  );
  const letter = $derived(solutionLetter(index));
  const isRated = $derived(isRecommended && !solution.isRunbook);
  const fixed = $derived(ready?.fixedText ?? null);
  const withTitle = $derived(fixed === null && hasTitle(ready));
  const body = $derived(fixed ?? draft.body);
  const prompt = $derived(promptText(draft.title, body, withTitle));
  const tags = $derived(
    TAG_NAMES.filter((tag) => isRated || solution[tag].level !== null).map((tag) => ({
      tag,
      note: solution[tag].note,
      ...tagView(tag, solution[tag].level),
    })),
  );
  const notes = $derived(tags.filter(({ note }) => note !== ""));

  function selectUnlessPressed(event: FocusEvent & { currentTarget: HTMLElement }) {
    if (!event.currentTarget.matches(":active")) {
      onselect();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<article
  id={`solution-${index + 1}`}
  tabindex="-1"
  aria-labelledby={`${uid}-title`}
  onfocusin={selectUnlessPressed}
  onclick={onselect}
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
      {#if solution.isRunbook}
        <StatusBadge tone="info" label="From the runbook" size="sm" live={false} />
      {/if}
      {#if isChosen}<StatusBadge tone="ok" label="Started" size="sm" live={false} />{/if}
    </p>
    <h3 id={`${uid}-title`} class="text-lg font-semibold wrap-anywhere">{solution.title}</h3>
    {#if !runbook}
      <p class="max-w-3xl text-sm whitespace-pre-wrap wrap-anywhere">
        <InlineCode text={solution.summary} />
      </p>
    {/if}
  </div>

  {#if runbook}
    <section
      id={`source-${runbook.source.id}`}
      tabindex="-1"
      aria-label="Steps"
      class="scroll-mt-20"
    >
      {@render runbook.render(runbook.source.text)}
    </section>
  {/if}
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
    {#if ready?.digest}<HiddenInput name="digest" value={ready.digest} />{/if}
    {#if sentPlan !== null}<HiddenInput name="plan" value={sentPlan} />{/if}
    {#if version}<HiddenInput name="version" value={version} />{/if}
    {#if isEditing && fixed === null}
      {#if withTitle}
        <TextInput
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
        name="body"
        label="Prompt"
        required
        rows={18}
        mono
        bind:value={() => draft.body, (next) => onedit({ body: next })}
      />
    {:else}
      {#if fixed === null}
        <HiddenInput name="title" value={draft.title} />
        <HiddenInput name="body" value={draft.body} />
      {/if}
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
          {#if ready?.ending}
            <div class="space-y-1 border-t border-border-subtle pt-3 text-xs text-fg-secondary">
              <p>garimpo adds this at the end:</p>
              <pre class="font-mono whitespace-pre-wrap">{ready.ending}</pre>
            </div>
          {/if}
        </div>
      </details>
    {/if}
    {#if isEditing && fixed === null && ready?.ending}
      <details class="text-sm text-fg-secondary">
        <summary class="cursor-pointer py-1">garimpo adds this at the end</summary>
        <pre class="mt-2 font-mono text-xs whitespace-pre-wrap wrap-anywhere">{ready.ending}</pre>
      </details>
    {/if}
    {#if plan !== null && solution.checks.length > 0}
      <fieldset class="space-y-2">
        <legend class="text-sm font-medium">This solution also wants to check</legend>
        {#each solution.checks as check, at}
          <CheckboxInput
            label={`${check.title}: a problem while ${limitText(check)}`}
            description={`${labelIn(CHECK_SOURCES, check.source)}: ${check.query}`}
            checked={!leftOut.includes(at)}
            onchange={() =>
              (leftOut = leftOut.includes(at)
                ? leftOut.filter((other) => other !== at)
                : [...leftOut, at])}
          />
        {/each}
      </fieldset>
    {/if}
    {#if problem}<p class="text-sm text-status-warning-text">{problem}</p>{/if}
    <div class="flex flex-wrap items-center gap-2">
      {#if fixed === null}
        <Button
          variant="secondary"
          size="sm"
          class="min-h-11 sm:min-h-9"
          aria-label={`${isEditing ? "Close the editor" : "Edit the prompt"} of solution ${letter}`}
          onclick={() => (isEditing = !isEditing)}
        >
          {isEditing ? "Done" : "Edit"}
        </Button>
      {/if}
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
      {#if isEdited && fixed === null}
        <Button variant="secondary" size="sm" class="min-h-11 sm:min-h-9" onclick={onreset}>
          Undo my edits
        </Button>
      {/if}
      {#if ready}
        <Button
          type="submit"
          size="sm"
          class="ml-auto min-h-11 sm:min-h-9"
          disabled={isPending || problem !== null}
          aria-label={`Start solution ${letter}: ${solution.title}`}
        >
          {isPending ? "Starting…" : "Start"}
        </Button>
      {/if}
    </div>
  </form>
</article>
