export const APP_TITLE = "CI & Fleet Control Plane";

export function formatPageTitle(pageTitle?: string | null): string {
  const trimmed = pageTitle?.trim();
  if (!trimmed || trimmed === APP_TITLE) {
    return APP_TITLE;
  }
  return `${trimmed} | ${APP_TITLE}`;
}

export function formatErrorPageTitle(status?: number | null): string {
  const label = typeof status === "number" && status > 0 ? `Error ${status}` : "Error";
  return formatPageTitle(label);
}
