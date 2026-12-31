import { assertInvariant } from "$lib/invariant";
import { isValidComponentValue } from "$lib/lazy-component";

export type FixPlanComponent = typeof import("$lib/components/inbox/FixPlan.svelte").default;
export type FixResultComponent = typeof import("$lib/components/inbox/FixResult.svelte").default;
export type ItemActivityComponent =
  typeof import("$lib/components/inbox/ItemActivity.svelte").default;
export type ItemEvidenceComponent =
  typeof import("$lib/components/inbox/ItemEvidence.svelte").default;
export type RunbookComponent = typeof import("$lib/components/inbox/Runbook.svelte").default;

export interface PreloadedInboxPanels {
  readonly fixPlan: FixPlanComponent | null;
  readonly fixResult: FixResultComponent | null;
  readonly runbook: RunbookComponent | null;
}

export interface OptionalInboxPanelMap extends PreloadedInboxPanels {
  readonly itemActivity: ItemActivityComponent | null;
  readonly itemEvidence: ItemEvidenceComponent | null;
}

function assertValidPanelComponent(value: unknown, label: string): void {
  assertInvariant(label.trim().length > 0, "SSR inbox panel label must be non-empty");
  assertInvariant(
    isValidComponentValue(value),
    `SSR inbox panel "${label}" must resolve to a valid component`,
  );
}

export const ssrOptionalInboxPanels: OptionalInboxPanelMap = import.meta.env.SSR
  ? await Promise.all([
      import("$lib/components/inbox/FixPlan.svelte"),
      import("$lib/components/inbox/FixResult.svelte"),
      import("$lib/components/inbox/ItemActivity.svelte"),
      import("$lib/components/inbox/ItemEvidence.svelte"),
      import("$lib/components/inbox/Runbook.svelte"),
    ]).then(([fixPlan, fixResult, itemActivity, itemEvidence, runbook]) => {
      assertValidPanelComponent(fixPlan.default, "fix plan");
      assertValidPanelComponent(fixResult.default, "fix result");
      assertValidPanelComponent(itemActivity.default, "activity");
      assertValidPanelComponent(itemEvidence.default, "evidence");
      assertValidPanelComponent(runbook.default, "runbook");
      return Object.freeze({
        fixPlan: fixPlan.default,
        fixResult: fixResult.default,
        itemActivity: itemActivity.default,
        itemEvidence: itemEvidence.default,
        runbook: runbook.default,
      });
    })
  : Object.freeze({
      fixPlan: null,
      fixResult: null,
      itemActivity: null,
      itemEvidence: null,
      runbook: null,
    });
