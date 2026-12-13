<script lang="ts">
  import { page } from "$app/state";
  import { SurfaceCard } from "$lib/components/ui";

  const notFound = $derived(page.status === 404);
  const errorId = $derived(page.error?.errorId?.trim());

  function tryAgain() {
    window.location.reload();
  }
</script>

<div class="flex justify-center pt-16 pb-8">
  <SurfaceCard as="section" ariaLabelledby="error-heading" class="w-full max-w-lg">
    <p class="font-mono text-xs font-medium tracking-wider text-accent">Error {page.status}</p>
    <h1 id="error-heading" class="mt-2 text-2xl font-semibold tracking-tight text-fg-primary">
      {notFound ? "Page not found" : "Something went wrong"}
    </h1>
    <p class="mt-3 text-sm leading-relaxed text-fg-secondary">
      {#if notFound}
        The page you requested does not exist or may have moved. Return to the overview or try
        loading this page again.
      {:else}
        Something went wrong while loading this page. Return to the overview or try loading this
        page again.
      {/if}
    </p>
    {#if errorId}
      <p class="mt-4 font-mono text-xs text-fg-muted">
        Error reference: <span class="text-fg-secondary">{errorId}</span>
      </p>
    {/if}
    <div class="mt-6 flex flex-wrap items-center gap-3">
      <a
        href="/"
        class="inline-flex min-h-11 items-center rounded-control bg-accent px-4 text-sm
               font-medium text-canvas transition-colors hover:bg-accent-hover"
      >
        Back to Overview
      </a>
      <button
        type="button"
        onclick={tryAgain}
        class="inline-flex min-h-11 cursor-pointer items-center rounded-control border
               border-border-default bg-surface-elevated px-4 text-sm font-medium text-fg-primary
               transition-colors hover:border-border-strong hover:bg-surface"
      >
        Try again
      </button>
    </div>
  </SurfaceCard>
</div>
