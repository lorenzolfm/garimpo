<script lang="ts">
  import WebhookDeliveryTable from "$lib/components/WebhookDeliveryTable.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
</script>

<section class="space-y-4">
  <div class="space-y-1">
    <SectionHeading title="Webhook Deliveries" />
    <p class="text-xs text-fg-secondary">
      Recent GitHub webhook deliveries routed to this project. Verified payloads are retained for 7
      days for inspection and replay.
    </p>
  </div>

  <WebhookDeliveryTable
    mode="project"
    basePath={`/projects/${data.project.slug}/webhooks`}
    deliveriesState={data.deliveriesState}
    selectedStatus={data.selectedStatus}
    selectedEvent={data.selectedEvent}
    beforeDeliveryId={data.beforeDeliveryId}
    {form}
  />
</section>
