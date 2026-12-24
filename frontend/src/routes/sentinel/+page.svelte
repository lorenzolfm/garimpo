<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { goto } from "$app/navigation";
  import {
    AlertBanner,
    Button,
    DataTable,
    HiddenInput,
    PageHeader,
    SelectInput,
    StatusBadge,
    SurfaceCard,
    TextInput,
  } from "$lib/components/ui";
  import {
    MUTE_REASON_MAX_LENGTH,
    SENTINEL_SEVERITIES,
    SENTINEL_STATES,
    SNOOZE_LENGTHS,
    buildSentinelQuery,
    buildSentinelUrl,
    countCodePoints,
    severityBadge,
    stateBadge,
  } from "$lib/sentinel";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
  let sweeping = $state(false);
  let applyingFilters = $state(false);
  let filterError = $state<string | null>(null);
  let muting = $state<Record<string, boolean>>({});
  let muteReasons = $state<Record<string, string>>({});

  const status = $derived(data.status);
  const paused = $derived(status.pause !== null);
  let stateInput = $derived(data.state);
  let severityInput = $derived(data.severity);

  function pageQuery(after?: string | null) {
    return buildSentinelQuery({
      state: data.state,
      severity: data.severity,
      after,
    });
  }

  const filterQuery = $derived(pageQuery(data.after));
  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";

  async function applyFilters(next: { state?: string; severity?: string }) {
    if (applyingFilters) {
      return;
    }
    applyingFilters = true;
    filterError = null;
    try {
      const url = buildSentinelUrl({
        state: next.state ?? stateInput,
        severity: next.severity ?? severityInput,
      });
      await goto(url, { reset: false });
    } catch (caught) {
      console.error("Filtering Sentinel findings failed:", caught);
      filterError = "Could not apply filters. Try again.";
      stateInput = data.state;
      severityInput = data.severity;
    } finally {
      applyingFilters = false;
    }
  }

  function submitFilters(event: SubmitEvent) {
    event.preventDefault();
    void applyFilters({ state: stateInput, severity: severityInput });
  }
</script>

