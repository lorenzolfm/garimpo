import { requireAuthenticatedSession } from "$lib/server/auth";
import { listProjectWebhookDeliveries, parseId } from "$lib/server/ci";
import {
  loadWebhookDeliveriesState,
  parseWebhookDeliveryFilters,
  webhookDeliveryActions,
} from "$lib/server/webhooks";
import type { WebhookDeliveriesLoadState } from "$lib/webhooks";
import { error } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ parent, locals, params, url }) => {
  const session = requireAuthenticatedSession(locals);
  const { project } = await parent();
  const projectId = parseId(project.id);
  const { selectedStatus, selectedEvent, beforeDeliveryId } = parseWebhookDeliveryFilters(
    url.searchParams,
  );

  let deliveriesState: WebhookDeliveriesLoadState;
  if (projectId === null || project.slug !== params.slug) {
    deliveriesState = { kind: "error", problem: "Invalid project identifier." };
  } else {
    deliveriesState = await loadWebhookDeliveriesState(
      () =>
        listProjectWebhookDeliveries(session.token, projectId, {
          status: selectedStatus,
          eventName: selectedEvent,
          limit: 50,
          beforeDeliveryId,
        }),
      {
        onNotFound: () => error(404, "No such project."),
      },
    );
  }

  return {
    pageTitle: `${project.slug} · Webhooks`,
    deliveriesState,
    selectedStatus,
    selectedEvent,
    beforeDeliveryId,
  };
};

export const actions: Actions = webhookDeliveryActions;
