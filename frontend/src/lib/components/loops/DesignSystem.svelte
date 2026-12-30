<script lang="ts">
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { swatch, type DesignSystemView } from "$lib/design-canvas";

  interface Props {
    system: DesignSystemView;
  }

  let { system }: Props = $props();

  const groups = $derived(
    [
      { label: "Colors", tokens: system.colors },
      { label: "Fonts", tokens: system.fonts },
      { label: "Type sizes", tokens: system.typeSizes },
      { label: "Spacing", tokens: system.spacing },
      { label: "Corners", tokens: system.radii },
      { label: "Components", tokens: system.components },
    ].filter((group) => group.tokens.length > 0),
  );
</script>

<SurfaceCard as="section" ariaLabelledby="design-system" class="space-y-5">
  <SectionHeading id="design-system" title="Design system of the page" />
  <p class="text-sm text-fg-secondary">
    garimpo read this from the page. It is in the project's context, so the next proposals start
    from it.
  </p>
  <dl class="grid gap-5 md:grid-cols-2 xl:grid-cols-3">
    {#each groups as group (group.label)}
      <div class="min-w-0 space-y-2">
        <dt class="text-xs font-semibold text-fg-secondary">{group.label}</dt>
        <dd>
          <ul class="flex flex-wrap gap-2">
            {#each group.tokens as token (token.value)}
              {@const color = swatch(token.value)}
              <li
                class="inline-flex min-w-0 items-center gap-2 rounded-control border
                       border-border-subtle px-2 py-1 font-mono text-xs"
              >
                {#if color !== null}
                  <span
                    aria-hidden="true"
                    class="h-4 w-4 shrink-0 rounded-sm border border-border-strong"
                    style:background-color={color}
                  ></span>
                {/if}
                <span class="wrap-anywhere">{token.value}</span>
                <span class="text-fg-secondary">{token.uses}×</span>
              </li>
            {/each}
          </ul>
        </dd>
      </div>
    {/each}
  </dl>
  {#if system.inconsistencies.length > 0}
    <div class="space-y-2">
      <SectionHeading title="Inconsistencies" level="h3" />
      <ul class="list-disc space-y-1 pl-5 text-sm">
        {#each system.inconsistencies as inconsistency}
          <li class="wrap-anywhere">{inconsistency}</li>
        {/each}
      </ul>
    </div>
  {/if}
</SurfaceCard>
