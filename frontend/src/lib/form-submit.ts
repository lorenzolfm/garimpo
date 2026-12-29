import type { SubmitFunction } from "$app/forms";
import { assertInvariant } from "$lib/invariant";

export interface GuardedEnhanceUpdateOptions {
  readonly reset?: boolean;
  readonly refreshAll?: boolean;
  readonly navigate?: boolean;
}

export interface GuardedEnhanceOptions {
  readonly isPending: () => boolean;
  readonly onStart: () => void;
  readonly onFinish: () => void;
  readonly updateOptions?: GuardedEnhanceUpdateOptions;
}

export function createGuardedEnhance(options: GuardedEnhanceOptions): SubmitFunction {
  assertInvariant(
    options !== null && typeof options === "object",
    "GuardedEnhanceOptions must be an object",
  );
  assertInvariant(typeof options.isPending === "function", "isPending must be a function");
  assertInvariant(typeof options.onStart === "function", "onStart must be a function");
  assertInvariant(typeof options.onFinish === "function", "onFinish must be a function");

  return ({ cancel }) => {
    if (options.isPending()) {
      cancel();
      return;
    }
    options.onStart();
    return async ({ update }) => {
      try {
        if (options.updateOptions === undefined) {
          await update();
        } else {
          await update(options.updateOptions);
        }
      } finally {
        options.onFinish();
      }
    };
  };
}
