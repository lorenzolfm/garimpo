import { parseId } from "$lib/server/ci";
import { authMetadata, control, unary } from "$lib/server/grpc";
import { runBrokerRegistry, type RunStreamClient } from "$lib/server/run-broker";
import { error } from "@sveltejs/kit";
import { createHash } from "node:crypto";
import type { RequestHandler } from "./$types";

function runStreamClient(sessionToken: string): RunStreamClient {
  const client = control();
  const metadata = authMetadata(sessionToken);
  return {
    watchRun: (request) => client.watchRun(request, metadata),
    streamJobLogs: (request) => client.streamJobLogs(request, metadata),
    getJobTestTimings: (request) => unary(client, client.getJobTestTimings, request, { metadata }),
    listRunAnnotations: (request) =>
      unary(client, client.listRunAnnotations, request, { metadata }),
  };
}

export const GET: RequestHandler = ({ locals, params, request }) => {
  if (locals.session?.status !== "authenticated") {
    error(401, "Authentication required.");
  }
  const sessionToken = locals.session.token;
  const runId = parseId(params.id);
  if (runId === null) {
    error(404, "No such run.");
  }
  const scopeKey = createHash("sha256").update(sessionToken).digest("hex");
  return runBrokerRegistry.openEventStream(runId, request, runStreamClient(sessionToken), scopeKey);
};
