<script lang="ts">
  import InlineCode from "$lib/components/InlineCode.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import { headerClaims, solutionToShow, type ItemView } from "$lib/inbox-item";

  interface Props {
    item: ItemView;
    onsource: (id: string) => void;
    onsolution: (index: number) => void;
  }

  let { item, onsource, onsolution }: Props = $props();

  const sources = $derived(new Map(item.sources.map((source) => [source.id, source])));
  const claims = $derived(headerClaims(item));
  const solution = $derived(solutionToShow(item));
  const index = $derived(item.solutions.indexOf(solution));
  const summary = $derived(solution.summary);
  const heading = "text-xs font-semibold text-fg-secondary";
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
</script>

{#snippet chips(ids: string[])}
  {#each ids as id (id)}
    {@const source = sources.get(id)}
    {#if source}
      <Button
        variant="plain"
        aria-label={`Source: ${source.label}`}
        onclick={() => onsource(id)}
        class="mr-1 mb-1 inline-flex min-h-11 min-w-11 items-center justify-center rounded-full
               border border-border-control px-3 align-baseline text-xs text-fg-primary
               hover:border-fg-primary sm:mb-0 sm:min-h-6 sm:min-w-0 sm:px-2"
      >
        {source.label}
      </Button>
    {/if}
  {/each}
{/snippet}

{#snippet jump(text: string)}
  <a
    class={link}
    href={`#solution-${index + 1}`}
    onclick={(event) => {
      event.preventDefault();
      onsolution(index);
    }}>{text}</a
  >
{/snippet}

<dl class="grid gap-x-6 gap-y-4 leading-relaxed lg:grid-cols-3">
  {#if item.whatIsWrong}
    <div class="space-y-1">
      <dt class={heading}>What is wrong</dt>
      <dd class="whitespace-pre-wrap wrap-anywhere">
        <InlineCode text={item.whatIsWrong} />
        {@render chips(claims.wrongSourceIds)}
      </dd>
    </div>
  {/if}
  {#if item.whyItMatters}
    <div class="space-y-1">
      <dt class={heading}>Why it matters</dt>
      <dd class="whitespace-pre-wrap wrap-anywhere"><InlineCode text={item.whyItMatters} /></dd>
    </div>
  {/if}
  <div class="space-y-1">
    <dt class={heading}>What to do</dt>
    {#if item.noRecommendation}
      <dd class="space-y-1 wrap-anywhere">
        <p class="whitespace-pre-wrap"><InlineCode text={item.noRecommendation} /></p>
        <p class="text-sm">{@render jump("See where to start")}</p>
      </dd>
    {:else}
      <dd class="space-y-1 wrap-anywhere">
        <p class="font-medium">{@render jump(solution.title)}</p>
        {#if summary}
          <p class="line-clamp-4 text-sm text-fg-secondary">
            <InlineCode text={summary} />
          </p>
        {/if}
      </dd>
    {/if}
  </div>
</dl>

{#if claims.others.length > 0}
  <section aria-label="What garimpo found" class="max-w-3xl space-y-1.5 text-sm leading-relaxed">
    <h2 class={heading}>What garimpo found</h2>
    {#each claims.others as claim}
      <p class="whitespace-pre-wrap wrap-anywhere">
        <InlineCode text={claim.text} />
        {@render chips(claim.sourceIds)}
      </p>
    {/each}
  </section>
{/if}
