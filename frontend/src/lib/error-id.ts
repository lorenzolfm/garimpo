declare const errorIdBrand: unique symbol;

export type ErrorId = string & { readonly [errorIdBrand]: "ErrorId" };

export const ERROR_ID_BYTES = 4;
export const ERROR_ID_HEX_LENGTH = ERROR_ID_BYTES * 2;
const ERROR_ID_PATTERN = /^[0-9a-f]{8}$/;

export function parseErrorId(raw: string | undefined): ErrorId | null {
  if (raw === undefined) {
    return null;
  }
  const trimmed = raw.trim();
  if (trimmed.length !== ERROR_ID_HEX_LENGTH || !ERROR_ID_PATTERN.test(trimmed)) {
    return null;
  }
  return trimmed as ErrorId;
}
