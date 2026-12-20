import { isValidProjectSlug } from "$lib/fuzz";
import * as env from "$app/env/private";
import { badgeOrigin } from "$lib/badges";
import type { RequestHandler } from "./$types";

const BADGE_FETCH_TIMEOUT_MS = 5_000;

const BADGE_BYTES_MAX = 8192;

async function readBadge(body: ReadableStream<Uint8Array>) {
  const reader = body.getReader();
  const bytes = new Uint8Array(BADGE_BYTES_MAX);
  let length = 0;
  try {
    while (length <= BADGE_BYTES_MAX) {
      const { done, value } = await reader.read();
      if (done) return length > 0 ? bytes.subarray(0, length) : null;
      if (!value.length || value.length > BADGE_BYTES_MAX - length) return null;
      bytes.set(value, length);
      length += value.length;
    }
    return null;
  } finally {
    await reader.cancel();
  }
}

export const GET: RequestHandler = async ({ params, url }) => {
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

  const badGateway = () => new Response("Bad gateway", { status: 502 });
  try {
    const upstream = await fetch(upstreamUrl, {
      credentials: "omit",
      redirect: "error",
      headers: { accept: "image/svg+xml" },
      signal: AbortSignal.timeout(BADGE_FETCH_TIMEOUT_MS),
    });
    if (!upstream.ok) {
      await upstream.body?.cancel();
      return new Response(null, { status: upstream.status });
    }
    const type = upstream.headers.get("content-type")?.split(";", 1)[0]?.trim().toLowerCase();
    if (upstream.status !== 200 || type !== "image/svg+xml" || !upstream.body) {
      await upstream.body?.cancel();
      return badGateway();
    }
    const svg = await readBadge(upstream.body);
    if (!svg) return badGateway();
    return new Response(svg, {
      headers: {
        "content-type": "image/svg+xml; charset=utf-8",
        "cache-control": "no-cache",
        "x-content-type-options": "nosniff",
        "content-security-policy": "default-src 'none'; sandbox",
      },
    });
  } catch {
    return badGateway();
  }
};
