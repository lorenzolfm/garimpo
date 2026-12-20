import * as env from "$app/env/private";
import { EndpointConfigError } from "$lib/server/grpc";

const DEV_GARIMPO_REST_URL = "http://127.0.0.1:8080";

export function restBaseUrl(): string {
  const raw = env.GARIMPO_REST_URL;
  if (raw === undefined) {
    if (env.NODE_ENV === "production") {
      throw new EndpointConfigError("GARIMPO_REST_URL is required when NODE_ENV=production");
    }
    return DEV_GARIMPO_REST_URL;
  }
  const trimmed = raw.trim();
  if (trimmed.length === 0) {
    throw new EndpointConfigError("GARIMPO_REST_URL must not be empty");
  }
  if (/\s/.test(trimmed)) {
    throw new EndpointConfigError("GARIMPO_REST_URL must not contain whitespace");
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw new EndpointConfigError("GARIMPO_REST_URL must be a valid HTTP(S) URL");
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    throw new EndpointConfigError("GARIMPO_REST_URL must use http:// or https://");
  }
  return trimmed.replace(/\/+$/, "");
}
