export const GRANT_PERMISSION_METHOD = "/garimpo.admin.v1.AdminService/GrantPermission";
export const REVOKE_PERMISSION_METHOD = "/garimpo.admin.v1.AdminService/RevokePermission";
export const LIST_PERMISSIONS_METHOD = "/garimpo.admin.v1.AdminService/ListPermissions";
export const SET_CRON_ENABLED_METHOD = "/garimpo.admin.v1.AdminService/SetCronEnabled";
export const LIST_CRONS_METHOD = "/garimpo.admin.v1.AdminService/ListCrons";

export const PERMISSIONED_ADMIN_METHODS = [
  GRANT_PERMISSION_METHOD,
  REVOKE_PERMISSION_METHOD,
  LIST_PERMISSIONS_METHOD,
  SET_CRON_ENABLED_METHOD,
  LIST_CRONS_METHOD,
] as const;

export type PermissionedAdminMethod = (typeof PERMISSIONED_ADMIN_METHODS)[number];

export const PERMISSION_EXPIRY_MIN_MS = 1_000;
export const PERMISSION_EXPIRY_MAX_HOURS = 8760;
export const PERMISSION_EXPIRY_MAX_MS = PERMISSION_EXPIRY_MAX_HOURS * 60 * 60 * 1_000;

export const ADMIN_ERROR_FORBIDDEN = "the admin holds no live grant of this RPC";
export const ADMIN_ERROR_NO_ADMIN = "public_id: no admin has it";
export const ADMIN_ERROR_NO_ACTIVE_ADMIN = "public_id: no active admin has it";
export const ADMIN_ERROR_TO_ONESELF = "public_id: no admin grants to themselves";
export const ADMIN_ERROR_ALREADY_GRANTED = "the admin holds a live grant of that RPC already";
export const ADMIN_ERROR_NO_LIVE_GRANT = "the admin holds no live grant of that RPC";

const UUIDV7_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const ISO_8601_TIMESTAMP_PATTERN =
  /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.(\d{1,9}))?(Z|[+-]\d{2}:\d{2})$/;

export type AdminPublicId = string & { readonly __brand: "AdminPublicId" };

export type PermissionExpiryInput = { kind: "never" } | { kind: "expires_at"; expiresAt: Date };

export type PermissionExpiryPayload = { kind: "never" } | { kind: "expires_at"; expiresAt: string };

export type PermissionExpiryParseResult =
  { ok: true; value: PermissionExpiryInput } | { ok: false; error: string };

export function isPermissionedAdminMethod(value: unknown): value is PermissionedAdminMethod {
  return (
    typeof value === "string" && (PERMISSIONED_ADMIN_METHODS as readonly string[]).includes(value)
  );
}

export function parseAdminPublicId(value: unknown): AdminPublicId | null {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  if (!UUIDV7_PATTERN.test(trimmed)) {
    return null;
  }
  return trimmed.toLowerCase() as AdminPublicId;
}

export function isValidAdminPublicId(value: unknown): value is AdminPublicId {
  return typeof value === "string" && UUIDV7_PATTERN.test(value);
}

