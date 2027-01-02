<script lang="ts">
  import { enhance, type SubmitFunction } from "$app/forms";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable from "$lib/components/ui/DataTable.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { dueText } from "$lib/inbox";
  import { assertInvariant } from "$lib/invariant";
  import {
    VERDICTS,
    beforeLines,
    limitText,
    outcomeText,
    roleText,
    stageText,
    verdictOf,
    type FixView,
  } from "$lib/fix-check";

  interface Props {
    fix: FixView;
    canCheck: boolean;
    onanswer: SubmitFunction;
  }

  let { fix, canCheck, onanswer }: Props = $props();

  const uid = $props.id();
  let isPending = $state(false);

  const decision = $derived(fix.decision);
  const verdict = $derived(decision ? verdictOf(decision.verdict) : null);
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
  const cell = "px-4 py-2.5 align-top text-sm";
  const columns = [
    { label: "Check" },
    { label: "Before" },
    { label: "After the merge" },
    { label: "Verdict" },
  ] as const;

  const submitting: SubmitFunction = ({ cancel }) => {
    if (isPending) {
      cancel();
      return;
    }
    isPending = true;
    return async ({ update }) => {
      try {
        await update({ reset: false });
      } finally {
        assertInvariant(isPending, "submitting must own pending state");
        isPending = false;
      }
    };
  };

  const submittingAnswer: SubmitFunction = async (input) => {
    if (isPending) {
      input.cancel();
      return;
    }
    isPending = true;
    let cancelled = false;
    let after: Awaited<ReturnType<SubmitFunction>>;
    try {
      after = await onanswer({
        ...input,
        cancel: () => {
          cancelled = true;
          input.cancel();
        },
      });
    } catch (caught) {
      isPending = false;
      throw caught;
    }
    if (cancelled) {
      isPending = false;
      return;
    }
    return async (result) => {
      try {
        if (typeof after === "function") {
          await after(result);
        } else {
          await result.update({ reset: false });
        }
      } finally {
        assertInvariant(isPending, "submittingAnswer must own pending state");
        isPending = false;
      }
    };
  };
</script>

