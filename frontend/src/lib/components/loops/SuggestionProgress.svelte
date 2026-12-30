<script lang="ts">
  import { enhance } from "$app/forms";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import {
    PROSE_MAX_LENGTH,
    SUGGESTION_OUTCOMES,
    labelOf,
    shipCommand,
    type SuggestionView,
  } from "$lib/loops";

  let { suggestion }: { suggestion: SuggestionView } = $props();

  let isRecording = $state(false);
  const awaitsReflection = $derived(suggestion.state === "merged" || suggestion.state === "closed");
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
</script>

{#if suggestion.issueUrl}
  <SurfaceCard as="section" ariaLabelledby="issue" class="space-y-4">
    <SectionHeading id="issue" title="On GitHub" />
    <p class="flex flex-wrap gap-x-5 gap-y-2">
      <a class={link} href={suggestion.issueUrl} rel="noreferrer">
        Issue #{suggestion.issueNumber}
      </a>
      {#if suggestion.pullRequestUrl}
        <a class={link} href={suggestion.pullRequestUrl} rel="noreferrer">
          Pull request #{suggestion.pullRequestNumber}
        </a>
      {/if}
    </p>
    {#if suggestion.state === "started"}
      {@const command = shipCommand(suggestion.issueUrl)}
      <div class="space-y-2">
        <p class="text-sm text-fg-secondary">
          Hand it to lune from a checkout, or do it yourself. garimpo follows the pull request that
          says <code class="font-mono">Closes #{suggestion.issueNumber}</code>.
        </p>
        <div class="flex flex-wrap items-center gap-3">
          <code class="rounded-control bg-canvas px-3 py-2 font-mono text-xs wrap-anywhere">
            {command}
          </code>
          <CopyButton value={command} label="Copy command" />
        </div>
      </div>
    {/if}
  </SurfaceCard>
{/if}

{#if awaitsReflection}
  <SurfaceCard as="section" ariaLabelledby="reflect" class="space-y-4">
    <SectionHeading id="reflect" title="Did it work?" />
    <form
      method="POST"
      action="?/reflect"
      class="space-y-4"
      use:enhance={() => {
        isRecording = true;
        return async ({ update }) => {
          try {
            await update({ reset: false });
          } finally {
            isRecording = false;
          }
        };
      }}
    >
      <SelectInput name="outcome" label="Outcome" wrapperClass="max-w-xs">
        {#each SUGGESTION_OUTCOMES as outcome (outcome.id)}
          <option value={outcome.id}>{outcome.label}</option>
        {/each}
      </SelectInput>
      <TextareaInput
        name="note"
        label="What you saw (optional)"
        rows={3}
        maxlength={PROSE_MAX_LENGTH}
      />
      <Button type="submit" disabled={isRecording}>
        {isRecording ? "Recording…" : "Record"}
      </Button>
    </form>
  </SurfaceCard>
{/if}

{#if suggestion.outcome}
  <SurfaceCard as="section" ariaLabelledby="outcome" class="space-y-2">
    <SectionHeading id="outcome" title={labelOf(SUGGESTION_OUTCOMES, suggestion.outcome)} />
    {#if suggestion.outcomeNote}
      <p class="whitespace-pre-wrap wrap-anywhere">{suggestion.outcomeNote}</p>
    {/if}
  </SurfaceCard>
{/if}
{#if suggestion.dismissReason}
  <SurfaceCard as="section" ariaLabelledby="dismissed" class="space-y-2">
    <SectionHeading id="dismissed" title="Why it was dismissed" />
    <p class="whitespace-pre-wrap wrap-anywhere">{suggestion.dismissReason}</p>
  </SurfaceCard>
{/if}
