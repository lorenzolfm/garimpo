<script lang="ts">
  import { tick } from "svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import {
    CHECK_QUERY_MAX_LENGTH,
    CHECK_SOURCES,
    CHECK_TITLE_MAX_LENGTH,
    COMPARISONS,
    addCustomCheck,
    canAddCustomCheck,
    dropCustomCheck,
    durationText,
    focusTargetAfterAdd,
    focusTargetAfterDrop,
    limitText,
    roleText,
    type PlanEdit,
    type PlanFocusTarget,
    type PlanView,
    type ProposalView,
  } from "$lib/fix-check";
  import { assertNever } from "$lib/invariant";
  import { formatPoint } from "$lib/loops";
  import NumberField from "./NumberField.svelte";

  interface Props {
    plan: PlanView;
    edit: PlanEdit;
    onedit: (edit: PlanEdit) => void;
  }

  let { plan, edit, onedit }: Props = $props();

  const uid = $props.id();
  const blank: ProposalView = {
    title: "",
    source: "metrics",
    query: "",
    comparison: "above",
    threshold: 0,
  };
  let isEditing = $state(false);
  let draft = $state<ProposalView>({ ...blank });
  let editToggleButton = $state<HTMLButtonElement | undefined>(undefined);
  let draftNameInput = $state<HTMLInputElement | undefined>(undefined);
  let removeButtons = $state<(HTMLButtonElement | undefined)[]>([]);

  const kept = $derived(new Map(edit.kept.map((check) => [check.position, check])));
  const count = $derived(edit.kept.length + edit.added.length);
  const hasProblem = $derived(
    edit.added.length > 0 ||
      edit.kept.some(({ position }) => plan.checks[position]?.role === "problem"),
  );
  const canAdd = $derived(canAddCustomCheck(draft, count, plan.checksMax));

  function connectedElement<T extends HTMLElement>(element: T | null | undefined): T | undefined {
    return element != null && element.isConnected ? element : undefined;
  }

  function applyFocusTarget(target: PlanFocusTarget) {
    switch (target.kind) {
      case "none":
        return;
      case "remove":
        (
          connectedElement(removeButtons[target.index]) ??
          connectedElement(draftNameInput) ??
          connectedElement(editToggleButton)
        )?.focus();
        return;
      case "draft-name":
        (connectedElement(draftNameInput) ?? connectedElement(editToggleButton))?.focus();
        return;
      case "edit-toggle":
        connectedElement(editToggleButton)?.focus();
        return;
      default:
        assertNever(target, "PlanFocusTarget");
    }
  }

  function change(position: number, next: Partial<PlanEdit["kept"][number]>) {
    onedit({
      ...edit,
      kept: edit.kept.map((check) => (check.position === position ? { ...check, ...next } : check)),
    });
  }

  function toggle(position: number) {
    const { comparison, threshold } = plan.checks[position];
    const next = kept.has(position)
      ? edit.kept.filter((check) => check.position !== position)
      : [...edit.kept, { position, comparison, threshold }];
    onedit({ ...edit, kept: next.toSorted((left, right) => left.position - right.position) });
  }

  async function add() {
    if (!isEditing) {
      return;
    }
    const next = addCustomCheck(edit, draft, plan.checksMax);
    if (next === null) {
      return;
    }
    onedit(next);
    draft = { ...blank };
    await tick();
    applyFocusTarget(focusTargetAfterAdd({ isEditing, count, checksMax: plan.checksMax }));
  }

  async function drop(removedIndex: number) {
    if (!isEditing) {
      return;
    }
    const next = dropCustomCheck(edit, removedIndex);
    if (next === null) {
      return;
    }
    onedit(next);
    await tick();
    applyFocusTarget(
      focusTargetAfterDrop({
        isEditing,
        removedIndex,
        remainingAddedCount: edit.added.length,
        count,
        checksMax: plan.checksMax,
      }),
    );
  }
</script>

