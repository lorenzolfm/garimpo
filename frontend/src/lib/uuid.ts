export const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function isStrictUuid(value: string): boolean {
  return UUID_PATTERN.test(value);
}

export function isTrimmedUuid(value: string): boolean {
  return UUID_PATTERN.test(value.trim());
}

export function isNullableTrimmedUuid(value: string | null | undefined): value is string {
  return typeof value === "string" && UUID_PATTERN.test(value.trim());
}
