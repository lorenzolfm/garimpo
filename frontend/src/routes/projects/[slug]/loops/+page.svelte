<script lang="ts">
  import { enhance } from "$app/forms";
  import { tick } from "svelte";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import LoopForm from "$lib/components/loops/LoopForm.svelte";
  import {
    AlertBanner,
    Button,
    HiddenInput,
    SectionHeading,
    SelectInput,
    StatusBadge,
    SurfaceCard,
    TextInput,
    TextareaInput,
  } from "$lib/components/ui";
  import { analysisStateBadge } from "$lib/analyses";
  import {
    CONTEXT_BODY_MAX_LENGTH,
    CONTEXT_KINDS,
    LOOP_CADENCES,
    LOOP_NAME_MAX_LENGTH,
    OWN_LOOP,
    WRITABLE_CONTEXT_KINDS,
    labelOf,
    templatesByArea,
    usageText,
    type WritableContextKindName,
  } from "$lib/loops";
  import type { PageProps } from "./$types";

  let { data, form, params }: PageProps = $props();
  let kind = $state<WritableContextKindName>("link");
  let adding = $state(false);
  let confirmingRemoveId = $state<string | null>(null);
  let removingId = $state<string | null>(null);
  let keepContextButton = $state<HTMLButtonElement | undefined>(undefined);
  const areas = $derived(templatesByArea(data.templates));
  const templateGalleryOpen = $derived(data.loops.length === 0 || data.chosen !== null);

  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";

  async function cancelRemove() {
    const previousId = confirmingRemoveId;
    confirmingRemoveId = null;
    await tick();
    if (previousId) {
      document.getElementById(`remove-context-trigger-${previousId}`)?.focus();
    }
  }

  async function toggleRemove(itemId: string) {
    if (confirmingRemoveId === itemId) {
      await cancelRemove();
      return;
    }
    confirmingRemoveId = itemId;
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
                  <span>Last run <Timestamp iso={loop.lastRun.requestedAt} /></span>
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
      <summary id="new-loop-heading" class="cursor-pointer font-medium">New loop</summary>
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
                <a class={link} href={`/projects/${params.slug}/loops#new-loop`}>All templates</a>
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
                             border-border-subtle p-4 transition-colors hover:border-border-strong"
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
      Every loop of this project reads this before it runs. It sees the address of a link and your
      description, but it can't open the page. Don't put secrets here.
    </p>
    {#if data.context.length > 0}
      <ul class="divide-y divide-border-subtle rounded-card border border-border-subtle">
        {#each data.context as item (item.publicId)}
          {@const isConfirming = confirmingRemoveId === item.publicId}
          {@const confirmPanelId = `remove-context-confirm-${item.publicId}`}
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
                  {#if item.url}
                    <a class={[link, "wrap-anywhere"]} href={item.url} rel="noreferrer"
                      >{item.title}</a
                    >
                  {:else}
                    <span class="font-medium wrap-anywhere">{item.title}</span>
                  {/if}
                </p>
                {#if item.body}
                  <p class="text-sm whitespace-pre-wrap text-fg-secondary wrap-anywhere">
                    {item.body}
                  </p>
                {/if}
              </div>
              <Button
                id={`remove-context-trigger-${item.publicId}`}
                type="button"
                variant={isConfirming ? "secondary" : "danger"}
                size="sm"
                class="min-h-11 shrink-0"
                aria-expanded={isConfirming}
                aria-controls={confirmPanelId}
                aria-label={isConfirming ? `Cancel removing ${item.title}` : `Remove ${item.title}`}
                disabled={removingId !== null}
                onclick={() => void toggleRemove(item.publicId)}
              >
                {isConfirming ? "Cancel" : "Remove"}
              </Button>
            </div>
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
                    removingId = item.publicId;
                    return async ({ update }) => {
                      try {
                        await update();
                      } finally {
                        removingId = null;
                        if (confirmingRemoveId === item.publicId) {
                          confirmingRemoveId = null;
                        }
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
                      disabled={removingId !== null}
                      bind:element={keepContextButton}
                      onclick={() => void cancelRemove()}
                    >
                      Keep
                    </Button>
                    <Button type="submit" variant="danger" size="sm" disabled={removingId !== null}>
                      {removingId === item.publicId ? "Removing…" : "Confirm remove"}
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
          return async ({ update }) => {
            try {
              await update();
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
        {/if}
        <TextareaInput
          name="body"
          label={kind === "link" ? "What it is (optional)" : "Text"}
          required={kind !== "link"}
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
