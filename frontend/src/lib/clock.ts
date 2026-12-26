import { browser } from "$app/env";
import { readable } from "svelte/store";

const TICK_MS = 30_000;

export const clock = readable(0, (set) => {
  set(Date.now());
  if (!browser) {
    return;
  }
  const timer = setInterval(() => set(Date.now()), TICK_MS);
  return () => clearInterval(timer);
});
