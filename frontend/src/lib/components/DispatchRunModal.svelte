<script lang="ts">
  import { enhance } from "$app/forms";
  import { untrack } from "svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CheckboxInput from "$lib/components/ui/CheckboxInput.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import OverlaySurface from "$lib/components/ui/OverlaySurface.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import { assertInvariant } from "$lib/invariant";
  import {
    DISPATCH_INPUTS_LOAD_FALLBACK,
    defaultDispatchInputValues,
    dispatchFailureMessage,
    formatDispatchInputLabel,
    isDispatchBranchSynced,
    mergeDispatchInputValues,
    parseDispatchInputsResponse,
    pruneUnsetDispatchInputFormData,
    type DispatchInputSpecView,
  } from "$lib/runs";

  const BRANCH_RELOAD_DEBOUNCE_MS = 300;

  export interface DispatchRunProject {
    id: string;
    slug: string;
    repository: string;
    defaultBranch: string;
    dispatchInputs?: readonly DispatchInputSpecView[] | null;
  }

  interface Props {
    open: boolean;
    project: DispatchRunProject | null;
    initialBranch: string;
    initialSha: string;
    initialInputs?: Record<string, string> | null;
    action?: string;
    initialProblem?: string | null;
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
    action = "?/run",
    initialProblem = null,
    submitting = false,
    onSubmitStart,
    onSubmitEnd,
    onClose,
  }: Props = $props();

  const uid = $props.id();
  const titleId = `${uid}-title`;
  const subtitleId = `${uid}-subtitle`;
  const formId = `${uid}-form`;
  const branchId = `${uid}-branch`;
  const shaId = `${uid}-sha`;
  const shaHintId = `${uid}-sha-hint`;

  function resolveInitialBranch(
    target: DispatchRunProject | null,
    requestedBranch: string,
  ): string {
    const trimmed = requestedBranch.trim();
    return trimmed.length > 0 ? trimmed : (target?.defaultBranch ?? "");
  }

  function initialLoadedBranch(
    target: DispatchRunProject | null,
    requestedBranch: string,
  ): string | null {
    if (!target?.dispatchInputs) {
      return null;
    }
    const resolved = resolveInitialBranch(target, requestedBranch);
    return resolved.length > 0 && resolved === target.defaultBranch ? resolved : null;
  }

  function initialSpecs(
    target: DispatchRunProject | null,
    loaded: string | null,
  ): DispatchInputSpecView[] {
    return loaded === null ? [] : [...(target?.dispatchInputs ?? [])];
  }

  interface DispatchModalAlert {
    readonly message: string;
    readonly sequence: number;
  }

  let alertSequence = 0;
  let lastScrolledAlertSequence = 0;

  function createModalAlert(message: string): DispatchModalAlert {
    const trimmed = message.trim();
    assertInvariant(trimmed.length > 0, "dispatch modal alert message must be non-empty");
    alertSequence += 1;
    assertInvariant(alertSequence > 0, "dispatch modal alert sequence must stay positive");
    return { message: trimmed, sequence: alertSequence };
  }

  function normalizeInitialProblem(raw: string | null): DispatchModalAlert | null {
    if (raw === null) {
      return null;
    }
    const trimmed = raw.trim();
    return trimmed.length > 0 ? createModalAlert(trimmed) : null;
  }

  let branch = $state(untrack(() => resolveInitialBranch(project, initialBranch)));
  let sha = $state(untrack(() => initialSha || ""));
  let loadedBranch = $state<string | null>(
    untrack(() => initialLoadedBranch(project, initialBranch)),
  );
  let specs = $state<DispatchInputSpecView[]>(untrack(() => initialSpecs(project, loadedBranch)));
  let values = $state<Record<string, string>>(
    untrack(() => ({ ...defaultDispatchInputValues(specs), ...initialInputs })),
  );
  let submitAlert = $state<DispatchModalAlert | null>(
    untrack(() => normalizeInitialProblem(initialProblem)),
  );
  let loadingInputs = $state(false);
  let loadAlert = $state<DispatchModalAlert | null>(null);
  let branchInputEl = $state<HTMLInputElement | undefined>(undefined);
  let errorBannerEl = $state<HTMLDivElement | null>(null);
  let wasOpen = false;
  let fetchEpoch = 0;
  let branchReloadTimer: ReturnType<typeof setTimeout> | null = null;

  const modalOpen = $derived(open && project !== null);
  const trimmedBranch = $derived(branch.trim());
  const branchSynced = $derived(isDispatchBranchSynced(branch, loadedBranch));
  const submitDisabled = $derived(submitting || loadingInputs || !branchSynced);

  function clearBranchReloadTimer() {
    if (branchReloadTimer !== null) {
      clearTimeout(branchReloadTimer);
      branchReloadTimer = null;
    }
  }

  function cancelBranchReload() {
    clearBranchReloadTimer();
    fetchEpoch += 1;
    loadingInputs = false;
    loadAlert = null;
  }

  $effect(() => () => {
    cancelBranchReload();
  });

  $effect(() => {
    if (modalOpen && project && !wasOpen) {
      cancelBranchReload();
      branch = resolveInitialBranch(project, initialBranch);
      sha = initialSha || "";
      loadedBranch = initialLoadedBranch(project, initialBranch);
      specs = initialSpecs(project, loadedBranch);
      values = { ...defaultDispatchInputValues(specs), ...initialInputs };
      submitAlert = normalizeInitialProblem(initialProblem);
      reloadInputsIfUnsynced();
    } else if (!modalOpen && wasOpen) {
      cancelBranchReload();
      loadedBranch = null;
      submitAlert = null;
    }
    wasOpen = modalOpen;
  });

  $effect(() => {
    if (!modalOpen || errorBannerEl === null) {
      return;
    }
    const latestSequence = Math.max(submitAlert?.sequence ?? 0, loadAlert?.sequence ?? 0);
    if (latestSequence > lastScrolledAlertSequence) {
      lastScrolledAlertSequence = latestSequence;
      errorBannerEl.scrollIntoView?.({ block: "nearest" });
    }
  });

  function scheduleBranchReload() {
    cancelBranchReload();
    branchReloadTimer = setTimeout(reloadInputsIfUnsynced, BRANCH_RELOAD_DEBOUNCE_MS);
  }

  function reloadInputsIfUnsynced() {
    clearBranchReloadTimer();
    const trimmed = branch.trim();
    if (trimmed.length > 0 && trimmed !== loadedBranch) {
      void reloadInputsForBranch(trimmed);
    }
  }

  async function reloadInputsForBranch(nextBranch: string) {
    if (!project) {
      return;
    }
    const epoch = ++fetchEpoch;
    loadingInputs = true;
    loadAlert = null;
    try {
      const projectId = encodeURIComponent(project.id);
      const branchParam = encodeURIComponent(nextBranch);
      const url = `/api/projects/${projectId}/dispatch-inputs?branch=${branchParam}`;
      const response = await fetch(url);
      const body: unknown = await response.json();
      if (epoch !== fetchEpoch) {
        return;
      }
      const parsed = parseDispatchInputsResponse(response.ok, body);
      if (!parsed.ok) {
        loadAlert = createModalAlert(parsed.message);
        return;
      }
      const nextSpecs = parsed.inputs;
      const priorSpecs = specs;
      const priorValues = values;
      specs = nextSpecs;
      const overrides = loadedBranch === null ? initialInputs : null;
      values = mergeDispatchInputValues(priorSpecs, priorValues, nextSpecs, overrides);
      loadedBranch = nextBranch;
    } catch {
      if (epoch === fetchEpoch) {
        loadAlert = createModalAlert(DISPATCH_INPUTS_LOAD_FALLBACK);
      }
    } finally {
      if (epoch === fetchEpoch) {
        loadingInputs = false;
      }
    }
  }

  function parseNumericInput(raw: string | undefined): number | undefined {
    if (raw === undefined || raw.trim() === "") {
      return undefined;
    }
    const parsed = Number(raw);
    return Number.isFinite(parsed) ? parsed : undefined;
  }
