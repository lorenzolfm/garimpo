<script lang="ts">
  import { enhance, type SubmitFunction } from "$app/forms";
  import {
    ALL_INSIGHT_METRICS,
    buildScopeOptions,
    metricLabel,
    type CreateInsightFailure,
    type InsightMetricName,
  } from "$lib/performance";
  import { flushSync, onMount, tick, untrack } from "svelte";

  type Props = {
    projectSlug: string;
    checkNames: readonly string[];
    machineNames: readonly string[];
    initialMetric: InsightMetricName;
    initialScope: string;
    allowedMetrics?: readonly InsightMetricName[];
    initialTitle?: string;
    initialAction?: string;
    formAction?: string;
    onclose: () => void;
  };

  let {
    projectSlug,
    checkNames,
    machineNames,
    initialMetric,
    initialScope,
    allowedMetrics = ALL_INSIGHT_METRICS,
    initialTitle = "",
    initialAction = "",
    formAction = "?/createInsight",
    onclose,
  }: Props = $props();

  let dialog: HTMLDialogElement;
  let metricSelectEl: HTMLSelectElement;
  let problemEl: HTMLParagraphElement | undefined = $state();
  let metric = $state(untrack(() => initialMetric));
  let scope = $state(untrack(() => initialScope));
  let title = $state(untrack(() => initialTitle));
  let action = $state(untrack(() => initialAction));
  let baselineDays = $state<number | undefined>(30);
  let thresholdPercent = $state<number | undefined>(10);
  let reflectWindowDays = $state<number | undefined>(7);
  let reflectMinRuns = $state<number | undefined>(50);
  let showAdvanced = $state(false);
  let submitting = $state(false);
  let failure = $state<CreateInsightFailure>();
  const fieldErrors = $derived(failure?.fieldErrors ?? {});
  const metricOptions = $derived.by(() => {
    if (allowedMetrics.length === 0) {
      throw new Error("Invariant violation: allowedMetrics must be non-empty");
    }
    if (!allowedMetrics.includes(initialMetric)) {
      throw new Error(
        `Invariant violation: initialMetric ${initialMetric} is not in allowedMetrics`,
      );
    }
    return allowedMetrics;
  });
  const scopeOptions = $derived(buildScopeOptions(metric, projectSlug, checkNames, machineNames));

  type FieldName = keyof CreateInsightFailure["fieldErrors"];

  function fieldAttributes(name: FieldName) {
    return {
      name,
      "aria-invalid": Boolean(fieldErrors[name]),
      "aria-describedby": fieldErrors[name] ? `error-${name}` : undefined,
    };
  }

  let previouslyFocused: HTMLElement | null = null;
  let focusRestored = false;

  function restoreFocus(): void {
    if (focusRestored) return;
    focusRestored = true;
    if (previouslyFocused?.isConnected) {
      previouslyFocused.focus();
    }
  }

  function handleDialogClose(): void {
    restoreFocus();
    onclose();
  }

  onMount(() => {
    previouslyFocused =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    focusRestored = false;
    const element = dialog;
    element.showModal();
    metricSelectEl.focus();
    return () => {
      if (element.open) {
        element.close();
      }
      restoreFocus();
    };
  });

  $effect(() => {
    if (!scopeOptions.some((option) => option.value === scope)) {
      scope = scopeOptions[0]?.value ?? "";
    }
  });

  const submit: SubmitFunction<{ created: unknown }, CreateInsightFailure> = ({ cancel }) => {
    if (submitting || scopeOptions.length === 0) {
      cancel();
      return;
    }
    submitting = true;
    failure = undefined;
    return async ({ result, update, formElement }) => {
      if (!formElement.isConnected) return;
      try {
        if (result.type === "failure") {
          failure = result.data ?? { fieldErrors: {}, problem: "Unable to create insight." };
          const errors = failure.fieldErrors;
          if (
            errors.baselineDays ||
            errors.thresholdPercent ||
            errors.reflectWindowDays ||
            errors.reflectMinRuns
          ) {
            showAdvanced = true;
          }
          await tick();
          problemEl?.focus();
          return;
        }
        await update({ reset: false, navigate: false });
        if (result.type === "success" && formElement.isConnected) dialog.close();
      } finally {
        submitting = false;
      }
    };
  };
</script>

