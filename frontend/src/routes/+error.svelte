<script lang="ts">
  import { page } from "$app/state";

  const GENERIC_MESSAGES = new Set(["not found", "internal error", "internal server error"]);

  const status = $derived(page.status);
  const isNotFound = $derived(status === 404);
  const heading = $derived(isNotFound ? "Page not found" : "Something went wrong");

  const description = $derived.by(() => {
    const raw = page.error?.message?.trim();
    if (raw && !GENERIC_MESSAGES.has(raw.toLowerCase())) {
      return raw;
    }

    return isNotFound
      ? "The route you requested does not exist in the garimpo control plane. Check the URL or return to the overview."
      : "An unexpected error occurred while loading this page. Try returning to the overview.";
  });
</script>

<svelte:head>
  <title>{status} · garimpo</title>
</svelte:head>

<div class="flex justify-center pt-16 pb-8">
  <section
    aria-labelledby="error-heading"
    class="w-full max-w-md rounded-lg border border-zinc-800 bg-zinc-900/50 p-8"
  >
    <p class="font-mono text-sm font-semibold tracking-wider text-amber-400">
      {status}
    </p>
    <h1 id="error-heading" class="mt-2 text-2xl font-semibold tracking-tight text-zinc-100">
      {heading}
    </h1>
    <p class="mt-3 text-sm leading-relaxed text-zinc-400">
      {description}
    </p>
    <div class="mt-6">
      <a
        href="/"
        class="inline-flex items-center justify-center rounded-md bg-amber-500 px-4 py-2 text-sm font-medium text-zinc-950 hover:bg-amber-400 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-amber-400"
      >
        Back to Overview
      </a>
    </div>
  </section>
</div>
