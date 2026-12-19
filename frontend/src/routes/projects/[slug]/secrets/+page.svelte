<script lang="ts">
  import { enhance } from "$app/forms";
  import { tick } from "svelte";
  import {
    AlertBanner,
    Button,
    DataTable,
    FormField,
    HiddenInput,
    SectionHeading,
    StatusBadge,
    SurfaceCard,
    TextInput,
    TextareaInput,
    type DataTableColumns,
  } from "$lib/components/ui";
  import { formatTimestamp } from "$lib/format";
  import {
    PROJECT_SECRET_PLAINTEXT_BYTES_MAX,
    defaultBranchPatternFor,
    secretByteLength,
    type ProjectSecretMetaView,
  } from "$lib/secrets";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  type Panel =
    | { mode: "closed" }
    | { mode: "create"; name: string; branchPattern: string; problem?: string }
    | { mode: "rotate"; secretId: string; name: string; branchPattern: string; problem?: string }
    | { mode: "delete"; secretId: string };

  function panelFor(result: ActionData, projectId: string): Panel {
    if (result?.intent === "save" && "problem" in result && result.projectId === projectId) {
      return {
        ...result.target,
        name: result.name,
        branchPattern: result.branchPattern,
        problem: result.problem,
      };
    }
    return { mode: "closed" };
  }

  let panel = $derived(panelFor(form, data.project.id));
  let pending = $state<"save" | "delete" | null>(null);
  let valueBytes = $state<number | null>(0);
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

  type ReturnFocus =
    | { kind: "create"; source: "header" | "empty" }
    | { kind: "rotate"; secretId: string }
    | { kind: "delete"; secretId: string };

  let returnFocus: ReturnFocus | null = null;
  let addSecretButton = $state<HTMLButtonElement | undefined>(undefined);
  let addFirstSecretButton = $state<HTMLButtonElement | undefined>(undefined);
  let secretNameInput = $state<HTMLInputElement | undefined>(undefined);
  let secretValueInput = $state<HTMLTextAreaElement | undefined>(undefined);
  let confirmDeleteButton = $state<HTMLButtonElement | undefined>(undefined);

  function focusById(id: string): void {
    if (typeof document === "undefined") {
      return;
    }
    const target = document.getElementById(id);
    if (target instanceof HTMLElement) {
      target.focus();
    }
  }

  async function restoreFocus(target: ReturnFocus | null): Promise<void> {
    if (target === null) {
      return;
    }
    await tick();
    switch (target.kind) {
      case "create":
        if (target.source === "empty" && addFirstSecretButton?.isConnected) {
          addFirstSecretButton.focus();
        } else if (addSecretButton?.isConnected) {
          addSecretButton.focus();
        }
        break;
      case "rotate":
        focusById(`rotate-secret-${target.secretId}`);
        break;
      case "delete":
        focusById(`delete-secret-trigger-${target.secretId}`);
        break;
    }
  }

  async function openCreateForm(source: "header" | "empty" = "header") {
    returnFocus = { kind: "create", source };
    valueBytes = 0;
    panel = { mode: "create", name: "", branchPattern: defaultBranchPattern };
    await tick();
    secretNameInput?.focus();
  }

  async function openRotateForm(secret: ProjectSecretMetaView) {
    returnFocus = { kind: "rotate", secretId: secret.id };
    valueBytes = 0;
    panel = {
      mode: "rotate",
      secretId: secret.id,
      name: secret.name,
      branchPattern: secret.branchPattern,
    };
    await tick();
    secretValueInput?.focus();
  }

  async function closeForm() {
    const target = returnFocus;
    returnFocus = null;
    panel = { mode: "closed" };
    await restoreFocus(target);
  }

  async function toggleDelete(secretId: string) {
    if (panel.mode === "delete" && panel.secretId === secretId) {
      const target: ReturnFocus = { kind: "delete", secretId };
      returnFocus = null;
      panel = { mode: "closed" };
      await restoreFocus(target);
      return;
    }
    returnFocus = { kind: "delete", secretId };
    panel = { mode: "delete", secretId };
    await tick();
    confirmDeleteButton?.focus();
  }

  const columns: DataTableColumns = [
    { label: "Name" },
    { label: "Branch pattern" },
    { label: "Updated" },
    { label: "Actions", align: "right" },
  ];
</script>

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

  <SurfaceCard as="section" padding="sm" class="space-y-2 text-xs text-fg-secondary">
    <p class="font-medium text-fg-primary">Write-only secrets and branch matching</p>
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
    </ul>
  </SurfaceCard>

  {#if atLimit && panel.mode !== "rotate"}
    <AlertBanner tone="warning">
      This project has reached the {data.secretLimit}-secret limit. Delete an obsolete secret before
      adding a new one, or rotate an existing secret below.
    </AlertBanner>
  {/if}

  {#if secretsProblem}
    <AlertBanner tone="error">{secretsProblem}</AlertBanner>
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
          <AlertBanner tone="error">{panel.problem}</AlertBanner>
        {/if}

        <form
          method="POST"
          action="?/save"
          class="space-y-4"
          use:enhance={({ formElement }) => {
            pending = "save";
            formElement.reset();
            valueBytes = 0;
            return async ({ update }) => {
              try {
                await update({ reset: false });
              } finally {
                pending = null;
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
                />
                <p class="text-xs text-fg-muted">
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
                />
                <p class="text-xs text-fg-muted">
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
              id="secret-value"
              name="value"
              rows={4}
              mono
              disabled={pending !== null}
              oninput={(event) => (valueBytes = secretByteLength(event.currentTarget.value))}
              required
              autocomplete="off"
              spellcheck={false}
              placeholder={panel.mode === "rotate"
                ? "Paste the replacement secret value"
                : "Paste the plaintext secret value"}
            />
            <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
              <span class="text-fg-muted">
                Encrypted immediately on the server and never shown again.
              </span>
              <span
                class={valueTooLarge
                  ? "font-mono text-status-error-text"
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
              disabled={pending !== null || valueTooLarge || secretsProblem !== null}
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
    <DataTable caption={`Secrets for ${data.project.slug}`} {columns}>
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
            {formatTimestamp(secret.updatedAt)}
          </td>
          <td class="px-4 py-3 text-right">
            <div class="inline-flex flex-wrap items-center justify-end gap-2">
              <Button
                id={`rotate-secret-${secret.id}`}
                type="button"
                variant="secondary"
                size="sm"
                aria-label={`Rotate secret ${secret.name}`}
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
                  ? `Cancel deleting secret ${secret.name}`
                  : `Delete secret ${secret.name}`}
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
                use:enhance={() => {
                  pending = "delete";
                  return async ({ update }) => {
                    try {
                      await update({ reset: false });
                    } finally {
                      pending = null;
                    }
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
                    onclick={() => toggleDelete(secret.id)}
                  >
                    Keep secret
                  </Button>
                  <Button
                    bind:element={confirmDeleteButton}
                    type="submit"
                    variant="danger"
                    size="sm"
                    disabled={pending !== null}
                  >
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