function parseStrictIso8601Ms(value: string): number | null {
  const match = ISO_8601_TIMESTAMP_PATTERN.exec(value);
  if (!match) {
    return null;
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const hour = Number(match[4]);
  const minute = Number(match[5]);
  const second = Number(match[6]);
  const zone = match[8];

  if (month < 1 || month > 12 || day < 1 || day > 31 || hour > 23 || minute > 59 || second > 59) {
    return null;
  }
  const calendarCheck = new Date(Date.UTC(year, month - 1, day));
  if (
    calendarCheck.getUTCFullYear() !== year ||
    calendarCheck.getUTCMonth() !== month - 1 ||
    calendarCheck.getUTCDate() !== day
  ) {
    return null;
  }
  if (zone !== "Z") {
    const offsetHour = Number(zone.slice(1, 3));
    const offsetMinute = Number(zone.slice(4, 6));
    if (offsetHour > 23 || offsetMinute > 59) {
      return null;
    }
  }
  const parsedMs = Date.parse(value);
  return Number.isFinite(parsedMs) ? parsedMs : null;
}

export function shortRpcName(method: string): string {
  const slash = method.lastIndexOf("/");
  return slash >= 0 ? method.slice(slash + 1) : method;
}

export function rpcServicePath(method: string): string {
  const slash = method.lastIndexOf("/");
  return slash > 0 ? method.slice(0, slash) : "";
}

export function validatePermissionExpiry(
  raw: unknown,
  nowMs: number = Date.now(),
): PermissionExpiryParseResult {
  if (!Number.isFinite(nowMs)) {
    throw new RangeError("validatePermissionExpiry requires a finite nowMs timestamp");
  }
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
    return { ok: false, error: "Select a valid expiry option." };
  }
  const record = raw as Record<string, unknown>;
  if (record.kind === "never") {
    return { ok: true, value: { kind: "never" } };
  }
  if (record.kind === "expires_at") {
    if (typeof record.expiresAt !== "string" || record.expiresAt.trim().length === 0) {
      return { ok: false, error: "Enter a valid future expiry timestamp." };
    }
    const parsedMs = parseStrictIso8601Ms(record.expiresAt.trim());
    if (parsedMs === null) {
      return { ok: false, error: "Expiry must be a valid ISO-8601 timestamp." };
    }
    const deltaMs = parsedMs - nowMs;
    if (deltaMs < PERMISSION_EXPIRY_MIN_MS) {
      return {
        ok: false,
        error: "Expiry must be strictly in the future (at least 1 second from now).",
      };
    }
    if (deltaMs > PERMISSION_EXPIRY_MAX_MS) {
      return {
        ok: false,
        error: `Expiry cannot be more than ${PERMISSION_EXPIRY_MAX_HOURS} hours (365 days) ahead.`,
      };
    }
    return { ok: true, value: { kind: "expires_at", expiresAt: new Date(parsedMs) } };
  }
  return { ok: false, error: "Select a valid expiry option." };
}

export interface FormattedPermissionError {
  message: string;
  requiredPermission?: PermissionedAdminMethod;
}

export function formatPermissionActionError(
  action: "grant" | "revoke",
  rawMessage: string,
  isPermissionDenied: boolean,
): FormattedPermissionError {
  if (isPermissionDenied && rawMessage === ADMIN_ERROR_FORBIDDEN) {
    const requiredPermission =
      action === "grant" ? GRANT_PERMISSION_METHOD : REVOKE_PERMISSION_METHOD;
    const verb = action === "grant" ? "grant" : "revoke";
    return {
      message: `You do not have permission to ${verb} RPC access.`,
      requiredPermission,
    };
  }
  if (rawMessage === ADMIN_ERROR_NO_ACTIVE_ADMIN || rawMessage === ADMIN_ERROR_NO_ADMIN) {
    return {
      message: "No active admin account matches that public ID. Check the UUID and try again.",
    };
  }
  if (rawMessage === ADMIN_ERROR_TO_ONESELF) {
    return {
      message:
        "Admins cannot grant permissions to themselves. Ask another permitted admin to grant it.",
    };
  }
  if (rawMessage === ADMIN_ERROR_ALREADY_GRANTED) {
    return {
      message:
        "This admin already holds an active grant for that RPC method. " +
        "Revoke the existing grant first to change its expiry.",
    };
  }
  if (rawMessage === ADMIN_ERROR_NO_LIVE_GRANT) {
    return {
      message:
        "This admin does not hold an active grant for that RPC method. " +
        "It may have already expired or been revoked.",
    };
  }
  const trimmed = rawMessage.trim();
  return { message: trimmed.length > 0 ? trimmed : "Permission request failed. Please try again." };
}
