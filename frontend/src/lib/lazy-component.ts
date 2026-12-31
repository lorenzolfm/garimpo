import { assertInvariant, assertNever } from "$lib/invariant";

export type LazyComponentState<T> =
  | { readonly kind: "idle" }
  | { readonly kind: "loading" }
  | { readonly kind: "loaded"; readonly component: T }
  | { readonly kind: "failed" };

export interface LazyComponentControllerOptions<T> {
  readonly label: string;
  readonly load: () => Promise<{ readonly default: T }>;
  readonly initial?: T | null;
  readonly onStateChange: (state: LazyComponentState<T>) => void;
  readonly onError?: (label: string, error: unknown) => void;
}

export interface LazyComponentController<T> {
  readonly getState: () => LazyComponentState<T>;
  readonly ensure: () => void;
  readonly retry: () => void;
  readonly resetFailed: () => void;
  readonly seed: (component: T | null | undefined) => void;
  readonly dispose: () => void;
}

export function isValidComponentValue<T>(value: unknown): value is T {
  return (
    value !== null &&
    value !== undefined &&
    (typeof value === "function" || typeof value === "object")
  );
}

function defaultOnError(label: string, error: unknown): void {
  console.error(`Loading lazy component "${label}" failed:`, error);
}

export function createLazyComponentController<T>(
  options: LazyComponentControllerOptions<T>,
): LazyComponentController<T> {
  assertInvariant(
    typeof options.label === "string" && options.label.trim().length > 0,
    "lazy component label must be non-empty",
  );
  assertInvariant(typeof options.load === "function", "lazy component load must be a function");
  assertInvariant(
    typeof options.onStateChange === "function",
    "lazy component onStateChange must be a function",
  );

  const label = options.label.trim();
  const onError = options.onError ?? defaultOnError;

  let state: LazyComponentState<T>;
  if (options.initial !== undefined && options.initial !== null) {
    assertInvariant(
      isValidComponentValue<T>(options.initial),
      `lazy component "${label}" initial value must be a component`,
    );
    state = { kind: "loaded", component: options.initial };
  } else {
    state = { kind: "idle" };
  }

  let disposed = false;
  let activeRequestId = 0;

  function setState(next: LazyComponentState<T>): void {
    if (
      state.kind === next.kind &&
      (state.kind !== "loaded" || (next.kind === "loaded" && state.component === next.component))
    ) {
      return;
    }
    state = next;
    options.onStateChange(next);
  }

  function startLoad(): void {
    const requestId = ++activeRequestId;
    setState({ kind: "loading" });

    let loadPromise: Promise<{ readonly default: T }>;
    try {
      loadPromise = Promise.resolve(options.load());
    } catch (caught: unknown) {
      onError(label, caught);
      if (!disposed && requestId === activeRequestId) {
        setState({ kind: "failed" });
      }
      return;
    }

    loadPromise.then(
      (mod) => {
        if (disposed || requestId !== activeRequestId) {
          return;
        }
        if (mod !== null && typeof mod === "object" && isValidComponentValue<T>(mod.default)) {
          setState({ kind: "loaded", component: mod.default });
          return;
        }
        onError(label, new Error(`Lazy module "${label}" resolved without a valid default export`));
        setState({ kind: "failed" });
      },
      (caught: unknown) => {
        onError(label, caught);
        if (!disposed && requestId === activeRequestId) {
          setState({ kind: "failed" });
        }
      },
    );
  }

  function ensure(): void {
    if (disposed) {
      return;
    }
    switch (state.kind) {
      case "idle":
        startLoad();
        return;
      case "loading":
      case "loaded":
      case "failed":
        return;
      default:
        assertNever(state, "LazyComponentState");
    }
  }

  function retry(): void {
    if (disposed) {
      return;
    }
    switch (state.kind) {
      case "idle":
      case "failed":
        startLoad();
        return;
      case "loading":
      case "loaded":
        return;
      default:
        assertNever(state, "LazyComponentState");
    }
  }

  function resetFailed(): void {
    if (disposed) {
      return;
    }
    if (state.kind === "failed") {
      activeRequestId += 1;
      setState({ kind: "idle" });
    }
  }

  function seed(component: T | null | undefined): void {
    if (disposed || component === null || component === undefined) {
      return;
    }
    assertInvariant(
      isValidComponentValue<T>(component),
      `lazy component "${label}" seeded value must be a component`,
    );
    if (state.kind === "loaded") {
      return;
    }
    activeRequestId += 1;
    setState({ kind: "loaded", component });
  }

  function dispose(): void {
    if (disposed) {
      return;
    }
    disposed = true;
    activeRequestId += 1;
  }

  return {
    getState: () => state,
    ensure,
    retry,
    resetFailed,
    seed,
    dispose,
  };
}
