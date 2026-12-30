import { ERROR_ID_BYTES, parseErrorId, type ErrorId } from "$lib/error-id";
import {
  clearSessionCookie,
  readSessionCookie,
  safeRedirectTarget,
  whoAmI,
  whoAmICached,
} from "$lib/server/auth";
import { describeGrpcError } from "$lib/server/grpc";
import {
  foreignRequest,
  isLoginOff,
  requireFixedOrigin,
  sharedSession,
} from "$lib/server/no-login";
import { error, json, redirect } from "@sveltejs/kit";
import type { Handle, HandleServerError, ServerInit } from "@sveltejs/kit/hooks";
import { randomBytes } from "node:crypto";

// Every check below reads the route that SvelteKit's router matched, not the raw pathname.
// The router decodes the pathname before it matches, so "/admin/passkeys/%62egin" runs the
// "/admin/passkeys/begin" handler while its pathname matches no string here. A route id is
// null when no route matched.
type RouteId = string | null;

function isLoginRoute(routeId: RouteId): boolean {
  return (
    routeId === "/login" ||
    routeId === "/login/passkey/begin" ||
    routeId === "/login/passkey/finish" ||
    routeId === "/logout"
  );
}

function isPublicRoute(routeId: RouteId): boolean {
  return routeId === "/healthz" || routeId === "/badges/[slug]" || isLoginRoute(routeId);
}

function isAllowedDuringPasswordChange(routeId: RouteId): boolean {
  return routeId === "/healthz" || routeId === "/admin/password" || routeId === "/logout";
}

function isAdminRoute(routeId: RouteId): boolean {
  return routeId === "/admin" || (routeId !== null && routeId.startsWith("/admin/"));
}

function isAdminApiRoute(routeId: RouteId): boolean {
  return (
    routeId === "/admin/passkeys/begin" ||
    routeId === "/admin/passkeys/finish" ||
    routeId === "/admin/passkeys/step-up" ||
    routeId === "/admin/permissions/grant" ||
    routeId === "/admin/permissions/revoke" ||
    routeId === "/api/projects/[id]/dispatch-inputs" ||
    routeId === "/runs/[id]/events"
  );
}

export function canUseCachedSession(method: string, routeId: RouteId): boolean {
  if (method !== "GET" && method !== "HEAD") {
    return false;
  }
  if (isAdminRoute(routeId) || isAdminApiRoute(routeId) || isLoginRoute(routeId)) {
    return false;
  }
  return true;
}

function isPasskeyApiRoute(routeId: RouteId): boolean {
  return (
    isAdminApiRoute(routeId) ||
    routeId === "/login/passkey/begin" ||
    routeId === "/login/passkey/finish"
  );
}

const CONSOLE_HEADER = "x-garimpo-console";
const CONSOLE_HEADER_VALUE = "1";

function withConsoleMarker(response: Response): Response {
  response.headers.set(CONSOLE_HEADER, CONSOLE_HEADER_VALUE);
  return response;
}

function withNoStore(response: Response): Response {
  response.headers.set("cache-control", "no-store");
  return withConsoleMarker(response);
}

function consoleRedirect(location: string): Response {
  return withNoStore(
    new Response(null, {
      status: 303,
      headers: { location },
    }),
  );
}

function isCrossSiteRequest(request: Request, url: URL): boolean {
  const origin = request.headers.get("origin");
  if (origin !== null && origin !== url.origin) {
    return true;
  }
  const fetchSite = request.headers.get("sec-fetch-site");
  if (fetchSite !== null && fetchSite !== "same-origin" && fetchSite !== "none") {
    return true;
  }
  return false;
}

export const init: ServerInit = () => {
  requireFixedOrigin();
};

const handleWithoutLogin: Handle = async ({ event, resolve }) => {
  const routeId = event.route.id;
  const foreign = foreignRequest(event.request, event.url);
  if (foreign !== null) {
    error(403, foreign);
  }
  if (isLoginRoute(routeId)) {
    redirect(303, safeRedirectTarget(event.url.searchParams.get("next")));
  }
  try {
    event.locals.session = await sharedSession({
      useCache: canUseCachedSession(event.request.method, routeId),
    });
  } catch (caught) {
    console.error("Opening the session without a login failed:", caught);
    const status = describeGrpcError(caught).isUnavailable ? 503 : 500;
    const message =
      status === 503
        ? "Admin service is currently unreachable."
        : "The server opened no session without a login.";
    if (isAdminApiRoute(routeId)) {
      return withNoStore(json({ error: message }, { status }));
    }
    error(status, message);
  }
  const response = withNoStore(await resolve(event));
  // Inside another website's frame, a click there would come from this origin.
  response.headers.set("x-frame-options", "DENY");
  return response;
};

