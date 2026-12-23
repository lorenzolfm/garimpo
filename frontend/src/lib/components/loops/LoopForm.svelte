<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    Button,
    CheckboxInput,
    HiddenInput,
    SelectInput,
    TextInput,
    TextareaInput,
  } from "$lib/components/ui";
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
    tourText,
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
  let saving = $state(false);
  const asked = $derived(pagesAsked(pages, settings));
  const visits = $derived(asked.own !== "no" || asked.competitors !== "no");

  const TOUR_HELP =
    `Write one page on each line, as https://address | Name, and at most ${TOUR_PAGES_MAX} in ` +
    "all. Each run opens them in a browser without signing in, takes screenshots and checks them.";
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
    value={settings.objective}
  />
  {#if visits}
    <div class="space-y-1.5">
      <div class={["grid gap-4", asked.competitors !== "no" && "lg:grid-cols-2"]}>
        {#if asked.own !== "no"}
          <TextareaInput
            name="own_pages"
            label={asked.own === "required" ? "Pages to visit" : "Pages to visit (optional)"}
            required={asked.own === "required"}
            rows={4}
            mono
            spellcheck="false"
            placeholder="https://shop.example/ | Home"
            aria-describedby={`${pageHelpId}-tour`}
            value={tourText(settings.tour, false)}
          />
        {/if}
        {#if asked.competitors !== "no"}
          <TextareaInput
            name="competitor_pages"
            label={asked.competitors === "required"
              ? "Pages of competitors"
              : "Pages of competitors (optional)"}
            required={asked.competitors === "required"}
            rows={4}
            mono
            spellcheck="false"
            placeholder="https://rival.example/ | Rival, home"
            aria-describedby={`${pageHelpId}-tour`}
            value={tourText(settings.tour, true)}
          />
        {/if}
      </div>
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
    <SelectInput name="cadence" label="Runs" value={settings.cadence}>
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
    <TextInput
      type="number"
      name="tokens_per_week_max"
      label="Most tokens a week"
      required
      min={TOKENS_PER_WEEK_MIN}
      max={TOKENS_PER_WEEK_MAX}
      step={100_000}
      defaultValue={settings.tokensPerWeekMax}
    />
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
          checked={settings.reads.includes(read.id)}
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
