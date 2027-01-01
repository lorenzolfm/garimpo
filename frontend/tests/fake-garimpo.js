import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { Server, ServerCredentials } from "@grpc/grpc-js";
import { createTestViteServer } from "./vite-server.js";

export const token = "test-admin-token";

/**
 * @typedef {(name: string, request: any, authorization: string[]) => object} Answer
 * @typedef {import("@protobuf-ts/runtime-rpc").ServiceType} ServiceType
 */

/**
 * The web app over an in-process gRPC server that the test answers for.
 */
export async function startFakeGarimpo() {
  const rpc = new Server();
  /** @type {Set<string>} */
  const authFailures = new Set();
  const port = await new Promise((resolve, reject) => {
    rpc.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, port) => {
      if (error) reject(error);
      else resolve(port);
    });
  });
  process.env.GARIMPO_GRPC_URL = process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${port}`;
  const http = createHttpServer();
  const vite = await createTestViteServer({ wsServer: http });
  http.on("request", vite.middlewares);
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const address = /** @type {import("node:net").AddressInfo} */ (http.address());
  const origin = `http://127.0.0.1:${address.port}`;

  /**
   * @param {ServiceType} service
   * @param {Answer} answer
   * @param {boolean | "any"} needsSession "any" leaves the check to the answer
   */
  function register(service, answer, needsSession = true) {
    /** @type {Record<string, import("@grpc/grpc-js").MethodDefinition<any, any>>} */
    const definition = {};
    /** @type {import("@grpc/grpc-js").UntypedServiceImplementation} */
    const implementation = {};
    for (const method of service.methods) {
      definition[method.name] = {
        path: `/${service.typeName}/${method.name}`,
        requestStream: false,
        responseStream: !!method.serverStreaming,
        requestSerialize: (data) => Buffer.from(method.I.toBinary(data)),
        requestDeserialize: (data) => method.I.fromBinary(data),
        responseSerialize: (data) => Buffer.from(method.O.toBinary(data)),
        responseDeserialize: (data) => method.O.fromBinary(data),
      };
      /** @param {import("@grpc/grpc-js").ServerUnaryCall<any, any>} call */
      function response(call) {
        const authorization = call.metadata.get("authorization").map(String);
        if (needsSession !== "any") {
          const valid = needsSession
            ? authorization.length === 1 && authorization[0] === `Bearer ${token}`
            : authorization.length === 0;
          if (!valid) authFailures.add(method.name);
          assert.ok(valid, method.name);
        }
        return method.O.create(answer(method.name, call.request, authorization));
      }
      if (method.serverStreaming) {
        implementation[method.name] = (
          /** @type {import("@grpc/grpc-js").ServerWritableStream<any, any>} */ stream,
        ) => {
          try {
            stream.write(response(stream));
          } catch (error) {
            stream.emit("error", error);
          }
        };
      } else {
        implementation[method.name] = (
          /** @type {import("@grpc/grpc-js").ServerUnaryCall<any, any>} */ call,
          /** @type {import("@grpc/grpc-js").sendUnaryData<any>} */ reply,
        ) => {
          try {
            reply(null, response(call));
          } catch (error) {
            reply(/** @type {Error} */ (error));
          }
        };
      }
    }
    rpc.addService(definition, implementation);
  }

  /** @param {string} path */
  async function page(path) {
    const response = await fetch(`${origin}${path}`, {
      headers: { cookie: `garimpo_session=${token}` },
      redirect: "manual",
    });
    return { status: response.status, body: await response.text() };
  }

  /**
   * @param {string} path
   * @param {[string, string][]} fields
   */
  async function submit(path, fields) {
    const response = await fetch(`${origin}${path}`, {
      method: "POST",
      headers: { cookie: `garimpo_session=${token}`, origin, accept: "text/html" },
      body: new URLSearchParams(fields),
      redirect: "manual",
    });
    return {
      status: response.status,
      location: response.headers.get("location"),
      body: await response.text(),
    };
  }

  /**
   * What the page gets when it sends a form with JavaScript, without a load.
   * @param {string} path
   * @param {[string, string][]} fields
   */
  async function act(path, fields) {
    const response = await fetch(`${origin}${path}`, {
      method: "POST",
      headers: {
        cookie: `garimpo_session=${token}`,
        origin,
        accept: "application/json",
        "x-sveltekit-action": "true",
      },
      body: new URLSearchParams(fields),
    });
    return await response.json();
  }

  async function stop() {
    http.closeAllConnections();
    http.close();
    await vite.close();
    rpc.forceShutdown();
    assert.deepEqual([...authFailures], []);
  }

  return { vite, origin, register, page, submit, act, stop };
}

/** @param {{ code: number; message: string }} refusal */
export function refused({ code, message }) {
  return Object.assign(new Error(message), { code, details: message });
}
