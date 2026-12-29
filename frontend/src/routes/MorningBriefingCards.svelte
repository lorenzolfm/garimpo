<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import GradeLabel from "$lib/components/inbox/GradeLabel.svelte";
  import RunPriorityBadge from "$lib/components/RunPriorityBadge.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import Skeleton from "$lib/components/ui/Skeleton.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { kindHref } from "$lib/inbox";
  import { signalKindLabel, signalKindTone } from "$lib/insights";
  import { runStateLabel } from "$lib/labels";
  import {
    capacityConstraintSummary,
    capacityStatusBadge,
    slotStatusTone,
    type BriefingViewState,
    type CapacityStatusBadge,
  } from "$lib/morning-briefing";
  import { heldRunCountLabel, shortSha, stateTone } from "$lib/runs";
  import type { LifecycleState } from "$lib/visual-system";

  interface Props {
    state: BriefingViewState;
    retrying?: boolean;
    onRetry?: () => void;
  }

  let { state, retrying = false, onRetry }: Props = $props();

  const cardClass = $derived(
    state.kind === "disconnected"
      ? "flex h-full flex-col justify-between opacity-75"
      : "flex h-full flex-col justify-between",
  );
  const linkClass =
    "inline-flex min-h-9 shrink-0 items-center gap-1 rounded-control px-2 -mx-2 py-1.5 text-xs " +
    "font-medium whitespace-nowrap text-fg-primary underline underline-offset-4 " +
    "transition-colors hover:bg-surface-subtle hover:decoration-2";
  const inlineLinkClass =
    "font-medium text-fg-primary underline underline-offset-2 transition-colors hover:decoration-2";
  const rowLinkClass =
    "group flex items-center justify-between gap-2.5 rounded-control border " +
    "border-border-control bg-surface-subtle px-3 py-2 transition-colors " +
    "hover:border-fg-secondary hover:bg-surface-elevated";
  const rowTitleClass = "truncate text-sm font-medium text-fg-primary group-hover:underline";

  function failureBadgeLabel(count: number): string {
    return `${count} recent ${count === 1 ? "failure" : "failures"}`;
  }

  function configSyncBadgeLabel(count: number): string {
    return `${count} config sync ${count === 1 ? "error" : "errors"}`;
  }

  function capacityBadgeState(badge: CapacityStatusBadge): LifecycleState {
    if (badge.tone === "ok") {
      return "online";
    }
    return badge.label === "0 ready" ? "held" : "offline";
  }

  const loadingStatusLabel = $derived(
    state.kind === "loading"
      ? "Loading morning briefing…"
      : state.kind === "checking"
        ? "Checking control plane status…"
        : null,
  );
</script>

