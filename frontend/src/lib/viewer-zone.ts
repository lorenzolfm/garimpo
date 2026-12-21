import { browser } from "$app/env";
import { tick } from "svelte";
import { readable } from "svelte/store";

export const viewerZone = readable("UTC", (set) => {
  if (browser) {
    void tick().then(() => set(Intl.DateTimeFormat().resolvedOptions().timeZone));
  }
});
