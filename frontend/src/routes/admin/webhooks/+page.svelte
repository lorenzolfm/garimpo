<script lang="ts">
  import WebhookDeliveryTable from "$lib/components/WebhookDeliveryTable.svelte";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
</script>

<WebhookDeliveryTable
  mode="unmatched"
  basePath="/admin/webhooks"
  deliveriesState={data.deliveriesState}
  selectedStatus={data.selectedStatus}
  selectedEvent={data.selectedEvent}
  beforeDeliveryId={data.beforeDeliveryId}
  {form}
/>
