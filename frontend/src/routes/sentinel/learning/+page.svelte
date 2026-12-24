<script lang="ts">
  import { enhance } from "$app/forms";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import {
    AlertBanner,
    Button,
    DataTable,
    HiddenInput,
    PageHeader,
    SurfaceCard,
  } from "$lib/components/ui";
  import { opinionsText, percent, timeToAction } from "$lib/sentinel";
  import type { PageData, PageProps } from "./$types";

  type Change = PageData["suggested"][number];

  let { data, form }: PageProps = $props();
  let deciding = $state(false);

  const scorecard = $derived(data.scorecard);
  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";
  const fileText = "mt-2 rounded-control bg-canvas p-4 whitespace-pre-wrap wrap-anywhere";
</script>

{#snippet number(name: string, value: string | number)}
  <div>
    <dt class="text-sm text-fg-secondary">{name}</dt>
    <dd class="font-mono text-xl">{value}</dd>
  </div>
{/snippet}

{#snippet details(change: Change)}
  <h3 class="font-medium wrap-anywhere">{change.title}</h3>
  <ul class="list-disc space-y-1 pl-5 text-sm text-fg-secondary">
    {#each change.evidence as line}
      <li class="wrap-anywhere">{line}</li>
    {/each}
  </ul>
  {#if change.fingerprints.length}
    <p class="flex flex-wrap gap-x-3 gap-y-1 text-sm">
      {#each change.fingerprints as fingerprint (fingerprint)}
        <a class={[link, "font-mono"]} href={`/inbox/finding/${fingerprint}`}>{fingerprint}</a>
      {/each}
    </p>
  {/if}
  {#if change.fileText}
    <details class="text-sm">
      <summary class="cursor-pointer text-fg-secondary">The same change in the config file</summary>
      <pre class={fileText}>{change.fileText}</pre>
    </details>
  {/if}
{/snippet}

{#snippet decision(change: Change, action: "accept" | "reject" | "revert", text: string)}
  <form
    method="POST"
    action={`?/${action}`}
    use:enhance={({ cancel }) => {
      if (deciding) {
        cancel();
        return;
      }
      deciding = true;
      return async ({ update }) => {
        try {
          await update();
        } finally {
          deciding = false;
        }
      };
    }}
  >
    <HiddenInput name="id" value={change.id} />
    <HiddenInput name="digest" value={change.digest} />
    <Button
      type="submit"
      size="sm"
      variant={action === "accept" ? "primary" : "secondary"}
      disabled={deciding}
      aria-label={`${text}: ${change.title}`}
    >
      {text}
    </Button>
  </form>
{/snippet}

<div class="space-y-6">
  <a href="/sentinel" class={link}>← Sentinel</a>
  <PageHeader title="What Sentinel learned">
    Sentinel suggests changes to itself. Nothing changes until you accept it, and you can revert it.
  </PageHeader>

  {#if form?.problem}
    <AlertBanner>{form.problem}</AlertBanner>
  {:else if form?.decided}
    <AlertBanner tone="ok">
      <span class="capitalize">{form.decided.status}</span>: {form.decided.title}.
      {form.decided.status === "rejected" ? "" : "It counts from the next sweep."}
    </AlertBanner>
  {/if}

  <section aria-labelledby="scorecard" class="space-y-4">
    <h2 id="scorecard" class="text-lg font-semibold">Is Sentinel worth your attention?</h2>
    {#if scorecard}
      {@const total = scorecard.total}
      <SurfaceCard as="div" padding="sm" class="space-y-4">
        <p class="text-sm text-fg-secondary">
          Findings raised from <Timestamp iso={scorecard.since} /> to
          <Timestamp iso={scorecard.until} />
        </p>
        <dl class="grid grid-cols-2 gap-4 sm:grid-cols-4">
          {@render number("Precision", percent(total.precision))}
          {@render number("Median time to action", timeToAction(total.minutesToAction))}
          {@render number("Raised", total.raised)}
          {@render number("Acted on", total.acted)}
          {@render number("Dismissed", total.dismissed)}
          {@render number("Ignored", total.ignored)}
          {@render number("Undecided", total.undecided)}
          {@render number("Grade raised by a person", scorecard.regrades.up)}
          {@render number("Grade lowered by a person", scorecard.regrades.down)}
        </dl>
        <h3 class="font-medium">What people called the findings</h3>
        <dl class="grid grid-cols-2 gap-4 sm:grid-cols-4">
          {@render number("Useful", scorecard.opinions.useful)}
          {@render number("Not worth it", scorecard.opinions.notWorthIt)}
          {@render number("Expected", scorecard.opinions.expected)}
          {@render number("Wrong", scorecard.opinions.wrong)}
        </dl>
        <h3 class="font-medium">After a fix, the signal</h3>
        <dl class="grid grid-cols-2 gap-4 sm:grid-cols-5">
          {@render number("Went away", scorecard.fixes.gone)}
          {@render number("Halved or better", scorecard.fixes.reduced)}
          {@render number("Didn't improve", scorecard.fixes.unchanged)}
          {@render number("Too early to tell", scorecard.fixes.tooEarly)}
          {@render number("No data", scorecard.fixes.unknown)}
        </dl>
      </SurfaceCard>
      {#if scorecard.probes.length}
        <DataTable
          caption="Outcomes by probe"
          columns={[
            { label: "Probe" },
            { label: "Raised", align: "right" },
            { label: "Acted on", align: "right" },
            { label: "Dismissed", align: "right" },
            { label: "Ignored", align: "right" },
            { label: "Precision", align: "right" },
            { label: "Time to action", align: "right" },
            { label: "Grade changed", align: "right" },
            { label: "People said", align: "right" },
          ]}
        >
          {#each scorecard.probes as probe (`${probe.project ?? ""}/${probe.probe}`)}
            <tr>
              <td class="px-4 py-3">
                <span class="font-mono">{probe.probe}</span>
                <span class="text-fg-secondary">
                  {probe.kind}{probe.project ? ` · ${probe.project}` : ""}
                </span>
              </td>
              <td class="px-4 py-3 text-right font-mono">{probe.raised}</td>
              <td class="px-4 py-3 text-right font-mono">{probe.acted}</td>
              <td class="px-4 py-3 text-right font-mono">{probe.dismissed}</td>
              <td class="px-4 py-3 text-right font-mono">{probe.ignored}</td>
              <td class="px-4 py-3 text-right font-mono">{percent(probe.precision)}</td>
              <td class="px-4 py-3 text-right font-mono">{timeToAction(probe.minutesToAction)}</td>
              <td class="px-4 py-3 text-right font-mono whitespace-nowrap">
                {probe.regrades.up} up, {probe.regrades.down} down
              </td>
              <td class="px-4 py-3 text-right font-mono">{opinionsText(probe.opinions)}</td>
            </tr>
          {/each}
        </DataTable>
      {/if}
    {:else}
      <p class="rounded-card border border-border-subtle p-6 text-fg-secondary">
        No numbers yet. Sentinel measures itself about once an hour.
      </p>
    {/if}
  </section>

  <section aria-labelledby="suggested" class="space-y-4">
    <h2 id="suggested" class="text-lg font-semibold">Suggested changes</h2>
    {#each data.suggested as change (change.id)}
      <SurfaceCard padding="sm" class="space-y-3">
        {@render details(change)}
        <div class="flex flex-wrap gap-2">
          {@render decision(change, "accept", "Accept")}
          {@render decision(change, "reject", "Reject")}
        </div>
      </SurfaceCard>
    {:else}
      <p class="rounded-card border border-border-subtle p-6 text-fg-secondary">
        Nothing to change.
      </p>
    {/each}
  </section>

  {#if data.accepted.length}
    <section aria-labelledby="accepted" class="space-y-4">
      <h2 id="accepted" class="text-lg font-semibold">Accepted changes</h2>
      {#each data.accepted as change (change.id)}
        <SurfaceCard padding="sm" class="space-y-3">
          {@render details(change)}
          <div class="flex flex-wrap items-center gap-3 text-sm text-fg-secondary">
            {@render decision(change, "revert", "Revert")}
            {#if change.decidedAt}<span>Accepted <Timestamp iso={change.decidedAt} /></span>{/if}
          </div>
        </SurfaceCard>
      {/each}
    </section>
  {/if}

  {#if data.past.length}
    <section aria-labelledby="past" class="space-y-4">
      <h2 id="past" class="text-lg font-semibold">Rejected and reverted</h2>
      <ul class="divide-y divide-border-subtle text-sm">
        {#each data.past as change (change.id)}
          {@const at = change.revertedAt ?? change.decidedAt}
          <li class="flex flex-wrap items-baseline gap-x-3 py-2">
            <span class="wrap-anywhere">{change.title}</span>
            <span class="text-fg-secondary">
              {change.status}
              {#if at}<Timestamp iso={at} />{/if}
            </span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</div>
