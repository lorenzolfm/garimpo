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

export interface HorizontalScrollMetrics {
  scrollLeft: number;
  clientWidth: number;
  scrollWidth: number;
}

export interface HorizontalScrollFades {
  showStartFade: boolean;
  showEndFade: boolean;
}

const SCROLL_FADE_EPSILON_PX = 1;

export function computeHorizontalScrollFades(
  metrics: HorizontalScrollMetrics,
  epsilon: number = SCROLL_FADE_EPSILON_PX,
): HorizontalScrollFades {
  const { scrollLeft, clientWidth, scrollWidth } = metrics;
  if (
    !Number.isFinite(scrollLeft) ||
    !Number.isFinite(clientWidth) ||
    !Number.isFinite(scrollWidth) ||
    clientWidth <= 0 ||
    scrollWidth <= clientWidth + epsilon
  ) {
    return { showStartFade: false, showEndFade: false };
  }

  return {
    showStartFade: scrollLeft > epsilon,
    showEndFade: scrollLeft + clientWidth < scrollWidth - epsilon,
  };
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
