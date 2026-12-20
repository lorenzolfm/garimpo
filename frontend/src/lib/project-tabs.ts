export type ProjectTabId =
  "overview" | "fuzzing" | "mutants" | "observability" | "notifications" | "secrets" | "webhooks";

export interface ProjectTabDefinition {
  readonly id: ProjectTabId;
  readonly label: string;
  readonly pathSuffix: string;
}

export const PROJECT_TABS: readonly ProjectTabDefinition[] = Object.freeze([
  { id: "overview", label: "Overview", pathSuffix: "" },
  { id: "fuzzing", label: "Fuzzing", pathSuffix: "/fuzzing" },
  { id: "mutants", label: "Mutants", pathSuffix: "/mutants" },
  { id: "observability", label: "Observability", pathSuffix: "/observability" },
  { id: "notifications", label: "Notifications", pathSuffix: "/notifications" },
  { id: "secrets", label: "Secrets", pathSuffix: "/secrets" },
  { id: "webhooks", label: "Webhooks", pathSuffix: "/webhooks" },
]);

export function projectTabHref(slug: string, tab: ProjectTabDefinition): string {
  return `/projects/${slug}${tab.pathSuffix}`;
}

export function isProjectTabActive(tabId: ProjectTabId, routeId: string | null): boolean {
  switch (tabId) {
    case "overview":
      return routeId === "/projects/[slug]";
    case "fuzzing":
      return (
        routeId === "/projects/[slug]/fuzzing" ||
        routeId === "/projects/[slug]/crashes/[artifactId]"
      );
    case "mutants":
      return routeId === "/projects/[slug]/mutants";
    case "observability":
      return routeId === "/projects/[slug]/observability";
    case "notifications":
      return routeId === "/projects/[slug]/notifications";
    case "secrets":
      return routeId === "/projects/[slug]/secrets";
    case "webhooks":
      return routeId === "/projects/[slug]/webhooks";
  }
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
