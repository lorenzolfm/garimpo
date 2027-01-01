import { requireAuthenticatedSession } from "$lib/server/auth";
import { parseId } from "$lib/server/ci";
import { authMetadata, control, unary } from "$lib/server/grpc";
import { runBrokerRegistry, type RunStreamClient } from "$lib/server/run-broker";
import { error } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

function runStreamClient(token: string): RunStreamClient {
  const client = control();
  const metadata = authMetadata(token);
  return {
    token,
    watchRun: (request) => client.watchRun(request, metadata),
    streamJobLogs: (request) => client.streamJobLogs(request, metadata),
    getJobTestTimings: (request) => unary(client, client.getJobTestTimings, request, { metadata }),
    listRunAnnotations: (request) =>
      unary(client, client.listRunAnnotations, request, { metadata }),
  };
}

export const GET: RequestHandler = ({ params, request, locals }) => {
  const runId = parseId(params.id);
  if (runId === null) {
    error(404, "No such run.");
  }
  return runBrokerRegistry.openEventStream(
    runId,
    request,
    runStreamClient(requireAuthenticatedSession(locals).token),
  );
};
