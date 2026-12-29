export type DesignCanvasComponent =
  typeof import("$lib/components/loops/DesignCanvas.svelte").default;
export type DesignSystemComponent =
  typeof import("$lib/components/loops/DesignSystem.svelte").default;
export type SuggestionEvidenceComponent =
  typeof import("$lib/components/loops/SuggestionEvidence.svelte").default;
export type FixPlanComponent = typeof import("$lib/components/inbox/FixPlan.svelte").default;
export type FixResultComponent = typeof import("$lib/components/inbox/FixResult.svelte").default;
export type ItemActivityComponent =
  typeof import("$lib/components/inbox/ItemActivity.svelte").default;
export type ItemEvidenceComponent =
  typeof import("$lib/components/inbox/ItemEvidence.svelte").default;
export type RunbookComponent = typeof import("$lib/components/inbox/Runbook.svelte").default;
export type StepUpModalComponent = typeof import("$lib/components/StepUpModal.svelte").default;

export interface PreloadedInboxDesignPanels {
  readonly designCanvas: DesignCanvasComponent | null;
  readonly designSystem: DesignSystemComponent | null;
}

export interface OptionalInboxPanelMap extends PreloadedInboxDesignPanels {
  readonly suggestionEvidence: SuggestionEvidenceComponent | null;
  readonly fixPlan: FixPlanComponent | null;
  readonly fixResult: FixResultComponent | null;
  readonly itemActivity: ItemActivityComponent | null;
  readonly itemEvidence: ItemEvidenceComponent | null;
  readonly runbook: RunbookComponent | null;
}

export const ssrOptionalInboxPanels: OptionalInboxPanelMap = import.meta.env.SSR
  ? await Promise.all([
      import("$lib/components/loops/DesignCanvas.svelte"),
      import("$lib/components/loops/DesignSystem.svelte"),
      import("$lib/components/loops/SuggestionEvidence.svelte"),
      import("$lib/components/inbox/FixPlan.svelte"),
      import("$lib/components/inbox/FixResult.svelte"),
      import("$lib/components/inbox/ItemActivity.svelte"),
      import("$lib/components/inbox/ItemEvidence.svelte"),
      import("$lib/components/inbox/Runbook.svelte"),
    ]).then(
      ([
        designCanvas,
        designSystem,
        suggestionEvidence,
        fixPlan,
        fixResult,
        itemActivity,
        itemEvidence,
        runbook,
      ]) =>
        Object.freeze({
          designCanvas: designCanvas.default,
          designSystem: designSystem.default,
          suggestionEvidence: suggestionEvidence.default,
          fixPlan: fixPlan.default,
          fixResult: fixResult.default,
          itemActivity: itemActivity.default,
          itemEvidence: itemEvidence.default,
          runbook: runbook.default,
        }),
    )
  : Object.freeze({
      designCanvas: null,
      designSystem: null,
      suggestionEvidence: null,
      fixPlan: null,
      fixResult: null,
      itemActivity: null,
      itemEvidence: null,
      runbook: null,
    });
