<script lang="ts">
  import { enhance } from "$app/forms";
  import { tick, untrack } from "svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CheckboxInput from "$lib/components/ui/CheckboxInput.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import {
    addTourRowTo,
    canAddTourRow,
    countConfiguredTourRows,
    readsSelectionFrom,
    removeTourRowFrom,
    serializeTourRows,
    tokenBudgetHelper,
    tourRowUrlError,
    tourRowsFrom,
    tourUrlInputId,
    type TourFocusTarget,
    type TourRow,
    type TourSection,
  } from "$lib/components/loops/loop-ui";
  import { assertNever } from "$lib/invariant";
  import {
    LOOP_CADENCES,
    LOOP_NAME_MAX_LENGTH,
    LOOP_READS,
    PROSE_MAX_LENGTH,
    RUNS_PER_WEEK_MAX,
    TOKENS_PER_WEEK_MAX,
    TOKENS_PER_WEEK_MIN,
    TOUR_PAGES_MAX,
    pagesAsked,
    type LoopCadenceName,
    type LoopReadName,
    type LoopSettingsView,
    type LoopTemplatePagesName,
  } from "$lib/loops";

  interface Props {
    action: string;
    settings: Readonly<LoopSettingsView>;
    pages: LoopTemplatePagesName | null;
    submitLabel: string;
  }

  let { action, settings, pages, submitLabel }: Props = $props();
  const pageHelpId = $props.id();
  const tokenHelpId = $derived(`${pageHelpId}-tokens`);
  const addOwnId = $derived(`${pageHelpId}-add-own`);
  const addCompetitorId = $derived(`${pageHelpId}-add-competitor`);
  let saving = $state(false);
  const asked = $derived(pagesAsked(pages, settings));
  const visits = $derived(asked.own !== "no" || asked.competitors !== "no");

  const initialAsked = untrack(() => pagesAsked(pages, settings));
  const initialOwn = untrack(() =>
    tourRowsFrom(settings.tour, false, initialAsked.own === "required", 1),
  );
  const initialCompetitors = untrack(() =>
    tourRowsFrom(
      settings.tour,
      true,
      initialAsked.competitors === "required",
      initialOwn.length + 1,
    ),
  );
  let nextRowId = initialOwn.length + initialCompetitors.length + 1;
  let name = $state(untrack(() => settings.name));
  let ownRows = $state<TourRow[]>(initialOwn);
  let competitorRows = $state<TourRow[]>(initialCompetitors);
  let objective = $state(untrack(() => settings.objective));
  let pageUrl = $state(untrack(() => settings.pageUrl ?? ""));
  let cadence = $state<LoopCadenceName>(untrack(() => settings.cadence));
  let reads = $state<Record<LoopReadName, boolean>>(
    untrack(() => readsSelectionFrom(settings.reads)),
  );
  let runsPerWeekMax = $state<number | undefined>(untrack(() => settings.runsPerWeekMax));
  let tokensPerWeekMax = $state<number | undefined>(untrack(() => settings.tokensPerWeekMax));

  const configuredTourCount = $derived(countConfiguredTourRows(ownRows, competitorRows));
  const canAddMorePages = $derived(canAddTourRow(ownRows, competitorRows));
  const ownSerialized = $derived(serializeTourRows(ownRows));
  const competitorSerialized = $derived(serializeTourRows(competitorRows));
  const tokenHelperText = $derived(tokenBudgetHelper(tokensPerWeekMax));

  function focusEnabledById(id: string) {
    const element = document.getElementById(id);
    if (element === null || !element.isConnected) {
      return;
    }
    if (
      (element instanceof HTMLButtonElement || element instanceof HTMLInputElement) &&
      element.disabled
    ) {
      return;
    }
    element.focus();
  }

  function applyTourFocus(target: TourFocusTarget) {
    switch (target.kind) {
      case "row":
        focusEnabledById(tourUrlInputId(pageHelpId, target.section, target.rowId));
        return;
      case "add":
        focusEnabledById(target.section === "competitor" ? addCompetitorId : addOwnId);
        return;
      default:
        assertNever(target, "TourFocusTarget");
    }
  }

  async function addTourRow(section: TourSection) {
    const updated = addTourRowTo(ownRows, competitorRows, section, nextRowId);
    if (updated === null) {
      return;
    }
    nextRowId += 1;
    ownRows = updated.ownRows;
    competitorRows = updated.competitorRows;
    await tick();
    applyTourFocus(updated.focus);
  }

  async function removeTourRow(section: TourSection, rowId: number, required: boolean) {
    const updated = removeTourRowFrom(ownRows, competitorRows, section, rowId, required);
    if (updated === null) {
      return;
    }
    ownRows = updated.ownRows;
    competitorRows = updated.competitorRows;
    await tick();
    applyTourFocus(updated.focus);
  }

  const TOUR_HELP =
    `Add at most ${TOUR_PAGES_MAX} pages in all. Each run opens them in a browser without ` +
    "signing in, takes screenshots and checks them.";
