<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { isInternal, type EventView } from "$lib/inbox-item";

  let { summary, events }: { summary: string; events: EventView[] } = $props();

  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";
</script>

<div class="space-y-5">
  <p class="max-w-3xl leading-relaxed wrap-anywhere">{summary}</p>
  <ol class="space-y-5">
    {#each events as event, index}
      <li class="grid grid-cols-[2rem_1fr] gap-3">
        <span
          aria-hidden="true"
          class="inline-flex h-7 w-7 items-center justify-center rounded-full border
                 border-border-default font-mono text-xs text-fg-secondary">{index + 1}</span
        >
        <div class="min-w-0 space-y-1">
          <p class="font-medium wrap-anywhere">
            {event.title}
            {#if event.isByPerson}
              <span class="font-normal text-fg-secondary">by {event.email ?? "a person"}</span>
            {/if}
          </p>
          <p class="text-xs text-fg-secondary"><Timestamp iso={event.at} /></p>
          {#if event.text}
            <p class="text-sm whitespace-pre-wrap wrap-anywhere">{event.text}</p>
          {/if}
          {#if event.points.length > 0}
            <ul class="list-disc space-y-1 pl-5 text-sm text-fg-secondary">
              {#each event.points as point}
                <li class="wrap-anywhere">{point}</li>
              {/each}
            </ul>
          {/if}
          {#if event.url}
            <a
              class={[link, "text-sm"]}
              href={event.url}
              rel={isInternal(event.url) ? undefined : "noopener noreferrer"}>Open it</a
            >
          {/if}
        </div>
      </li>
    {/each}
  </ol>
</div>
