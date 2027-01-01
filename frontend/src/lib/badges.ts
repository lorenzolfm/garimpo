import type { ProjectHeaderView } from "$lib/fuzz";

type BadgeProject = Pick<ProjectHeaderView, "slug" | "visibility" | "badgeToken">;

const GARIMPO_PUBLIC_URL = "https://garimpo.lorenzo.sh";

export function badgeOrigin(raw: string | undefined): string | null {
  if (!raw || !/^https?:\/\/[^\s/?#@\\]+\/*$/i.test(raw)) return null;
  try {
    return new URL(raw).origin;
  } catch {
    return null;
  }
}

export function projectBadge(
  project: BadgeProject,
  pageOrigin: string,
  publicUrl: string | undefined,
  restUrl: string | undefined,
) {
  const slug = encodeURIComponent(project.slug);
  const path = `/badges/${slug}.svg`;
  if (project.visibility === "public") {
    const origin = badgeOrigin(publicUrl);
    if (!origin) return null;
    const src = origin + path;
    return { src, markdown: `[![Garimpo CI](${src})](${GARIMPO_PUBLIC_URL})` };
  }
  if (!badgeOrigin(restUrl) || !project.badgeToken) return null;
  const src = `${path}?token=${encodeURIComponent(project.badgeToken)}`;
  const target = `${pageOrigin}/projects/${slug}`;
  return { src, markdown: `[![Build status](${pageOrigin}${src})](${target})` };
}
