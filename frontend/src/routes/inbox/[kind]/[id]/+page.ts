import type { PreloadedInboxDesignPanels } from "$lib/inbox-ssr-panels";
import type { PageLoad } from "./$types";

function loadOptionalPanel<T>(
  label: string,
  loader: () => Promise<{ readonly default: T }>,
): Promise<T | null> {
  return loader()
    .then((mod) => mod.default)
    .catch((caught: unknown) => {
      console.error(`Preloading optional inbox panel "${label}" failed:`, caught);
      return null;
    });
}

export const load: PageLoad = async ({ data }) => {
  const needsDesign = Boolean(data.suggestion?.design);

  const [designCanvas, designSystem] = await Promise.all([
    needsDesign
      ? loadOptionalPanel(
          "design canvas",
          () => import("$lib/components/loops/DesignCanvas.svelte"),
        )
      : Promise.resolve(null),
    needsDesign
      ? loadOptionalPanel(
          "design system",
          () => import("$lib/components/loops/DesignSystem.svelte"),
        )
      : Promise.resolve(null),
  ]);

  const preloadedDesignPanels: PreloadedInboxDesignPanels = {
    designCanvas,
    designSystem,
  };

  return {
    ...data,
    preloadedDesignPanels,
  };
};
