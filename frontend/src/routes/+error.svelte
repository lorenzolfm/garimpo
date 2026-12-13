<script lang="ts">
  import { page } from "$app/state";
  import { SurfaceCard } from "$lib/components/ui";

  const notFound = $derived(page.status === 404);
</script>

<div class="flex justify-center pt-16 pb-8">
  <SurfaceCard as="section" ariaLabelledby="error-heading" class="w-full max-w-md">
    <p class="font-mono text-sm font-semibold tracking-wider text-accent">{page.status}</p>
    <h1 id="error-heading" class="mt-2 text-2xl font-semibold tracking-tight text-fg-primary">
      {notFound ? "Page not found" : "Something went wrong"}
    </h1>
    <p class="mt-3 text-sm leading-relaxed text-fg-secondary">
      {notFound
        ? "There is no page at this address. Check the URL or go back to the overview."
        : "This page failed to load. Go back to the overview and try again."}
    </p>
    <a
      href="/"
      class="mt-6 inline-flex min-h-11 items-center rounded-control bg-accent px-4 text-sm
             font-medium text-canvas transition-colors hover:bg-accent-hover"
    >
      Back to Overview
    </a>
  </SurfaceCard>
</div>
