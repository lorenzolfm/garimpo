import { requireAuthenticatedSession } from "$lib/server/auth";
import { listUnmatchedWebhookDeliveries } from "$lib/server/ci";
import {
  loadWebhookDeliveriesState,
  parseWebhookDeliveryFilters,
  webhookDeliveryActions,
} from "$lib/server/webhooks";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, url }) => {
  const session = requireAuthenticatedSession(locals);
  const { selectedStatus, selectedEvent, beforeDeliveryId } = parseWebhookDeliveryFilters(
    url.searchParams,
  );

  const deliveriesState = await loadWebhookDeliveriesState(() =>
    listUnmatchedWebhookDeliveries(session.token, {
      status: selectedStatus,
      eventName: selectedEvent,
      limit: 50,
      beforeDeliveryId,
    }),
  );

  return {
    pageTitle: "Unmatched Webhooks",
    deliveriesState,
    selectedStatus,
    selectedEvent,
    beforeDeliveryId,
  };
};

export const actions: Actions = webhookDeliveryActions;