export const handle: Handle = async ({ event, resolve }) => {
  const routeId = event.route.id;
  event.locals.session = null;

  if (routeId === "/badges/[slug]") {
    event.setHeaders({ "cache-control": "no-store, no-cache, max-age=0, must-revalidate" });
    return resolve(event);
  }

  if (routeId === "/healthz") {
    return resolve(event);
  }

  if (isLoginOff()) {
    return handleWithoutLogin({ event, resolve });
  }

  if (
    event.request.method === "POST" &&
    isPasskeyApiRoute(routeId) &&
    isCrossSiteRequest(event.request, event.url)
  ) {
    return withNoStore(json({ error: "Cross-site requests are forbidden." }, { status: 403 }));
  }

  if (routeId === "/logout" && event.request.method === "POST") {
    return withNoStore(await resolve(event));
  }

  const cookie = readSessionCookie(event.cookies);
  if (cookie.state === "malformed") {
    clearSessionCookie(event.cookies, event.url, event.request);
  } else if (cookie.state === "valid") {
    try {
      const identity = canUseCachedSession(event.request.method, routeId)
        ? await whoAmICached(cookie.token)
        : await whoAmI(cookie.token);
      if (identity.status === "authenticated") {
        event.locals.session = {
          status: "authenticated",
          publicId: identity.publicId,
          totpEnabled: identity.totpEnabled,
          withoutLogin: false,
          token: cookie.token,
        };
      } else if (identity.status === "must_change_password") {
        event.locals.session = {
          status: "must_change_password",
          token: cookie.token,
        };
      } else {
        clearSessionCookie(event.cookies, event.url, event.request);
      }
    } catch (caught) {
      const info = describeGrpcError(caught);
      const status = info.isUnavailable ? 503 : 500;
      const message = info.isUnavailable
        ? "Admin service is currently unreachable."
        : "Failed to verify admin session.";
      if (isAdminApiRoute(routeId)) {
        return withNoStore(json({ error: message }, { status }));
      }
      if (!isPublicRoute(routeId)) {
        error(status, message);
      }
    }
  }

  if (!event.locals.session) {
    if (isAdminApiRoute(routeId)) {
      return withNoStore(json({ error: "Authentication required." }, { status: 401 }));
    }
    if (!isPublicRoute(routeId)) {
      const target = event.url.pathname + event.url.search;
      const loginUrl =
        target && target !== "/" ? `/login?next=${encodeURIComponent(target)}` : "/login";
      if (event.isDataRequest || event.request.headers.has("x-sveltekit-action")) {
        event.setHeaders({
          "cache-control": "no-store",
          [CONSOLE_HEADER]: CONSOLE_HEADER_VALUE,
        });
        redirect(303, loginUrl);
      }
      return consoleRedirect(loginUrl);
    }
    return withNoStore(await resolve(event));
  }

  if (event.locals.session.status === "must_change_password") {
    if (isAdminApiRoute(routeId)) {
      return withNoStore(json({ error: "Password change required." }, { status: 403 }));
    }
    if (!isAllowedDuringPasswordChange(routeId)) {
      redirect(303, "/admin/password");
    }
    return withNoStore(await resolve(event));
  }

  if (routeId === "/login") {
    const next = safeRedirectTarget(event.url.searchParams.get("next"));
    redirect(303, next);
  }

  return withNoStore(await resolve(event));
};

function generateErrorId(): ErrorId {
  const raw = randomBytes(ERROR_ID_BYTES).toString("hex");
  const errorId = parseErrorId(raw);
  if (errorId === null) {
    throw new Error(`Generated errorId failed format invariant: ${raw}`);
  }
  return errorId;
}

function safeClientMessage(message: string): string {
  const trimmed = message.trim();
  return trimmed.length > 0 ? trimmed : "Request failed";
}

export const handleError: HandleServerError = ({ kind, error, event }) => {
  let status = 500;
  if (kind !== "unknown") {
    status = error.status;
    if (status === 404) {
      return {
        message: "Page not found",
      };
    }
    if (status >= 400 && status < 500) {
      return {
        message: safeClientMessage(error.message),
      };
    }
  }

  const errorId = generateErrorId();
  const { method } = event.request;
  const { pathname } = event.url;
  console.error(
    `[error:${errorId}] Unhandled server error (${status}) on ${method} ${pathname}:`,
    error,
  );

  return {
    message: "An unexpected error occurred.",
    errorId,
  };
};