<SurfaceCard as="section" ariaLabelledby={`${uid}-title`} class="space-y-5">
  <div class="flex flex-wrap items-center gap-3">
    <h2 id={`${uid}-title`} class="text-lg font-semibold tracking-tight">Did the fix work?</h2>
    {#if verdict}
      <StatusBadge tone={verdict.tone} label={verdict.label} live={false} />
    {/if}
  </div>

  <div class="max-w-3xl space-y-2 text-sm">
    {#if decision}
      <p class="wrap-anywhere">{decision.reason}</p>
      {#if decision.isOverruled}
        <p class="text-fg-secondary">
          A person decided this. garimpo's own verdict was
          {verdictOf(decision.verdictOfGarimpo).label}.
        </p>
      {/if}
    {:else}
      <p>{stageText(fix)}</p>
      {#if fix.stuckReason}<p class="wrap-anywhere">{fix.stuckReason}</p>{/if}
      {#if fix.isAsked}<p>Someone pressed Check now. It takes a minute or two.</p>{/if}
    {/if}
    <ul class="flex flex-wrap gap-x-4 gap-y-1 text-fg-secondary">
      {#if fix.solution}<li class="wrap-anywhere">Solution: {fix.solution}</li>{/if}
      {#if fix.pullRequest}
        <li>
          <a class={link} href={fix.pullRequest.url} rel="noopener noreferrer"
            >Pull request #{fix.pullRequest.number}</a
          >
        </li>
      {/if}
      {#if fix.mergedAt}<li>Merged <RelativeTime iso={fix.mergedAt} /></li>{/if}
      {#if fix.deployedAt}
        <li>
          Measurement started <RelativeTime iso={fix.deployedAt} />{fix.version
            ? `, version ${fix.version.slice(0, 10)}`
            : ""}
        </li>
      {/if}
      {#if fix.stage === "watching" && fix.nextLookAt}
        <li>Next check <RelativeTime iso={fix.nextLookAt} text={dueText} /></li>
      {/if}
    </ul>
  </div>

  {#if fix.rollBack}<AlertBanner>{fix.rollBack}</AlertBanner>{/if}

  <DataTable variant="embedded" density="compact" caption="Values before and after" {columns}>
    {#each fix.rows as row}
      {@const rowVerdict = row.verdict === null ? null : verdictOf(row.verdict)}
      <tr>
        <th scope="row" class={[cell, "font-medium wrap-anywhere"]}>
          {row.check.title}
          <span class="block text-xs font-normal text-fg-secondary">
            {roleText(row.check)}
            {limitText(row.check)}
          </span>
        </th>
        <td class={[cell, "wrap-anywhere"]}>
          {#each beforeLines(row) as { text, when }}
            <span class="block">
              {text}
              <span class="text-xs text-fg-secondary">{when}</span>
            </span>
          {:else}
            Not read yet
          {/each}
        </td>
        <td class={[cell, "wrap-anywhere"]}>
          {#each row.readings as reading}
            <span class="block">
              {outcomeText(reading.outcome)}
              <span class="text-xs text-fg-secondary">{reading.label.toLowerCase()}</span>
            </span>
          {:else}
            Not read yet
          {/each}
        </td>
        <td class={cell}>
          {#if rowVerdict}
            <StatusBadge tone={rowVerdict.tone} label={rowVerdict.label} size="sm" live={false} />
          {:else}
            <span class="text-fg-secondary">{decision ? "None" : "Not yet"}</span>
          {/if}
        </td>
      </tr>
    {/each}
  </DataTable>

  <div class="flex flex-wrap items-center gap-2">
    {#if canCheck}
      <form method="POST" action="?/checkNow" use:enhance={submitting}>
        <Button type="submit" size="sm" class="min-h-11 sm:min-h-9" disabled={isPending}>
          Check now
        </Button>
      </form>
    {/if}
    {#if decision}
      <form
        method="POST"
        action="?/overrule"
        use:enhance={submitting}
        class="flex items-center gap-2"
      >
        <label for={`${uid}-verdict`} class="sr-only">Your verdict</label>
        <SelectInput
          id={`${uid}-verdict`}
          name="verdict"
          size="sm"
          class="min-h-11 !w-auto sm:min-h-9"
          defaultValue={decision.verdict}
        >
          {#each VERDICTS as { id, label } (id)}
            <option value={id} selected={id === decision.verdict}>{label}</option>
          {/each}
        </SelectInput>
        <Button
          type="submit"
          variant="secondary"
          size="sm"
          class="min-h-11 sm:min-h-9"
          disabled={isPending}
        >
          Set the verdict
        </Button>
      </form>
    {/if}
    {#if fix.canReopen}
      <form method="POST" action="?/answerFix" use:enhance={submittingAnswer}>
        <HiddenInput name="answer" value="reopen" />
        <Button
          type="submit"
          variant="secondary"
          size="sm"
          class="min-h-11 sm:min-h-9"
          disabled={isPending}
        >
          Reopen the issue
        </Button>
      </form>
    {/if}
  </div>

  {#if fix.comment}
    <form method="POST" action="?/answerFix" use:enhance={submittingAnswer} class="space-y-2">
      <HiddenInput name="answer" value="comment" />
      <details class="text-sm">
        <summary class="min-h-11 cursor-pointer py-3 hover:text-fg-primary sm:min-h-0 sm:py-1">
          Tell the issue on GitHub
        </summary>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <pre
          tabindex="0"
          role="region"
          aria-label="GitHub issue comment"
          class="my-2 max-h-80 overflow-auto rounded-control border border-border-subtle bg-canvas
                 p-4 font-mono text-xs whitespace-pre-wrap wrap-anywhere">{fix.comment}</pre>
        <Button
          type="submit"
          variant="secondary"
          size="sm"
          class="min-h-11 sm:min-h-9"
          disabled={isPending}
        >
          Add this comment
        </Button>
      </details>
    </form>
  {/if}

  {#if fix.tried.length > 0}
    <div class="space-y-2">
      <h3 class="font-medium">Already tried</h3>
      <ul class="space-y-2 text-sm">
        {#each fix.tried as tried}
          {@const found = verdictOf(tried.verdict)}
          <li class="wrap-anywhere">
            <StatusBadge tone={found.tone} label={found.label} size="sm" live={false} />
            <span class="font-medium">{tried.solution ?? "A fix"}</span>
            <span class="text-fg-secondary">{tried.reason}</span>
          </li>
        {/each}
      </ul>
    </div>
  {/if}
</SurfaceCard>
