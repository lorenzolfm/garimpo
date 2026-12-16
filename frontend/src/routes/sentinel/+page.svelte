<script lang="ts">
  import { enhance } from "$app/forms";
  import { AlertBanner, DataTable, PageHeader, SurfaceCard } from "$lib/components/ui";
  import { formatTimestamp } from "$lib/format";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
  let sweeping = $state(false);

  const states = [
    ["held", "Held"],
    ["open", "Open"],
    ["quiet", "Quiet"],
    ["closedCompleted", "Closed as completed"],
    ["closedNotPlanned", "Closed as not planned"],
    ["muted", "Muted"],
  ];
  function pageQuery(after?: string | null) {
    const params = new URLSearchParams();
    if (data.state) params.set("state", data.state);
    if (data.severity) params.set("severity", data.severity);
    if (after) params.set("after", after);
    return params.toString();
  }
  const filterQuery = $derived(pageQuery(data.after));
  const control =
    "rounded-control border border-border-strong bg-surface-elevated px-3 py-2 text-sm";
  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";
</script>

<div class="space-y-6">
  <PageHeader title="Sentinel inbox">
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
        <button
          disabled={sweeping}
          class="rounded-control bg-accent px-4 py-2 text-sm font-semibold text-canvas
                 hover:bg-accent-hover disabled:opacity-60"
        >
          {sweeping ? "Sweeping…" : "Sweep now"}
        </button>
      </form>
    {/snippet}
  </PageHeader>

  {#if form?.problem}
    <AlertBanner>{form.problem}</AlertBanner>
  {:else if form?.muted}
    <AlertBanner tone="ok">Muted finding <code>{form.muted}</code>.</AlertBanner>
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
            <a href={`/sentinel/${action.fingerprint}`} class={[link, "font-mono"]}>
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
    <form method="GET" action="/sentinel" class="flex flex-wrap items-end gap-3">
      <label class="grid gap-1 text-sm text-fg-secondary">
        State
        <select name="state" value={data.state} class={control}>
          <option value="">All states</option>
          {#each states as [value, name]}
            <option {value}>{name}</option>
          {/each}
        </select>
      </label>
      <label class="grid gap-1 text-sm text-fg-secondary">
        Minimum severity
        <select name="severity" value={data.severity} class={control}>
          <option value="">All severities</option>
          <option value="info">Info</option>
          <option value="warning">Warning</option>
          <option value="critical">Critical</option>
        </select>
      </label>
      <button class={control}>Apply filters</button>
      {#if data.state || data.severity}
        <a href="/sentinel" class={[link, "py-2 text-sm"]}>Clear filters</a>
      {/if}
    </form>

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
          <tr class="align-top">
            <td class="px-4 py-3 font-medium capitalize">
              <span
                class:text-status-error-text={finding.severity === "critical"}
                class:text-accent={finding.severity === "warning"}>{finding.severity}</span
              >
            </td>
            <td class="px-4 py-3 font-mono">{finding.subject}</td>
            <td class="min-w-52 px-4 py-3">
              <a class={link} href={`/sentinel/${finding.fingerprint}`}>{finding.title}</a>
              <details class="mt-2 text-sm text-fg-secondary">
                <summary class="cursor-pointer">Evidence</summary>
                <pre class="my-2 whitespace-pre-wrap wrap-anywhere">{finding.evidence}</pre>
                {#each finding.links as item}
                  <a class={[link, "block"]} href={item.href}>{item.label}</a>
                {/each}
              </details>
            </td>
            <td class="px-4 py-3">
              <span class="capitalize">{finding.state}</span>
              {#if finding.muteReason || finding.holdReason}
                <p class="mt-1 text-xs text-fg-secondary">
                  {finding.muteReason || finding.holdReason}
                </p>
              {/if}
            </td>
            <td class="px-4 py-3 text-fg-secondary">{formatTimestamp(finding.lastSeen)}</td>
            <td class="px-4 py-3">
              {#if finding.issue}
                <a class={link} href={finding.issue.href}>{finding.issue.label}</a>
              {:else}
                —
              {/if}
            </td>
            <td class="space-y-2 px-4 py-3">
              {#if finding.state === "held"}
                <a
                  class={[link, "whitespace-nowrap"]}
                  href={`/sentinel/${finding.fingerprint}#file-issue`}
                  aria-label={`File issue for ${finding.title}`}
                  ><span aria-hidden="true">▶</span> File issue</a
                >
              {/if}
              {#if finding.state !== "muted"}
                <details>
                  <summary class="cursor-pointer text-fg-secondary">Mute</summary>
                  <form
                    method="POST"
                    action={`?/mute&${filterQuery}`}
                    use:enhance
                    class="mt-2 grid min-w-40 gap-2"
                  >
                    <input type="hidden" name="fingerprint" value={finding.fingerprint} />
                    <label class="grid gap-1 text-xs">
                      Mute reason
                      <input name="reason" required maxlength="512" class={control} />
                    </label>
                    <button class={control}>Mute finding</button>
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
