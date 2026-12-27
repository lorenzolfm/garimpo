<script lang="ts">
  import { page } from "$app/state";
  import { SurfaceCard } from "$lib/components/ui";
  import { parseErrorId } from "$lib/error-id";

  const copy = $derived(
    page.status === 404
      ? {
          heading: "Page not found",
          description:
            "The page you requested does not exist or may have moved. " +
            "Return to the overview or try loading this page again.",
        }
      : {
          heading: "Something went wrong",
          description:
            "Something went wrong while loading this page. " +
            "Return to the overview or try loading this page again.",
        },
  );
  const errorId = $derived(parseErrorId(page.error?.errorId));

  function tryAgain() {
    window.location.reload();
  }
</script>

<div class="flex justify-center pt-16 pb-8">
  <SurfaceCard as="section" ariaLabelledby="error-heading" class="w-full max-w-lg">
    <p class="font-mono text-xs font-medium tracking-wider text-fg-secondary">
      Error {page.status}
    </p>
    <h1 id="error-heading" class="mt-2 text-2xl font-semibold tracking-tight text-fg-primary">
      {copy.heading}
    </h1>
    <p class="mt-3 text-sm leading-relaxed text-fg-secondary">
      {copy.description}
    </p>
    {#if errorId !== null}
      <p class="mt-4 font-mono text-xs text-fg-muted">
        Error reference: <span class="text-fg-secondary">{errorId}</span>
      </p>
    {/if}
    <div class="mt-6 flex flex-wrap items-center gap-3">
      <a
        href="/"
        class="inline-flex min-h-11 items-center rounded-control border border-accent-border
               bg-accent px-4 text-sm font-medium text-accent-text transition-colors
               hover:bg-accent-hover"
      >
        Back to Overview
      </a>
      <button
        type="button"
        onclick={tryAgain}
        class="inline-flex min-h-11 cursor-pointer items-center rounded-control border
               border-border-control bg-surface-elevated px-4 text-sm font-medium text-fg-primary
               transition-colors hover:border-fg-secondary hover:bg-surface"
      >
        Try again
      </button>
    </div>
  </SurfaceCard>
</div>
