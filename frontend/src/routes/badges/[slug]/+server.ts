import { isValidProjectSlug } from "$lib/fuzz";
import * as env from "$app/env/private";
import { badgeOrigin } from "$lib/badges";
import type { RequestHandler } from "./$types";

const BADGE_FETCH_TIMEOUT_MS = 5_000;

export const GET: RequestHandler = async ({ params, url, fetch }) => {
  const rawSlug = params.slug;
  if (!rawSlug.endsWith(".svg")) {
    return new Response("Not found", {
      status: 404,
      headers: { "content-type": "text/plain; charset=utf-8" },
    });
  }
  const slug = rawSlug.slice(0, -".svg".length);
  if (!isValidProjectSlug(slug)) {
    return new Response("Not found", {
      status: 404,
      headers: { "content-type": "text/plain; charset=utf-8" },
    });
  }

  const baseUrl = badgeOrigin(env.GARIMPO_REST_URL);
  if (!baseUrl) {
    return new Response("Not found", { status: 404 });
  }

  const upstreamUrl = new URL(`/badges/${encodeURIComponent(slug)}.svg`, `${baseUrl}/`);
  const branch = url.searchParams.get("branch");
  if (branch !== null) {
    upstreamUrl.searchParams.set("branch", branch);
  }
  const token = url.searchParams.get("token");
  if (token !== null) {
    upstreamUrl.searchParams.set("token", token);
  }

  let upstream: Response;
  try {
    upstream = await fetch(upstreamUrl, {
      method: "GET",
      headers: { accept: "image/svg+xml" },
      signal: AbortSignal.timeout(BADGE_FETCH_TIMEOUT_MS),
    });
  } catch (caught) {
    console.error("Badge proxy upstream request failed:", caught);
    return new Response("Bad gateway", {
      status: 502,
      headers: { "content-type": "text/plain; charset=utf-8" },
    });
  }

  const headers = new Headers();
  const contentType = upstream.headers.get("content-type");
  if (contentType !== null) {
    headers.set("content-type", contentType);
  }
  const cacheControl = upstream.headers.get("cache-control");
  if (cacheControl !== null) {
    headers.set("cache-control", cacheControl);
  } else if (upstream.ok) {
    headers.set("cache-control", "no-cache");
  }
  const contentTypeOptions = upstream.headers.get("x-content-type-options");
  if (contentTypeOptions !== null) {
    headers.set("x-content-type-options", contentTypeOptions);
  } else if (upstream.ok) {
    headers.set("x-content-type-options", "nosniff");
  }

  return new Response(await upstream.arrayBuffer(), {
    status: upstream.status,
    headers,
  });
};
