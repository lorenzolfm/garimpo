import { assertNever } from "$lib/invariant";
import {
  GRANT_PERMISSION_METHOD,
  LIST_CRONS_METHOD,
  LIST_PERMISSIONS_METHOD,
  PERMISSIONED_ADMIN_METHODS,
  REVOKE_PERMISSION_METHOD,
  SET_CRON_ENABLED_METHOD,
  isPermissionedAdminMethod,
  isValidAdminPublicId,
  type PermissionExpiryInput,
  type PermissionedAdminMethod,
} from "$lib/permissions";
import type {
  BeginAddPasskeyResponse,
  BeginPasskeySignInResponse,
  BeginPasskeyStepUpResponse,
  Cron,
  FinishAddPasskeyRequest,
  FinishPasskeySignInResponse,
  PasskeyAssertion,
  PasswordProof,
  Permission,
  SignInResponse,
  StepUpProof,
} from "$lib/proto/garimpo/admin/v1/admin";
import type { Duration } from "$lib/proto/google/protobuf/duration";
import type { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import type { PasskeyEnrollment } from "$lib/step-up";
import {
  GrpcStatus,
  admin,
  authMetadata,
  describeGrpcError,
  invariant,
  registerAuthenticatedCallErrorListener,
  unary,
} from "$lib/server/grpc";
import { timestampToIso } from "$lib/server/proto";
import { redirect, type Cookies } from "@sveltejs/kit";
import { createHash } from "node:crypto";

export const SESSION_COOKIE = "garimpo_session";
export const SESSION_MAX_AGE_SECONDS = 60 * 60 * 8;
export const ADMIN_TIMEOUT_MS = 30_000;
export const WHOAMI_CACHE_DEFAULT_TTL_MS = 20_000;
export const WHOAMI_CACHE_MAX_TTL_MS = 59_000;
export const WHOAMI_CACHE_DEFAULT_MAX_ENTRIES = 256;
export const MUST_CHANGE_PASSWORD_MESSAGE =
  "the password is the one the admin was made with: change it first";
export const TOTP_ON_MESSAGE = "TOTP is on: remove it to enrol again";
export {
  GRANT_PERMISSION_METHOD,
  LIST_CRONS_METHOD,
  LIST_PERMISSIONS_METHOD,
  PERMISSIONED_ADMIN_METHODS,
  REVOKE_PERMISSION_METHOD,
  SET_CRON_ENABLED_METHOD,
  type PermissionExpiryInput,
  type PermissionedAdminMethod,
};

export const MIN_PASSWORD_LENGTH = 15;
export const MAX_PASSWORD_BYTES = 1024;
export const PASSKEY_NAME_MAX_CHARS = 64;

export const CHALLENGE_BYTES = 32;
export const CREDENTIAL_ID_BYTES_MAX = 1023;
export const CLIENT_DATA_BYTES_MAX = 2048;
export const AUTHENTICATOR_DATA_BYTES_MAX = 2048;
export const ATTESTATION_OBJECT_BYTES_MAX = 2048;
export const SIGNATURE_BYTES_MAX = 72;
export const USER_HANDLE_BYTES_MAX = 64;

const SESSION_TOKEN_PATTERN = /^[A-Za-z0-9_-]{1,256}$/;
const BASE64URL_PATTERN = /^[A-Za-z0-9_-]+$/;
const CONTROL_CHAR_PATTERN = /[\u0000-\u001f\u007f]/;
const REDIRECT_BASE_ORIGIN = "https://garimpo.invalid";
const PERMISSIONS_MAX_PAGES = 20;
const PERMISSIONS_PAGE_MAX = 100;

export type SecondFactorKind = "none" | "totp" | "recovery";

export type SecondFactorInput =
  { kind: "none" } | { kind: "totp"; code: string } | { kind: "recovery"; code: string };

export type SecondFactorParseResult =
  { ok: true; value: SecondFactorInput } | { ok: false; error: string; kind: SecondFactorKind };

export type SessionCookieState =
  { state: "absent" } | { state: "valid"; token: string } | { state: "malformed" };

export type WhoAmIResult =
  | { status: "authenticated"; publicId: string; totpEnabled: boolean }
  | { status: "must_change_password" }
  | { status: "unauthenticated" };

export type AuthenticatedWhoAmIResult = Extract<WhoAmIResult, { status: "authenticated" }>;

export interface WhoAmICacheOptions {
  ttlMs?: number;
  maxEntries?: number;
  now?: () => number;
}

interface WhoAmICacheEntry {
  value: AuthenticatedWhoAmIResult;
  expiresAt: number;
}

interface InFlightWhoAmILookup {
  promise: Promise<WhoAmIResult>;
  invalidated: boolean;
}

export function hashSessionToken(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

function validateCacheTtlMs(ttlMs: number): void {
  invariant(
    Number.isInteger(ttlMs) && ttlMs > 0 && ttlMs <= WHOAMI_CACHE_MAX_TTL_MS,
    `whoAmI cache TTL must be an integer in 1..${WHOAMI_CACHE_MAX_TTL_MS} ms`,
  );
}

function validateCacheMaxEntries(maxEntries: number): void {
  invariant(
    Number.isInteger(maxEntries) && maxEntries > 0,
    "whoAmI cache maxEntries must be a positive integer",
  );
}

export class WhoAmICache {
  private readonly entries = new Map<string, WhoAmICacheEntry>();
  private readonly inFlight = new Map<string, InFlightWhoAmILookup>();
  private ttlMs: number;
  private maxEntries: number;
  private now: () => number;

  constructor(options: WhoAmICacheOptions = {}) {
    this.ttlMs = options.ttlMs ?? WHOAMI_CACHE_DEFAULT_TTL_MS;
    this.maxEntries = options.maxEntries ?? WHOAMI_CACHE_DEFAULT_MAX_ENTRIES;
    this.now = options.now ?? Date.now;
    validateCacheTtlMs(this.ttlMs);
    validateCacheMaxEntries(this.maxEntries);
  }

  get size(): number {
    return this.entries.size;
  }

  getKeysForTesting(): string[] {
    return Array.from(this.entries.keys());
  }

  configure(options: WhoAmICacheOptions): void {
    if (options.ttlMs !== undefined) {
      validateCacheTtlMs(options.ttlMs);
      this.ttlMs = options.ttlMs;
    }
    if (options.maxEntries !== undefined) {
      validateCacheMaxEntries(options.maxEntries);
      this.maxEntries = options.maxEntries;
      this.evictOverflow();
    }
    if (options.now !== undefined) {
      this.now = options.now;
    }
  }

  private getValid(key: string): AuthenticatedWhoAmIResult | undefined {
    const entry = this.entries.get(key);
    if (entry === undefined) {
      return undefined;
    }
    if (entry.expiresAt <= this.now()) {
      this.entries.delete(key);
      return undefined;
    }
    this.entries.delete(key);
    this.entries.set(key, entry);
    return entry.value;
  }

  private setValid(key: string, value: AuthenticatedWhoAmIResult, expiresAt: number): void {
    if (expiresAt <= this.now()) {
      this.entries.delete(key);
      return;
    }
    if (this.entries.has(key)) {
      this.entries.delete(key);
    }
    this.entries.set(key, { value, expiresAt });
    this.evictOverflow();
  }

  private evictOverflow(): void {
    while (this.entries.size > this.maxEntries) {
      const oldestKey = this.entries.keys().next().value;
      if (oldestKey === undefined) {
        break;
      }
      this.entries.delete(oldestKey);
    }
  }

  lookup(token: string, fetcher: (token: string) => Promise<WhoAmIResult>): Promise<WhoAmIResult> {
    const key = hashSessionToken(token);
    const cached = this.getValid(key);
    if (cached !== undefined) {
      return Promise.resolve(cached);
    }
    const existing = this.inFlight.get(key);
    if (existing !== undefined) {
      return existing.promise;
    }
    const startedAt = this.now();
    const record: InFlightWhoAmILookup = {
      invalidated: false,
      promise: Promise.resolve({ status: "unauthenticated" }),
    };
    record.promise = fetcher(token)
      .then((result) => {
        if (result.status === "authenticated") {
          if (!record.invalidated) {
            this.setValid(key, result, startedAt + this.ttlMs);
          }
        } else {
          this.entries.delete(key);
        }
        return result;
      })
      .finally(() => {
        if (this.inFlight.get(key) === record) {
          this.inFlight.delete(key);
        }
      });
    this.inFlight.set(key, record);
    return record.promise;
  }

  evict(token: string): void {
    const key = hashSessionToken(token);
    this.entries.delete(key);
    const pending = this.inFlight.get(key);
    if (pending !== undefined) {
      pending.invalidated = true;
      this.inFlight.delete(key);
    }
  }

  clear(): void {
    for (const pending of this.inFlight.values()) {
      pending.invalidated = true;
    }
    this.inFlight.clear();
    this.entries.clear();
  }
}

const sessionWhoAmICache = new WhoAmICache();

export function evictWhoAmICache(token: string): void {
  sessionWhoAmICache.evict(token);
}

export function clearWhoAmICache(): void {
  sessionWhoAmICache.clear();
}

export function configureWhoAmICache(options: WhoAmICacheOptions): void {
  sessionWhoAmICache.configure(options);
}

export function getWhoAmICacheSize(): number {
  return sessionWhoAmICache.size;
}

export function getWhoAmICacheKeysForTesting(): string[] {
  return sessionWhoAmICache.getKeysForTesting();
}

registerAuthenticatedCallErrorListener((token, error) => {
  if (
    error.code === GrpcStatus.UNAUTHENTICATED ||
    (error.code === GrpcStatus.PERMISSION_DENIED && error.details === MUST_CHANGE_PASSWORD_MESSAGE)
  ) {
    evictWhoAmICache(token);
  }
});

export interface PasskeySummary {
  name: string;
  credentialId: string;
  addedAt: string | null;
}

export type PermissionStatus =
  { kind: "active" } | { kind: "revoked"; at: string | null; by: string } | { kind: "expired" };

export interface PermissionSummary {
  method: string;
  grantedAt: string | null;
  granter: { kind: "at_creation" } | { kind: "admin"; by: string; expiresAt: string | null };
  status: PermissionStatus;
}

export interface PermissionListResult {
  items: PermissionSummary[];
  truncated: boolean;
}

export type CronSwitchState =
  { kind: "never_changed" } | { kind: "changed"; enabled: boolean; at: string | null; by: string };

export interface CronSummary {
  key: string;
  intervalSeconds: number | null;
  timeoutSeconds: number | null;
  state: CronSwitchState;
}

export interface TotpEnrollment {
  otpauthUri: string;
  secret: string | null;
  issuer: string | null;
  account: string | null;
}

export function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function readFormString(formData: FormData, key: string): string {
  const entry = formData.get(key);
  return typeof entry === "string" ? entry : "";
}

export function requireAnySession(locals: App.Locals): App.AdminSession {
  if (!locals.session) {
    redirect(303, "/login");
  }
  return locals.session;
}

export function requireAuthenticatedSession(
  locals: App.Locals,
): Extract<App.AdminSession, { status: "authenticated" }> {
  const session = requireAnySession(locals);
  if (session.status === "must_change_password") {
    redirect(303, "/admin/password");
  }
  return session;
}

export function isPlainLocalhostHttp(url: URL, request: Request): boolean {
  const forwardedProto = request.headers
    .get("x-forwarded-proto")
    ?.split(",")[0]
    ?.trim()
    .toLowerCase();
  if (forwardedProto === "https" || url.protocol === "https:") {
    return false;
  }
  const host = url.hostname.toLowerCase();
  return host === "localhost" || host === "127.0.0.1" || host === "::1" || host === "[::1]";
}

export function readSessionCookie(cookies: Cookies): SessionCookieState {
  const value = cookies.get(SESSION_COOKIE);
  if (value === undefined || value.length === 0) {
    return { state: "absent" };
  }
  if (!SESSION_TOKEN_PATTERN.test(value)) {
    return { state: "malformed" };
  }
  return { state: "valid", token: value };
}

export function getSessionToken(cookies: Cookies): string | null {
  const cookie = readSessionCookie(cookies);
  return cookie.state === "valid" ? cookie.token : null;
}

export function setSessionCookie(
  cookies: Cookies,
  token: string,
  url: URL,
  request: Request,
): void {
  invariant(
    SESSION_TOKEN_PATTERN.test(token),
    "session token set in cookie must match base64url token format",
  );
  cookies.set(SESSION_COOKIE, token, {
    httpOnly: true,
    sameSite: "lax",
    path: "/",
    secure: !isPlainLocalhostHttp(url, request),
    maxAge: SESSION_MAX_AGE_SECONDS,
  });
}

export function clearSessionCookie(cookies: Cookies, url: URL, request: Request): void {
  cookies.delete(SESSION_COOKIE, {
    httpOnly: true,
    sameSite: "lax",
    path: "/",
    secure: !isPlainLocalhostHttp(url, request),
  });
}

export function safeRedirectTarget(next: unknown, fallback = "/"): string {
  invariant(
    fallback.startsWith("/") && !fallback.startsWith("//"),
    "redirect fallback must be a relative path",
  );
  if (typeof next !== "string" || next.length === 0) {
    return fallback;
  }
  if (CONTROL_CHAR_PATTERN.test(next) || next.includes("\\")) {
    return fallback;
  }
  const trimmed = next.trim();
  if (!trimmed.startsWith("/") || trimmed.startsWith("//")) {
    return fallback;
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed, REDIRECT_BASE_ORIGIN);
  } catch {
    return fallback;
  }
  if (parsed.origin !== REDIRECT_BASE_ORIGIN) {
    return fallback;
  }
  // Parsing removes dot segments, so "/.//evil.com" comes back as "//evil.com": a
  // protocol-relative URL that the browser sends to another host. Check the parsed path,
  // the one the redirect uses, and not only the raw input.
  if (parsed.pathname.startsWith("//")) {
    return fallback;
  }
  if (
    parsed.pathname === "/login" ||
    parsed.pathname.startsWith("/login/") ||
    parsed.pathname === "/logout" ||
    parsed.pathname.startsWith("/logout/")
  ) {
    return fallback;
  }
  const target = `${parsed.pathname}${parsed.search}${parsed.hash}`;
  invariant(
    target.startsWith("/") && !target.startsWith("//"),
    "a redirect target is a path on this origin",
  );
  return target;
}

export function parseSecondFactorFields(
  kindRaw: unknown,
  codeRaw: unknown,
  options: { allowNone: boolean },
): SecondFactorParseResult {
  const kind = typeof kindRaw === "string" ? kindRaw.trim() : "";
  const code = typeof codeRaw === "string" ? codeRaw.trim() : "";

  if (kind === "" || kind === "none") {
    if (!options.allowNone) {
      return {
        ok: false,
        error: "Select a TOTP code or recovery code to confirm.",
        kind: "totp",
      };
    }
    return { ok: true, value: { kind: "none" } };
  }

  if (kind === "totp") {
    if (!code) {
      const hint = options.allowNone ? ", or select None" : "";
      return { ok: false, error: `Enter a TOTP code${hint}.`, kind: "totp" };
    }
    return { ok: true, value: { kind: "totp", code } };
  }

  if (kind === "recovery") {
    if (!code) {
      const hint = options.allowNone ? ", or select None" : "";
      return { ok: false, error: `Enter a recovery code${hint}.`, kind: "recovery" };
    }
    return { ok: true, value: { kind: "recovery", code } };
  }

  return {
    ok: false,
    error: "Invalid second factor method.",
    kind: options.allowNone ? "none" : "totp",
  };
}

export function parseSecondFactor(
  formData: FormData,
  options: { allowNone: boolean } = { allowNone: true },
): SecondFactorParseResult {
  const kindEntry = formData.get("secondFactorKind");
  const codeEntry = formData.get("secondFactorCode");
  if (kindEntry !== null && typeof kindEntry !== "string") {
    return {
      ok: false,
      error: "Invalid second factor method.",
      kind: options.allowNone ? "none" : "totp",
    };
  }
  if (codeEntry !== null && typeof codeEntry !== "string") {
    return {
      ok: false,
      error: "Invalid second factor code.",
      kind: options.allowNone ? "none" : "totp",
    };
  }
  return parseSecondFactorFields(kindEntry ?? (options.allowNone ? "none" : ""), codeEntry ?? "", {
    allowNone: options.allowNone,
  });
}

function toProtoSecondFactor(input: SecondFactorInput): PasswordProof["secondFactor"] {
  switch (input.kind) {
    case "totp":
      invariant(input.code.length > 0, "totp second factor requires non-empty code");
      return { oneofKind: "totpCode", totpCode: input.code };
    case "recovery":
      invariant(input.code.length > 0, "recovery second factor requires non-empty code");
      return { oneofKind: "recoveryCode", recoveryCode: input.code };
    case "none":
      return { oneofKind: "none", none: {} };
    default:
      return assertNever(input);
  }
}

export function buildPasswordStepUpProof(
  password: string,
  secondFactor: SecondFactorInput,
): StepUpProof {
  invariant(password.length > 0, "password step-up proof requires non-empty password");
  return {
    by: {
      oneofKind: "password",
      password: {
        password,
        secondFactor: toProtoSecondFactor(secondFactor),
      },
    },
  };
}

export function buildPasskeyStepUpProof(assertion: PasskeyAssertion): StepUpProof {
  return {
    by: {
      oneofKind: "passkey",
      passkey: assertion,
    },
  };
}

export function parseStepUpProof(
  stepUp: unknown,
): { ok: true; proof: StepUpProof } | { ok: false; error: string } {
  if (!isPlainObject(stepUp)) {
    return { ok: false, error: "Step-up verification is required." };
  }
  if (stepUp.kind === "password") {
    if (typeof stepUp.password !== "string" || stepUp.password.length === 0) {
      return { ok: false, error: "Current password is required." };
    }
    if (Buffer.byteLength(stepUp.password, "utf8") > MAX_PASSWORD_BYTES) {
      return { ok: false, error: `Current password must be at most ${MAX_PASSWORD_BYTES} bytes.` };
    }
    const kindRaw = stepUp.secondFactorKind ?? "none";
    const codeRaw = stepUp.secondFactorCode ?? "";
    if (typeof kindRaw !== "string" || typeof codeRaw !== "string") {
      return { ok: false, error: "Invalid second factor payload." };
    }
    const parsedFactor = parseSecondFactorFields(kindRaw, codeRaw, { allowNone: true });
    if (!parsedFactor.ok) {
      return { ok: false, error: parsedFactor.error };
    }
    return { ok: true, proof: buildPasswordStepUpProof(stepUp.password, parsedFactor.value) };
  }
  if (stepUp.kind === "passkey") {
    const parsedAssertion = parsePasskeyAssertion(stepUp.assertion);
    if (!parsedAssertion.ok) {
      return { ok: false, error: parsedAssertion.error };
    }
    return { ok: true, proof: buildPasskeyStepUpProof(parsedAssertion.assertion) };
  }
  return { ok: false, error: "Invalid step-up verification method." };
}

function dateToTimestamp(date: Date): Timestamp {
  const ms = date.getTime();
  invariant(Number.isFinite(ms), "dateToTimestamp requires a valid Date");
  const seconds = Math.floor(ms / 1_000);
  const nanos = (ms - seconds * 1_000) * 1_000_000;
  invariant(
    Number.isInteger(nanos) && nanos >= 0 && nanos < 1_000_000_000,
    "dateToTimestamp produced out-of-range nanos",
  );
  return { seconds: BigInt(seconds), nanos };
}

export { timestampToIso };

export function durationToSeconds(duration?: Duration): number | null {
  if (!duration) {
    return null;
  }
  const seconds = Number(duration.seconds) + duration.nanos / 1_000_000_000;
  if (!Number.isFinite(seconds) || seconds < 0) {
    return null;
  }
  return seconds;
}

export function bytesToBase64Url(bytes: Uint8Array): string {
  return Buffer.from(bytes).toString("base64url");
}

export function parseBase64UrlField(
  value: unknown,
  fieldName: string,
  maxBytes: number,
  exactBytes?: number,
): { ok: true; bytes: Uint8Array } | { ok: false; error: string } {
  invariant(maxBytes > 0, "maxBytes must be positive");
  if (typeof value !== "string" || value.length === 0) {
    return { ok: false, error: `Missing ${fieldName}.` };
  }
  const maxEncodedLen = Math.ceil((maxBytes * 4) / 3);
  if (value.length > maxEncodedLen || !BASE64URL_PATTERN.test(value)) {
    return { ok: false, error: `Invalid ${fieldName}.` };
  }
  const decoded = Buffer.from(value, "base64url");
  if (decoded.byteLength === 0 || decoded.byteLength > maxBytes) {
    return { ok: false, error: `Invalid ${fieldName} length.` };
  }
  if (exactBytes !== undefined && decoded.byteLength !== exactBytes) {
    return { ok: false, error: `Invalid ${fieldName} length.` };
  }
  return { ok: true, bytes: new Uint8Array(decoded) };
}

export function parsePasskeyAssertion(
  raw: unknown,
): { ok: true; assertion: PasskeyAssertion } | { ok: false; error: string } {
  if (!isPlainObject(raw)) {
    return { ok: false, error: "Incomplete passkey assertion." };
  }
  const challenge = parseBase64UrlField(
    raw.challenge,
    "challenge",
    CHALLENGE_BYTES,
    CHALLENGE_BYTES,
  );
  if (!challenge.ok) {
    return challenge;
  }
  const credentialId = parseBase64UrlField(
    raw.credentialId,
    "credentialId",
    CREDENTIAL_ID_BYTES_MAX,
  );
  if (!credentialId.ok) {
    return credentialId;
  }
  const clientDataJson = parseBase64UrlField(
    raw.clientDataJson,
    "clientDataJson",
    CLIENT_DATA_BYTES_MAX,
  );
  if (!clientDataJson.ok) {
    return clientDataJson;
  }
  const authenticatorData = parseBase64UrlField(
    raw.authenticatorData,
    "authenticatorData",
    AUTHENTICATOR_DATA_BYTES_MAX,
  );
  if (!authenticatorData.ok) {
    return authenticatorData;
  }
  const signature = parseBase64UrlField(raw.signature, "signature", SIGNATURE_BYTES_MAX);
  if (!signature.ok) {
    return signature;
  }

  let userHandle: Uint8Array | undefined;
  if (raw.userHandle !== undefined && raw.userHandle !== null && raw.userHandle !== "") {
    const parsedHandle = parseBase64UrlField(raw.userHandle, "userHandle", USER_HANDLE_BYTES_MAX);
    if (!parsedHandle.ok) {
      return parsedHandle;
    }
    userHandle = parsedHandle.bytes;
  }

  return {
    ok: true,
    assertion: {
      challenge: challenge.bytes,
      credentialId: credentialId.bytes,
      clientDataJson: clientDataJson.bytes,
      authenticatorData: authenticatorData.bytes,
      signature: signature.bytes,
      userHandle,
    },
  };
}

export function parseOtpauthUri(uri: string): TotpEnrollment {
  try {
    const parsed = new URL(uri);
    if (parsed.protocol !== "otpauth:" || parsed.host.toLowerCase() !== "totp") {
      return { otpauthUri: uri, secret: null, issuer: null, account: null };
    }
    const secret = parsed.searchParams.get("secret");
    const issuer = parsed.searchParams.get("issuer");
    let account: string | null = null;
    try {
      const rawLabel = decodeURIComponent(parsed.pathname.replace(/^\/+/, ""));
      const colon = rawLabel.indexOf(":");
      account = colon >= 0 ? rawLabel.slice(colon + 1) : rawLabel || null;
    } catch {
      account = null;
    }
    return {
      otpauthUri: uri,
      secret,
      issuer,
      account,
    };
  } catch {
    return {
      otpauthUri: uri,
      secret: null,
      issuer: null,
      account: null,
    };
  }
}

export async function whoAmI(token: string): Promise<WhoAmIResult> {
  const client = admin();
  try {
    const response = await unary(
      client,
      client.whoAmI,
      {},
      { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
    );
    invariant(response.publicId.length > 0, "WhoAmI returned an empty public_id");
    return {
      status: "authenticated",
      publicId: response.publicId,
      totpEnabled: response.totpEnabled,
    };
  } catch (error) {
    const info = describeGrpcError(error);
    if (info.isUnauthenticated) {
      evictWhoAmICache(token);
      return { status: "unauthenticated" };
    }
    if (info.isPermissionDenied && info.rawMessage === MUST_CHANGE_PASSWORD_MESSAGE) {
      evictWhoAmICache(token);
      return { status: "must_change_password" };
    }
    throw error;
  }
}

export function whoAmICached(token: string): Promise<WhoAmIResult> {
  return sessionWhoAmICache.lookup(token, whoAmI);
}

export async function signIn(
  email: string,
  password: string,
  secondFactor: SecondFactorInput,
): Promise<SignInResponse> {
  const client = admin();
  const response = await unary(
    client,
    client.signIn,
    {
      email,
      password,
      secondFactor: toProtoSecondFactor(secondFactor),
    },
    { timeoutMs: ADMIN_TIMEOUT_MS },
  );
  invariant(response.sessionToken.length > 0, "SignIn returned an empty session_token");
  return response;
}

export async function openNoLoginSession(): Promise<string> {
  const client = admin();
  const response = await unary(
    client,
    client.openNoLoginSession,
    {},
    { timeoutMs: ADMIN_TIMEOUT_MS },
  );
  invariant(
    SESSION_TOKEN_PATTERN.test(response.sessionToken),
    "OpenNoLoginSession must return a base64url session_token",
  );
  return response.sessionToken;
}

export async function signOut(token: string): Promise<void> {
  evictWhoAmICache(token);
  const client = admin();
  try {
    await unary(
      client,
      client.signOut,
      {},
      { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
    );
  } finally {
    evictWhoAmICache(token);
  }
}

export async function changePassword(
  token: string,
  currentPassword: string,
  newPassword: string,
  secondFactor: SecondFactorInput,
): Promise<void> {
  const client = admin();
  try {
    await unary(
      client,
      client.changePassword,
      {
        currentPassword,
        newPassword,
        secondFactor: toProtoSecondFactor(secondFactor),
      },
      { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
    );
  } finally {
    evictWhoAmICache(token);
  }
}

export async function enrolTotp(token: string): Promise<TotpEnrollment> {
  const client = admin();
  const response = await unary(
    client,
    client.enrolTotp,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
  invariant(response.otpauthUri.length > 0, "EnrolTotp returned an empty otpauth_uri");
  return parseOtpauthUri(response.otpauthUri);
}

export async function confirmTotp(
  token: string,
  password: string,
  totpCode: string,
): Promise<string[]> {
  const client = admin();
  try {
    const response = await unary(
      client,
      client.confirmTotp,
      { password, totpCode },
      { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
    );
    return response.recoveryCodes;
  } finally {
    evictWhoAmICache(token);
  }
}

export async function verifyStepUp(token: string, proof: StepUpProof): Promise<void> {
  const client = admin();
  await unary(
    client,
    client.verifyStepUp,
    { proof },
    {
      metadata: authMetadata(token),
      timeoutMs: ADMIN_TIMEOUT_MS,
    },
  );
}

export async function removeTotp(token: string, proof: StepUpProof): Promise<void> {
  const client = admin();
  try {
    await unary(
      client,
      client.removeTotp,
      { proof },
      { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
    );
  } finally {
    evictWhoAmICache(token);
  }
}

export async function listPasskeys(token: string): Promise<PasskeySummary[]> {
  const client = admin();
  const response = await unary(
    client,
    client.listPasskeys,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
  return response.passkeys.map((passkey) => ({
    name: passkey.name,
    credentialId: bytesToBase64Url(passkey.credentialId),
    addedAt: timestampToIso(passkey.addedAt),
  }));
}

export async function checkPasskeyEnrollment(token: string): Promise<PasskeyEnrollment> {
  invariant(
    SESSION_TOKEN_PATTERN.test(token),
    "checkPasskeyEnrollment requires a valid session token",
  );
  try {
    const passkeys = await listPasskeys(token);
    return passkeys.length > 0 ? "registered" : "none";
  } catch (caught) {
    if (caught instanceof Error && caught.message.startsWith("Invariant violation:")) {
      throw caught;
    }
    const info = describeGrpcError(caught);
    if (info.isUnauthenticated) {
      redirect(303, "/login");
    }
    if (info.isPermissionDenied && info.rawMessage === MUST_CHANGE_PASSWORD_MESSAGE) {
      redirect(303, "/admin/password");
    }
    return "unknown";
  }
}

export async function beginAddPasskey(token: string): Promise<BeginAddPasskeyResponse> {
  const client = admin();
  return unary(
    client,
    client.beginAddPasskey,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
}

export async function finishAddPasskey(
  token: string,
  request: FinishAddPasskeyRequest,
): Promise<void> {
  const client = admin();
  try {
    await unary(client, client.finishAddPasskey, request, {
      metadata: authMetadata(token),
      timeoutMs: ADMIN_TIMEOUT_MS,
    });
  } finally {
    evictWhoAmICache(token);
  }
}

export async function removePasskey(
  token: string,
  credentialId: Uint8Array,
  proof: StepUpProof,
): Promise<void> {
  const client = admin();
  try {
    await unary(
      client,
      client.removePasskey,
      { credentialId, proof },
      { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
    );
  } finally {
    evictWhoAmICache(token);
  }
}

export async function beginPasskeySignIn(): Promise<BeginPasskeySignInResponse> {
  const client = admin();
  return unary(client, client.beginPasskeySignIn, {}, { timeoutMs: ADMIN_TIMEOUT_MS });
}

export async function finishPasskeySignIn(
  assertion: PasskeyAssertion,
): Promise<FinishPasskeySignInResponse> {
  const client = admin();
  const response = await unary(
    client,
    client.finishPasskeySignIn,
    { assertion },
    { timeoutMs: ADMIN_TIMEOUT_MS },
  );
  invariant(response.sessionToken.length > 0, "FinishPasskeySignIn returned an empty token");
  return response;
}

export async function beginPasskeyStepUp(token: string): Promise<BeginPasskeyStepUpResponse> {
  const client = admin();
  return unary(
    client,
    client.beginPasskeyStepUp,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
}

function summarizePermission(permission: Permission, nowMs: number): PermissionSummary {
  // The backend sets every oneof below. An absent one is a broken response: fail the
  // section loudly rather than show it as a default that the backend did not send.
  let granter: PermissionSummary["granter"];
  let expired = false;
  if (permission.granter.oneofKind === "atCreation") {
    granter = { kind: "at_creation" };
  } else if (permission.granter.oneofKind === "grantedBy") {
    const grantedBy = permission.granter.grantedBy;
    let expiresAt: string | null;
    if (grantedBy.expiry.oneofKind === "expiresAt") {
      expiresAt = timestampToIso(grantedBy.expiry.expiresAt);
      invariant(expiresAt !== null, "ListPermissions returned an expiry that is not a time");
      if (Date.parse(expiresAt) <= nowMs) {
        expired = true;
      }
    } else {
      invariant(grantedBy.expiry.oneofKind === "never", "ListPermissions omitted a grant's expiry");
      expiresAt = null;
    }
    granter = { kind: "admin", by: grantedBy.by, expiresAt };
  } else {
    invariant(false, "ListPermissions omitted a permission's granter");
  }

  let status: PermissionStatus;
  if (permission.revocation) {
    status = {
      kind: "revoked",
      at: timestampToIso(permission.revocation.at),
      by: permission.revocation.by,
    };
  } else if (expired) {
    status = { kind: "expired" };
  } else {
    status = { kind: "active" };
  }

  invariant(permission.method.length > 0, "ListPermissions returned an empty method");
  return {
    method: permission.method,
    grantedAt: timestampToIso(permission.grantedAt),
    granter,
    status,
  };
}

export async function grantPermission(
  token: string,
  publicId: string,
  method: PermissionedAdminMethod,
  expiry: PermissionExpiryInput,
  proof: StepUpProof,
): Promise<void> {
  invariant(isValidAdminPublicId(publicId), "grantPermission requires a valid UUIDv7 publicId");
  invariant(isPermissionedAdminMethod(method), "grantPermission requires a permissioned method");
  invariant(proof.by.oneofKind !== undefined, "grantPermission requires a step-up proof");
  const client = admin();
  let protoExpiry:
    | { oneofKind: "never"; never: Record<string, never> }
    | { oneofKind: "expiresAt"; expiresAt: Timestamp };
  switch (expiry.kind) {
    case "never":
      protoExpiry = { oneofKind: "never", never: {} };
      break;
    case "expires_at":
      protoExpiry = { oneofKind: "expiresAt", expiresAt: dateToTimestamp(expiry.expiresAt) };
      break;
    default:
      assertNever(expiry);
  }
  try {
    await unary(
      client,
      client.grantPermission,
      {
        publicId,
        method,
        expiry: protoExpiry,
        proof,
      },
      { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
    );
  } finally {
    evictWhoAmICache(token);
  }
}

export async function revokePermission(
  token: string,
  publicId: string,
  method: PermissionedAdminMethod,
  proof: StepUpProof,
): Promise<void> {
  invariant(isValidAdminPublicId(publicId), "revokePermission requires a valid UUIDv7 publicId");
  invariant(isPermissionedAdminMethod(method), "revokePermission requires a permissioned method");
  invariant(proof.by.oneofKind !== undefined, "revokePermission requires a step-up proof");
  const client = admin();
  try {
    await unary(
      client,
      client.revokePermission,
      {
        publicId,
        method,
        proof,
      },
      { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
    );
  } finally {
    evictWhoAmICache(token);
  }
}

export async function listPermissions(
  token: string,
  publicId: string,
): Promise<PermissionListResult> {
  invariant(isValidAdminPublicId(publicId), "listPermissions requires a valid UUIDv7 publicId");
  const client = admin();
  const metadata = authMetadata(token);
  const nowMs = Date.now();
  const collected: PermissionSummary[] = [];
  let after: bigint | undefined;
  let truncated = false;

  for (let page = 0; page < PERMISSIONS_MAX_PAGES; page++) {
    const response = await unary(
      client,
      client.listPermissions,
      { publicId, after },
      { metadata, timeoutMs: ADMIN_TIMEOUT_MS },
    );
    invariant(
      response.permissions.length <= PERMISSIONS_PAGE_MAX,
      "ListPermissions page exceeded backend page bound",
    );
    for (const permission of response.permissions) {
      collected.push(summarizePermission(permission, nowMs));
    }
    if (response.nextAfter === undefined) {
      break;
    }
    invariant(
      after === undefined || response.nextAfter > after,
      "ListPermissions cursor must strictly advance",
    );
    after = response.nextAfter;
    if (page === PERMISSIONS_MAX_PAGES - 1) {
      truncated = true;
    }
  }

  return { items: collected, truncated };
}

function summarizeCron(cron: Cron): CronSummary {
  let state: CronSwitchState;
  if (cron.switch.oneofKind === "changed") {
    state = {
      kind: "changed",
      enabled: cron.switch.changed.enabled,
      at: timestampToIso(cron.switch.changed.at),
      by: cron.switch.changed.by,
    };
  } else {
    // An absent switch is a broken response, not a cron that was never changed.
    invariant(cron.switch.oneofKind === "neverChanged", "ListCrons omitted a cron's switch");
    state = { kind: "never_changed" };
  }

  return {
    key: cron.key,
    intervalSeconds: durationToSeconds(cron.interval),
    timeoutSeconds: durationToSeconds(cron.timeout),
    state,
  };
}

export async function listCrons(token: string): Promise<CronSummary[]> {
  const client = admin();
  const response = await unary(
    client,
    client.listCrons,
    {},
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
  return response.crons.map(summarizeCron);
}

export async function setCronEnabled(token: string, key: string, enabled: boolean): Promise<void> {
  invariant(key.length > 0, "setCronEnabled requires non-empty cron key");
  const client = admin();
  await unary(
    client,
    client.setCronEnabled,
    {
      key,
      switch: enabled ? { oneofKind: "on", on: {} } : { oneofKind: "off", off: {} },
    },
    { metadata: authMetadata(token), timeoutMs: ADMIN_TIMEOUT_MS },
  );
}
