import { defineEnvVars } from "@sveltejs/kit/env";

const optional = { schema: (value: string | undefined) => value };

export const variables = defineEnvVars({
  NODE_ENV: optional,
  GARIMPO_ADMIN_GRPC_URL: optional,
  GARIMPO_GRPC_URL: optional,
  GARIMPO_PUBLIC_BADGE_URL: optional,
  GARIMPO_REST_URL: optional,
  GARIMPO_WORKER_SERVER_URL: optional,
  GARIMPO_RUN_ACTOR: optional,
  GARIMPO_GITHUB_TOKEN: optional,
});
