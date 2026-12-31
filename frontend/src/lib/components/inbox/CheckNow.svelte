<script lang="ts">
  import { enhance } from "$app/forms";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import {
    CHECKS_HREF,
    activityText,
    lastCheckedAt,
    neverChecked,
    type SourceCheckView,
  } from "$lib/inbox";

  interface Props {
    checks: SourceCheckView[];
    now: number;
    action: string;
    compact?: boolean;
  }

  let { checks, now, action, compact = false }: Props = $props();

  let isChecking = $state(false);
  const last = $derived(lastCheckedAt(checks));
  const never = $derived(neverChecked(checks));
</script>

<div class={compact ? "flex items-center gap-2" : "space-y-1.5 text-sm text-fg-secondary"}>
  <form
    method="POST"
    {action}
    use:enhance={({ cancel }) => {
      if (isChecking) {
        cancel();
        return;
      }
      isChecking = true;
      return async ({ update }) => {
        try {
          await update({ reset: false });
        } finally {
          isChecking = false;
        }
      };
    }}
  >
    <Button
      type="submit"
      variant="primary"
      size="sm"
      class="min-h-11 shrink-0 whitespace-nowrap sm:min-h-8"
      disabled={isChecking}
    >
      {isChecking ? "Checking…" : "Check now"}
    </Button>
  </form>
  <p role="status" class="sr-only">
    {isChecking ? "Checking for problems. This can take a few minutes." : ""}
  </p>
  {#if !compact}
    <p>
      {#if last}
        Last checked <RelativeTime iso={last} {now} text={activityText} />.
        {#if never.length > 0}{never.join(" and ")} never ran.{/if}
      {:else}
        Never checked.
      {/if}
    </p>
    <p>
      <a
        href={CHECKS_HREF}
        class="inline-flex min-h-11 items-center text-fg-primary underline underline-offset-2
               hover:decoration-2 sm:min-h-0"
      >
        Checks and learning
      </a>
    </p>
  {/if}
</div>
