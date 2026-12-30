import { RUNBOOK_SOURCE } from "$lib/inbox-item";
import type { PreloadedInboxPanels } from "$lib/inbox-ssr-panels";
import { assertInvariant } from "$lib/invariant";
import { isValidComponentValue } from "$lib/lazy-component";
import type { PageLoad } from "./$types";

function loadOptionalPanel<T>(
  label: string,
  loader: () => Promise<{ readonly default: T }>,
): Promise<T | null> {
  assertInvariant(label.trim().length > 0, "optional inbox panel label must be non-empty");
  assertInvariant(typeof loader === "function", "optional inbox panel loader must be callable");

  return Promise.resolve()
    .then(loader)
    .then((mod) => {
      if (mod !== null && typeof mod === "object" && isValidComponentValue<T>(mod.default)) {
        return mod.default;
      }
      console.error(
        `Preloading optional inbox panel "${label}" resolved without a valid default export`,
      );
      return null;
    })
    .catch((caught: unknown) => {
      console.error(`Preloading optional inbox panel "${label}" failed:`, caught);
      return null;
    });
}

export const load: PageLoad = async ({ data }) => {
  const needsDesign = Boolean(data.suggestion?.design);
  const needsFixPlan = data.item.plan !== null;
  const needsFixResult = data.item.fix !== null;
  const needsRunbook = data.item.sources.some(({ id }) => id === RUNBOOK_SOURCE);

  const [designCanvas, designSystem, fixPlan, fixResult, runbook] = await Promise.all([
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
    needsFixPlan
      ? loadOptionalPanel("fix plan", () => import("$lib/components/inbox/FixPlan.svelte"))
      : Promise.resolve(null),
    needsFixResult
      ? loadOptionalPanel("fix result", () => import("$lib/components/inbox/FixResult.svelte"))
      : Promise.resolve(null),
    needsRunbook
      ? loadOptionalPanel("runbook", () => import("$lib/components/inbox/Runbook.svelte"))
      : Promise.resolve(null),
  ]);

  const preloadedPanels: PreloadedInboxPanels = {
    designCanvas,
    designSystem,
    fixPlan,
    fixResult,
    runbook,
  };

  return {
    ...data,
    preloadedPanels,
  };
};
