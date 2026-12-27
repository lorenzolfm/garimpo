<script lang="ts">
  import { enhance } from "$app/forms";
  import { tick, untrack } from "svelte";
  import {
    Button,
    CheckboxInput,
    HiddenInput,
    SelectInput,
    StatusBadge,
    TextInput,
    TextareaInput,
  } from "$lib/components/ui";
  import {
    canAddTourRow,
    countConfiguredTourRows,
    serializeTourRows,
    tokenBudgetHelper,
    tourRowUrlError,
    tourRowsFrom,
    type TourRow,
  } from "$lib/components/loops/loop-ui";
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
  let ownRows = $state<TourRow[]>(initialOwn);
  let competitorRows = $state<TourRow[]>(initialCompetitors);
  let objective = $state(untrack(() => settings.objective));
  let cadence = $state<LoopCadenceName>(untrack(() => settings.cadence));
  let reads = $state<Record<LoopReadName, boolean>>(
    untrack(
      () =>
        Object.fromEntries(
          LOOP_READS.map((read) => [read.id, settings.reads.includes(read.id)]),
        ) as Record<LoopReadName, boolean>,
    ),
  );
  let tokensPerWeekMax = $state<number | undefined>(untrack(() => settings.tokensPerWeekMax));

  const configuredTourCount = $derived(countConfiguredTourRows(ownRows, competitorRows));
  const canAddMorePages = $derived(canAddTourRow(ownRows, competitorRows));
  const ownSerialized = $derived(serializeTourRows(ownRows));
  const competitorSerialized = $derived(serializeTourRows(competitorRows));
  const tokenHelperText = $derived(tokenBudgetHelper(tokensPerWeekMax));

  function tourUrlInputId(isCompetitor: boolean, rowId: number): string {
    return `${pageHelpId}-${isCompetitor ? "comp" : "own"}-url-${rowId}`;
  }

  async function addTourRow(isCompetitor: boolean) {
    if (!canAddMorePages) {
      return;
    }
    const row: TourRow = { id: nextRowId++, url: "", label: "" };
    if (isCompetitor) {
      competitorRows = [...competitorRows, row];
    } else {
      ownRows = [...ownRows, row];
    }
    await tick();
    document.getElementById(tourUrlInputId(isCompetitor, row.id))?.focus();
  }

  async function removeTourRow(isCompetitor: boolean, rowId: number, required: boolean) {
    const rows = isCompetitor ? competitorRows : ownRows;
    const removedIndex = rows.findIndex((row) => row.id === rowId);
    const clearedRequired = required && rows.length <= 1;
    const next = clearedRequired
      ? rows.map((row) => (row.id === rowId ? { ...row, url: "", label: "" } : row))
      : rows.filter((row) => row.id !== rowId);
    if (isCompetitor) {
      competitorRows = next;
    } else {
      ownRows = next;
    }
    const focusId = clearedRequired
      ? tourUrlInputId(isCompetitor, rowId)
      : next.length > 0
        ? tourUrlInputId(
            isCompetitor,
            next[Math.min(Math.max(removedIndex, 0), next.length - 1)].id,
          )
        : isCompetitor
          ? addCompetitorId
          : addOwnId;
    await tick();
    document.getElementById(focusId)?.focus();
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
  <TextInput
    name="name"
    label="Name"
    required
    maxlength={LOOP_NAME_MAX_LENGTH}
    defaultValue={settings.name}
  />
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
                      id={tourUrlInputId(false, row.id)}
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
                      onclick={() => void removeTourRow(false, row.id, ownRequired)}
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
            onclick={() => void addTourRow(false)}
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
                      id={tourUrlInputId(true, row.id)}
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
                      onclick={() => void removeTourRow(true, row.id, competitorsRequired)}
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
            onclick={() => void addTourRow(true)}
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
        defaultValue={settings.pageUrl ?? ""}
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
      {#each LOOP_CADENCES as cadence (cadence.id)}
        <option value={cadence.id}>{cadence.label}</option>
      {/each}
    </SelectInput>
    <TextInput
      type="number"
      name="runs_per_week_max"
      label="Most runs a week"
      required
      min={1}
      max={RUNS_PER_WEEK_MAX}
      defaultValue={settings.runsPerWeekMax}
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
