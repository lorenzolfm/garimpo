<script lang="ts">
  import { enhance } from "$app/forms";
  import { Button, CheckboxInput, SelectInput, TextInput, TextareaInput } from "$lib/components/ui";
  import {
    LOOP_CADENCES,
    LOOP_NAME_MAX_LENGTH,
    LOOP_READS,
    PROSE_MAX_LENGTH,
    RUNS_PER_WEEK_MAX,
    TOKENS_PER_WEEK_MAX,
    TOKENS_PER_WEEK_MIN,
    type LoopSettingsView,
  } from "$lib/loops";

  interface Props {
    action: string;
    settings: Readonly<LoopSettingsView>;
    submitLabel: string;
  }

  let { action, settings, submitLabel }: Props = $props();
  const pageHelpId = $props.id();
  let saving = $state(false);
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
  <div class="space-y-1.5">
    <TextInput
      type="url"
      name="page_url"
      label="Page to redesign (optional)"
      pattern="https://.*"
      placeholder="https://"
      aria-describedby={pageHelpId}
      defaultValue={settings.pageUrl ?? ""}
    />
    <p id={pageHelpId} class="text-xs text-fg-secondary">
      With a page, each run takes its screenshot and suggests redesigns of it on a canvas. The
      runner opens the address without signing in, so it must be a page that anyone can open.
    </p>
  </div>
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
