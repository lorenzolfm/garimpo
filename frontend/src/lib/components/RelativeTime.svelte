<script lang="ts">
  import { formatTimestamp } from "$lib/format";
  import { ageText } from "$lib/inbox";
  import { viewerZone } from "$lib/viewer-zone";

  let {
    iso,
    now,
    text = ageText,
  }: {
    iso: string;
    now: number;
    text?: (iso: string, now: number) => string;
  } = $props();
</script>

<time datetime={iso} title={formatTimestamp(iso, $viewerZone)}>{text(iso, now)}</time>
