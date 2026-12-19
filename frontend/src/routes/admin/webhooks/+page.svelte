<script lang="ts">
  import WebhookDeliveryTable from "$lib/components/WebhookDeliveryTable.svelte";
  import { AdminSubNav, PageHeader } from "$lib/components/ui";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
</script>

<div class="space-y-6">
  <PageHeader title="Unmatched Webhooks" compact>
    Invalid-signature, malformed, and unregistered-repository webhook failures. Unverified request
    bodies are never persisted.
  </PageHeader>

  <AdminSubNav current="/admin/webhooks" />

  <WebhookDeliveryTable
    mode="unmatched"
    basePath="/admin/webhooks"
    deliveriesState={data.deliveriesState}
    selectedStatus={data.selectedStatus}
    selectedEvent={data.selectedEvent}
    beforeDeliveryId={data.beforeDeliveryId}
    {form}
  />
</div>
