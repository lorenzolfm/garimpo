import { assertInvariant as invariant } from "$lib/invariant";
import { createHash } from "node:crypto";

export const WHOAMI_CACHE_DEFAULT_TTL_MS = 20_000;
const WHOAMI_CACHE_MAX_TTL_MS = 59_000;
const WHOAMI_CACHE_DEFAULT_MAX_ENTRIES = 256;
export const MUST_CHANGE_PASSWORD_MESSAGE =
  "the password is the one the admin was made with: change it first";

export type WhoAmIResult =
  | { status: "authenticated"; publicId: string; totpEnabled: boolean }
  | { status: "must_change_password" }
  | { status: "unauthenticated" };

type Authenticated = Extract<WhoAmIResult, { status: "authenticated" }>;
type Entry =
  | { state: "pending"; expiresAt: number; promise: Promise<WhoAmIResult> }
  | { state: "ready"; expiresAt: number; value: Authenticated };

interface CacheOptions {
  ttlMs?: number;
  maxEntries?: number;
  now?: () => number;
}

export function hashSessionToken(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

export class WhoAmICache {
  private readonly entries = new Map<string, Entry>();
  private readonly ttlMs: number;
  private readonly maxEntries: number;
  private readonly now: () => number;

  constructor(options: CacheOptions = {}) {
    this.ttlMs = options.ttlMs ?? WHOAMI_CACHE_DEFAULT_TTL_MS;
    this.maxEntries = options.maxEntries ?? WHOAMI_CACHE_DEFAULT_MAX_ENTRIES;
    this.now = options.now ?? (() => performance.now());
    invariant(
      Number.isInteger(this.ttlMs) && this.ttlMs > 0 && this.ttlMs <= WHOAMI_CACHE_MAX_TTL_MS,
      `whoAmI cache TTL must be an integer in 1..${WHOAMI_CACHE_MAX_TTL_MS} ms`,
    );
    invariant(
      Number.isSafeInteger(this.maxEntries) && this.maxEntries > 0,
      "whoAmI cache maxEntries must be a positive integer",
    );
  }

  get size(): number {
    return this.entries.size;
  }

  getKeysForTesting(): string[] {
    return Array.from(this.entries.keys());
  }

  lookup(token: string, fetcher: (token: string) => Promise<WhoAmIResult>): Promise<WhoAmIResult> {
    const key = hashSessionToken(token);
    const now = this.now();
    const entry = this.entries.get(key);
    if (entry !== undefined) {
      this.entries.delete(key);
      if (now < entry.expiresAt) {
        this.entries.set(key, entry);
        return entry.state === "pending" ? entry.promise : Promise.resolve(entry.value);
      }
    }

    const expiresAt = now + this.ttlMs;
    const promise = fetcher(token)
      .then((result) => {
        if (result.status === "authenticated" && this.entries.get(key) === pending) {
          if (this.now() < expiresAt) {
            this.entries.set(key, { state: "ready", expiresAt, value: result });
          }
        }
        return result;
      })
      .finally(() => {
        if (this.entries.get(key) === pending) {
          this.entries.delete(key);
        }
      });
    const pending: Entry = { state: "pending", expiresAt, promise };
    if (this.entries.size === this.maxEntries) {
      const oldest = this.entries.keys().next();
      invariant(!oldest.done, "a full session cache must have an oldest entry");
      this.entries.delete(oldest.value);
    }
    this.entries.set(key, pending);
    invariant(this.entries.size <= this.maxEntries, "session cache exceeded capacity");
    return promise;
  }

  evict(token: string): void {
    this.entries.delete(hashSessionToken(token));
  }

  clear(): void {
    this.entries.clear();
  }
}

export let sessionCache = new WhoAmICache();

export function resetSessionCacheForTesting(options: CacheOptions = {}): void {
  sessionCache = new WhoAmICache(options);
}
