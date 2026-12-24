export const PROJECT_TABS = Object.freeze([
  { id: "overview", label: "Overview" },
  { id: "loops", label: "Loops" },
  { id: "fuzzing", label: "Fuzzing" },
  { id: "mutants", label: "Mutants" },
  { id: "observability", label: "Observability" },
  { id: "notifications", label: "Notifications" },
  { id: "secrets", label: "Secrets" },
  { id: "webhooks", label: "Webhooks" },
] as const);

type ProjectTabDefinition = (typeof PROJECT_TABS)[number];
type ProjectTabId = ProjectTabDefinition["id"];

function projectTabPath(slug: string, tabId: ProjectTabId): string {
  const root = `/projects/${slug}`;
  return tabId === "overview" ? root : `${root}/${tabId}`;
}

export function projectTabHref(slug: string, tab: ProjectTabDefinition): string {
  return projectTabPath(slug, tab.id);
}

export function isProjectTabActive(tabId: ProjectTabId, routeId: string | null): boolean {
  if (routeId === "/projects/[slug]/crashes/[artifactId]") {
    return tabId === "fuzzing";
  }
  if (routeId === "/projects/[slug]/loops/[loop]") {
    return tabId === "loops";
  }
  if (routeId === "/projects/[slug]/observability/insights/[id]") {
    return tabId === "observability";
  }
  return routeId === projectTabPath("[slug]", tabId);
}

export function scrollToProjectTab(
  rail: Pick<HTMLElement, "clientWidth" | "scrollTo">,
  tab: Pick<HTMLElement, "offsetLeft" | "offsetWidth">,
  behavior: ScrollBehavior,
) {
  const left = tab.offsetLeft + (tab.offsetWidth - rail.clientWidth) / 2;
  rail.scrollTo({ left, behavior });
}

export function resolveTabScrollBehavior(
  prefersReducedMotion: boolean,
  isInitialLoad: boolean,
): ScrollBehavior {
  if (prefersReducedMotion || isInitialLoad) {
    return "auto";
  }
  return "smooth";
}
