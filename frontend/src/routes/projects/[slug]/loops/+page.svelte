<script lang="ts">
  import { enhance } from "$app/forms";
  import { tick } from "svelte";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import LoopForm from "$lib/components/loops/LoopForm.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CheckboxInput from "$lib/components/ui/CheckboxInput.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import { analysisStateBadge } from "$lib/analyses";
  import {
    ALL_TEMPLATES,
    CONTEXT_BODY_MAX_LENGTH,
    CONTEXT_FILE_PATH_MAX_LENGTH,
    CONTEXT_KINDS,
    LOOP_CADENCES,
    LOOP_NAME_MAX_LENGTH,
    OWN_LOOP,
    WRITABLE_CONTEXT_KINDS,
    contextFileStatusBadge,
    contextFileWarning,
    labelOf,
    latestRunContextFiles,
    shortSha,
    templatesByArea,
    usageText,
    type ContextItemView,
    type WritableContextKindName,
  } from "$lib/loops";
  import type { PageProps } from "./$types";

  interface EditDraft {
    id: string;
    kind: WritableContextKindName;
    title: string;
    url: string;
    body: string;
    filePath: string;
    asInstruction: boolean;
    isSending: boolean;
  }

  let { data, form, params }: PageProps = $props();
  let kind = $state<WritableContextKindName>("link");
  let addAsInstruction = $state(false);
  let adding = $state(false);
  let editing = $state<EditDraft | null>(null);
  let removal = $state<{ id: string; isSending: boolean } | null>(null);
  let keepContextButton = $state<HTMLButtonElement | undefined>(undefined);
  const areas = $derived(templatesByArea(data.templates));
  const templateGalleryOpen = $derived(data.loops.length === 0 || data.isChoosing);
  const latestFiles = $derived(latestRunContextFiles(data.loops));
  const latestFileByPath = $derived(new Map(latestFiles.map((file) => [file.filePath, file])));
  const skippedFiles = $derived(latestFiles.filter((file) => file.status !== "loaded"));

  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";

  async function closeEdit(itemId: string) {
    editing = null;
    await tick();
    document.getElementById(`edit-context-trigger-${itemId}`)?.focus();
  }

  async function toggleEdit(item: ContextItemView) {
    if (item.kind === "design_system") {
      return;
    }
    if (editing?.id === item.publicId) {
      await closeEdit(item.publicId);
      return;
    }
    removal = null;
    editing = {
      id: item.publicId,
      kind: item.kind,
      title: item.title,
      url: item.url ?? "",
      body: item.body ?? "",
      filePath: item.filePath ?? "",
      asInstruction: item.asInstruction,
      isSending: false,
    };
  }

  async function closeRemoval(itemId: string) {
    removal = null;
    await tick();
    document.getElementById(`remove-context-trigger-${itemId}`)?.focus();
  }

  async function toggleRemoval(itemId: string) {
    if (removal?.id === itemId) {
      await closeRemoval(itemId);
      return;
    }
    editing = null;
    removal = { id: itemId, isSending: false };
    await tick();
    keepContextButton?.focus();
  }
</script>

