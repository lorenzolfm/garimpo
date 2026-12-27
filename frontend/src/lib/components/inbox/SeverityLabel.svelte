<script lang="ts">
  import { gradeOfSeverity, severityLabel } from "$lib/inbox";
  import GradeLabel from "./GradeLabel.svelte";

  let { severity }: { severity: string } = $props();

  const grade = $derived(gradeOfSeverity(severity));
</script>

{#if grade}
  <GradeLabel {grade} />
{:else}
  <span class="text-xs whitespace-nowrap text-fg-secondary">{severityLabel(severity)}</span>
{/if}
