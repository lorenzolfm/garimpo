import { parseId } from "$lib/server/ci";
import { control, unary } from "$lib/server/grpc";
import { runBrokerRegistry, type RunStreamClient } from "$lib/server/run-broker";
import { error } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

function runStreamClient(): RunStreamClient {
  const client = control();
  return {
    watchRun: (request) => client.watchRun(request),
    streamJobLogs: (request) => client.streamJobLogs(request),
    getJobTestTimings: (request) => unary(client, client.getJobTestTimings, request),
    listRunAnnotations: (request) => unary(client, client.listRunAnnotations, request),
  };
}

export const GET: RequestHandler = ({ params, request }) => {
  const runId = parseId(params.id);
  if (runId === null) {
    error(404, "No such run.");
  }
  return runBrokerRegistry.openEventStream(runId, request, runStreamClient());
};
