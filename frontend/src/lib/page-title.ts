export const APP_TITLE = "garimpo";

export function formatPageTitle(pageTitle: string | undefined): string {
  const topic = pageTitle?.trim();
  return topic ? `${topic} | ${APP_TITLE}` : APP_TITLE;
}

export function formatErrorPageTitle(status: number): string {
  return formatPageTitle(`Error ${status}`);
}
