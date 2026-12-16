import type { RunSnapshot } from "$lib/runs";
import { grpcCode, grpcProblem, jobView, logChunkView, parseId, runView } from "$lib/server/ci";
import { authMetadata, control, unary } from "$lib/server/grpc";
import type { StreamJobLogsResponse, WatchRunResponse } from "$lib/proto/garimpo/v1/control";
import { status as GrpcStatus, type ClientReadableStream } from "@grpc/grpc-js";
import { error } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

const PING_MS = 15_000;
const JOBS_FOLLOWED_MAX = 64;

export const GET: RequestHandler = ({ locals, params, request }) => {
  if (locals.session?.status !== "authenticated") {
    error(401, "Authentication required.");
  }
  const sessionToken = locals.session.token;
  const runId = parseId(params.id);
  if (runId === null) {
    error(404, "No such run.");
  }
  const client = control();
  const encoder = new TextEncoder();
  const calls: ClientReadableStream<unknown>[] = [];
  const followed = new Set<string>();
  let open = true;
  let runEnded = false;
  let logsOpen = 0;
  const requestedTimings = new Map<bigint, number>();
  let timingsQueue = Promise.resolve();
  let ping: ReturnType<typeof setInterval> | undefined;
  let controllerRef: ReadableStreamDefaultController<Uint8Array> | undefined;

  const stop = (closeStream: boolean) => {
    if (!open) {
      return;
    }
    open = false;
    clearInterval(ping);
    for (const call of calls) {
      call.cancel();
    }
    if (closeStream && controllerRef !== undefined) {
      controllerRef.close();
    }
  };

  const send = (event: string, data: unknown) => {
    if (!open || controllerRef === undefined) {
      return;
    }
    controllerRef.enqueue(encoder.encode(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`));
  };

  const endIfDone = () => {
    if (runEnded && logsOpen === 0) {
      send("end", {});
      stop(true);
    }
  };

  const problem = (what: string, caught: unknown) => {
    if (grpcCode(caught) === GrpcStatus.CANCELLED) {
      return;
    }
    console.error(`${what} failed:`, caught);
    send("problem", { message: `${what}: ${grpcProblem(caught)}` });
  };

  const readTimings = (jobId: bigint, attempt: number) => {
    if (requestedTimings.get(jobId) === attempt) {
      return;
    }
    requestedTimings.set(jobId, attempt);
    timingsQueue = timingsQueue.then(async () => {
      try {
        if (open && requestedTimings.get(jobId) === attempt) {
          const { report } = await unary(
            client,
            client.getJobTestTimings,
            { jobId, attempt },
            { metadata: authMetadata(sessionToken) },
          );
          if (report !== undefined) {
            send("test-timings", { jobId: jobId.toString(), report });
          }
        }
      } catch (caught) {
        console.error(`Reading test timings for job ${jobId} failed`, caught);
      }
    });
  };

  const followLogs = (jobId: bigint) => {
    const key = jobId.toString();
    if (!open || followed.has(key) || followed.size >= JOBS_FOLLOWED_MAX) {
      return;
    }
    followed.add(key);
    logsOpen += 1;
    let settled = false;
    const settle = () => {
      if (settled) {
        return;
      }
      settled = true;
      logsOpen -= 1;
      endIfDone();
    };
    const call = client.streamJobLogs({ jobId, follow: true }, authMetadata(sessionToken));
    calls.push(call);
    call.on("data", (response: StreamJobLogsResponse) => {
      if (response.chunk !== undefined) {
        send("log", logChunkView(response.chunk));
      }
    });
    call.on("error", (caught: unknown) => {
      problem(`logs of job ${key}`, caught);
      settle();
    });
    call.on("end", settle);
  };

  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      controllerRef = controller;
      send("reset", {});
      ping = setInterval(() => {
        if (open) {
          controller.enqueue(encoder.encode(": ping\n\n"));
        }
      }, PING_MS);
      const watch = client.watchRun({ runId }, authMetadata(sessionToken));
      calls.push(watch);
      watch.on("data", (response: WatchRunResponse) => {
        if (response.run === undefined) {
          return;
        }
        const snapshot: RunSnapshot = {
          run: runView(response.run),
          jobs: response.jobs.map(jobView),
        };
        send("run", snapshot);
        for (const job of response.jobs) {
          followLogs(job.id);
          if (job.finishedAt !== undefined && job.attempt > 0) {
            readTimings(job.id, job.attempt);
          }
        }
      });
      const watchEnded = () => {
        void timingsQueue.then(() => {
          runEnded = true;
          endIfDone();
        });
      };
      watch.on("error", (caught: unknown) => {
        problem("watching the run", caught);
        watchEnded();
      });
      watch.on("end", watchEnded);
      request.signal.addEventListener("abort", () => stop(false));
    },
    cancel() {
      stop(false);
    },
  });

  return new Response(stream, {
    headers: {
      "content-type": "text/event-stream; charset=utf-8",
      "cache-control": "no-store",
      "x-accel-buffering": "no",
    },
  });
};
