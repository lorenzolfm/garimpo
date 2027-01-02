<script lang="ts">
  import type { Snippet } from "svelte";
  import { horizontalScrollFades, NO_SCROLL_FADES } from "$lib/scroll-fades";

  interface Props {
    label: string;
    children: Snippet;
  }

  let { label, children }: Props = $props();

  let scrollerEl = $state<HTMLDivElement>();
  let contentEl = $state<HTMLDivElement>();
  let fades = $state.raw(NO_SCROLL_FADES);
  const canScroll = $derived(fades.showStartFade || fades.showEndFade);

  function updateFades() {
    fades = scrollerEl ? horizontalScrollFades(scrollerEl) : NO_SCROLL_FADES;
  }

  $effect(() => {
    if (!scrollerEl || !contentEl) {
      return;
    }
    const observer = new ResizeObserver(updateFades);
    observer.observe(scrollerEl);
    observer.observe(contentEl);
    return () => {
      observer.disconnect();
    };
  });
</script>

<div class="relative overflow-hidden rounded-md border border-border-subtle bg-canvas/70">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users scroll the content here.) -->
  <div
    bind:this={scrollerEl}
    onscroll={updateFades}
    tabindex={canScroll ? 0 : undefined}
    role="region"
    aria-label={label}
    class="peer relative overflow-x-auto scroll-p-1 rounded-[inherit]
           focus-visible:-outline-offset-2"
  >
    <div bind:this={contentEl} class="w-fit min-w-full">
      {@render children()}
    </div>
  </div>
  <div
    aria-hidden="true"
    data-scroll-fade="start"
    data-visible={fades.showStartFade ? "true" : "false"}
    class={[
      "pointer-events-none absolute inset-y-0 left-0 w-6 bg-linear-to-r from-canvas",
      "to-transparent transition-opacity duration-150 peer-focus-visible:inset-y-0.5",
      "peer-focus-visible:left-0.5 peer-focus-visible:rounded-l-sm",
      fades.showStartFade ? "opacity-100" : "opacity-0",
    ]}
  ></div>
  <div
    aria-hidden="true"
    data-scroll-fade="end"
    data-visible={fades.showEndFade ? "true" : "false"}
    class={[
      "pointer-events-none absolute inset-y-0 right-0 w-6 bg-linear-to-l from-canvas",
      "to-transparent transition-opacity duration-150 peer-focus-visible:inset-y-0.5",
      "peer-focus-visible:right-0.5 peer-focus-visible:rounded-r-sm",
      fades.showEndFade ? "opacity-100" : "opacity-0",
    ]}
  ></div>
</div>
