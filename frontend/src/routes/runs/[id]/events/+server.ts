import { parseId } from "$lib/server/ci";
import { control } from "$lib/server/grpc";
import { runBrokerRegistry } from "$lib/server/run-broker";
import { error } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const GET: RequestHandler = ({ params, request }) => {
  const runId = parseId(params.id);
  if (runId === null) {
    error(404, "No such run.");
  }
  return runBrokerRegistry.openEventStream(runId, request, control());
};
