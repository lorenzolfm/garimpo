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

function cloneUpdateOptions(
  updateOptions: GuardedEnhanceUpdateOptions | undefined,
): GuardedEnhanceUpdateOptions | undefined {
  if (updateOptions === undefined) {
    return undefined;
  }
  assertInvariant(updateOptions !== null, "updateOptions must not be null");
  assertInvariant(typeof updateOptions === "object", "updateOptions must be an object");
  if (updateOptions.reset !== undefined) {
    assertInvariant(
      typeof updateOptions.reset === "boolean",
      "updateOptions.reset must be boolean",
    );
  }
  if (updateOptions.refreshAll !== undefined) {
    assertInvariant(
      typeof updateOptions.refreshAll === "boolean",
      "updateOptions.refreshAll must be boolean",
    );
  }
  if (updateOptions.navigate !== undefined) {
    assertInvariant(
      typeof updateOptions.navigate === "boolean",
      "updateOptions.navigate must be boolean",
    );
  }
  return {
    ...(updateOptions.reset !== undefined ? { reset: updateOptions.reset } : {}),
    ...(updateOptions.refreshAll !== undefined ? { refreshAll: updateOptions.refreshAll } : {}),
    ...(updateOptions.navigate !== undefined ? { navigate: updateOptions.navigate } : {}),
  };
}

export function createGuardedEnhance(options: GuardedEnhanceOptions): SubmitFunction {
  assertInvariant(options !== null, "GuardedEnhanceOptions must not be null");
  assertInvariant(typeof options === "object", "GuardedEnhanceOptions must be an object");
  const { isPending, onStart, onFinish } = options;
  assertInvariant(typeof isPending === "function", "isPending must be a function");
  assertInvariant(typeof onStart === "function", "onStart must be a function");
  assertInvariant(typeof onFinish === "function", "onFinish must be a function");
  const updateOptions = cloneUpdateOptions(options.updateOptions);

  return ({ cancel }) => {
    assertInvariant(typeof cancel === "function", "cancel must be a function");
    const pendingBefore = isPending();
    assertInvariant(typeof pendingBefore === "boolean", "isPending must return a boolean");
    if (pendingBefore) {
      cancel();
      return;
    }
    onStart();
    assertInvariant(isPending() === true, "onStart must mark submission as pending");
    return async ({ update }) => {
      assertInvariant(typeof update === "function", "update must be a function");
      try {
        if (updateOptions === undefined) {
          await update();
        } else {
          await update(updateOptions);
        }
      } finally {
        onFinish();
      }
    };
  };
}
