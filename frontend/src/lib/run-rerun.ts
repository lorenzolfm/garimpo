import type { enhance } from "$app/forms";

export type RerunSubmit = NonNullable<Parameters<typeof enhance>[1]>;

export type RerunTarget =
  | { kind: "job"; id: string; name: string; includeDownstream: boolean }
  | { kind: "failed_only" | "all" };
