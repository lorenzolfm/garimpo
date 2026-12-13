<script lang="ts">
  import { page } from "$app/state";

  const notFound = $derived(page.status === 404);
</script>

<div class="flex justify-center pt-16 pb-8">
  <section
    aria-labelledby="error-heading"
    class="w-full max-w-md rounded-lg border border-zinc-800 bg-zinc-900/50 p-8"
  >
    <p class="font-mono text-sm font-semibold tracking-wider text-amber-400">{page.status}</p>
    <h1 id="error-heading" class="mt-2 text-2xl font-semibold tracking-tight text-zinc-100">
      {notFound ? "Page not found" : "Something went wrong"}
    </h1>
    <p class="mt-3 text-sm leading-relaxed text-zinc-400">
      {notFound
        ? "There is no page at this address. Check the URL or go back to the overview."
        : "This page failed to load. Go back to the overview and try again."}
    </p>
    <a
      href="/"
      class="mt-6 inline-flex min-h-11 items-center rounded-md bg-amber-500 px-4 text-sm
             font-medium text-zinc-950 transition-colors hover:bg-amber-400"
    >
      Back to Overview
    </a>
  </section>
</div>
