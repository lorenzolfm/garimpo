import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import { getWebhookDelivery, grpcCode, grpcProblem, replayWebhookDelivery } from "$lib/server/ci";
import {
  parseWebhookCursor,
  parseWebhookEventFilter,
  parseWebhookStatusFilter,
  type WebhookDeliveriesLoadState,
  type WebhookDeliveryStatusName,
  type WebhookDeliveryView,
} from "$lib/webhooks";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { fail } from "@sveltejs/kit";

export interface WebhookDeliveryFilters {
  selectedStatus: WebhookDeliveryStatusName | null;
  selectedEvent: string | null;
  beforeDeliveryId: string | null;
}

export interface WebhookDeliveriesPage {
  deliveries: WebhookDeliveryView[];
  nextBeforeDeliveryId: string | null;
}

export function parseWebhookDeliveryFilters(searchParams: URLSearchParams): WebhookDeliveryFilters {
  return {
    selectedStatus: parseWebhookStatusFilter(searchParams.get("status")),
    selectedEvent: parseWebhookEventFilter(searchParams.get("event")),
    beforeDeliveryId: parseWebhookCursor(searchParams.get("before")),
  };
}

export async function loadWebhookDeliveriesState(
  fetchPage: () => Promise<WebhookDeliveriesPage>,
  options: { onNotFound?: () => never } = {},
): Promise<WebhookDeliveriesLoadState> {
  try {
    const page = await fetchPage();
    return {
      kind: "loaded",
      deliveries: page.deliveries,
      nextBeforeDeliveryId: page.nextBeforeDeliveryId,
    };
  } catch (caught) {
    if (options.onNotFound && grpcCode(caught) === GrpcStatus.NOT_FOUND) {
      options.onNotFound();
    }
    return { kind: "error", problem: grpcProblem(caught) };
  }
}

interface WebhookActionEvent {
  locals: App.Locals;
  request: Request;
}

async function readDeliveryActionInput(
  locals: App.Locals,
  request: Request,
): Promise<
  | { ok: true; token: string; deliveryId: string }
  | { ok: false; failure: ReturnType<typeof fail<{ intent: "error"; problem: string }>> }
> {
  const session = requireAuthenticatedSession(locals);
  const form = await request.formData();
  const deliveryId = readFormString(form, "deliveryId").trim();
  if (!deliveryId) {
    return {
      ok: false,
      failure: fail(400, { intent: "error" as const, problem: "Missing webhook delivery ID." }),
    };
  }
  return { ok: true, token: session.token, deliveryId };
}

export const webhookDeliveryActions = {
  inspect: async ({ locals, request }: WebhookActionEvent) => {
    const input = await readDeliveryActionInput(locals, request);
    if (!input.ok) {
      return input.failure;
    }
    try {
      const inspected = await getWebhookDelivery(input.token, input.deliveryId);
      return { intent: "inspect" as const, inspected };
    } catch (caught) {
      const code = grpcCode(caught);
      const status = code === GrpcStatus.NOT_FOUND ? 404 : 502;
      return fail(status, { intent: "error" as const, problem: grpcProblem(caught) });
    }
  },
  replay: async ({ locals, request }: WebhookActionEvent) => {
    const input = await readDeliveryActionInput(locals, request);
    if (!input.ok) {
      return input.failure;
    }
    try {
      const replayed = await replayWebhookDelivery(input.token, input.deliveryId);
      return { intent: "replay" as const, replayed, replayedSourceId: input.deliveryId };
    } catch (caught) {
      const code = grpcCode(caught);
      const status =
        code === GrpcStatus.NOT_FOUND ? 404 : code === GrpcStatus.FAILED_PRECONDITION ? 409 : 502;
      return fail(status, { intent: "error" as const, problem: grpcProblem(caught) });
    }
  },
};
