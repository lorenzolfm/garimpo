<script lang="ts">
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import { runPriorityBadge, type RunPriorityContext } from "$lib/runs";

  interface Props {
    run: RunPriorityContext;
  }

  let { run }: Props = $props();

  const badge = $derived(runPriorityBadge(run));
</script>

{#if badge !== null}
  <StatusBadge {...badge} size="sm" live={false} />
  {#if run.prSenderIsBot === true}
    <span
      title="Pull request event sent by a bot"
      class="rounded-control border border-border-default bg-surface-elevated px-1.5 py-0.5
             font-mono text-[10px] text-fg-secondary"
    >
      bot
    </span>
  {/if}
{/if}
