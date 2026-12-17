export const SECRETS_PER_PROJECT_MAX = 128;
export const PROJECT_SECRET_PLAINTEXT_BYTES_MAX = 65_536;

export type SecretFormMode = "create" | "rotate";

export type ProjectSecretMetaView = {
  id: string;
  projectId: string;
  name: string;
  branchPattern: string;
  createdAt: string;
  updatedAt: string;
};

export type SecretsLoadState =
  | { readonly kind: "loaded"; readonly secrets: ProjectSecretMetaView[] }
  | { readonly kind: "error"; readonly problem: string };

export type SecretValidationResult<T> = { ok: true; value: T } | { ok: false; error: string };

const SECRET_NAME_PATTERN = /^[A-Z][A-Z0-9_]{0,63}$/;
const BRANCH_PATTERN_REST = /^[A-Za-z0-9._/*-]+$/;
const BRANCH_PATTERN_REST_MAX = 240;

const utf8Encoder = new TextEncoder();

export function parseSecretFormMode(raw: unknown): SecretFormMode | null {
  if (raw === "create" || raw === "rotate") {
    return raw;
  }
  return null;
}

function encodeSecret(raw: string): Uint8Array | null {
  if (raw.length > PROJECT_SECRET_PLAINTEXT_BYTES_MAX) {
    return null;
  }
  const bytes = utf8Encoder.encode(raw);
  return bytes.length <= PROJECT_SECRET_PLAINTEXT_BYTES_MAX ? bytes : null;
}

export function secretByteLength(raw: string): number | null {
  return encodeSecret(raw)?.length ?? null;
}

export function validateSecretName(raw: string): SecretValidationResult<string> {
  const value = raw.trim();
  if (value.length === 0) {
    return { ok: false, error: "Secret name is required." };
  }
  if (!SECRET_NAME_PATTERN.test(value)) {
    return {
      ok: false,
      error: "Secret name must match ^[A-Z][A-Z0-9_]{0,63}$ (uppercase letters, digits, and _).",
    };
  }
  return { ok: true, value };
}

export function validateBranchPattern(raw: string): SecretValidationResult<string> {
  const value = raw.trim();
  if (value.length === 0) {
    return { ok: false, error: "Branch pattern is required." };
  }
  if (value.startsWith("refs/pull/")) {
    return {
      ok: false,
      error:
        "Pull requests never receive project secrets. " +
        "Use a pattern starting with refs/heads/ or refs/tags/.",
    };
  }
  let rest: string;
  if (value.startsWith("refs/heads/")) {
    rest = value.slice("refs/heads/".length);
  } else if (value.startsWith("refs/tags/")) {
    rest = value.slice("refs/tags/".length);
  } else {
    return {
      ok: false,
      error: "Branch pattern must start with 'refs/heads/' or 'refs/tags/' and never 'refs/pull/'.",
    };
  }
  if (
    rest.length === 0 ||
    rest.length > BRANCH_PATTERN_REST_MAX ||
    rest.endsWith("/") ||
    rest.includes("..") ||
    value.includes("//") ||
    !BRANCH_PATTERN_REST.test(rest)
  ) {
    return {
      ok: false,
      error:
        "Branch pattern must be a valid ref glob under refs/heads/ or refs/tags/ " +
        "(letters, digits, ., _, /, *, -; no '..', '//', or trailing '/').",
    };
  }
  return { ok: true, value };
}

export function defaultBranchPatternFor(defaultBranch: string): string {
  if (defaultBranch.includes("*") || defaultBranch.trim() !== defaultBranch) {
    return "";
  }
  const candidate = `refs/heads/${defaultBranch}`;
  const validated = validateBranchPattern(candidate);
  return validated.ok ? validated.value : "";
}

export function validateSecretValue(raw: string): SecretValidationResult<Uint8Array> {
  if (raw.length === 0) {
    return { ok: false, error: "Secret value must not be empty." };
  }
  const bytes = encodeSecret(raw);
  if (bytes === null) {
    return {
      ok: false,
      error: "Secret value must be at most 65,536 bytes (64 KiB).",
    };
  }
  return { ok: true, value: bytes };
}
