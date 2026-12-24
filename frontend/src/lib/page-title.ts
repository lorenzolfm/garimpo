import type { LayoutServerLoadEvent } from "../routes/$types";

type PageRouteId = NonNullable<LayoutServerLoadEvent["route"]["id"]>;

export const APP_TITLE = "garimpo";

export const ROUTE_PAGE_TITLES: Readonly<Record<PageRouteId, string>> = {
  "/": "Overview",
  "/inbox": "Inbox",
  "/inbox/[kind]/[id]": "Inbox item",
  "/projects": "Projects",
  "/projects/[slug]": "Project Details",
  "/projects/[slug]/crashes/[artifactId]": "Crash Details",
  "/projects/[slug]/loops": "Loops",
  "/projects/[slug]/loops/[loop]": "Loop",
  "/projects/[slug]/mutants": "Mutants",
  "/projects/[slug]/fuzzing": "Fuzzing",
  "/projects/[slug]/observability": "Observability",
  "/projects/[slug]/observability/insights/[id]": "Insight",
  "/projects/[slug]/notifications": "Notifications",
  "/projects/[slug]/secrets": "Secrets",
  "/projects/[slug]/webhooks": "Webhooks",
  "/machines": "Machines",
  "/runs": "Runs",
  "/runs/[id]": "Run Details",
  "/performance": "Performance",
  "/insights": "Insights",
  "/schedule": "Schedule",
  "/sentinel": "Sentinel",
  "/sentinel/learning": "Sentinel Learning",
  "/data-sources": "Data sources",
  "/login": "Sign in",
  "/logout": "Sign Out",
  "/admin": "Admin",
  "/admin/password": "Change Password",
  "/admin/totp": "TOTP 2FA",
  "/admin/passkeys": "Passkeys",
  "/admin/permissions": "Admin Permissions",
  "/admin/webhooks": "Unmatched Webhooks",
};

export function formatPageTitle(pageTitle: string | undefined): string {
  const topic = pageTitle?.trim();
  return topic ? `${topic} | ${APP_TITLE}` : APP_TITLE;
}

function hasPageTitle(routeId: string | null | undefined): routeId is PageRouteId {
  return routeId != null && Object.hasOwn(ROUTE_PAGE_TITLES, routeId);
}

export function resolvePageTitle(routeId: string | null | undefined, pageTitle?: string): string {
  const override = pageTitle?.trim();
  if (override) {
    return formatPageTitle(override);
  }
  return formatPageTitle(hasPageTitle(routeId) ? ROUTE_PAGE_TITLES[routeId] : undefined);
}

export function formatErrorPageTitle(status: number): string {
  return formatPageTitle(`Error ${status}`);
}
