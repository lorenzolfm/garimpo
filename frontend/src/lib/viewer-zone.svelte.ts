import { browser } from "$app/env";
import { tick } from "svelte";
import { assertInvariant, assertNever } from "./invariant.ts";

export const DEFAULT_VIEWER_ZONE = "UTC";

export interface ViewerZoneOptions {
  readonly enabled?: boolean;
  readonly schedule?: () => Promise<void>;
  readonly resolveTimeZone?: () => string;
  readonly onError?: (error: unknown) => void;
}

type ResolutionPhase =
  | { readonly kind: "disabled" }
  | { readonly kind: "idle" }
  | { readonly kind: "pending" }
  | { readonly kind: "resolved" };

type ResolvedTimeZoneResult =
  | { readonly kind: "valid"; readonly zone: string }
  | { readonly kind: "empty" }
  | { readonly kind: "invalid"; readonly error: unknown };

function defaultResolveTimeZone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone;
}

function defaultOnError(error: unknown): void {
  console.error("Resolving viewer time zone failed:", error);
}

function parseTimeZone(candidate: unknown): ResolvedTimeZoneResult {
  if (candidate === undefined || candidate === null) {
    return { kind: "empty" };
  }
  if (typeof candidate !== "string") {
    return {
      kind: "invalid",
      error: new TypeError(`resolveTimeZone must return a string, got ${typeof candidate}`),
    };
  }
  const trimmed = candidate.trim();
  if (trimmed.length === 0) {
    return { kind: "empty" };
  }
  try {
    new Intl.DateTimeFormat("en-US", { timeZone: trimmed });
    return { kind: "valid", zone: trimmed };
  } catch (caught: unknown) {
    return { kind: "invalid", error: caught };
  }
}

export function createViewerZone(options: ViewerZoneOptions = {}): { readonly current: string } {
  const enabled = options.enabled === undefined ? browser : options.enabled;
  const schedule = options.schedule === undefined ? tick : options.schedule;
  const resolveTimeZone =
    options.resolveTimeZone === undefined ? defaultResolveTimeZone : options.resolveTimeZone;
  const onError = options.onError === undefined ? defaultOnError : options.onError;

  assertInvariant(typeof enabled === "boolean", "enabled must be a boolean");
  assertInvariant(typeof schedule === "function", "schedule must be a function");
  assertInvariant(typeof resolveTimeZone === "function", "resolveTimeZone must be a function");
  assertInvariant(typeof onError === "function", "onError must be a function");

  let current = $state(DEFAULT_VIEWER_ZONE);
  let phase: ResolutionPhase = enabled ? { kind: "idle" } : { kind: "disabled" };

  function finishWithError(caught: unknown): void {
    assertInvariant(phase.kind === "pending", `expected pending phase, got ${phase.kind}`);
    phase = { kind: "resolved" };
    onError(caught);
  }

  function finishWithZone(candidate: unknown): void {
    assertInvariant(phase.kind === "pending", `expected pending phase, got ${phase.kind}`);
    phase = { kind: "resolved" };
    const parsed = parseTimeZone(candidate);
    switch (parsed.kind) {
      case "valid":
        current = parsed.zone;
        assertInvariant(current.length > 0, "resolved viewer zone must be non-empty");
        return;
      case "empty":
        return;
      case "invalid":
        onError(parsed.error);
        return;
      default:
        assertNever(parsed, "resolved time zone result");
    }
  }

  function ensureScheduled(): void {
    switch (phase.kind) {
      case "disabled":
      case "pending":
      case "resolved":
        return;
      case "idle":
        break;
      default:
        assertNever(phase, "viewer zone resolution phase");
    }

    phase = { kind: "pending" };
    let scheduledPromise: Promise<void>;
    try {
      scheduledPromise = Promise.resolve(schedule());
    } catch (caught: unknown) {
      finishWithError(caught);
      return;
    }

    scheduledPromise.then(
      () => {
        let candidate: unknown;
        try {
          candidate = resolveTimeZone();
        } catch (caught: unknown) {
          finishWithError(caught);
          return;
        }
        finishWithZone(candidate);
      },
      (caught: unknown) => {
        finishWithError(caught);
      },
    );
  }

  return {
    get current() {
      ensureScheduled();
      assertInvariant(current.length > 0, "viewerZone.current must be non-empty");
      return current;
    },
  };
}

export const viewerZone = createViewerZone();
