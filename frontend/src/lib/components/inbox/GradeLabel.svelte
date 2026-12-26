<script lang="ts">
  import { INBOX_GRADES, labelIn, type InboxGradeName } from "$lib/inbox";
  import InboxIcon from "./InboxIcon.svelte";

  let { grade, reason }: { grade: InboxGradeName; reason?: string } = $props();

  const TONES: Record<InboxGradeName, string> = {
    critical: "text-status-error-text",
    high: "text-status-warning-text",
    medium: "text-status-info-text",
    low: "text-fg-secondary",
  };
</script>

<span
  title={reason}
  class={["inline-flex items-center gap-1 text-xs font-medium whitespace-nowrap", TONES[grade]]}
>
  <InboxIcon name={grade} class="h-3.5 w-3.5" />
  {labelIn(INBOX_GRADES, grade)}
</span>
