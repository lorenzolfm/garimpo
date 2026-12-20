export interface BadgeSnippetOptions {
  branch?: string | null;
  token?: string | null;
}

export function buildBadgePath(slug: string, options: BadgeSnippetOptions = {}): string {
  const params = new URLSearchParams();
  const branch = options.branch?.trim();
  if (branch) {
    params.set("branch", branch);
  }
  const token = options.token?.trim();
  if (token) {
    params.set("token", token);
  }
  const query = params.toString();
  const base = `/badges/${encodeURIComponent(slug)}.svg`;
  return query.length > 0 ? `${base}?${query}` : base;
}

export function buildBadgeMarkdown(
  origin: string,
  slug: string,
  options: BadgeSnippetOptions = {},
): string {
  const normalizedOrigin = origin.replace(/\/+$/, "");
  const badgePath = buildBadgePath(slug, options);
  const badgeUrl = `${normalizedOrigin}${badgePath}`;
  const projectUrl = `${normalizedOrigin}/projects/${encodeURIComponent(slug)}`;
  return `[![Build status](${badgeUrl})](${projectUrl})`;
}
