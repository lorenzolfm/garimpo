import { dev } from "$app/env";
import * as env from "$app/env/private";
import { openNoLoginSession, whoAmI, whoAmICached } from "$lib/server/auth";

const READ_METHODS = new Set(["GET", "HEAD", "OPTIONS"]);
const OPEN_ATTEMPTS_MAX = 2;

export function isLoginOff(): boolean {
  return env.GARIMPO_LOGIN === "none";
}

/**
 * Without a fixed origin, the app takes it from the Host header, which any website can choose.
 *
 * Every build needs it, also one that starts without NODE_ENV=production.
 */
export function requireFixedOrigin(): void {
  if (isLoginOff() && !dev && !env.ORIGIN) {
    throw new Error("ORIGIN is required when GARIMPO_LOGIN=none");
  }
}

/**
 * Why a request may come from another website, or null when it may not.
 *
 * A session cookie with SameSite=Lax does this work when there is a login. Without one, the
 * browser of a person on the private network carries the access for every website it opens.
 */
export function foreignRequest(request: Request, url: URL): string | null {
  // A website can point its own name at this address, and its requests are then same-origin.
  if (request.headers.get("host") !== url.host) {
    return `garimpo has another address. Open ${url.origin} instead.`;
  }
  const isRead = READ_METHODS.has(request.method);
  if (!isRead && request.headers.get("origin") !== url.origin) {
    return "Cross-site requests are forbidden.";
  }
  // Browsers leave these headers out over plain HTTP.
  const site = request.headers.get("sec-fetch-site");
  if (site === null || site === "same-origin" || site === "none") {
    return null;
  }
  const opensPage =
    isRead &&
    request.headers.get("sec-fetch-mode") === "navigate" &&
    request.headers.get("sec-fetch-dest") === "document";
  return opensPage ? null : "Cross-site requests are forbidden.";
}

let shared: Promise<string> | null = null;

function sharedToken(): Promise<string> {
  if (shared === null) {
    const opening = openNoLoginSession();
    shared = opening;
    opening.catch(() => forget(opening));
  }
  return shared;
}

function forget(token: Promise<string>): void {
  if (shared === token) {
    shared = null;
  }
}

/** The one session that every browser shares. The server ends it after a while or a restart. */
export async function sharedSession(
  options: { useCache?: boolean } = {},
): Promise<Extract<App.AdminSession, { status: "authenticated" }>> {
  const useCache = options.useCache ?? false;
  for (let attempt = 0; attempt < OPEN_ATTEMPTS_MAX; attempt++) {
    const pending = sharedToken();
    const token = await pending;
    const identity = useCache ? await whoAmICached(token) : await whoAmI(token);
    if (identity.status === "authenticated") {
      return {
        status: "authenticated",
        publicId: identity.publicId,
        totpEnabled: identity.totpEnabled,
        withoutLogin: true,
        token,
      };
    }
    forget(pending);
  }
  throw new Error("the server ended the session without a login as soon as it opened");
}
