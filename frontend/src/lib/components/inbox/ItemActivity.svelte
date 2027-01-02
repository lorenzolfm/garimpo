<script lang="ts">
  import InlineCode from "$lib/components/InlineCode.svelte";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import { isInternal, type EventView } from "$lib/inbox-item";

  interface Props {
    summary: string;
    events: EventView[];
    now: number;
  }

  let { summary, events, now }: Props = $props();

  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
</script>

<div class="space-y-5">
  <p class="max-w-3xl leading-relaxed wrap-anywhere"><InlineCode text={summary} /></p>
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
          <p class="text-xs text-fg-secondary"><RelativeTime iso={event.at} {now} /></p>
          {#if event.text}
            <p class="text-sm whitespace-pre-wrap wrap-anywhere">
              <InlineCode text={event.text} />
            </p>
          {/if}
          {#if event.points.length > 0}
            <ul class="list-disc space-y-1 pl-5 text-sm text-fg-secondary">
              {#each event.points as point}
                <li class="wrap-anywhere"><InlineCode text={point} /></li>
              {/each}
            </ul>
          {/if}
          {#if event.url}
            {@const external = !isInternal(event.url)}
            <a
              class={[link, "inline-flex min-h-11 items-center text-sm sm:min-h-7"]}
              href={event.url}
              aria-label={external
                ? `Open it: ${event.title} (opens in new tab)`
                : `Open it: ${event.title}`}
              target={external ? "_blank" : undefined}
              rel={external ? "noopener noreferrer" : undefined}>Open it</a
            >
          {/if}
        </div>
      </li>
    {/each}
  </ol>
</div>