<div class="space-y-6">
  {#if form && "problem" in form && form.problem}
    <AlertBanner>{form.problem}</AlertBanner>
  {:else if form && "message" in form && form.message}
    <AlertBanner tone="ok">{form.message}</AlertBanner>
  {/if}

  <section aria-labelledby="loops" class="space-y-4">
    <SectionHeading id="loops" title="Loops" />
    {#if data.loops.length === 0}
      <p class="text-sm text-fg-secondary">
        A loop is a standing question about this project. An agent looks into it and suggests
        changes with their evidence. You choose what to start.
      </p>
    {:else}
      <ul class="grid gap-4 lg:grid-cols-2">
        {#each data.loops as loop (loop.publicId)}
          <li>
            <SurfaceCard padding="sm" class="h-full space-y-3">
              <div class="flex flex-wrap items-center gap-2">
                <h3 class="font-semibold wrap-anywhere">
                  <a class={link} href={`/projects/${params.slug}/loops/${loop.publicId}`}>
                    {loop.settings.name}
                  </a>
                </h3>
                {#if loop.paused}
                  <StatusBadge tone="neutral" label="Paused" size="sm" live={false} />
                {/if}
                {#if loop.newSuggestions > 0}
                  <StatusBadge
                    tone="warning"
                    label={`${loop.newSuggestions} new`}
                    size="sm"
                    live={false}
                  />
                {/if}
              </div>
              <p class="line-clamp-3 text-sm text-fg-secondary wrap-anywhere">
                {loop.settings.objective}
              </p>
              <p class="flex flex-wrap items-center gap-2 text-xs text-fg-secondary">
                <span>{labelOf(LOOP_CADENCES, loop.settings.cadence)}</span>
                <span aria-hidden="true">·</span>
                {#if loop.lastRun}
                  {@const badge = analysisStateBadge(loop.lastRun.state)}
                  <span>Last run <RelativeTime iso={loop.lastRun.requestedAt} /></span>
                  <StatusBadge tone={badge.tone} label={badge.label} size="sm" live={false} />
                {:else}
                  <span>Never ran</span>
                {/if}
              </p>
              <p class="text-xs text-fg-secondary">Last 7 days: {usageText(loop)}</p>
            </SurfaceCard>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <section id="new-loop" aria-labelledby="new-loop-heading" class="space-y-4">
    <details open={templateGalleryOpen} class="rounded-card border border-border-subtle p-5">
      <summary class="cursor-pointer font-medium">
        <h2 id="new-loop-heading" class="inline">New loop</h2>
      </summary>
      <div class="mt-4 space-y-4">
        {#if data.chosen}
          {@const { slug, template, settings } = data.chosen}
          <SurfaceCard class="space-y-5">
            <div class="space-y-1">
              <h3 class="font-semibold">
                {template ? template.settings.name : "Your own loop"}
              </h3>
              <p class="text-sm text-fg-secondary">
                {template
                  ? template.purpose
                  : "Ask your own question. The agent looks for answers."}
                <a class={link} href={`?template=${ALL_TEMPLATES}#new-loop`}>All templates</a>
              </p>
              {#if template && template.pages !== "unused" && template.pages !== "optional"}
                <p class="text-sm text-fg-secondary">It needs an analyst runner with a browser.</p>
              {/if}
            </div>
            {#if template}
              <details class="text-sm text-fg-secondary">
                <summary class="cursor-pointer py-1">What each suggestion must show</summary>
                <p class="mt-1 max-w-3xl">{template.evidence}</p>
              </details>
            {/if}
            {#key slug}
              <LoopForm
                action={`?/create&template=${encodeURIComponent(slug)}`}
                {settings}
                pages={template?.pages ?? null}
                submitLabel="Create loop"
              />
            {/key}
          </SurfaceCard>
        {:else}
          <p class="text-sm text-fg-secondary">
            Start from a template and change what you like, or
            <a class={link} href={`?template=${OWN_LOOP}#new-loop`}>write your own loop</a>.
          </p>
          {#each areas as area (area.id)}
            <section aria-labelledby={`area-${area.id}`} class="space-y-3">
              <h3 id={`area-${area.id}`} class="text-sm font-semibold">{area.label}</h3>
              <ul class="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                {#each area.templates as template (template.slug)}
                  <li>
                    <a
                      href={`?template=${encodeURIComponent(template.slug)}#new-loop`}
                      class="surface-card block h-full space-y-1 rounded-control border
                             border-border-control p-4 transition-colors hover:border-fg-secondary"
                    >
                      <span class="block font-medium">{template.settings.name}</span>
                      <span class="block text-sm text-fg-secondary">{template.purpose}</span>
                    </a>
                  </li>
                {/each}
              </ul>
            </section>
          {/each}
        {/if}
      </div>
    </details>
  </section>

  <section aria-labelledby="context" class="space-y-4">
    <SectionHeading id="context" title="Context" />
    <p class="text-sm text-fg-secondary">
      Every loop of this project reads this before it runs. Repository files are read from the
      default branch with secrets masked.
    </p>
    {#if skippedFiles.length > 0}
      <AlertBanner tone="warning">
        Last run skipped {skippedFiles.length} context
        {skippedFiles.length === 1 ? "file" : "files"}:
        {skippedFiles.map(contextFileWarning).join("; ")}. The run completed normally.
      </AlertBanner>
    {/if}
    {#if data.context.length > 0}
      <ul class="divide-y divide-border-subtle rounded-card border border-border-subtle">
        {#each data.context as item (item.publicId)}
          {@const isEditing = editing?.id === item.publicId}
          {@const isSaving = isEditing && (editing?.isSending ?? false)}
          {@const isConfirming = removal?.id === item.publicId}
          {@const isSending = removal?.isSending ?? false}
          {@const editPanelId = `edit-context-form-${item.publicId}`}
          {@const confirmPanelId = `remove-context-confirm-${item.publicId}`}
          {@const latestFile =
            item.kind === "repo_file" && item.filePath
              ? (latestFileByPath.get(item.filePath) ?? null)
              : null}
          <li class="space-y-3 px-5 py-4">
            <div class="flex items-start justify-between gap-4">
              <div class="min-w-0 space-y-1">
                <p class="flex flex-wrap items-center gap-2">
                  <StatusBadge
                    tone="neutral"
                    label={labelOf(CONTEXT_KINDS, item.kind)}
                    size="sm"
                    live={false}
                  />
                  {#if item.kind === "repo_file" && item.asInstruction}
                    <StatusBadge tone="info" label="Instruction" size="sm" live={false} />
                  {/if}
                  {#if latestFile && latestFile.status !== "loaded"}
                    {@const fileBadge = contextFileStatusBadge(latestFile.status)}
                    <StatusBadge
                      tone={fileBadge.tone}
                      label={fileBadge.label}
                      size="sm"
                      live={false}
                    />
                  {/if}
                  {#if item.url}
                    <a class={[link, "wrap-anywhere"]} href={item.url} rel="noreferrer"
                      >{item.title}</a
                    >
                  {:else}
                    <span class="font-medium wrap-anywhere">{item.title}</span>
                  {/if}
                  {#if item.kind === "repo_file" && item.filePath}
                    <code class="text-xs font-mono text-fg-secondary wrap-anywhere"
                      >{item.filePath}</code
                    >
                  {/if}
                  {#if latestFile?.status === "loaded" && latestFile.commitSha}
                    <code
                      class="rounded border border-border-subtle bg-surface-subtle px-1.5 py-0.5
                             text-xs font-mono text-fg-secondary"
                      title={`Loaded at commit ${latestFile.commitSha}`}
                    >
                      {shortSha(latestFile.commitSha)}
                    </code>
                  {/if}
                </p>
                {#if item.body}
                  <p class="text-sm whitespace-pre-wrap text-fg-secondary wrap-anywhere">
                    {item.body}
                  </p>
                {/if}
              </div>
              <div class="flex shrink-0 items-center gap-2">
                {#if item.kind !== "design_system"}
                  <Button
                    id={`edit-context-trigger-${item.publicId}`}
                    type="button"
                    variant="secondary"
                    size="sm"
                    class="min-h-11 shrink-0"
                    aria-expanded={isEditing}
                    aria-controls={editPanelId}
                    aria-label={isEditing ? `Cancel editing ${item.title}` : `Edit ${item.title}`}
                    disabled={isSaving || isSending}
                    onclick={() => void toggleEdit(item)}
                  >
                    {isEditing ? "Cancel" : "Edit"}
                  </Button>
                {/if}
                <Button
                  id={`remove-context-trigger-${item.publicId}`}
                  type="button"
                  variant={isConfirming ? "secondary" : "danger"}
                  size="sm"
                  class="min-h-11 shrink-0"
                  aria-expanded={isConfirming}
                  aria-controls={confirmPanelId}
                  aria-label={isConfirming
                    ? `Cancel removing ${item.title}`
                    : `Remove ${item.title}`}
                  disabled={isSending || isSaving}
                  onclick={() => void toggleRemoval(item.publicId)}
                >
                  {isConfirming ? "Cancel" : "Remove"}
                </Button>
              </div>
            </div>
            {#if isEditing && editing}
              <div
                id={editPanelId}
                class="rounded-control border border-border-default bg-surface-subtle/50 p-4"
              >
                <form
                  method="POST"
                  action="?/edit"
                  class="space-y-4"
                  use:enhance={() => {
                    if (editing?.id === item.publicId) {
                      editing = { ...editing, isSending: true };
                    }
                    return async ({ result, update }) => {
                      let succeeded = false;
                      try {
                        await update();
                        succeeded = result.type === "success";
                      } finally {
                        if (succeeded) {
                          await closeEdit(item.publicId);
                        } else if (editing?.id === item.publicId) {
                          editing = { ...editing, isSending: false };
                        }
                      }
                    };
                  }}
                >
                  <HiddenInput name="id" value={item.publicId} />
                  <div class="grid gap-4 sm:grid-cols-[12rem_1fr]">
                    <SelectInput name="kind" label="Kind" bind:value={editing.kind}>
                      {#each WRITABLE_CONTEXT_KINDS as choice (choice.id)}
                        <option value={choice.id}>{choice.label}</option>
                      {/each}
                    </SelectInput>
                    <TextInput
                      name="title"
                      label="Title"
                      required
                      maxlength={LOOP_NAME_MAX_LENGTH}
                      bind:value={editing.title}
                    />
                  </div>
                  {#if editing.kind === "link"}
                    <TextInput
                      type="url"
                      name="url"
                      label="Address"
                      required
                      pattern="https://.*"
                      placeholder="https://"
                      bind:value={editing.url}
                    />
                  {:else if editing.kind === "repo_file"}
                    <TextInput
                      name="file_path"
                      label="File path"
                      required
                      maxlength={CONTEXT_FILE_PATH_MAX_LENGTH}
                      placeholder="docs/architecture.md"
                      class="font-mono"
                      bind:value={editing.filePath}
                    />
                    <CheckboxInput
                      name="as_instruction"
                      value="true"
                      label="Treat as instruction (default: read as data)"
                      description="Use for skills, playbooks, or rules the agent should follow."
                      bind:checked={editing.asInstruction}
                    />
                  {/if}
                  <TextareaInput
                    name="body"
                    label={editing.kind === "link"
                      ? "What it is (optional)"
                      : editing.kind === "repo_file"
                        ? "Description (optional)"
                        : "Text"}
                    required={editing.kind !== "link" && editing.kind !== "repo_file"}
                    rows={4}
                    maxlength={CONTEXT_BODY_MAX_LENGTH}
                    bind:value={editing.body}
                  />
                  <div class="flex flex-wrap items-center justify-end gap-2">
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      disabled={isSaving}
                      onclick={() => void closeEdit(item.publicId)}
                    >
                      Cancel
                    </Button>
                    <Button type="submit" size="sm" disabled={isSaving}>
                      {isSaving ? "Saving…" : "Save"}
                    </Button>
                  </div>
                </form>
              </div>
            {/if}
            {#if isConfirming}
              <div
                id={confirmPanelId}
                class="rounded-control border border-status-error-border bg-status-error-bg/40 p-3"
              >
                <form
                  method="POST"
                  action="?/remove"
                  class="flex flex-wrap items-center justify-between gap-3"
                  use:enhance={() => {
                    removal = { id: item.publicId, isSending: true };
                    return async ({ update }) => {
                      try {
                        await update();
                      } finally {
                        await closeRemoval(item.publicId);
                      }
                    };
                  }}
                >
                  <HiddenInput name="id" value={item.publicId} />
                  <p class="text-xs text-fg-primary wrap-anywhere">
                    Remove <span class="font-semibold">{item.title}</span>? Loops will no longer
                    read this context item.
                  </p>
                  <div class="flex flex-wrap items-center gap-2">
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      disabled={isSending}
                      bind:element={keepContextButton}
                      onclick={() => void closeRemoval(item.publicId)}
                    >
                      Keep
                    </Button>
                    <Button type="submit" variant="danger" size="sm" disabled={isSending}>
                      {isSending ? "Removing…" : "Confirm remove"}
                    </Button>
                  </div>
                </form>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    <details class="rounded-card border border-border-subtle p-5">
      <summary class="cursor-pointer font-medium">Add context</summary>
      <form
        method="POST"
        action="?/add"
        class="mt-5 space-y-4"
        use:enhance={() => {
          adding = true;
          return async ({ result, update }) => {
            try {
              await update();
              if (result.type === "success") {
                addAsInstruction = false;
              }
            } finally {
              adding = false;
            }
          };
        }}
      >
        <div class="grid gap-4 sm:grid-cols-[12rem_1fr]">
          <SelectInput name="kind" label="Kind" bind:value={kind}>
            {#each WRITABLE_CONTEXT_KINDS as choice (choice.id)}
              <option value={choice.id}>{choice.label}</option>
            {/each}
          </SelectInput>
          <TextInput name="title" label="Title" required maxlength={LOOP_NAME_MAX_LENGTH} />
        </div>
        {#if kind === "link"}
          <TextInput
            type="url"
            name="url"
            label="Address"
            required
            pattern="https://.*"
            placeholder="https://"
          />
        {:else if kind === "repo_file"}
          <TextInput
            name="file_path"
            label="File path"
            required
            maxlength={CONTEXT_FILE_PATH_MAX_LENGTH}
            placeholder="docs/architecture.md"
            class="font-mono"
          />
          <CheckboxInput
            name="as_instruction"
            value="true"
            label="Treat as instruction (default: read as data)"
            description="Use for skills, playbooks, or rules the agent should follow."
            bind:checked={addAsInstruction}
          />
        {/if}
        <TextareaInput
          name="body"
          label={kind === "link"
            ? "What it is (optional)"
            : kind === "repo_file"
              ? "Description (optional)"
              : "Text"}
          required={kind !== "link" && kind !== "repo_file"}
          rows={5}
          maxlength={CONTEXT_BODY_MAX_LENGTH}
        />
        <Button type="submit" variant="secondary" disabled={adding}>
          {adding ? "Adding…" : "Add"}
        </Button>
      </form>
    </details>
  </section>
</div>
