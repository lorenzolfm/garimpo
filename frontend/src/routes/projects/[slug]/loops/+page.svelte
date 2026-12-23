<script lang="ts">
  import { enhance } from "$app/forms";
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
    BETTER_PAGE,
    CONTEXT_BODY_MAX_LENGTH,
    CONTEXT_KINDS,
    LOOP_CADENCES,
    LOOP_NAME_MAX_LENGTH,
    TRUSTWORTHY_TESTS,
    WRITABLE_CONTEXT_KINDS,
    labelOf,
    usageText,
    type WritableContextKindName,
  } from "$lib/loops";
  import type { PageProps } from "./$types";

  let { data, form, params }: PageProps = $props();
  let kind = $state<WritableContextKindName>("link");
  let adding = $state(false);

  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";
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
    <details class="rounded-card border border-border-subtle p-5" open={data.loops.length === 0}>
      <summary class="cursor-pointer font-medium">New loop</summary>
      <div class="mt-5">
        <LoopForm action="?/create" settings={TRUSTWORTHY_TESTS} submitLabel="Create loop" />
      </div>
    </details>
    <details class="rounded-card border border-border-subtle p-5">
      <summary class="cursor-pointer font-medium">New design loop</summary>
      <div class="mt-5 space-y-5">
        <p class="text-sm text-fg-secondary">
          The agent looks at a page and draws two or three redesigns of it. You comment on them, ask
          for revisions and pick one. It needs an analyst runner with a browser.
        </p>
        <LoopForm action="?/create" settings={BETTER_PAGE} submitLabel="Create design loop" />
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
          <li class="flex items-start justify-between gap-4 px-5 py-4">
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
            <form method="POST" action="?/remove" use:enhance>
              <HiddenInput name="id" value={item.publicId} />
              <Button
                type="submit"
                variant="secondary"
                size="sm"
                class="min-h-11"
                aria-label={`Remove ${item.title}`}
              >
                Remove
              </Button>
            </form>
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
