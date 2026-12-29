import { assertInvariant } from "$lib/invariant";
import type { PreloadedScheduleDrawer } from "$lib/schedule-ssr-drawers";
import type { PageLoad } from "./$types";

function isValidComponentValue<T>(value: unknown): value is T {
  return (
    value !== null &&
    value !== undefined &&
    (typeof value === "function" || typeof value === "object")
  );
}

function loadOptionalDrawer<T>(
  label: string,
  loader: () => Promise<{ readonly default: T }>,
): Promise<T | null> {
  assertInvariant(label.trim().length > 0, "optional schedule drawer label must be non-empty");
  assertInvariant(typeof loader === "function", "optional schedule drawer loader must be callable");

  return Promise.resolve()
    .then(loader)
    .then((mod) => {
      if (mod !== null && typeof mod === "object" && isValidComponentValue<T>(mod.default)) {
        return mod.default;
      }
      console.error(
        `Preloading optional schedule drawer "${label}" resolved without a valid default export`,
      );
      return null;
    })
    .catch((caught: unknown) => {
      console.error(`Preloading optional schedule drawer "${label}" failed:`, caught);
      return null;
    });
}

export const load: PageLoad = async ({ data }) => {
  const needsBookingForm = data.queryPrefill.openBooking && data.selectedSlotId === null;
  const needsDetailPanel = !needsBookingForm && data.selectedSlotState.kind === "loaded";
  assertInvariant(
    !(needsBookingForm && needsDetailPanel),
    "schedule initial load cannot preload both drawers",
  );

  let preloadedDrawer: PreloadedScheduleDrawer = { kind: "none" };
  if (needsBookingForm) {
    const component = await loadOptionalDrawer(
      "booking form",
      () => import("$lib/components/schedule/SlotBookingForm.svelte"),
    );
    if (component !== null) {
      preloadedDrawer = { kind: "booking-form", component };
    }
  } else if (needsDetailPanel) {
    const component = await loadOptionalDrawer(
      "slot detail panel",
      () => import("$lib/components/schedule/SlotDetailPanel.svelte"),
    );
    if (component !== null) {
      preloadedDrawer = { kind: "detail-panel", component };
    }
  }

  return {
    ...data,
    preloadedDrawer,
  };
};
