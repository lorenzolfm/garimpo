<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { goto } from "$app/navigation";
  import { tick } from "svelte";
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
  let openMuteFingerprint = $state<string | null>(null);
  let muteReasonInput = $state<HTMLInputElement | undefined>(undefined);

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

  async function openMute(fingerprint: string) {
    openMuteFingerprint = fingerprint;
    await tick();
    muteReasonInput?.focus();
  }

  async function closeMute(restoreFocus = true) {
    const previous = openMuteFingerprint;
    openMuteFingerprint = null;
    if (!restoreFocus || previous === null) {
      return;
    }
    await tick();
    document.getElementById(`mute-finding-trigger-${previous}`)?.focus();
  }

  async function toggleMute(fingerprint: string) {
    if (openMuteFingerprint === fingerprint) {
      await closeMute(true);
      return;
    }
    await openMute(fingerprint);
  }

  function handleMuteKeydown(event: KeyboardEvent) {
    if (event.key !== "Escape") {
      return;
    }
    if (openMuteFingerprint !== null && muting[openMuteFingerprint]) {
      return;
    }
    event.preventDefault();
    void closeMute(true);
  }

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
    <AlertBanner id="sentinel-status-banner" tabindex={-1} tone="ok">
      Muted finding <code>{form.muted}</code>.
    </AlertBanner>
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
        <Button href="/sentinel" variant="secondary" size="sm" class="min-h-9">
          Clear filters
        </Button>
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
          { label: "Actions", align: "right" },
        ]}
      >
        {#each data.findings as finding (finding.fingerprint)}
          {@const severity = severityBadge(finding.severity)}
          {@const state = stateBadge(finding.state)}
          {@const isMuting = Boolean(muting[finding.fingerprint])}
          {@const isMuteOpen =
            openMuteFingerprint === finding.fingerprint && finding.state !== "muted"}
          {@const mutePanelId = `mute-finding-panel-${finding.fingerprint}`}
          {@const reasonInputId = `mute-reason-${finding.fingerprint}`}
          {@const reasonDraft = muteReasons[finding.fingerprint] ?? ""}
          {@const reasonLength = countCodePoints(reasonDraft.trim())}
          {@const reasonTooLong = reasonLength > MUTE_REASON_MAX_LENGTH}
          <tr class="align-top">
            <td class="px-4 py-3">
              <StatusBadge tone={severity.tone} label={severity.label} size="sm" live={false} />
            </td>
            <td class="px-4 py-3 font-mono">{finding.subject}</td>
            <td class="min-w-52 px-4 py-3">
              <a
                id={`finding-title-${finding.fingerprint}`}
                class={link}
                href={`/inbox/finding/${finding.fingerprint}`}
              >
                {finding.title}
              </a>
              <details class="mt-2 text-sm text-fg-secondary">
                <summary class="cursor-pointer" aria-label={`Evidence for ${finding.title}`}>
                  Evidence
                </summary>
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
            <td class="space-y-2 px-4 py-3 text-right">
              <div class="inline-flex flex-wrap items-center justify-end gap-2">
                {#if finding.suggested || finding.state === "held"}
                  {@const verb = finding.suggested ? "Review suggestion" : "File issue"}
                  <Button
                    href={`/inbox/finding/${finding.fingerprint}#solutions`}
                    variant="primary"
                    size="sm"
                    class="whitespace-nowrap"
                    aria-label={`${verb} for ${finding.title}`}
                  >
                    <span aria-hidden="true" class="mr-1.5">▶</span>{verb}
                  </Button>
                {/if}
                {#if finding.state !== "muted"}
                  <Button
                    id={`mute-finding-trigger-${finding.fingerprint}`}
                    type="button"
                    variant="secondary"
                    size="sm"
                    class="min-w-18"
                    aria-expanded={isMuteOpen}
                    aria-controls={mutePanelId}
                    aria-label={isMuteOpen
                      ? `Cancel muting ${finding.title}`
                      : `Mute ${finding.title}`}
                    disabled={isMuting}
                    onclick={() => void toggleMute(finding.fingerprint)}
                  >
                    {isMuteOpen ? "Cancel" : "Mute"}
                  </Button>
                {/if}
              </div>
              {#if finding.state !== "muted"}
                <details class="text-right">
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
                    class="mt-2 flex flex-wrap justify-end gap-2"
                  >
                    <HiddenInput name="fingerprint" value={finding.fingerprint} />
                    {#each SNOOZE_LENGTHS as [hours, name] (hours)}
                      <Button type="submit" variant="secondary" size="sm" name="hours" value={hours}
                        >{name}</Button
                      >
                    {/each}
                  </form>
                </details>
              {/if}
            </td>
          </tr>
          {#if isMuteOpen}
            <tr id={mutePanelId} class="bg-surface-elevated/60" onkeydown={handleMuteKeydown}>
              <td colspan="7" class="px-4 py-3">
                <form
                  method="POST"
                  action={`?/mute&${filterQuery}`}
                  use:enhance={({ cancel }) => {
                    const targetFingerprint = finding.fingerprint;
                    if (muting[targetFingerprint]) {
                      cancel();
                      return;
                    }
                    muting[targetFingerprint] = true;
                    return async ({ result, update }) => {
                      try {
                        await update();
                        if (result.type === "success") {
                          delete muteReasons[targetFingerprint];
                          const wasOpen = openMuteFingerprint === targetFingerprint;
                          if (wasOpen) {
                            openMuteFingerprint = null;
                          }
                          if (wasOpen) {
                            await tick();
                            const titleLink = document.getElementById(
                              `finding-title-${targetFingerprint}`,
                            );
                            if (titleLink) {
                              titleLink.focus();
                            } else {
                              document.getElementById("sentinel-status-banner")?.focus();
                            }
                          }
                        }
                      } finally {
                        delete muting[targetFingerprint];
                      }
                    };
                  }}
                  class="flex flex-wrap items-center justify-between gap-3"
                >
                  <HiddenInput name="fingerprint" value={finding.fingerprint} />
                  <div class="flex min-w-0 flex-1 flex-wrap items-center gap-3">
                    <span class="text-xs text-fg-secondary">
                      Mute finding:
                      <span class="font-medium text-fg-primary">{finding.title}</span>
                    </span>
                    <div class="min-w-56 flex-1 max-w-xl">
                      <label for={reasonInputId} class="sr-only">Mute reason</label>
                      <TextInput
                        id={reasonInputId}
                        name="reason"
                        size="sm"
                        required
                        maxlength={MUTE_REASON_MAX_LENGTH * 2}
                        aria-invalid={reasonTooLong}
                        disabled={isMuting}
                        placeholder="Enter reason..."
                        bind:element={muteReasonInput}
                        value={reasonDraft}
                        oninput={(event) => {
                          muteReasons[finding.fingerprint] = event.currentTarget.value;
                        }}
                      />
                    </div>
                    <span
                      class={[
                        "font-mono text-[11px] whitespace-nowrap",
                        reasonTooLong ? "text-status-error-text" : "text-fg-secondary",
                      ]}
                    >
                      {reasonLength} / {MUTE_REASON_MAX_LENGTH} characters
                    </span>
                  </div>
                  <div class="flex shrink-0 items-center gap-2">
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      disabled={isMuting}
                      onclick={() => void closeMute(true)}
                    >
                      Cancel
                    </Button>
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
              </td>
            </tr>
          {/if}
        {/each}
      </DataTable>
    {:else}
      <SurfaceCard as="div" padding="sm" class="flex flex-wrap items-center justify-between gap-3">
        <p class="text-sm text-fg-secondary">
          {data.state || data.severity ? "No findings match these filters." : "No findings yet."}
        </p>
        {#if data.state || data.severity}
          <Button href="/sentinel" variant="secondary" size="sm">Clear filters</Button>
        {/if}
      </SurfaceCard>
    {/if}
    {#if (data.findings.length > 0 && data.next) || data.after}
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          {#if data.findings.length > 0 && data.next}
            <Button href={`/sentinel?${pageQuery(data.next)}`} variant="secondary" size="sm">
              Older findings
            </Button>
          {/if}
        </div>
        {#if data.after}
          <Button href={`/sentinel?${pageQuery()}`} variant="secondary" size="sm">
            Most recent findings
          </Button>
        {/if}
      </div>
    {/if}
  </section>
</div>