<SurfaceCard as="section" ariaLabelledby={`${uid}-title`} class="space-y-4">
  <div class="flex flex-wrap items-start justify-between gap-3">
    <div class="max-w-3xl space-y-1">
      <h3 id={`${uid}-title`} class="text-lg font-semibold tracking-tight">
        How garimpo checks the fix
      </h3>
      <p class="text-sm text-fg-secondary">
        {plan.starts} It checks soon after, after an hour, and for the last time after
        {durationText(edit.watchHours * 60)}. It only reads.
      </p>
    </div>
    <Button
      bind:element={editToggleButton}
      variant="secondary"
      size="sm"
      class="min-h-11 sm:min-h-9"
      aria-expanded={isEditing}
      onclick={() => (isEditing = !isEditing)}
    >
      {isEditing ? "Done" : "Edit the checks"}
    </Button>
  </div>

  <ul class="divide-y divide-border-subtle">
    {#each plan.checks as check, position}
      {@const current = kept.get(position)}
      {#if current || isEditing}
        <li class={["space-y-2 py-3", current ? "" : "opacity-60"]}>
          <div class="flex flex-wrap items-start justify-between gap-2">
            <div class="min-w-0 space-y-1">
              <p class="font-medium wrap-anywhere">{check.title}</p>
              <p class="text-sm text-fg-secondary">
                {roleText(check)}
                {limitText(current ?? check)}, over {durationText(check.windowMinutes)}. Before:
                {check.before === null ? "read when you press Start" : formatPoint(check.before)}.
              </p>
            </div>
            {#if isEditing}
              <Button
                variant="secondary"
                size="sm"
                class="min-h-11 sm:min-h-9"
                aria-label={`${current ? "Leave out" : "Take back"}: ${check.title}`}
                onclick={() => toggle(position)}
              >
                {current ? "Leave out" : "Take back"}
              </Button>
            {/if}
          </div>
          {#if isEditing && current}
            <div class="flex flex-wrap items-end gap-2">
              <SelectInput
                size="sm"
                class="min-h-11 !w-auto sm:min-h-9"
                aria-label={`Comparison of ${check.title}`}
                bind:value={
                  () => current.comparison, (comparison) => change(position, { comparison })
                }
              >
                {#each COMPARISONS as { id, label } (id)}<option value={id}>{label}</option>{/each}
              </SelectInput>
              <NumberField
                class="min-h-11 !w-32 sm:min-h-9"
                ariaLabel={`Limit of ${check.title}`}
                value={current.threshold}
                oncommit={(threshold) => change(position, { threshold })}
              />
            </div>
          {/if}
          {#if check.query}
            <details class="text-sm text-fg-secondary">
              <summary class="cursor-pointer py-1">Query ({check.source})</summary>
              <pre
                class="mt-1 font-mono text-xs whitespace-pre-wrap wrap-anywhere">{check.query}</pre>
            </details>
          {/if}
        </li>
      {/if}
    {/each}
    {#each edit.added as check, at}
      <li class="flex flex-wrap items-start justify-between gap-2 py-3">
        <div class="min-w-0 space-y-1">
          <p class="font-medium wrap-anywhere">{check.title}</p>
          <p class="text-sm text-fg-secondary">
            Still a problem while the value is {limitText(check)}.
          </p>
          <pre class="font-mono text-xs whitespace-pre-wrap wrap-anywhere">{check.query}</pre>
        </div>
        {#if isEditing}
          <Button
            bind:element={removeButtons[at]}
            variant="secondary"
            size="sm"
            class="min-h-11 sm:min-h-9"
            aria-label={`Remove: ${check.title}`}
            onclick={() => drop(at)}
          >
            Remove
          </Button>
        {/if}
      </li>
    {/each}
  </ul>

  {#if !hasProblem}
    <p role="alert" class="text-sm text-status-warning-text">
      Keep at least one check that says if the problem is gone.
    </p>
  {/if}

  {#if isEditing}
    <NumberField
      label="Hours to watch"
      min={plan.watchHoursMin}
      max={plan.watchHoursMax}
      step="1"
      wrapperClass="max-w-40"
      value={edit.watchHours}
      oncommit={(hours) => onedit({ ...edit, watchHours: Math.round(hours) })}
    />
    {#if count < plan.checksMax}
      <fieldset class="space-y-3 rounded-control border border-border-subtle p-4">
        <legend class="px-1 text-sm font-medium">Add a check</legend>
        <TextInput
          bind:element={draftNameInput}
          label="Name"
          size="sm"
          maxlength={CHECK_TITLE_MAX_LENGTH}
          bind:value={draft.title}
        />
        <SelectInput label="Reads" size="sm" bind:value={draft.source}>
          {#each CHECK_SOURCES as { id, label } (id)}<option value={id}>{label}</option>{/each}
        </SelectInput>
        <TextareaInput
          label="Query that gives one number"
          size="sm"
          rows={3}
          mono
          maxlength={CHECK_QUERY_MAX_LENGTH}
          bind:value={draft.query}
        />
        <div class="flex flex-wrap items-end gap-2">
          <SelectInput
            label="Still a problem while"
            size="sm"
            wrapperClass="w-40"
            bind:value={draft.comparison}
          >
            {#each COMPARISONS as { id, label } (id)}<option value={id}>{label}</option>{/each}
          </SelectInput>
          <NumberField
            label="Limit"
            wrapperClass="w-32"
            value={draft.threshold}
            oncommit={(threshold) => (draft.threshold = threshold)}
          />
          <Button size="sm" class="min-h-11 sm:min-h-9" disabled={!canAdd} onclick={add}>Add</Button
          >
        </div>
      </fieldset>
    {/if}
  {/if}

  {#if plan.notes.length > 0}
    <ul class="list-disc space-y-1 pl-5 text-sm text-fg-secondary">
      {#each plan.notes as note}<li class="wrap-anywhere">{note}</li>{/each}
    </ul>
  {/if}
</SurfaceCard>
