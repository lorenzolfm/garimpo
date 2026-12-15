<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    ALL_INSIGHT_METRICS,
    buildScopeOptions,
    isInsightMetricName,
    metricLabel,
    type InsightMetricName,
  } from "$lib/performance";
  import type {
    CreateInsightFieldErrors,
    CreateInsightFormValues,
  } from "../../../routes/performance/+page.server";
  import { tick } from "svelte";

  type Props = {
    open: boolean;
    projectSlug: string;
    checkNames: readonly string[];
    machineNames: readonly string[];
    initialMetric: InsightMetricName;
    initialScope: string;
    initialValues?: CreateInsightFormValues | null;
    fieldErrors?: CreateInsightFieldErrors;
    problem?: string | null;
    onclose: () => void;
    oncreated: () => void;
  };

  let {
    open,
    projectSlug,
    checkNames,
    machineNames,
    initialMetric,
    initialScope,
    initialValues = null,
    fieldErrors = {},
    problem = null,
    onclose,
    oncreated,
  }: Props = $props();

  let metric = $state<InsightMetricName>("job_duration_p95");
  let scope = $state("project");
  let title = $state("");
  let action = $state("");
  let githubIssueNumber = $state("");
  let baselineDays = $state("30");
  let thresholdPercent = $state("10");
  let reflectWindowDays = $state("7");
  let reflectMinRuns = $state("50");
  let showAdvanced = $state(false);
  let submitting = $state(false);

  let metricSelectEl = $state<HTMLSelectElement | null>(null);
  let wasOpen = false;

  const scopeOptions = $derived(buildScopeOptions(metric, projectSlug, checkNames, machineNames));

  const hasAdvancedErrors = $derived(
    Boolean(
      fieldErrors.baselineDays ||
      fieldErrors.thresholdPercent ||
      fieldErrors.reflectWindowDays ||
      fieldErrors.reflectMinRuns,
    ),
  );

  $effect(() => {
    if (open && !wasOpen) {
      wasOpen = true;
      if (initialValues) {
        metric = isInsightMetricName(initialValues.metric) ? initialValues.metric : initialMetric;
        scope = initialValues.scope || initialScope;
        title = initialValues.title;
        action = initialValues.action;
        githubIssueNumber = initialValues.githubIssueNumber;
        baselineDays = initialValues.baselineDays || "30";
        thresholdPercent = initialValues.thresholdPercent || "10";
        reflectWindowDays = initialValues.reflectWindowDays || "7";
        reflectMinRuns = initialValues.reflectMinRuns || "50";
        showAdvanced = hasAdvancedErrors;
      } else {
        metric = initialMetric;
        scope = initialScope;
        title = "";
        action = "";
        githubIssueNumber = "";
        baselineDays = "30";
        thresholdPercent = "10";
        reflectWindowDays = "7";
        reflectMinRuns = "50";
        showAdvanced = false;
      }
      void tick().then(() => {
        metricSelectEl?.focus();
      });
    } else if (!open && wasOpen) {
      wasOpen = false;
    }
  });

  $effect(() => {
    if (hasAdvancedErrors) {
      showAdvanced = true;
    }
  });

  $effect(() => {
    const options = scopeOptions;
    if (options.length === 0) {
      scope = "";
    } else if (!options.some((opt) => opt.value === scope)) {
      scope = options[0].value;
    }
  });

  function handleWindowKeydown(event: KeyboardEvent): void {
    if (open && event.key === "Escape") {
      event.preventDefault();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#if open}
  <div
    class="fixed inset-0 top-16 z-30 bg-canvas/60 backdrop-blur-[1px]"
    aria-hidden="true"
    onclick={onclose}
  ></div>

  <div
    role="dialog"
    aria-modal="true"
    aria-labelledby="create-insight-drawer-title"
    class="fixed top-16 right-0 bottom-0 z-40 flex w-[420px] max-w-full flex-col border-l
           border-border-default bg-surface shadow-2xl"
  >
    <div class="flex items-start justify-between gap-4 border-b border-border-subtle px-6 py-5">
      <div class="space-y-1">
        <h2 id="create-insight-drawer-title" class="text-lg font-semibold text-fg-primary">
          New tracked insight
        </h2>
        <p class="text-xs text-fg-secondary">
          Baseline is measured automatically from the past {baselineDays || "30"} days.
        </p>
      </div>
      <button
        type="button"
        aria-label="Close drawer"
        onclick={onclose}
        class="rounded-control p-1.5 text-fg-secondary transition-colors hover:bg-surface-elevated
               hover:text-fg-primary"
      >
        <svg
          class="h-4 w-4"
          viewBox="0 0 16 16"
          fill="none"
          stroke="currentColor"
          stroke-width="1.8"
        >
          <path d="M3.5 3.5l9 9M12.5 3.5l-9 9" stroke-linecap="round" />
        </svg>
      </button>
    </div>

    <form
      id="create-insight-form"
      method="POST"
      action="?/createInsight"
      use:enhance={() => {
        submitting = true;
        return async ({ result, update }) => {
          submitting = false;
          await update({ reset: false });
          if (result.type === "success") {
            oncreated();
          }
        };
      }}
      class="flex-1 space-y-4 overflow-y-auto px-6 py-5"
    >
      <input type="hidden" name="projectSlug" value={projectSlug} />

      {#if problem}
        <p
          role="alert"
          class="rounded-control border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs
                 text-rose-300"
        >
          {problem}
        </p>
      {/if}

      <div class="space-y-1.5">
        <label
          for="insight-metric"
          class="block font-mono text-[11px] uppercase tracking-wider text-fg-muted"
        >
          Metric
        </label>
        <select
          bind:this={metricSelectEl}
          id="insight-metric"
          name="metric"
          bind:value={metric}
          class="w-full rounded-control border border-border-default bg-canvas px-3 py-2 text-sm
                 text-fg-primary focus:border-accent focus:outline-none"
        >
          {#each ALL_INSIGHT_METRICS as m (m)}
            <option value={m}>{metricLabel(m)}</option>
          {/each}
        </select>
        {#if fieldErrors.metric}
          <p class="text-xs text-rose-300">{fieldErrors.metric}</p>
        {/if}
      </div>

      <div class="space-y-1.5">
        <label
          for="insight-scope"
          class="block font-mono text-[11px] uppercase tracking-wider text-fg-muted"
        >
          Scope
        </label>
        <select
          id="insight-scope"
          name="scope"
          bind:value={scope}
          disabled={scopeOptions.length === 0}
          class="w-full rounded-control border border-border-default bg-canvas px-3 py-2 font-mono
                 text-xs text-fg-primary focus:border-accent focus:outline-none disabled:opacity-50"
        >
          {#if scopeOptions.length === 0}
            <option value="">No compatible targets available</option>
          {:else}
            {#each scopeOptions as option (option.value)}
              <option value={option.value}>{option.label}</option>
            {/each}
          {/if}
        </select>
        {#if scopeOptions.length === 0}
          <p class="text-xs text-amber-300">
            This metric requires an enrolled machine. Enroll a worker on /machines first.
          </p>
        {/if}
        {#if fieldErrors.scope}
          <p class="text-xs text-rose-300">{fieldErrors.scope}</p>
        {/if}
      </div>

      <div class="space-y-1.5">
        <label
          for="insight-title"
          class="block font-mono text-[11px] uppercase tracking-wider text-fg-muted"
        >
          Title
        </label>
        <input
          id="insight-title"
          name="title"
          type="text"
          required
          maxlength={200}
          bind:value={title}
          placeholder="Reduce workerImage build time"
          class="w-full rounded-control border border-border-default bg-canvas px-3 py-2 text-sm
                 text-fg-primary placeholder:text-fg-muted focus:border-accent focus:outline-none"
        />
        {#if fieldErrors.title}
          <p class="text-xs text-rose-300">{fieldErrors.title}</p>
        {/if}
      </div>

      <div class="space-y-1.5">
        <label
          for="insight-action"
          class="block font-mono text-[11px] uppercase tracking-wider text-fg-muted"
        >
          Planned action
        </label>
        <textarea
          id="insight-action"
          name="action"
          rows={3}
          required
          maxlength={1024}
          bind:value={action}
          placeholder="Enable Nix store layer caching for workerImage derivation"
          class="w-full resize-none rounded-control border border-border-default bg-canvas px-3
                 py-2 text-sm text-fg-primary placeholder:text-fg-muted focus:border-accent
                 focus:outline-none"
        ></textarea>
        {#if fieldErrors.action}
          <p class="text-xs text-rose-300">{fieldErrors.action}</p>
        {/if}
      </div>

      <div class="space-y-1.5">
        <div class="flex items-center justify-between">
          <label
            for="insight-issue"
            class="block font-mono text-[11px] uppercase tracking-wider text-fg-muted"
          >
            GitHub issue
          </label>
          <span class="font-mono text-[11px] text-fg-muted">Optional</span>
        </div>
        <input
          id="insight-issue"
          name="githubIssueNumber"
          type="text"
          inputmode="numeric"
          bind:value={githubIssueNumber}
          placeholder="#142"
          class="w-full rounded-control border border-border-default bg-canvas px-3 py-2 font-mono
                 text-xs text-fg-primary placeholder:text-fg-muted focus:border-accent
                 focus:outline-none"
        />
        {#if fieldErrors.githubIssueNumber}
          <p class="text-xs text-rose-300">{fieldErrors.githubIssueNumber}</p>
        {/if}
      </div>

      <div class="pt-1">
        <button
          type="button"
          aria-expanded={showAdvanced}
          onclick={() => {
            showAdvanced = !showAdvanced;
          }}
          class="flex w-full items-center justify-between gap-2 rounded-control border
                 border-border-default bg-surface-elevated px-3 py-2.5 text-left text-xs
                 text-fg-secondary transition-colors hover:border-border-strong
                 hover:text-fg-primary"
        >
          <span>
            Evaluation settings ({baselineDays || "30"}d baseline, {thresholdPercent || "10"}%
            threshold, {reflectWindowDays || "7"}d / {reflectMinRuns || "50"} runs)
          </span>
          <svg
            class={`h-4 w-4 shrink-0 transition-transform ${showAdvanced ? "rotate-90" : ""}`}
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
          >
            <path d="M6 3.5L10.5 8 6 12.5" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </button>

        <div
          class:hidden={!showAdvanced}
          class="mt-3 grid grid-cols-2 gap-3 rounded-control border border-border-subtle
                 bg-surface-elevated/60 p-3"
        >
          <div class="space-y-1">
            <label
              for="insight-baseline-days"
              class="block font-mono text-[10px] uppercase tracking-wider text-fg-muted"
            >
              Baseline days
            </label>
            <input
              id="insight-baseline-days"
              name="baselineDays"
              type="number"
              min={1}
              max={365}
              bind:value={baselineDays}
              class="w-full rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                     font-mono text-xs text-fg-primary focus:border-accent focus:outline-none"
            />
            {#if fieldErrors.baselineDays}
              <p class="text-[11px] text-rose-300">{fieldErrors.baselineDays}</p>
            {/if}
          </div>

          <div class="space-y-1">
            <label
              for="insight-threshold-pct"
              class="block font-mono text-[10px] uppercase tracking-wider text-fg-muted"
            >
              Threshold (%)
            </label>
            <input
              id="insight-threshold-pct"
              name="thresholdPercent"
              type="number"
              min={0.1}
              max={100}
              step="any"
              bind:value={thresholdPercent}
              class="w-full rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                     font-mono text-xs text-fg-primary focus:border-accent focus:outline-none"
            />
            {#if fieldErrors.thresholdPercent}
              <p class="text-[11px] text-rose-300">{fieldErrors.thresholdPercent}</p>
            {/if}
          </div>

          <div class="space-y-1">
            <label
              for="insight-reflect-days"
              class="block font-mono text-[10px] uppercase tracking-wider text-fg-muted"
            >
              Reflect window (d)
            </label>
            <input
              id="insight-reflect-days"
              name="reflectWindowDays"
              type="number"
              min={1}
              max={365}
              bind:value={reflectWindowDays}
              class="w-full rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                     font-mono text-xs text-fg-primary focus:border-accent focus:outline-none"
            />
            {#if fieldErrors.reflectWindowDays}
              <p class="text-[11px] text-rose-300">{fieldErrors.reflectWindowDays}</p>
            {/if}
          </div>

          <div class="space-y-1">
            <label
              for="insight-reflect-runs"
              class="block font-mono text-[10px] uppercase tracking-wider text-fg-muted"
            >
              Min runs
            </label>
            <input
              id="insight-reflect-runs"
              name="reflectMinRuns"
              type="number"
              min={1}
              max={100000}
              bind:value={reflectMinRuns}
              class="w-full rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                     font-mono text-xs text-fg-primary focus:border-accent focus:outline-none"
            />
            {#if fieldErrors.reflectMinRuns}
              <p class="text-[11px] text-rose-300">{fieldErrors.reflectMinRuns}</p>
            {/if}
          </div>
        </div>
      </div>
    </form>

    <div
      class="flex items-center justify-end gap-3 border-t border-border-subtle bg-surface px-6
             py-4"
    >
      <button
        type="button"
        onclick={onclose}
        class="rounded-control border border-border-default bg-surface-elevated px-4 py-2 text-xs
               font-medium text-fg-primary transition-colors hover:border-border-strong"
      >
        Cancel
      </button>
      <button
        type="submit"
        form="create-insight-form"
        disabled={submitting || scopeOptions.length === 0}
        class="rounded-control bg-accent px-4 py-2 text-xs font-semibold text-canvas
               transition-colors hover:bg-accent-hover disabled:cursor-not-allowed
               disabled:opacity-50"
      >
        {submitting ? "Creating..." : "Create insight"}
      </button>
    </div>
  </div>
{/if}