</script>

<form
  method="POST"
  {action}
  class="space-y-5"
  use:enhance={() => {
    saving = true;
    return async ({ update }) => {
      try {
        await update({ reset: false });
      } finally {
        saving = false;
      }
    };
  }}
>
  {#if settings.template}
    <HiddenInput name="template" value={settings.template} />
  {/if}
  <TextInput name="name" label="Name" required maxlength={LOOP_NAME_MAX_LENGTH} bind:value={name} />
  <TextareaInput
    name="objective"
    label="Objective"
    required
    rows={4}
    maxlength={PROSE_MAX_LENGTH}
    bind:value={objective}
  />
  {#if visits}
    <div class="space-y-4 rounded-control border border-border-subtle bg-surface-subtle/30 p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <p class="text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
          Tour pages
        </p>
        <StatusBadge
          tone={configuredTourCount >= TOUR_PAGES_MAX ? "warning" : "neutral"}
          label={`${configuredTourCount} / ${TOUR_PAGES_MAX}`}
          size="sm"
          live={false}
        />
      </div>

      {#if asked.own !== "no"}
        {@const ownRequired = asked.own === "required"}
        <HiddenInput name="own_pages" value={ownSerialized} />
        <fieldset class="space-y-3">
          <legend class="text-xs font-semibold text-fg-primary">
            {ownRequired ? "Pages to visit" : "Pages to visit (optional)"}
          </legend>
          {#if ownRows.length > 0}
            <ul class="space-y-3">
              {#each ownRows as row, index (row.id)}
                {@const urlError = tourRowUrlError(row.url)}
                {@const errorId = `${pageHelpId}-own-err-${row.id}`}
                <li class="space-y-1.5">
                  <div class="grid gap-2 sm:grid-cols-[1fr_14rem_auto] sm:items-end">
                    <TextInput
                      id={tourUrlInputId(pageHelpId, "own", row.id)}
                      type="url"
                      label={index === 0 ? "Page URL" : undefined}
                      aria-label={index === 0 ? undefined : `Page URL ${index + 1}`}
                      required={(ownRequired && index === 0) || row.label.trim() !== ""}
                      pattern="https://.*"
                      mono
                      spellcheck="false"
                      placeholder="https://shop.example/"
                      aria-invalid={urlError !== null ? "true" : undefined}
                      aria-describedby={urlError !== null ? errorId : `${pageHelpId}-tour`}
                      bind:value={row.url}
                    />
                    <TextInput
                      label={index === 0 ? "Name (optional)" : undefined}
                      aria-label={index === 0 ? undefined : `Page name ${index + 1}`}
                      maxlength={LOOP_NAME_MAX_LENGTH}
                      placeholder="Home"
                      bind:value={row.label}
                    />
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      class="min-h-10"
                      aria-label={`Remove page ${index + 1}`}
                      disabled={ownRequired &&
                        ownRows.length === 1 &&
                        row.url === "" &&
                        row.label === ""}
                      onclick={() => void removeTourRow("own", row.id, ownRequired)}
                    >
                      Remove
                    </Button>
                  </div>
                  {#if urlError !== null}
                    <p id={errorId} role="alert" class="text-xs text-status-error-text">
                      {urlError}
                    </p>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
          <Button
            id={addOwnId}
            type="button"
            variant="secondary"
            size="sm"
            disabled={!canAddMorePages}
            onclick={() => void addTourRow("own")}
          >
            Add page
          </Button>
        </fieldset>
      {/if}

      {#if asked.competitors !== "no"}
        {@const competitorsRequired = asked.competitors === "required"}
        <HiddenInput name="competitor_pages" value={competitorSerialized} />
        <fieldset class="space-y-3 border-t border-border-subtle pt-4">
          <legend class="text-xs font-semibold text-fg-primary">
            {competitorsRequired ? "Pages of competitors" : "Pages of competitors (optional)"}
          </legend>
          {#if competitorRows.length > 0}
            <ul class="space-y-3">
              {#each competitorRows as row, index (row.id)}
                {@const urlError = tourRowUrlError(row.url)}
                {@const errorId = `${pageHelpId}-comp-err-${row.id}`}
                <li class="space-y-1.5">
                  <div class="grid gap-2 sm:grid-cols-[1fr_14rem_auto] sm:items-end">
                    <TextInput
                      id={tourUrlInputId(pageHelpId, "competitor", row.id)}
                      type="url"
                      label={index === 0 ? "Competitor URL" : undefined}
                      aria-label={index === 0 ? undefined : `Competitor URL ${index + 1}`}
                      required={(competitorsRequired && index === 0) || row.label.trim() !== ""}
                      pattern="https://.*"
                      mono
                      spellcheck="false"
                      placeholder="https://rival.example/"
                      aria-invalid={urlError !== null ? "true" : undefined}
                      aria-describedby={urlError !== null ? errorId : `${pageHelpId}-tour`}
                      bind:value={row.url}
                    />
                    <TextInput
                      label={index === 0 ? "Name (optional)" : undefined}
                      aria-label={index === 0 ? undefined : `Competitor name ${index + 1}`}
                      maxlength={LOOP_NAME_MAX_LENGTH}
                      placeholder="Rival, home"
                      bind:value={row.label}
                    />
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      class="min-h-10"
                      aria-label={`Remove competitor page ${index + 1}`}
                      disabled={competitorsRequired &&
                        competitorRows.length === 1 &&
                        row.url === "" &&
                        row.label === ""}
                      onclick={() => void removeTourRow("competitor", row.id, competitorsRequired)}
                    >
                      Remove
                    </Button>
                  </div>
                  {#if urlError !== null}
                    <p id={errorId} role="alert" class="text-xs text-status-error-text">
                      {urlError}
                    </p>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
          <Button
            id={addCompetitorId}
            type="button"
            variant="secondary"
            size="sm"
            disabled={!canAddMorePages}
            onclick={() => void addTourRow("competitor")}
          >
            Add competitor page
          </Button>
        </fieldset>
      {/if}

      <p id={`${pageHelpId}-tour`} class="text-xs text-fg-secondary">
        {TOUR_HELP}
      </p>
    </div>
  {/if}
  {#if asked.redesign !== "no"}
    <div class="space-y-1.5">
      <TextInput
        type="url"
        name="page_url"
        label={asked.redesign === "required" ? "Page to redesign" : "Page to redesign (optional)"}
        required={asked.redesign === "required"}
        pattern="https://.*"
        placeholder="https://"
        aria-describedby={pageHelpId}
        bind:value={pageUrl}
      />
      <p id={pageHelpId} class="text-xs text-fg-secondary">
        With a page, each run takes its screenshot and suggests redesigns of it on a canvas. The
        runner opens the address without signing in, so it must be a page that anyone can open.
        {#if visits}A loop with a page to redesign visits no other pages.{/if}
      </p>
    </div>
  {/if}
  <div class="grid gap-4 sm:grid-cols-3">
    <SelectInput name="cadence" label="Runs" bind:value={cadence}>
      {#each LOOP_CADENCES as choice (choice.id)}
        <option value={choice.id}>{choice.label}</option>
      {/each}
    </SelectInput>
    <TextInput
      type="number"
      name="runs_per_week_max"
      label="Most runs a week"
      required
      min={1}
      max={RUNS_PER_WEEK_MAX}
      bind:value={runsPerWeekMax}
    />
    <div class="space-y-1.5">
      <TextInput
        type="number"
        name="tokens_per_week_max"
        label="Most tokens a week"
        required
        min={TOKENS_PER_WEEK_MIN}
        max={TOKENS_PER_WEEK_MAX}
        step={100_000}
        aria-describedby={tokenHelpId}
        bind:value={tokensPerWeekMax}
      />
      <p id={tokenHelpId} class="text-xs text-fg-secondary">
        {tokenHelperText}
      </p>
    </div>
  </div>
  <fieldset class="space-y-2">
    <legend class="text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
      What it may read
    </legend>
    <div class="grid gap-2 sm:grid-cols-2">
      {#each LOOP_READS as read (read.id)}
        <CheckboxInput
          name="reads"
          value={read.id}
          label={read.label}
          description={read.description}
          bind:checked={reads[read.id]}
        />
      {/each}
    </div>
  </fieldset>
  <p class="text-sm text-fg-secondary">
    What the loop reads goes to Anthropic, which runs the agent. The agent can only read. It files,
    pushes and merges nothing.
  </p>
  <Button type="submit" disabled={saving}>{saving ? "Saving…" : submitLabel}</Button>
</form>