<div class="space-y-6">
  <PageHeader title="Sentinel">
    Every finding, its state and the health of Sentinel. What to do first is in
    <a
      class="text-accent underline underline-offset-2 hover:text-accent-hover"
      href="/inbox?kind=finding">the inbox</a
    >.
    {#snippet status()}
      <form
        method="POST"
        action={`?/sweep&${filterQuery}`}
        use:enhance={() => {
          sweeping = true;
          return async ({ update }) => {
            try {
              await update();
            } finally {
              sweeping = false;
            }
          };
        }}
      >
        <Button type="submit" variant="primary" disabled={sweeping || paused}>
          {sweeping ? "Sweeping…" : "Sweep now"}
        </Button>
      </form>
    {/snippet}
  </PageHeader>

  {#if status.pause}
    <AlertBanner tone="warning">
      Sentinel is paused since <Timestamp iso={status.pause.at} />: {status.pause.reason}. It
      sweeps, suggests and files nothing until <code>garimpo admin sentinel resume</code>.
    </AlertBanner>
  {/if}
  <p class="text-sm text-fg-secondary">
    {#if status.sweptAt}
      Last sweep <Timestamp iso={status.sweptAt} />
    {:else}
      No sweep yet
    {/if}
    · <a class={link} href="/sentinel?state=suggested">{status.waiting} waiting for you</a>
    {#if status.budget}
      · {status.budget.lastHour} of {status.budget.perHour} suggestions this hour ·
      {status.budget.lastDay} of {status.budget.perDay} today
    {/if}
    · <a class={link} href="/sentinel/learning">What Sentinel learned</a>
  </p>

  {#if form?.problem}
    <AlertBanner>{form.problem}</AlertBanner>
  {:else if form?.muted}
    <AlertBanner tone="ok">Muted finding <code>{form.muted}</code>.</AlertBanner>
  {:else if form?.snoozed}
    <AlertBanner tone="ok">Snoozed finding <code>{form.snoozed}</code>.</AlertBanner>
  {:else if form?.plan}
    {@const plan = form.plan}
    <SurfaceCard as="section" ariaLabelledby="sweep-plan" class="space-y-3">
      <h2 id="sweep-plan" class="text-lg font-semibold">Sweep plan</h2>
      <p>
        {plan.observed}
        {plan.observed === 1 ? "finding" : "findings"} observed ·
        {plan.failures} probe {plan.failures === 1 ? "failure" : "failures"}
      </p>
      {#if plan.tally}
        <dl class="flex flex-wrap gap-x-5 gap-y-2 text-sm">
          {#each Object.entries(plan.tally) as [name, count]}
            <div class="flex gap-2">
              <dt class="capitalize text-fg-secondary">{name}</dt>
              <dd class="font-mono">{count}</dd>
            </div>
          {/each}
        </dl>
      {/if}
      <ul class="divide-y divide-border-subtle text-sm">
        {#each plan.actions as action (action.id)}
          <li class="flex flex-wrap items-baseline gap-3 py-2">
            <a href={`/inbox/finding/${action.fingerprint}`} class={[link, "font-mono"]}>
              {action.fingerprint}
            </a>
            <span class="capitalize">{action.kind} · {action.status}</span>
            {#if action.reason}<span class="text-fg-secondary">{action.reason}</span>{/if}
          </li>
        {:else}
          <li>No actions planned.</li>
        {/each}
      </ul>
    </SurfaceCard>
  {/if}

  <section aria-labelledby="findings" class="space-y-4">
    <h2 id="findings" class="text-lg font-semibold">Findings</h2>
    <form
      method="GET"
      action="/sentinel"
      onsubmit={submitFilters}
      class="flex flex-wrap items-end justify-between gap-3 rounded-card border border-border-subtle
             bg-surface/80 px-4 py-3"
    >
      <div class="flex flex-wrap items-end gap-3">
        <SelectInput
          name="state"
          label="State"
          aria-label="Filter by state"
          size="sm"
          class="min-h-9"
          bind:value={stateInput}
          disabled={applyingFilters}
          onchange={(event) => void applyFilters({ state: event.currentTarget.value })}
        >
          <option value="">All states</option>
          {#each SENTINEL_STATES as [value, name] (value)}
            <option {value}>{name}</option>
          {/each}
        </SelectInput>
        <SelectInput
          name="severity"
          label="Minimum severity"
          aria-label="Filter by minimum severity"
          size="sm"
          class="min-h-9"
          bind:value={severityInput}
          disabled={applyingFilters}
          onchange={(event) => void applyFilters({ severity: event.currentTarget.value })}
        >
          <option value="">All severities</option>
          {#each SENTINEL_SEVERITIES as [value, name] (value)}
            <option {value}>{name}</option>
          {/each}
        </SelectInput>
        <noscript>
          <Button type="submit" variant="secondary" size="sm" class="min-h-9">Apply filters</Button>
        </noscript>
      </div>
      {#if data.state || data.severity}
        <a href="/sentinel" class={[link, "py-2 text-sm"]}>Clear filters</a>
      {/if}
    </form>

    {#if filterError !== null}
      <AlertBanner tone="error">{filterError}</AlertBanner>
    {/if}

    {#if data.findings.length}
      <DataTable
        caption="Sentinel findings by most recent sighting"
        columns={[
          { label: "Severity" },
          { label: "Subject" },
          { label: "Title" },
          { label: "State" },
          { label: "Last seen" },
          { label: "Issue" },
          { label: "Actions" },
        ]}
      >
        {#each data.findings as finding (finding.fingerprint)}
          {@const severity = severityBadge(finding.severity)}
          {@const state = stateBadge(finding.state)}
          {@const isMuting = Boolean(muting[finding.fingerprint])}
          {@const reasonDraft = muteReasons[finding.fingerprint] ?? ""}
          {@const reasonLength = countCodePoints(reasonDraft.trim())}
          {@const reasonTooLong = reasonLength > MUTE_REASON_MAX_LENGTH}
          <tr class="align-top">
            <td class="px-4 py-3">
              <StatusBadge tone={severity.tone} label={severity.label} size="sm" live={false} />
            </td>
            <td class="px-4 py-3 font-mono">{finding.subject}</td>
            <td class="min-w-52 px-4 py-3">
              <a class={link} href={`/inbox/finding/${finding.fingerprint}`}>{finding.title}</a>
              <details class="mt-2 text-sm text-fg-secondary">
                <summary class="cursor-pointer">Evidence</summary>
                <pre class="my-2 whitespace-pre-wrap wrap-anywhere">{finding.evidence}</pre>
                {#each finding.links as item}
                  <a class={[link, "block"]} href={item.href}>{item.label}</a>
                {/each}
              </details>
            </td>
            <td class="px-4 py-3">
              <StatusBadge tone={state.tone} label={state.label} size="sm" live={false} />
              {#if finding.suggested}
                <StatusBadge tone="info" label="Suggestion" size="sm" live={false} />
              {/if}
              {#if finding.muteReason || finding.holdReason}
                <p class="mt-1 text-xs text-fg-secondary">
                  {finding.muteReason || finding.holdReason}
                </p>
              {/if}
            </td>
            <td class="px-4 py-3 text-fg-secondary"><Timestamp iso={finding.lastSeen} /></td>
            <td class="px-4 py-3">
              {#if finding.issue}
                <a class={link} href={finding.issue.href}>{finding.issue.label}</a>
              {:else}
                —
              {/if}
            </td>
            <td class="space-y-2 px-4 py-3">
              {#if finding.suggested || finding.state === "held"}
                {@const verb = finding.suggested ? "Review suggestion" : "File issue"}
                <a
                  class={[link, "whitespace-nowrap"]}
                  href={`/inbox/finding/${finding.fingerprint}#solutions`}
                  aria-label={`${verb} for ${finding.title}`}
                  ><span aria-hidden="true">▶</span> {verb}</a
                >
              {/if}
              {#if finding.state !== "muted"}
                <details>
                  <summary
                    class="cursor-pointer text-sm text-fg-secondary hover:text-fg-primary"
                    aria-label={`Snooze ${finding.title}`}
                  >
                    Snooze
                  </summary>
                  <form
                    method="POST"
                    action={`?/snooze&${filterQuery}`}
                    use:enhance
                    class="mt-2 flex flex-wrap gap-2"
                  >
                    <HiddenInput name="fingerprint" value={finding.fingerprint} />
                    {#each SNOOZE_LENGTHS as [hours, name] (hours)}
                      <Button type="submit" variant="secondary" size="sm" name="hours" value={hours}
                        >{name}</Button
                      >
                    {/each}
                  </form>
                </details>
                <details>
                  <summary
                    class="cursor-pointer text-sm text-fg-secondary hover:text-fg-primary"
                    aria-label={`Mute ${finding.title}`}
                  >
                    Mute
                  </summary>
                  <form
                    method="POST"
                    action={`?/mute&${filterQuery}`}
                    use:enhance={({ cancel }) => {
                      if (muting[finding.fingerprint]) {
                        cancel();
                        return;
                      }
                      muting[finding.fingerprint] = true;
                      return async ({ result, update }) => {
                        try {
                          await update();
                          if (result.type === "success") {
                            delete muteReasons[finding.fingerprint];
                          }
                        } finally {
                          delete muting[finding.fingerprint];
                        }
                      };
                    }}
                    class="mt-2 grid min-w-56 gap-2 rounded-control border border-border-default
                           bg-surface-elevated p-3"
                  >
                    <HiddenInput name="fingerprint" value={finding.fingerprint} />
                    <TextInput
                      name="reason"
                      label="Mute reason"
                      size="sm"
                      required
                      maxlength={MUTE_REASON_MAX_LENGTH * 2}
                      aria-invalid={reasonTooLong}
                      disabled={isMuting}
                      placeholder="Enter reason..."
                      value={reasonDraft}
                      oninput={(event) => {
                        muteReasons[finding.fingerprint] = event.currentTarget.value;
                      }}
                    />
                    <span
                      class={[
                        "font-mono text-[11px]",
                        reasonTooLong ? "text-status-error-text" : "text-fg-secondary",
                      ]}
                    >
                      {reasonLength} / {MUTE_REASON_MAX_LENGTH} characters
                    </span>
                    <div class="flex justify-end">
                      <Button
                        type="submit"
                        variant="secondary"
                        size="sm"
                        disabled={isMuting || reasonTooLong}
                      >
                        {isMuting ? "Muting…" : "Mute finding"}
                      </Button>
                    </div>
                  </form>
                </details>
              {/if}
            </td>
          </tr>
        {/each}
      </DataTable>
      {#if data.next}
        <a class={link} href={`/sentinel?${pageQuery(data.next)}`}>Older findings</a>
      {/if}
    {:else}
      <p class="rounded-card border border-border-subtle p-6 text-fg-secondary">
        {data.state || data.severity ? "No findings match these filters." : "No findings yet."}
      </p>
    {/if}
    {#if data.after}
      <a class={link} href={`/sentinel?${pageQuery()}`}>Most recent findings</a>
    {/if}
  </section>
</div>
