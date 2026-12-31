<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import {
    COMPARISONS,
    durationText,
    limitText,
    roleText,
    type PlanEdit,
    type PlanView,
  } from "$lib/fix-check";
  import { formatPoint } from "$lib/solutions";
  import NumberField from "./NumberField.svelte";

  interface Props {
    plan: PlanView;
    edit: PlanEdit;
    onedit: (edit: PlanEdit) => void;
  }

  let { plan, edit, onedit }: Props = $props();

  const uid = $props.id();
  let isEditing = $state(false);

  const kept = $derived(new Map(edit.kept.map((check) => [check.position, check])));
  const hasProblem = $derived(
    edit.kept.some(({ position }) => plan.checks[position]?.role === "problem"),
  );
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
      variant="secondary"
      size="sm"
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
        </li>
      {/if}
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
  {/if}

  {#if plan.notes.length > 0}
    <ul class="list-disc space-y-1 pl-5 text-sm text-fg-secondary">
      {#each plan.notes as note}<li class="wrap-anywhere">{note}</li>{/each}
    </ul>
  {/if}
</SurfaceCard>