</script>

{#snippet fieldLabel(text: string, required: boolean)}
  {text}
  {#if required}
    <span aria-hidden="true" class="text-fg-primary">*</span>
  {/if}
{/snippet}

{#if project}
  <OverlaySurface
    open={modalOpen}
    variant="modal"
    size="lg"
    title={`Run ${project.slug}`}
    {titleId}
    description={`${project.repository} · Inputs from ci.toml`}
    descriptionId={subtitleId}
    descriptionClass="font-mono"
    {submitting}
    initialFocus={branchInputEl}
    bodyClass="space-y-5 overflow-y-auto px-6 py-5"
    {onClose}
  >
    <form
      id={formId}
      method="POST"
      {action}
      class="space-y-5"
      use:enhance={({ formData, cancel }) => {
        if (submitDisabled) {
          cancel();
          if (!loadingInputs) {
            reloadInputsIfUnsynced();
          }
          return;
        }
        if (!onSubmitStart()) {
          cancel();
          return;
        }
        submitAlert = null;
        pruneUnsetDispatchInputFormData(formData, specs);
        return async ({ result, update }) => {
          try {
            if (result.type === "failure" || result.type === "error") {
              submitAlert = createModalAlert(dispatchFailureMessage(result));
              return;
            }
            await update({ navigate: false });
            if (result.type === "redirect") {
              onClose();
            }
          } finally {
            onSubmitEnd();
          }
        };
      }}
    >
      <HiddenInput name="projectId" value={project.id} />

      {#if submitAlert !== null || loadAlert !== null}
        <div bind:this={errorBannerEl} class="space-y-3">
          {#if submitAlert !== null}
            <AlertBanner tone="error" class="px-3.5 py-2.5 text-xs">
              {submitAlert.message}
            </AlertBanner>
          {/if}
          {#if loadAlert !== null}
            <AlertBanner tone="warning" class="px-3.5 py-2.5 text-xs">
              {loadAlert.message}
              {#snippet action()}
                <Button type="button" variant="warning" size="sm" onclick={reloadInputsIfUnsynced}>
                  Retry
                </Button>
              {/snippet}
            </AlertBanner>
          {/if}
        </div>
      {/if}

      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <TextInput
          id={branchId}
          name="branch"
          bind:element={branchInputEl}
          bind:value={branch}
          required
          size="sm"
          mono
          class="w-full"
          oninput={scheduleBranchReload}
          onchange={reloadInputsIfUnsynced}
        >
          {#snippet label()}
            {@render fieldLabel("Branch", true)}
          {/snippet}
        </TextInput>
        <div class="space-y-1">
          <TextInput
            id={shaId}
            name="sha"
            label="Commit (optional)"
            bind:value={sha}
            placeholder="Latest on branch"
            pattern={"[0-9a-fA-F]{40}"}
            title="Enter a full 40-character hexadecimal commit SHA, or leave blank."
            aria-describedby={shaHintId}
            size="sm"
            mono
            class="w-full"
          />
          <p id={shaHintId} class="text-xs text-fg-muted">Full 40-char hex SHA, or leave blank.</p>
        </div>
      </div>

      <div class="border-t border-border-subtle"></div>

      <div class="space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
          <p
            aria-hidden="true"
            class="font-mono text-[11px] font-semibold uppercase tracking-wider
                       text-fg-secondary"
          >
            Dispatch inputs
          </p>
          <span
            role="status"
            aria-live="polite"
            class={[
              "inline-flex min-w-0 items-center gap-1.5 font-mono text-[11px] break-all",
              !loadingInputs && branchSynced ? "text-status-ok-text" : "text-fg-muted",
            ]}
          >
            {#if loadingInputs}
              Loading…
            {:else if branchSynced && loadedBranch}
              <span aria-hidden="true" class="h-1.5 w-1.5 shrink-0 rounded-full bg-status-ok-dot"
              ></span>
              Synced for {loadedBranch}
            {:else if trimmedBranch.length > 0 && loadAlert === null}
              Loading inputs for {trimmedBranch}…
            {/if}
          </span>
          <span class="text-[11px] text-fg-muted">
            <span aria-hidden="true" class="text-fg-primary">*</span> Required
          </span>
        </div>
        <fieldset
          disabled={loadingInputs || submitting}
          aria-busy={loadingInputs}
          class="min-w-0 space-y-4 border-0 p-0"
        >
          <legend class="sr-only">Dispatch inputs</legend>
          {#if loadAlert !== null}
            <p class="text-xs text-fg-muted">
              Retry loading branch inputs above before queuing a run.
            </p>
          {:else if specs.length === 0 && branchSynced}
            <p class="text-xs text-fg-muted">
              No dispatch inputs declared in
              <code class="font-mono text-fg-secondary">ci.toml</code>
              on this branch.
            </p>
          {:else}
            {#each specs as spec (spec.name)}
              {@const fieldId = `${uid}-input-${spec.name}`}
              {@const descriptionId = spec.description ? `${fieldId}-description` : undefined}
              {@const labelText = formatDispatchInputLabel(spec.name)}
              {#if spec.inputType === "choice"}
                <div class="space-y-1">
                  <SelectInput
                    id={fieldId}
                    name={`input:${spec.name}`}
                    aria-describedby={descriptionId}
                    bind:value={values[spec.name]}
                    required={spec.required}
                    size="sm"
                    class="w-full"
                  >
                    {#snippet label()}
                      {@render fieldLabel(labelText, spec.required)}
                    {/snippet}
                    {#if !spec.required && !spec.defaultValue}
                      <option value="">Select…</option>
                    {/if}
                    {#each spec.options as option (option)}
                      <option value={option}>{option}</option>
                    {/each}
                  </SelectInput>
                  {#if spec.description}
                    <p id={descriptionId} class="text-xs text-fg-muted">{spec.description}</p>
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
                    label={labelText}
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
                    aria-describedby={descriptionId}
                    value={parseNumericInput(values[spec.name])}
                    oninput={(event) => {
                      values[spec.name] = event.currentTarget.value;
                    }}
                    required={spec.required}
                    size="sm"
                    mono
                    class="w-full"
                  >
                    {#snippet label()}
                      {@render fieldLabel(labelText, spec.required)}
                    {/snippet}
                  </TextInput>
                  {#if spec.description}
                    <p id={descriptionId} class="text-xs text-fg-muted">{spec.description}</p>
                  {/if}
                </div>
              {:else}
                <div class="space-y-1">
                  <TextInput
                    id={fieldId}
                    type="text"
                    name={`input:${spec.name}`}
                    aria-describedby={descriptionId}
                    bind:value={values[spec.name]}
                    required={spec.required}
                    placeholder={spec.defaultValue ?? ""}
                    size="sm"
                    mono
                    class="w-full"
                  >
                    {#snippet label()}
                      {@render fieldLabel(labelText, spec.required)}
                    {/snippet}
                  </TextInput>
                  {#if spec.description}
                    <p id={descriptionId} class="text-xs text-fg-muted">{spec.description}</p>
                  {/if}
                </div>
              {/if}
            {/each}
          {/if}
        </fieldset>
      </div>
    </form>

    {#snippet footer()}
      <Button
        type="button"
        variant="secondary"
        size="md"
        class="min-h-11"
        disabled={submitting}
        onclick={onClose}
      >
        Cancel
      </Button>
      <Button
        type="submit"
        form={formId}
        variant="primary"
        size="md"
        class="min-h-11"
        disabled={submitDisabled}
      >
        {submitting ? "Queuing…" : "Run now"}
      </Button>
    {/snippet}
  </OverlaySurface>
{/if}