{#snippet inlineError(problem: string, retryLabel: string)}
  <div
    role="status"
    class="mt-3.5 flex flex-col gap-2.5 rounded-control border border-status-error-border
           bg-status-error-bg px-3.5 py-3 text-xs"
  >
    <p class="leading-relaxed text-status-error-text">{problem}</p>
    {#if onRetry}
      <div>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={onRetry}
          disabled={retrying}
          aria-label={retryLabel}
          class="min-h-9 disabled:cursor-wait disabled:opacity-70"
        >
          {retrying ? "Retrying…" : "Retry"}
        </Button>
      </div>
    {/if}
  </div>
{/snippet}

{#snippet fallbackCopy()}
  {#if state.kind === "disconnected"}
    <p class="mt-4 text-sm leading-relaxed text-fg-muted">Status unavailable while disconnected.</p>
  {:else}
    <Skeleton active variant="briefing" count={2} />
  {/if}
{/snippet}

<section
  aria-label="Morning Briefing"
  class="mt-5 grid grid-cols-1 items-stretch gap-4 md:grid-cols-2 lg:grid-cols-6"
>
  <span role="status" class="sr-only">{loadingStatusLabel ?? ""}</span>
  <SurfaceCard padding="sm" class={[cardClass, "lg:col-span-2"].join(" ")}>
    <div>
      <div class="flex items-center justify-between gap-3">
        <SectionHeading title="Machines & Capacity">
          {#snippet icon()}
            <svg
              class="h-4 w-4"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.75"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <rect width="20" height="8" x="2" y="3" rx="2" />
              <rect width="20" height="8" x="2" y="13" rx="2" />
              <line x1="6" x2="6.01" y1="7" y2="7" />
              <line x1="6" x2="6.01" y1="17" y2="17" />
            </svg>
          {/snippet}
        </SectionHeading>
        <a href="/machines" class={linkClass}>Machines</a>
      </div>

      {#if state.kind === "ready"}
        {@const capacity = state.briefing.capacity}
        {#if capacity.status === "error"}
          {@render inlineError(capacity.problem, "Retry loading machines and capacity")}
        {:else if capacity.data.totalWorkers === 0}
          <div class="mt-5 space-y-3">
            <p class="text-sm leading-relaxed text-fg-secondary">
              No machines paired yet. Pair a worker to start dispatching builds.
            </p>
            <a href="/machines" class={linkClass}>Pair a machine</a>
          </div>
        {:else}
          {@const cap = capacity.data}
          {@const badge = capacityStatusBadge(cap)}
          {@const constraint = capacityConstraintSummary(cap)}
          <div class="mt-5 space-y-3.5">
            <div class="flex items-start justify-between gap-2">
              <div class="min-w-0">
                <p
                  class="font-mono text-2xl font-semibold tracking-tight text-fg-primary
                         tabular-nums"
                >
                  {cap.onlineSlots}
                  <span class="text-fg-muted">/</span>
                  {cap.totalSlots}
                </p>
                <p class="mt-0.5 text-xs text-fg-muted">Ready concurrency slots</p>
              </div>
              <StatusBadge
                size="sm"
                live={false}
                tone={badge.tone}
                state={capacityBadgeState(badge)}
                label={badge.label}
              />
            </div>

            {#if constraint !== null}
              <p class="text-xs leading-relaxed text-status-warning-text">
                {constraint}
              </p>
            {/if}

            <dl
              class="grid grid-cols-5 divide-x divide-border-subtle rounded-control border
                     border-border-subtle bg-surface-subtle"
            >
              <div class="min-w-0 px-0.5 py-2 text-center sm:px-1">
                <dt
                  class="truncate font-mono text-[9px] tracking-normal text-fg-muted uppercase
                         sm:text-[10px] sm:tracking-wide"
                >
                  Online
                </dt>
                <dd
                  class={[
                    "mt-0.5 font-mono text-sm font-semibold tabular-nums",
                    cap.online > 0 ? "text-status-ok-text" : "text-fg-secondary",
                  ]}
                >
                  {cap.online}
                </dd>
              </div>
              <div class="min-w-0 px-0.5 py-2 text-center sm:px-1">
                <dt
                  class="truncate font-mono text-[9px] tracking-normal text-fg-muted uppercase
                         sm:text-[10px] sm:tracking-wide"
                >
                  Gated
                </dt>
                <dd
                  class={[
                    "mt-0.5 font-mono text-sm font-semibold tabular-nums",
                    cap.gated > 0 ? "text-status-warning-text" : "text-fg-secondary",
                  ]}
                >
                  {cap.gated}
                </dd>
              </div>
              <div class="min-w-0 px-0.5 py-2 text-center sm:px-1">
                <dt
                  class="truncate font-mono text-[9px] tracking-normal text-fg-muted uppercase
                         sm:text-[10px] sm:tracking-wide"
                >
                  Draining
                </dt>
                <dd
                  class={[
                    "mt-0.5 font-mono text-sm font-semibold tabular-nums",
                    cap.draining > 0 ? "text-status-warning-text" : "text-fg-secondary",
                  ]}
                >
                  {cap.draining}
                </dd>
              </div>
              <div class="min-w-0 px-0.5 py-2 text-center sm:px-1">
                <dt
                  class="truncate font-mono text-[9px] tracking-normal text-fg-muted uppercase
                         sm:text-[10px] sm:tracking-wide"
                >
                  Paused
                </dt>
                <dd
                  class={[
                    "mt-0.5 font-mono text-sm font-semibold tabular-nums",
                    cap.paused > 0 ? "text-status-warning-text" : "text-fg-secondary",
                  ]}
                >
                  {cap.paused}
                </dd>
              </div>
              <div class="min-w-0 px-0.5 py-2 text-center sm:px-1">
                <dt
                  class="truncate font-mono text-[9px] tracking-normal text-fg-muted uppercase
                         sm:text-[10px] sm:tracking-wide"
                >
                  Offline
                </dt>
                <dd
                  class={[
                    "mt-0.5 font-mono text-sm font-semibold tabular-nums",
                    cap.offline > 0 ? "text-status-error-text" : "text-fg-secondary",
                  ]}
                >
                  {cap.offline}
                </dd>
              </div>
            </dl>
          </div>
        {/if}
      {:else}
        {@render fallbackCopy()}
      {/if}
    </div>
  </SurfaceCard>

  <SurfaceCard padding="sm" class={[cardClass, "lg:col-span-2"].join(" ")}>
    <div>
      <div class="flex items-center justify-between gap-3">
        <SectionHeading title="Active & Queued Runs">
          {#snippet icon()}
            <svg
              class="h-4 w-4"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.75"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <polyline points="22 12 18 12 15 21 9 3 6 12 2 12" />
            </svg>
          {/snippet}
        </SectionHeading>
        <a href="/runs" class={linkClass}>All runs</a>
      </div>

      {#if state.kind === "ready"}
        {@const activeRuns = state.briefing.activeRuns}
        {#if activeRuns.status === "error"}
          {@render inlineError(activeRuns.problem, "Retry loading active runs")}
        {:else}
          {@const active = activeRuns.data}
          <div class="mt-3.5 flex flex-wrap items-center gap-1.5">
            <StatusBadge
              size="sm"
              live={false}
              tone={active.runningCount > 0 ? "info" : "neutral"}
              state="running"
              label={`${active.runningCount} running`}
            />
            <StatusBadge
              size="sm"
              live={false}
              tone={active.waitingCount > 0 ? "warning" : "neutral"}
              state="waiting"
              label={`${active.waitingCount} waiting`}
            />
            <StatusBadge
              size="sm"
              live={false}
              tone={active.pendingCount > 0 ? "warning" : "neutral"}
              state="pending"
              label={`${active.pendingCount} pending`}
            />
            <a
              href="/runs?state=held"
              class="inline-flex min-h-6 items-center rounded-full underline underline-offset-2
                     transition-colors hover:decoration-2"
            >
              <StatusBadge
                size="sm"
                live={false}
                tone={active.held.count > 0 ? "warning" : "neutral"}
                state="held"
                label={`${heldRunCountLabel(active.held)} held`}
              />
            </a>
          </div>

          {#if active.items.length === 0}
            <div class="mt-3.5 space-y-2">
              <p class="text-sm leading-relaxed text-fg-secondary">
                Queue is idle. No runs are currently running or waiting for a worker.
              </p>
              <a href="/runs" class={linkClass}>Inspect recent runs</a>
            </div>
          {:else}
            <ul class="mt-3.5 space-y-2">
              {#each active.items as run (run.id)}
                <li>
                  <a href={run.href} class={rowLinkClass}>
                    <div class="min-w-0 flex-1 space-y-0.5">
                      <p class={rowTitleClass} title={`${run.projectSlug} #${run.id}`}>
                        {run.projectSlug}
                        <span class="font-mono text-xs text-fg-muted">#{run.id}</span>
                      </p>
                      <p class="truncate font-mono text-xs text-fg-secondary">
                        {run.shortRef} · {shortSha(run.headSha)}
                      </p>
                    </div>
                    <div class="flex shrink-0 items-center gap-1.5">
                      <RunPriorityBadge {run} />
                      <StatusBadge
                        size="sm"
                        live={false}
                        tone={stateTone(run.state)}
                        state={run.state}
                        label={runStateLabel(run.state)}
                      />
                    </div>
                  </a>
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      {:else}
        {@render fallbackCopy()}
      {/if}
    </div>
  </SurfaceCard>

  <SurfaceCard padding="sm" class={[cardClass, "lg:col-span-2"].join(" ")}>
    <div>
      <div class="flex items-center justify-between gap-3">
        <SectionHeading title="Default-Branch Failures">
          {#snippet icon()}
            <svg
              class="h-4 w-4"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.75"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <circle cx="12" cy="12" r="10" />
              <line x1="12" x2="12" y1="8" y2="12" />
              <line x1="12" x2="12.01" y1="16" y2="16" />
            </svg>
          {/snippet}
        </SectionHeading>
        <a href="/projects" class={linkClass}>Projects</a>
      </div>

      {#if state.kind === "ready"}
        {@const branchFailures = state.briefing.defaultBranchFailures}
        {#if branchFailures.status === "error"}
          {@render inlineError(branchFailures.problem, "Retry loading default-branch failures")}
        {:else}
          {@const failures = branchFailures.data}
          {#if failures.totalProjects === 0}
            <div class="mt-5 space-y-3">
              <p class="text-sm leading-relaxed text-fg-secondary">
                No projects registered yet. Add a repository to track default-branch health.
              </p>
              <a href="/projects" class={linkClass}>Register a project</a>
            </div>
          {:else if failures.failureCount === 0 && failures.configSyncErrorCount === 0}
            <div class="mt-3.5 space-y-2.5">
              <StatusBadge
                size="sm"
                live={false}
                tone="ok"
                state="ok"
                label="All default branches green"
              />
              <p class="text-sm leading-relaxed text-fg-secondary">
                No recent failures on default branches across {failures.totalProjects}
                {failures.totalProjects === 1 ? "project" : "projects"}.
              </p>
            </div>
          {:else}
            <div class="mt-3.5 flex flex-wrap items-center gap-1.5">
              {#if failures.failureCount > 0}
                <StatusBadge
                  size="sm"
                  live={false}
                  tone="error"
                  state="failed"
                  label={failureBadgeLabel(failures.failureCount)}
                />
              {/if}
              {#if failures.configSyncErrorCount > 0}
                <StatusBadge
                  size="sm"
                  live={false}
                  tone="error"
                  state="error"
                  label={configSyncBadgeLabel(failures.configSyncErrorCount)}
                />
              {/if}
            </div>
            <ul class="mt-3.5 space-y-2">
              {#each failures.items as item (item.id)}
                <li>
                  <a href={item.href} class={rowLinkClass}>
                    <div class="min-w-0 flex-1 space-y-0.5">
                      <p class={rowTitleClass} title={`${item.projectSlug} #${item.id}`}>
                        {item.projectSlug}
                        <span class="font-mono text-xs text-fg-muted">#{item.id}</span>
                      </p>
                      <p class="truncate font-mono text-xs text-fg-secondary">
                        {item.branch} · {shortSha(item.headSha)}
                      </p>
                    </div>
                    <span class="shrink-0 font-mono text-[11px] text-fg-muted">
                      <RelativeTime iso={item.finishedAt ?? item.createdAt} />
                    </span>
                  </a>
                </li>
              {/each}
              {#each failures.configSyncErrors as item (item.projectId)}
                <li>
                  <a
                    href={item.href}
                    class="group flex flex-col gap-1 rounded-control border border-border-control
                           bg-surface-subtle px-3 py-2.5 transition-colors
                           hover:border-fg-secondary hover:bg-surface-elevated"
                  >
                    <div class="flex items-baseline justify-between gap-2">
                      <p class={rowTitleClass}>{item.projectSlug}</p>
                      {#if item.errorAt}
                        <span class="shrink-0 font-mono text-[11px] text-fg-muted">
                          <RelativeTime iso={item.errorAt} />
                        </span>
                      {/if}
                    </div>
                    <p title={item.error} class="truncate font-mono text-xs text-status-error-text">
                      {item.error}
                    </p>
                  </a>
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      {:else}
        {@render fallbackCopy()}
      {/if}
    </div>
  </SurfaceCard>

  <SurfaceCard padding="sm" class={[cardClass, "md:col-span-2 lg:col-span-3"].join(" ")}>
    <div>
      <SectionHeading title="Insights & Sentinel Alerts">
        {#snippet icon()}
          <svg
            class="h-4 w-4"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
          </svg>
        {/snippet}
      </SectionHeading>

      {#if state.kind === "ready"}
        {@const alerts = state.briefing.alerts}
        <div class="mt-5 grid grid-cols-1 gap-5 sm:grid-cols-2">
          <div class="space-y-3">
            <div class="flex items-center justify-between gap-2">
              <h3
                class="font-mono text-xs font-semibold tracking-wider text-fg-secondary uppercase"
              >
                Open Insights
              </h3>
              <a href={kindHref("insight")} class={linkClass}>All insights</a>
            </div>

            {#if alerts.insights.status === "error"}
              {@render inlineError(alerts.insights.problem, "Retry loading insights")}
            {:else}
              {@const insights = alerts.insights.data}
              <StatusBadge
                size="sm"
                live={false}
                tone={insights.openCount > 0 ? "info" : "neutral"}
                state={insights.openCount > 0 ? "suggested" : "done"}
                label={`${insights.openCount}${insights.hasMore ? "+" : ""} open`}
              />
              {#if insights.items.length === 0}
                <p class="text-sm leading-relaxed text-fg-secondary">
                  No open insights waiting for triage.
                </p>
              {:else}
                <ul class="space-y-2">
                  {#each insights.items as insight (insight.id)}
                    <li>
                      <a href={insight.href} class={rowLinkClass}>
                        <div class="min-w-0 flex-1 space-y-0.5">
                          <p class={rowTitleClass} title={insight.title}>
                            {insight.title}
                          </p>
                          <p class="truncate font-mono text-xs text-fg-muted">
                            {insight.projectSlug}
                          </p>
                        </div>
                        <StatusBadge
                          size="sm"
                          live={false}
                          tone={signalKindTone(insight.signalKind)}
                          label={signalKindLabel(insight.signalKind)}
                        />
                      </a>
                    </li>
                  {/each}
                </ul>
              {/if}
            {/if}
          </div>

          <div class="space-y-3">
            <div class="flex items-center justify-between gap-2">
              <h3
                class="font-mono text-xs font-semibold tracking-wider text-fg-secondary uppercase"
              >
                Sentinel Findings
              </h3>
              <a href={kindHref("finding")} class={linkClass}>All findings</a>
            </div>

            {#if alerts.findings.status === "error"}
              {@render inlineError(alerts.findings.problem, "Retry loading Sentinel findings")}
            {:else}
              {@const findings = alerts.findings.data}
              <StatusBadge
                size="sm"
                live={false}
                tone={findings.openCount > 0 ? "warning" : "ok"}
                state={findings.openCount > 0 ? "error" : "ok"}
                label={`${findings.openCount}${findings.hasMore ? "+" : ""} open`}
              />
              {#if findings.items.length === 0 && findings.openCount === 0}
                <p class="text-sm leading-relaxed text-fg-secondary">
                  No open Sentinel alerts across monitored services.
                </p>
              {:else if findings.items.length === 0}
                <p class="text-sm leading-relaxed text-fg-secondary">
                  {findings.openCount} waiting in the
                  <a href={kindHref("finding")} class={inlineLinkClass}>inbox</a>.
                </p>
              {:else}
                <ul class="space-y-2">
                  {#each findings.items as finding (finding.fingerprint)}
                    <li>
                      <a href={finding.href} class={rowLinkClass}>
                        <div class="min-w-0 flex-1 space-y-0.5">
                          <p class={rowTitleClass} title={finding.title}>
                            {finding.title}
                          </p>
                          <p class="truncate font-mono text-xs text-fg-muted">
                            {finding.subject}
                          </p>
                        </div>
                        {#if finding.grade}
                          <GradeLabel grade={finding.grade} />
                        {/if}
                      </a>
                    </li>
                  {/each}
                </ul>
              {/if}
            {/if}
          </div>
        </div>
      {:else}
        {@render fallbackCopy()}
      {/if}
    </div>
  </SurfaceCard>

  <SurfaceCard padding="sm" class={[cardClass, "md:col-span-2 lg:col-span-3"].join(" ")}>
    <div>
      <div class="flex items-center justify-between gap-3">
        <SectionHeading title="Upcoming Scheduled Windows">
          {#snippet icon()}
            <svg
              class="h-4 w-4"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.75"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <rect width="18" height="18" x="3" y="4" rx="2" ry="2" />
              <line x1="16" x2="16" y1="2" y2="6" />
              <line x1="8" x2="8" y1="2" y2="6" />
              <line x1="3" x2="21" y1="10" y2="10" />
            </svg>
          {/snippet}
        </SectionHeading>
        <a href="/schedule" class={linkClass}>Schedule</a>
      </div>

      {#if state.kind === "ready"}
        {@const scheduleSource = state.briefing.schedule}
        {#if scheduleSource.status === "error"}
          {@render inlineError(scheduleSource.problem, "Retry loading scheduled windows")}
        {:else}
          {@const schedule = scheduleSource.data}
          <div class="mt-3.5 flex flex-wrap items-center gap-1.5">
            <StatusBadge
              size="sm"
              live={false}
              tone={schedule.activeCount > 0 ? "info" : "neutral"}
              state="active"
              label={`${schedule.activeCount} active`}
            />
            <StatusBadge
              size="sm"
              live={false}
              tone="neutral"
              state="scheduled"
              label={`${schedule.scheduledCount} upcoming`}
            />
          </div>

          {#if schedule.items.length === 0}
            <div class="mt-3.5 space-y-2">
              <p class="text-sm leading-relaxed text-fg-secondary">
                No active or upcoming fuzzing or mutation windows scheduled.
              </p>
              <a href="/schedule" class={linkClass}>Book a window</a>
            </div>
          {:else}
            <ul class="mt-3.5 space-y-2">
              {#each schedule.items as slot (slot.publicId)}
                <li>
                  <a href={slot.href} class={rowLinkClass}>
                    <div class="min-w-0 flex-1 space-y-0.5">
                      <p class={rowTitleClass} title={slot.projectSlug}>
                        {slot.projectSlug}
                        <span class="font-mono text-xs text-fg-muted">
                          · {slot.kind} · {slot.capacityUnit}
                        </span>
                      </p>
                      <p class="truncate font-mono text-xs text-fg-secondary">
                        <RelativeTime iso={slot.startsAt} />
                      </p>
                    </div>
                    <StatusBadge
                      size="sm"
                      live={false}
                      tone={slotStatusTone(slot.status)}
                      state={slot.status === "active" ? "active" : "scheduled"}
                      label={slot.status === "active" ? "Active" : "Scheduled"}
                    />
                  </a>
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      {:else}
        {@render fallbackCopy()}
      {/if}
    </div>
  </SurfaceCard>
</section>
