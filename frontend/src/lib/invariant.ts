export function assertInvariant(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(`Invariant violation: ${message}`);
  }
}

export function assertNever(value: never, context?: string): never {
  const detail =
    context === undefined ? `variant ${String(value)}` : `${context}: ${String(value)}`;
  throw new Error(`Invariant violation: unexpected ${detail}`);
}
