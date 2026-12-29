import { browser } from "$app/env";
import { tick } from "svelte";

export interface ViewerZoneOptions {
  readonly enabled?: boolean;
  readonly schedule?: () => Promise<void>;
  readonly resolveTimeZone?: () => string;
}

export function createViewerZone(options: ViewerZoneOptions = {}): { readonly current: string } {
  const enabled = options.enabled ?? browser;
  const schedule = options.schedule ?? tick;
  const resolveTimeZone =
    options.resolveTimeZone ?? (() => Intl.DateTimeFormat().resolvedOptions().timeZone);

  let current = $state("UTC");
  let scheduled = false;

  function ensureScheduled() {
    if (!enabled || scheduled) {
      return;
    }
    scheduled = true;
    void schedule().then(() => {
      const next = resolveTimeZone();
      if (next.length > 0) {
        current = next;
      }
    });
  }

  return {
    get current() {
      ensureScheduled();
      return current;
    },
  };
}

export const viewerZone = createViewerZone();
