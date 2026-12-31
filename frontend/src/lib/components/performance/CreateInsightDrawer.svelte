<script lang="ts">
  import { enhance, type SubmitFunction } from "$app/forms";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import FormField from "$lib/components/ui/FormField.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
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
  let metricSelectEl: HTMLSelectElement | undefined = $state();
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
    metricSelectEl?.focus();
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
    <p id={`error-${name}`} class="text-xs text-status-error-text">{fieldErrors[name]}</p>
  {/if}
{/snippet}

{#snippet issueLabel()}
  <span class="flex items-center justify-between">
    <span>GitHub issue</span>
    <span class="font-mono text-[11px] font-normal normal-case tracking-normal text-fg-muted">
      Optional
    </span>
  </span>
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
    <Button
      type="button"
      variant="plain"
      aria-label="Close drawer"
      disabled={submitting}
      onclick={() => dialog.close()}
      class="rounded-control p-1.5 text-fg-secondary transition-colors hover:bg-surface-elevated
             hover:text-fg-primary"
    >
      <svg class="h-4 w-4" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8">
        <path d="M3.5 3.5l9 9M12.5 3.5l-9 9" stroke-linecap="round" />
      </svg>
    </Button>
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
    <HiddenInput name="projectSlug" value={projectSlug} />

    {#if failure}
      <p
        bind:this={problemEl}
        tabindex="-1"
        role="alert"
        class="rounded-control border border-status-error-border bg-status-error-bg px-3 py-2
               text-xs text-status-error-text"
      >
        {failure.problem}
      </p>
    {/if}

    <fieldset disabled={submitting} class="min-w-0 space-y-4">
      <FormField for="insight-metric" label="Metric">
        <SelectInput
          bind:element={metricSelectEl}
          id="insight-metric"
          {...fieldAttributes("metric")}
          bind:value={metric}
        >
          {#each metricOptions as m (m)}
            <option value={m}>{metricLabel(m)}</option>
          {/each}
        </SelectInput>
        {@render fieldError("metric")}
      </FormField>

      <FormField for="insight-scope" label="Scope">
        <SelectInput
          id="insight-scope"
          {...fieldAttributes("scope")}
          bind:value={scope}
          disabled={scopeOptions.length === 0}
        >
          {#if scopeOptions.length === 0}
            <option value="">No compatible targets available</option>
          {:else}
            {#each scopeOptions as option (option.value)}
              <option value={option.value}>{option.label}</option>
            {/each}
          {/if}
        </SelectInput>
        {#if scopeOptions.length === 0}
          <AlertBanner tone="warning" class="px-3 py-2 text-xs">
            This metric requires an enrolled machine. Enroll a worker on
            <a href="/machines" class="font-mono underline underline-offset-2 hover:text-fg-primary"
              >/machines</a
            >
            first.
          </AlertBanner>
        {/if}
        {@render fieldError("scope")}
      </FormField>

      <FormField for="insight-title" label="Title">
        <TextInput
          id="insight-title"
          {...fieldAttributes("title")}
          bind:value={title}
          type="text"
          required
          maxlength={200}
          placeholder="Reduce workerImage build time"
        />
        {@render fieldError("title")}
      </FormField>

      <FormField for="insight-action" label="Planned action">
        <TextareaInput
          id="insight-action"
          {...fieldAttributes("action")}
          bind:value={action}
          rows={3}
          required
          maxlength={1024}
          placeholder="Enable Nix store layer caching for workerImage derivation"
          class="resize-none"
        />
        {@render fieldError("action")}
      </FormField>

      <FormField for="insight-issue" label={issueLabel}>
        <TextInput
          id="insight-issue"
          {...fieldAttributes("githubIssueNumber")}
          type="text"
          inputmode="numeric"
          mono
          size="sm"
          placeholder="#142"
        />
        {@render fieldError("githubIssueNumber")}
      </FormField>

      <div class="pt-1">
        <Button
          type="button"
          variant="plain"
          aria-expanded={showAdvanced}
          onclick={() => {
            showAdvanced = !showAdvanced;
          }}
          class="flex w-full items-center justify-between gap-2 rounded-control border
                 border-border-control bg-surface-elevated px-3 py-2.5 text-left text-xs
                 text-fg-secondary transition-colors hover:border-fg-secondary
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
        </Button>

        <div
          class:hidden={!showAdvanced}
          class="mt-3 grid grid-cols-2 gap-3 rounded-control border border-border-subtle
                 bg-surface-elevated/60 p-3"
        >
          <FormField for="insight-baseline-days" label="Baseline days" density="sm">
            <TextInput
              id="insight-baseline-days"
              {...fieldAttributes("baselineDays")}
              type="number"
              size="sm"
              mono
              min={1}
              max={365}
              bind:value={baselineDays}
            />
            {@render fieldError("baselineDays")}
          </FormField>

          <FormField for="insight-threshold-pct" label="Threshold (%)" density="sm">
            <TextInput
              id="insight-threshold-pct"
              {...fieldAttributes("thresholdPercent")}
              type="number"
              size="sm"
              mono
              min={0.1}
              max={100}
              step="any"
              bind:value={thresholdPercent}
            />
            {@render fieldError("thresholdPercent")}
          </FormField>

          <FormField for="insight-reflect-days" label="Reflect window (d)" density="sm">
            <TextInput
              id="insight-reflect-days"
              {...fieldAttributes("reflectWindowDays")}
              type="number"
              size="sm"
              mono
              min={1}
              max={365}
              bind:value={reflectWindowDays}
            />
            {@render fieldError("reflectWindowDays")}
          </FormField>

          <FormField for="insight-reflect-runs" label="Min runs" density="sm">
            <TextInput
              id="insight-reflect-runs"
              {...fieldAttributes("reflectMinRuns")}
              type="number"
              size="sm"
              mono
              min={1}
              max={100000}
              bind:value={reflectMinRuns}
            />
            {@render fieldError("reflectMinRuns")}
          </FormField>
        </div>
      </div>
    </fieldset>
  </form>

  <div
    class="flex items-center justify-end gap-3 border-t border-border-subtle bg-surface px-6
           py-4"
  >
    <Button
      type="button"
      variant="secondary"
      size="sm"
      disabled={submitting}
      onclick={() => dialog.close()}
    >
      Cancel
    </Button>
    <Button
      type="submit"
      variant="primary"
      size="sm"
      form="create-insight-form"
      disabled={submitting || scopeOptions.length === 0}
    >
      {submitting ? "Creating..." : "Create insight"}
    </Button>
  </div>
</dialog>
