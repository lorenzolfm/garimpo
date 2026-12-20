import type { ProjectHeaderView } from "$lib/fuzz";

type BadgeProject = Pick<
  ProjectHeaderView,
  "slug" | "visibility" | "repository" | "defaultBranch" | "badgeToken"
>;

export function badgeOrigin(raw: string | undefined): string | null {
  if (!raw || !/^https?:\/\/[^\s/?#@\\]+\/*$/i.test(raw)) return null;
  try {
    return new URL(raw).origin;
  } catch {
    return null;
  }
}

function githubPath(value: string): string {
  return value
    .split("/")
    .map(encodeURIComponent)
    .join("/")
    .replaceAll("(", "%28")
    .replaceAll(")", "%29");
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
    const repo = githubPath(project.repository);
    const branch = githubPath(project.defaultBranch);
    const target = `https://github.com/${repo}/commits/${branch}`;
    return { src, markdown: `[![Build status](${src})](${target})` };
  }
  if (!badgeOrigin(restUrl) || !project.badgeToken) return null;
  const src = `${path}?token=${encodeURIComponent(project.badgeToken)}`;
  const target = `${pageOrigin}/projects/${slug}`;
  return { src, markdown: `[![Build status](${pageOrigin}${src})](${target})` };
}
