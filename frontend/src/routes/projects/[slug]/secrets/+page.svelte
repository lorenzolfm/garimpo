<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { afterNavigate } from "$app/navigation";
  import { hasExternalOpenDialog } from "$lib/keyboard-shortcuts";
  import { captureDeleteFocusNeighbors, deleteFocusCandidateIds } from "$lib/list-focus";
  import { tick } from "svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import DisclosureCard from "$lib/components/ui/DisclosureCard.svelte";
  import FormField from "$lib/components/ui/FormField.svelte";
  import { joinAriaIds } from "$lib/components/ui/form-control";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import {
    PROJECT_SECRET_PLAINTEXT_BYTES_MAX,
    canSubmitSecretSave,
    defaultBranchPatternFor,
    firstInvalidSecretControlId,
    secretByteLength,
    shouldDismissSecretPanelOnEscape,
    type ProjectSecretMetaView,
    type SecretFieldErrors,
    type SecretPendingMutation,
  } from "$lib/secrets";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  type Panel =
    | { mode: "closed" }
    | {
        mode: "create";
        source?: "header" | "empty";
        name: string;
        branchPattern: string;
        problem?: string;
        fieldErrors?: SecretFieldErrors;
      }
    | {
        mode: "rotate";
        secretId: string;
        name: string;
        branchPattern: string;
        problem?: string;
        fieldErrors?: SecretFieldErrors;
      }
    | { mode: "delete"; secretId: string };

  function panelFor(result: ActionData, projectId: string): Panel {
    if (result?.intent === "save" && "problem" in result && result.projectId === projectId) {
      return {
        ...result.target,
        name: result.name,
        branchPattern: result.branchPattern,
        problem: result.problem,
        fieldErrors: result.fieldErrors,
      };
    }
    return { mode: "closed" };
  }

  let panel = $derived(panelFor(form, data.project.id));
  let pending = $state<SecretPendingMutation>(null);
  let activeMutationToken = 0;
  let secretValue = $state("");
  const valueBytes = $derived(secretByteLength(secretValue));
  const valueTooLarge = $derived(valueBytes === null);
  const byteLimit = PROJECT_SECRET_PLAINTEXT_BYTES_MAX.toLocaleString("en-US");
  const defaultBranchPattern = $derived(defaultBranchPatternFor(data.project.defaultBranch));
  const secrets = $derived(data.secretsState.kind === "loaded" ? data.secretsState.secrets : []);
  const secretsProblem = $derived(
    data.secretsState.kind === "error" ? data.secretsState.problem : null,
  );
  const secretCount = $derived(
    data.secretsState.kind === "loaded" ? data.secretsState.secrets.length : null,
  );
  const atLimit = $derived(secretCount !== null && secretCount >= data.secretLimit);
  const canSaveSecret = $derived(canSubmitSecretSave({ pending, valueTooLarge, secretsProblem }));

  afterNavigate(() => {
    activeMutationToken += 1;
    pending = null;
    secretValue = "";
  });

  let addSecretButton = $state<HTMLButtonElement | undefined>(undefined);
  let addFirstSecretButton = $state<HTMLButtonElement | undefined>(undefined);
  let secretNameInput = $state<HTMLInputElement | undefined>(undefined);
  let secretValueInput = $state<HTMLTextAreaElement | undefined>(undefined);
  let keepSecretButton = $state<HTMLButtonElement | undefined>(undefined);

  function focusEnabledButton(button: HTMLButtonElement | undefined): boolean {
    if (!button || button.disabled) {
      return false;
    }
    button.focus();
    return true;
  }

  function focusElementById(elementId: string): boolean {
    if (typeof document === "undefined") {
      return false;
    }
    const target = document.getElementById(elementId);
    if (target instanceof HTMLElement) {
      target.focus();
      return true;
    }
    return false;
  }

  function focusEnabledTriggerById(elementId: string): boolean {
    if (typeof document === "undefined") {
      return false;
    }
    const trigger = document.getElementById(elementId);
    if (trigger instanceof HTMLButtonElement && !trigger.disabled) {
      trigger.focus();
      return true;
    }
    return false;
  }

  function focusFirstRowRotateTrigger(): boolean {
    const firstId = secrets[0]?.id;
    return firstId ? focusEnabledTriggerById(`rotate-secret-${firstId}`) : false;
  }

  async function openCreateForm(source: "header" | "empty") {
    if (pending !== null) {
      return;
    }
    secretValue = "";
    const token = activeMutationToken;
    const projectId = data.project.id;
    panel = { mode: "create", source, name: "", branchPattern: defaultBranchPattern };
    await tick();
    if (token !== activeMutationToken || data.project.id !== projectId || panel.mode !== "create") {
      return;
    }
    secretNameInput?.focus();
  }

  async function openRotateForm(secret: ProjectSecretMetaView) {
    if (pending !== null) {
      return;
    }
    secretValue = "";
    const token = activeMutationToken;
    const projectId = data.project.id;
    panel = {
      mode: "rotate",
      secretId: secret.id,
      name: secret.name,
      branchPattern: secret.branchPattern,
    };
    await tick();
    if (
      token !== activeMutationToken ||
      data.project.id !== projectId ||
      panel.mode !== "rotate" ||
      panel.secretId !== secret.id
    ) {
      return;
    }
    secretValueInput?.focus();
  }

  async function closeForm() {
    if (pending !== null || panel.mode === "closed") {
      return;
    }
    const previous = panel;
    const token = activeMutationToken;
    const projectId = data.project.id;
    secretValue = "";
    panel = { mode: "closed" };
    await tick();
    if (
      typeof document === "undefined" ||
      token !== activeMutationToken ||
      data.project.id !== projectId ||
      panel.mode !== "closed"
    ) {
      return;
    }
    if (
      previous.mode === "create" &&
      previous.source === "empty" &&
      focusEnabledButton(addFirstSecretButton)
    ) {
      return;
    }
    if (previous.mode === "rotate" || previous.mode === "delete") {
      const prefix = previous.mode === "rotate" ? "rotate-secret" : "delete-secret-trigger";
      if (focusEnabledTriggerById(`${prefix}-${previous.secretId}`)) {
        return;
      }
    }
    if (focusEnabledButton(addSecretButton)) {
      return;
    }
    focusFirstRowRotateTrigger();
  }

  async function toggleDelete(secretId: string) {
    if (pending !== null) {
      return;
    }
    if (panel.mode === "delete" && panel.secretId === secretId) {
      await closeForm();
      return;
    }
    const token = activeMutationToken;
    const projectId = data.project.id;
    panel = { mode: "delete", secretId };
    await tick();
    if (
      token !== activeMutationToken ||
      data.project.id !== projectId ||
      panel.mode !== "delete" ||
      panel.secretId !== secretId
    ) {
      return;
    }
    keepSecretButton?.focus();
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (typeof document === "undefined") {
      return;
    }
    let focusInsideDeleteControls = false;
    if (panel.mode === "delete") {
      const row = document.getElementById(`delete-secret-${panel.secretId}`);
      const trigger = document.getElementById(`delete-secret-trigger-${panel.secretId}`);
      const active = document.activeElement;
      focusInsideDeleteControls = Boolean(row?.contains(active) || active === trigger);
    }
    if (
      !shouldDismissSecretPanelOnEscape({
        panelMode: panel.mode,
        pending,
        key: event.key,
        isComposing: event.isComposing,
        defaultPrevented: event.defaultPrevented,
        externalDialogOpen: hasExternalOpenDialog(document, null),
        focusInsideDeleteControls,
      })
    ) {
      return;
    }
    event.preventDefault();
    void closeForm();
  }

  const columns: DataTableColumns = [
    { label: "Name" },
    { label: "Branch pattern" },
    { label: "Updated" },
    { label: "Actions", align: "right" },
  ];
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-6">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div class="space-y-1">
      <div class="flex flex-wrap items-center gap-2.5">
        <SectionHeading title="Project secrets" level="h2" />
        {#if secretCount !== null}
          <StatusBadge
            tone={atLimit ? "warning" : "neutral"}
            label={`${secretCount} / ${data.secretLimit} secrets`}
            size="sm"
            live={false}
          />
        {/if}
      </div>
      <p class="text-sm text-fg-secondary">
        Encrypted values injected into <code class="font-mono text-fg-primary">ci.toml</code>
        steps at runtime.
      </p>
    </div>

    <div class="flex flex-wrap items-center gap-2">
      {#if panel.mode === "closed" || panel.mode === "delete"}
        <Button
          bind:element={addSecretButton}
          type="button"
          variant="primary"
          size="sm"
          disabled={pending !== null || secretCount === null || atLimit}
          aria-describedby={atLimit ? "secrets-limit-banner" : undefined}
          onclick={() => openCreateForm("header")}
        >
          Add secret
        </Button>
      {:else}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={pending !== null}
          onclick={closeForm}>Cancel</Button
        >
      {/if}
    </div>
  </div>

  <DisclosureCard
    title="Write-only secrets and branch matching"
    summary="Encrypted at rest, branch-matched on deploy workers"
  >
    <ul class="list-disc space-y-1 pl-4">
      <li>
        Secrets are encrypted at rest and write-only. Stored values can never be viewed again after
        saving. Rotate a secret to replace its value.
      </li>
      <li>
        Pull requests never receive project secrets. Patterns must start with
        <code class="font-mono text-fg-primary">refs/heads/</code> or
        <code class="font-mono text-fg-primary">refs/tags/</code>.
      </li>
      <li>
        When multiple patterns match a deploy ref, the most specific matching branch pattern wins at
        deploy time (for example,
        <code class="font-mono text-fg-primary">refs/heads/main</code> overrides
        <code class="font-mono text-fg-primary">refs/heads/*</code>).
      </li>
      <li>
        Secret-bearing steps run only on Linux workers started with
        <code class="font-mono text-fg-primary">--label deploy</code>, isolated from ordinary jobs
        and Garimpo caches.
        <a
          href="/machines?pair=1&preset=deploy"
          class="font-medium text-fg-primary underline underline-offset-2 hover:decoration-2"
        >
          Pair a deploy worker
        </a>
        on Machines.
      </li>
    </ul>
  </DisclosureCard>

  {#if atLimit && panel.mode !== "rotate"}
    <AlertBanner id="secrets-limit-banner" tone="warning">
      This project has reached the {data.secretLimit}-secret limit. Delete an obsolete secret before
      adding a new one, or rotate an existing secret below.
    </AlertBanner>
  {/if}

  {#if secretsProblem}
    <AlertBanner id="secrets-load-problem" tone="error">{secretsProblem}</AlertBanner>
  {/if}

  {#if form?.intent === "save" && form.saved && form.secret.projectId === data.project.id}
    <AlertBanner tone="ok">
      {form.mode === "rotate" ? "Rotated" : "Saved"} secret
      <code class="font-mono">{form.secret.name}</code> for
      <code class="font-mono">{form.secret.branchPattern}</code>.
    </AlertBanner>
  {/if}

  {#if form?.intent === "delete" && form.projectId === data.project.id}
    <AlertBanner tone="ok">Deleted secret.</AlertBanner>
  {/if}

  {#if form?.intent === "error"}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {/if}

  {#if panel.mode === "create" || panel.mode === "rotate"}
    {#key panel}
      <SurfaceCard as="section" padding="md" class="space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <SectionHeading
            title={panel.mode === "rotate" ? `Rotate secret ${panel.name}` : "Add project secret"}
            level="h3"
          />
          <span class="font-mono text-xs text-fg-muted">
            {panel.mode === "rotate" ? "name & branch locked" : "write-only"}
          </span>
        </div>

        {#if panel.problem}
          <AlertBanner id="secret-form-problem" tabindex={-1} tone="error">
            {panel.problem}
          </AlertBanner>
        {/if}

        <form
          method="POST"
          action="?/save"
          class="space-y-4"
          use:enhance={({ cancel, formElement }) => {
            if (!canSubmitSecretSave({ pending, valueTooLarge, secretsProblem })) {
              cancel();
              return;
            }
            const token = ++activeMutationToken;
            const submittedProjectId = data.project.id;
            const source = panel.mode === "create" ? panel.source : undefined;
            const rotatedSecretId = panel.mode === "rotate" ? panel.secretId : null;
            pending = "save";
            secretValue = "";
            return async ({ result, update }) => {
              try {
                if (token !== activeMutationToken || data.project.id !== submittedProjectId) {
                  return;
                }
                await update({ reset: false });
                if (token !== activeMutationToken || data.project.id !== submittedProjectId) {
                  return;
                }
                if (result.type === "success") {
                  formElement.reset();
                }
                if (source && panel.mode === "create") {
                  panel = { ...panel, source };
                }
              } finally {
                if (token === activeMutationToken) {
                  secretValue = "";
                  if (pending === "save") {
                    pending = null;
                  }
                }
              }
              if (
                result.type === "redirect" ||
                token !== activeMutationToken ||
                data.project.id !== submittedProjectId
              ) {
                return;
              }
              await tick();
              if (
                typeof document === "undefined" ||
                token !== activeMutationToken ||
                data.project.id !== submittedProjectId ||
                pending !== null
              ) {
                return;
              }
              if (result.type === "success" && panel.mode === "closed") {
                const savedSecretId =
                  form?.intent === "save" && form.saved ? form.secret.id : rotatedSecretId;
                if (
                  rotatedSecretId !== null &&
                  focusEnabledTriggerById(`rotate-secret-${rotatedSecretId}`)
                ) {
                  return;
                }
                if (focusEnabledButton(addSecretButton)) {
                  return;
                }
                if (
                  savedSecretId !== null &&
                  focusEnabledTriggerById(`rotate-secret-${savedSecretId}`)
                ) {
                  return;
                }
                focusFirstRowRotateTrigger();
              } else if (panel.mode === "create" || panel.mode === "rotate") {
                const invalidId = firstInvalidSecretControlId(panel.fieldErrors, panel.mode);
                if (invalidId !== null && focusElementById(invalidId)) {
                  return;
                }
                if (panel.problem && focusElementById("secret-form-problem")) {
                  return;
                }
                if (panel.mode === "create") {
                  secretNameInput?.focus();
                } else {
                  secretValueInput?.focus();
                }
              }
            };
          }}
        >
          <HiddenInput name="mode" value={panel.mode} />
          <HiddenInput name="projectId" value={data.project.id} />

          {#if panel.mode === "rotate"}
            <HiddenInput name="secretId" value={panel.secretId} />
            <HiddenInput name="name" value={panel.name} />
            <HiddenInput name="branchPattern" value={panel.branchPattern} />
            <div class="grid gap-4 sm:grid-cols-2">
              <div class="space-y-1">
                <p class="text-xs font-medium uppercase tracking-wider text-fg-secondary">Name</p>
                <p
                  class="rounded-control border border-border-subtle bg-surface-subtle px-3.5 py-2.5
                       font-mono text-sm text-fg-primary"
                >
                  {panel.name}
                </p>
              </div>
              <div class="space-y-1">
                <p class="text-xs font-medium uppercase tracking-wider text-fg-secondary">
                  Branch pattern
                </p>
                <p
                  class="rounded-control border border-border-subtle bg-surface-subtle px-3.5 py-2.5
                       font-mono text-sm text-fg-primary"
                >
                  {panel.branchPattern}
                </p>
              </div>
            </div>
          {:else}
            <div class="grid gap-4 sm:grid-cols-2">
              <FormField for="secret-name" label="Name">
                <TextInput
                  bind:element={secretNameInput}
                  id="secret-name"
                  name="name"
                  disabled={pending !== null}
                  value={panel.name}
                  placeholder="DEPLOY_TOKEN"
                  required
                  mono
                  autocomplete="off"
                  spellcheck={false}
                  aria-invalid={panel.fieldErrors?.name ? "true" : undefined}
                  aria-describedby={joinAriaIds(
                    panel.fieldErrors?.name && "secret-name-error",
                    "secret-name-hint",
                  )}
                />
                {#if panel.fieldErrors?.name}
                  <p id="secret-name-error" class="text-xs text-status-error-text">
                    {panel.fieldErrors.name}
                  </p>
                {/if}
                <p id="secret-name-hint" class="text-xs text-fg-muted">
                  Uppercase letters, digits, and underscores (max 64 chars, starts with A-Z).
                </p>
              </FormField>

              <FormField for="secret-branch-pattern" label="Branch pattern">
                <TextInput
                  id="secret-branch-pattern"
                  name="branchPattern"
                  disabled={pending !== null}
                  value={panel.branchPattern}
                  placeholder="refs/heads/main"
                  required
                  mono
                  autocomplete="off"
                  spellcheck={false}
                  aria-invalid={panel.fieldErrors?.branchPattern ? "true" : undefined}
                  aria-describedby={joinAriaIds(
                    panel.fieldErrors?.branchPattern && "secret-branch-pattern-error",
                    "secret-branch-pattern-hint",
                  )}
                />
                {#if panel.fieldErrors?.branchPattern}
                  <p id="secret-branch-pattern-error" class="text-xs text-status-error-text">
                    {panel.fieldErrors.branchPattern}
                  </p>
                {/if}
                <p id="secret-branch-pattern-hint" class="text-xs text-fg-muted">
                  Start with <code class="font-mono">refs/heads/</code> or
                  <code class="font-mono">refs/tags/</code> (e.g.
                  <code class="font-mono">refs/tags/v*</code>).
                </p>
              </FormField>
            </div>
          {/if}

          <FormField for="secret-value" label="Secret value">
            <TextareaInput
              bind:element={secretValueInput}
              bind:value={secretValue}
              id="secret-value"
              name="value"
              rows={4}
              mono
              disabled={pending !== null}
              required
              autocomplete="off"
              spellcheck={false}
              aria-invalid={valueTooLarge || panel.fieldErrors?.value ? "true" : undefined}
              aria-describedby={joinAriaIds(
                panel.fieldErrors?.value && "secret-value-error",
                "secret-value-hint",
                "secret-value-bytes",
              )}
              placeholder={panel.mode === "rotate"
                ? "Paste the replacement secret value"
                : "Paste the plaintext secret value"}
            />
            {#if panel.fieldErrors?.value}
              <p id="secret-value-error" class="text-xs text-status-error-text">
                {panel.fieldErrors.value}
              </p>
            {/if}
            <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
              <span id="secret-value-hint" class="text-fg-muted">
                Encrypted immediately on the server and never shown again.
              </span>
              <span
                id="secret-value-bytes"
                class={valueTooLarge
                  ? "font-mono font-semibold text-status-error-text"
                  : "font-mono text-fg-muted"}
              >
                {#if valueBytes === null}
                  Over the {byteLimit}-byte limit
                {:else}
                  {valueBytes.toLocaleString("en-US")} / {byteLimit} bytes
                {/if}
              </span>
            </div>
          </FormField>

          <div class="flex flex-wrap items-center justify-end gap-2">
            {#if valueTooLarge}
              <span id="secret-save-disabled-reason" class="text-xs text-fg-muted">
                Shorten the secret value to enable saving.
              </span>
            {/if}
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={pending !== null}
              onclick={closeForm}>Cancel</Button
            >
            <Button
              type="submit"
              variant="primary"
              size="sm"
              disabled={!canSaveSecret}
              aria-describedby={joinAriaIds(
                valueTooLarge && "secret-value-bytes",
                valueTooLarge && "secret-save-disabled-reason",
                secretsProblem && "secrets-load-problem",
              )}
            >
              {#if pending === "save"}
                Saving...
              {:else if panel.mode === "rotate"}
                Rotate secret
              {:else}
                Save secret
              {/if}
            </Button>
          </div>
        </form>
      </SurfaceCard>
    {/key}
  {/if}

  {#if data.secretsState.kind === "loaded" && secrets.length === 0}
    <SurfaceCard as="section" padding="md" class="space-y-3 text-center">
      <p class="text-sm font-medium text-fg-primary">No secrets configured yet</p>
      <p class="mx-auto max-w-md text-xs text-fg-secondary">
        Store encrypted secrets for release branches or tags so workflow steps can use them without
        keeping credentials in git.
      </p>
      {#if panel.mode === "closed"}
        <div>
          <Button
            bind:element={addFirstSecretButton}
            type="button"
            variant="primary"
            size="sm"
            onclick={() => openCreateForm("empty")}
          >
            Add first secret
          </Button>
        </div>
      {/if}
    </SurfaceCard>
  {:else if secrets.length > 0}
    <DataTable caption={`Secrets for ${data.project.slug}`} {columns} stickyLastColumn>
      {#each secrets as secret (secret.id)}
        {@const isConfirmingDelete = panel.mode === "delete" && panel.secretId === secret.id}
        {@const deletePanelId = `delete-secret-${secret.id}`}
        <tr class="hover:bg-surface-subtle/40">
          <td class="px-4 py-3 font-mono text-sm font-medium text-fg-primary">
            {secret.name}
          </td>
          <td class="px-4 py-3 font-mono text-xs break-all text-fg-secondary">
            {secret.branchPattern}
          </td>
          <td class="px-4 py-3 font-mono text-xs text-fg-muted">
            <Timestamp iso={secret.updatedAt} />
          </td>
          <td class="px-4 py-3 text-right">
            <div class="inline-flex flex-wrap items-center justify-end gap-2">
              <Button
                id={`rotate-secret-${secret.id}`}
                type="button"
                variant="secondary"
                size="sm"
                aria-label={`Rotate secret ${secret.name} for ${secret.branchPattern}`}
                disabled={pending !== null}
                onclick={() => openRotateForm(secret)}
              >
                Rotate
              </Button>
              <Button
                id={`delete-secret-trigger-${secret.id}`}
                type="button"
                variant={isConfirmingDelete ? "secondary" : "danger"}
                size="sm"
                aria-expanded={isConfirmingDelete}
                aria-controls={deletePanelId}
                aria-label={isConfirmingDelete
                  ? `Cancel deleting secret ${secret.name} for ${secret.branchPattern}`
                  : `Delete secret ${secret.name} for ${secret.branchPattern}`}
                disabled={pending !== null}
                onclick={() => toggleDelete(secret.id)}
              >
                {isConfirmingDelete ? "Cancel" : "Delete"}
              </Button>
            </div>
          </td>
        </tr>
        {#if isConfirmingDelete}
          <tr id={deletePanelId} class="bg-status-error-bg/40">
            <td colspan="4" class="px-4 py-3">
              <form
                method="POST"
                action="?/delete"
                class="flex flex-wrap items-center justify-between gap-3"
                use:enhance={({ cancel }) => {
                  if (pending !== null) {
                    cancel();
                    return;
                  }
                  const token = ++activeMutationToken;
                  const submittedProjectId = data.project.id;
                  const deletingId = secret.id;
                  const neighbors = captureDeleteFocusNeighbors(
                    secrets.map((item) => item.id),
                    deletingId,
                  );
                  pending = "delete";
                  return async ({ result, update }) => {
                    try {
                      if (token !== activeMutationToken || data.project.id !== submittedProjectId) {
                        return;
                      }
                      await update({ reset: false });
                    } finally {
                      if (token === activeMutationToken && pending === "delete") {
                        pending = null;
                      }
                    }
                    if (
                      result.type === "redirect" ||
                      token !== activeMutationToken ||
                      data.project.id !== submittedProjectId
                    ) {
                      return;
                    }
                    await tick();
                    if (
                      typeof document === "undefined" ||
                      token !== activeMutationToken ||
                      data.project.id !== submittedProjectId ||
                      pending !== null ||
                      panel.mode !== "closed"
                    ) {
                      return;
                    }
                    const candidateIds = deleteFocusCandidateIds(
                      neighbors,
                      result.type === "success" ? "deleted" : "retained",
                      secrets[0]?.id ?? null,
                    );
                    for (const candidateId of candidateIds) {
                      if (focusEnabledTriggerById(`delete-secret-trigger-${candidateId}`)) {
                        return;
                      }
                    }
                    if (focusEnabledButton(addFirstSecretButton)) {
                      return;
                    }
                    focusEnabledButton(addSecretButton);
                  };
                }}
              >
                <HiddenInput name="projectId" value={data.project.id} />
                <HiddenInput name="secretId" value={secret.id} />
                <p class="text-xs text-fg-primary">
                  Permanently delete <code class="font-mono font-semibold">{secret.name}</code>
                  for <code class="font-mono">{secret.branchPattern}</code>? A broader pattern may
                  supply a different value. Without another match, this secret will be unavailable.
                </p>
                <div class="flex flex-wrap items-center gap-2">
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={pending !== null}
                    bind:element={keepSecretButton}
                    onclick={closeForm}
                  >
                    Keep secret
                  </Button>
                  <Button type="submit" variant="danger" size="sm" disabled={pending !== null}>
                    {pending === "delete" ? "Deleting..." : "Confirm delete"}
                  </Button>
                </div>
              </form>
            </td>
          </tr>
        {/if}
      {/each}
    </DataTable>
  {/if}
</div>
