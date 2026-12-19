import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  getWebhookDelivery,
  grpcCode,
  grpcProblem,
  listProjectWebhookDeliveries,
  parseId,
  replayWebhookDelivery,
} from "$lib/server/ci";
import {
  parseWebhookCursor,
  parseWebhookEventFilter,
  parseWebhookStatusFilter,
  type WebhookDeliveriesLoadState,
} from "$lib/webhooks";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ parent, locals, params, url }) => {
  const session = requireAuthenticatedSession(locals);
  const { project } = await parent();
  const projectId = parseId(project.id);
  const selectedStatus = parseWebhookStatusFilter(url.searchParams.get("status"));
  const selectedEvent = parseWebhookEventFilter(url.searchParams.get("event"));
  const beforeDeliveryId = parseWebhookCursor(url.searchParams.get("before"));

  let deliveriesState: WebhookDeliveriesLoadState;
  if (projectId === null || project.slug !== params.slug) {
    deliveriesState = { kind: "error", problem: "Invalid project identifier." };
  } else {
    try {
      const page = await listProjectWebhookDeliveries(session.token, projectId, {
        status: selectedStatus,
        eventName: selectedEvent,
        limit: 50,
        beforeDeliveryId,
      });
      deliveriesState = {
        kind: "loaded",
        deliveries: page.deliveries,
        nextBeforeDeliveryId: page.nextBeforeDeliveryId,
      };
    } catch (caught) {
      if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
        error(404, "No such project.");
      }
      deliveriesState = { kind: "error", problem: grpcProblem(caught) };
    }
  }

  return {
    pageTitle: `${project.slug} · Webhooks`,
    deliveriesState,
    selectedStatus,
    selectedEvent,
    beforeDeliveryId,
  };
};

export const actions: Actions = {
  inspect: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const deliveryId = readFormString(form, "deliveryId").trim();
    if (!deliveryId) {
      return fail(400, { intent: "error" as const, problem: "Missing webhook delivery ID." });
    }
    try {
      const inspected = await getWebhookDelivery(session.token, deliveryId);
      return { intent: "inspect" as const, inspected };
    } catch (caught) {
      const code = grpcCode(caught);
      const status = code === GrpcStatus.NOT_FOUND ? 404 : 502;
      return fail(status, { intent: "error" as const, problem: grpcProblem(caught) });
    }
  },
  replay: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const deliveryId = readFormString(form, "deliveryId").trim();
    if (!deliveryId) {
      return fail(400, { intent: "error" as const, problem: "Missing webhook delivery ID." });
    }
    try {
      const replayed = await replayWebhookDelivery(session.token, deliveryId);
      return { intent: "replay" as const, replayed, replayedSourceId: deliveryId };
    } catch (caught) {
      const code = grpcCode(caught);
      const status =
        code === GrpcStatus.NOT_FOUND ? 404 : code === GrpcStatus.FAILED_PRECONDITION ? 409 : 502;
      return fail(status, { intent: "error" as const, problem: grpcProblem(caught) });
    }
  },
};