{#snippet fieldError(name: FieldName)}
  {#if fieldErrors[name]}
    <p id={`error-${name}`} class="text-xs text-rose-300">{fieldErrors[name]}</p>
  {/if}
{/snippet}

<dialog
  bind:this={dialog}
  closedby={submitting ? "none" : "any"}
  oncancel={(event) => {
    if (submitting) event.preventDefault();
  }}
  onclose={handleDialogClose}
  aria-labelledby="create-insight-drawer-title"
  class="fixed inset-y-0 right-0 left-auto m-0 h-dvh max-h-full w-[420px] max-w-full flex-col
         border-l border-border-default bg-surface shadow-2xl open:flex backdrop:bg-canvas/60
         backdrop:backdrop-blur-[1px]"
>
  <div class="flex items-start justify-between gap-4 border-b border-border-subtle px-6 py-5">
    <div class="space-y-1">
      <h2 id="create-insight-drawer-title" class="text-lg font-semibold text-fg-primary">
        New tracked insight
      </h2>
      <p class="text-xs text-fg-secondary">
        Baseline is measured automatically from the past {baselineDays ?? 30} days.
      </p>
    </div>
    <button
      type="button"
      aria-label="Close drawer"
      disabled={submitting}
      onclick={() => dialog.close()}
      class="rounded-control p-1.5 text-fg-secondary transition-colors hover:bg-surface-elevated
               hover:text-fg-primary"
    >
      <svg class="h-4 w-4" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8">
        <path d="M3.5 3.5l9 9M12.5 3.5l-9 9" stroke-linecap="round" />
      </svg>
    </button>
  </div>

  <form
    id="create-insight-form"
    method="POST"
    action={formAction}
    use:enhance={submit}
    oninvalidcapture={(event) => {
      if (event.target instanceof HTMLInputElement && event.target.type === "number") {
        flushSync(() => (showAdvanced = true));
      }
    }}
    class="flex-1 space-y-4 overflow-y-auto px-6 py-5"
  >
    <input type="hidden" name="projectSlug" value={projectSlug} />

    {#if failure}
      <p
        bind:this={problemEl}
        tabindex="-1"
        role="alert"
        class="rounded-control border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs
                 text-rose-300"
      >
        {failure.problem}
      </p>
    {/if}

    <fieldset disabled={submitting} class="min-w-0 space-y-4">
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
          {...fieldAttributes("metric")}
          bind:value={metric}
          class="w-full rounded-control border border-border-default bg-canvas px-3 py-2 text-sm
                 text-fg-primary focus:border-accent"
        >
          {#each metricOptions as m (m)}
            <option value={m}>{metricLabel(m)}</option>
          {/each}
        </select>
        {@render fieldError("metric")}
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
          {...fieldAttributes("scope")}
          bind:value={scope}
          disabled={scopeOptions.length === 0}
          class="w-full rounded-control border border-border-default bg-canvas px-3 py-2 font-mono
                 text-xs text-fg-primary focus:border-accent disabled:opacity-50"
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
        {@render fieldError("scope")}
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
          {...fieldAttributes("title")}
          bind:value={title}
          type="text"
          required
          maxlength={200}
          placeholder="Reduce workerImage build time"
          class="w-full rounded-control border border-border-default bg-canvas px-3 py-2 text-sm
                 text-fg-primary placeholder:text-fg-muted focus:border-accent"
        />
        {@render fieldError("title")}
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
          {...fieldAttributes("action")}
          bind:value={action}
          rows={3}
          required
          maxlength={1024}
          placeholder="Enable Nix store layer caching for workerImage derivation"
          class="w-full resize-none rounded-control border border-border-default bg-canvas px-3
                 py-2 text-sm text-fg-primary placeholder:text-fg-muted focus:border-accent"
        ></textarea>
        {@render fieldError("action")}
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
          {...fieldAttributes("githubIssueNumber")}
          type="text"
          inputmode="numeric"
          placeholder="#142"
          class="w-full rounded-control border border-border-default bg-canvas px-3 py-2 font-mono
                 text-xs text-fg-primary placeholder:text-fg-muted focus:border-accent"
        />
        {@render fieldError("githubIssueNumber")}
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
            Evaluation settings ({baselineDays ?? 30}d baseline, {thresholdPercent ?? 10}%
            threshold, {reflectWindowDays ?? 7}d / {reflectMinRuns ?? 50} runs)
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
              {...fieldAttributes("baselineDays")}
              type="number"
              min={1}
              max={365}
              bind:value={baselineDays}
              class="w-full rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                     font-mono text-xs text-fg-primary focus:border-accent"
            />
            {@render fieldError("baselineDays")}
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
              {...fieldAttributes("thresholdPercent")}
              type="number"
              min={0.1}
              max={100}
              step="any"
              bind:value={thresholdPercent}
              class="w-full rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                     font-mono text-xs text-fg-primary focus:border-accent"
            />
            {@render fieldError("thresholdPercent")}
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
              {...fieldAttributes("reflectWindowDays")}
              type="number"
              min={1}
              max={365}
              bind:value={reflectWindowDays}
              class="w-full rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                     font-mono text-xs text-fg-primary focus:border-accent"
            />
            {@render fieldError("reflectWindowDays")}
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
              {...fieldAttributes("reflectMinRuns")}
              type="number"
              min={1}
              max={100000}
              bind:value={reflectMinRuns}
              class="w-full rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                     font-mono text-xs text-fg-primary focus:border-accent"
            />
            {@render fieldError("reflectMinRuns")}
          </div>
        </div>
      </div>
    </fieldset>
  </form>

  <div
    class="flex items-center justify-end gap-3 border-t border-border-subtle bg-surface px-6
             py-4"
  >
    <button
      type="button"
      disabled={submitting}
      onclick={() => dialog.close()}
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
</dialog>
