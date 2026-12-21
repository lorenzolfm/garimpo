<script lang="ts">
  import { enhance } from "$app/forms";
  import { untrack } from "svelte";
  import {
    AlertBanner,
    Button,
    CheckboxInput,
    HiddenInput,
    SelectInput,
    TextInput,
  } from "$lib/components/ui";
  import { trapDialogTabKey } from "$lib/focus-trap";
  import {
    defaultDispatchInputValues,
    formatDispatchInputLabel,
    mergeDispatchInputValues,
    pruneUnsetDispatchInputFormData,
    type DispatchInputSpecView,
  } from "$lib/runs";

  export interface DispatchRunProject {
    id: string;
    slug: string;
    repository: string;
    defaultBranch: string;
    dispatchInputs: readonly DispatchInputSpecView[];
  }

  interface Props {
    open: boolean;
    project: DispatchRunProject | null;
    initialBranch: string;
    initialSha: string;
    initialInputs?: Record<string, string> | null;
    errorMessage?: string | null;
    submitting?: boolean;
    onSubmitStart: () => boolean;
    onSubmitEnd: () => void;
    onClose: () => void;
  }

  let {
    open,
    project,
    initialBranch,
    initialSha,
    initialInputs = null,
    errorMessage = null,
    submitting = false,
    onSubmitStart,
    onSubmitEnd,
    onClose,
  }: Props = $props();

  const uid = $props.id();
  const titleId = `${uid}-title`;
  const subtitleId = `${uid}-subtitle`;
  const branchId = `${uid}-branch`;
  const shaId = `${uid}-sha`;

  let branch = $state(untrack(() => initialBranch || project?.defaultBranch || ""));
  let sha = $state(untrack(() => initialSha || ""));
  let specs = $state<DispatchInputSpecView[]>(
    untrack(() => (project ? [...project.dispatchInputs] : [])),
  );
  let values = $state<Record<string, string>>(
    untrack(() => {
      const baseSpecs = project ? project.dispatchInputs : [];
      const defaults = defaultDispatchInputValues(baseSpecs);
      return initialInputs ? { ...defaults, ...initialInputs } : defaults;
    }),
  );
  let loadingInputs = $state(false);
  let loadError = $state<string | null>(null);
  let dialogEl = $state<HTMLDivElement | null>(null);
  let wasOpen = false;
  let previouslyFocused: HTMLElement | null = null;
  let fetchEpoch = 0;

  $effect(() => {
    if (open && project && !wasOpen) {
      branch = initialBranch || project.defaultBranch;
      sha = initialSha || "";
      specs = [...project.dispatchInputs];
      const defaults = defaultDispatchInputValues(specs);
      values = initialInputs ? { ...defaults, ...initialInputs } : defaults;
      loadError = null;
      loadingInputs = false;
      if (branch.trim().length > 0 && branch.trim() !== project.defaultBranch) {
        void reloadInputsForBranch(branch, initialInputs);
      }
      if (typeof document !== "undefined") {
        previouslyFocused =
          document.activeElement instanceof HTMLElement ? document.activeElement : null;
        queueMicrotask(() => {
          dialogEl?.focus();
        });
      }
    } else if (!open && wasOpen) {
      fetchEpoch += 1;
      loadingInputs = false;
      loadError = null;
      if (previouslyFocused && previouslyFocused.isConnected) {
        previouslyFocused.focus();
      }
      previouslyFocused = null;
    }
    wasOpen = open;
  });

  async function reloadInputsForBranch(
    nextBranch: string,
    overrideValues?: Record<string, string> | null,
  ) {
    if (!project) {
      return;
    }
    const trimmed = nextBranch.trim();
    if (trimmed.length === 0) {
      return;
    }
    const epoch = ++fetchEpoch;
    loadingInputs = true;
    loadError = null;
    try {
      const projectId = encodeURIComponent(project.id);
      const branchParam = encodeURIComponent(trimmed);
      const url = `/api/projects/${projectId}/dispatch-inputs?branch=${branchParam}`;
      const response = await fetch(url);
      const body = (await response.json()) as {
        inputs?: DispatchInputSpecView[];
        problem?: string;
        error?: string;
      };
      if (epoch !== fetchEpoch) {
        return;
      }
      if (!response.ok) {
        loadError = body.problem ?? body.error ?? "Could not load dispatch inputs for this branch.";
        return;
      }
      const nextSpecs = body.inputs ?? [];
      const priorSpecs = specs;
      const priorValues = values;
      specs = nextSpecs;
      values = mergeDispatchInputValues(priorSpecs, priorValues, nextSpecs, overrideValues);
    } catch {
      if (epoch === fetchEpoch) {
        loadError = "Could not load dispatch inputs for this branch.";
      }
    } finally {
      if (epoch === fetchEpoch) {
        loadingInputs = false;
      }
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (!open) {
      return;
    }
    if (event.key === "Escape" && !submitting) {
      event.preventDefault();
      onClose();
      return;
    }
    trapDialogTabKey(event, dialogEl);
  }

  function parseNumericInput(raw: string | undefined): number | undefined {
    if (raw === undefined || raw.trim() === "") {
      return undefined;
    }
    const parsed = Number(raw);
    return Number.isFinite(parsed) ? parsed : undefined;
  }

  function handleBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget && !submitting) {
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open && project}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-surface-overlay p-4
           backdrop-blur-xs"
    role="presentation"
    onclick={handleBackdropClick}
  >
    <div
      bind:this={dialogEl}
      role="dialog"
      aria-modal="true"
      aria-labelledby={titleId}
      aria-describedby={subtitleId}
      tabindex="-1"
      class="surface-card w-full max-w-[480px] overflow-hidden rounded-card border
             border-border-default shadow-2xl"
    >
      <div class="flex items-start justify-between gap-4 px-6 pt-5 pb-4">
        <div class="min-w-0">
          <h2 id={titleId} class="text-base font-semibold tracking-tight text-fg-primary">
            Run {project.slug}
          </h2>
          <p id={subtitleId} class="mt-1 font-mono text-xs text-fg-secondary">
            {project.repository} · Inputs from ci.toml
          </p>
        </div>
        <Button
          variant="secondary"
          size="sm"
          aria-label="Close modal"
          disabled={submitting}
          onclick={onClose}
        >
          <span aria-hidden="true" class="text-base leading-none">×</span>
        </Button>
      </div>

      <form
        method="POST"
        action="?/run"
        use:enhance={({ formData, cancel }) => {
          if (!onSubmitStart()) {
            cancel();
            return;
          }
          pruneUnsetDispatchInputFormData(formData, specs);
          return async ({ update }) => {
            try {
              await update({ navigate: false });
            } finally {
              onSubmitEnd();
            }
          };
        }}
      >
        <HiddenInput name="projectId" value={project.id} />

        <div class="max-h-[70vh] space-y-5 overflow-y-auto px-6 pb-6">
          {#if errorMessage}
            <AlertBanner tone="error" class="px-3.5 py-2.5 text-xs">{errorMessage}</AlertBanner>
          {/if}
          {#if loadError}
            <AlertBanner tone="warning" class="px-3.5 py-2.5 text-xs">{loadError}</AlertBanner>
          {/if}

          <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <TextInput
              id={branchId}
              name="branch"
              label="Branch"
              bind:value={branch}
              required
              size="sm"
              mono
              class="w-full"
              onchange={() => void reloadInputsForBranch(branch)}
            />
            <TextInput
              id={shaId}
              name="sha"
              label="Commit (optional)"
              bind:value={sha}
              placeholder="Latest on branch"
              pattern={"[0-9a-fA-F]{40}"}
              size="sm"
              mono
              class="w-full"
            />
          </div>

          <div class="border-t border-border-subtle"></div>

          <div class="space-y-4">
            <div class="flex items-center justify-between gap-2">
              <p
                class="font-mono text-[11px] font-semibold uppercase tracking-wider
                       text-fg-secondary"
              >
                Dispatch inputs
              </p>
              {#if loadingInputs}
                <span class="font-mono text-[11px] text-fg-muted">Loading…</span>
              {/if}
            </div>

            {#if specs.length === 0}
              <p class="text-xs text-fg-muted">
                No dispatch inputs declared in
                <code class="font-mono text-fg-secondary">ci.toml</code>
                on this branch.
              </p>
            {:else}
              {#each specs as spec (spec.name)}
                {@const fieldId = `${uid}-input-${spec.name}`}
                {@const label = formatDispatchInputLabel(spec.name)}
                {@const fieldLabel = spec.required ? `${label} *` : label}
                {#if spec.inputType === "choice"}
                  <div class="space-y-1">
                    <SelectInput
                      id={fieldId}
                      name={`input:${spec.name}`}
                      label={fieldLabel}
                      bind:value={values[spec.name]}
                      required={spec.required}
                      size="sm"
                      class="w-full"
                    >
                      {#if !spec.required && !spec.defaultValue}
                        <option value="">Select…</option>
                      {/if}
                      {#each spec.options as option (option)}
                        <option value={option}>{option}</option>
                      {/each}
                    </SelectInput>
                    {#if spec.description}
                      <p class="text-xs text-fg-muted">{spec.description}</p>
                    {/if}
                  </div>
                {:else if spec.inputType === "boolean"}
                  <div class="pt-0.5">
                    <HiddenInput
                      name={`input:${spec.name}`}
                      value={values[spec.name] === "true" ? "true" : "false"}
                    />
                    <CheckboxInput
                      id={fieldId}
                      {label}
                      description={spec.description}
                      checked={values[spec.name] === "true"}
                      onchange={(event) => {
                        values[spec.name] = event.currentTarget.checked ? "true" : "false";
                      }}
                    />
                  </div>
                {:else if spec.inputType === "number"}
                  <div class="space-y-1">
                    <TextInput
                      id={fieldId}
                      type="number"
                      step="any"
                      name={`input:${spec.name}`}
                      label={fieldLabel}
                      value={parseNumericInput(values[spec.name])}
                      oninput={(event) => {
                        values[spec.name] = event.currentTarget.value;
                      }}
                      required={spec.required}
                      size="sm"
                      mono
                      wrapperClass="w-28"
                    />
                    {#if spec.description}
                      <p class="text-xs text-fg-muted">{spec.description}</p>
                    {/if}
                  </div>
                {:else}
                  <div class="space-y-1">
                    <TextInput
                      id={fieldId}
                      type="text"
                      name={`input:${spec.name}`}
                      label={fieldLabel}
                      bind:value={values[spec.name]}
                      required={spec.required}
                      placeholder={spec.defaultValue ?? ""}
                      size="sm"
                      mono
                      class="w-full"
                    />
                    {#if spec.description}
                      <p class="text-xs text-fg-muted">{spec.description}</p>
                    {/if}
                  </div>
                {/if}
              {/each}
            {/if}
          </div>
        </div>

        <div
          class="flex items-center justify-between border-t border-border-subtle
                 bg-surface-subtle/60 px-6 py-4"
        >
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={submitting}
            onclick={onClose}
          >
            Cancel
          </Button>
          <Button type="submit" variant="primary" size="sm" disabled={submitting || loadingInputs}>
            {submitting ? "Queuing…" : "Run now"}
          </Button>
        </div>
      </form>
    </div>
  </div>
{/if}
