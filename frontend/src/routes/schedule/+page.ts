import type { ScheduleDrawerMap } from "$lib/schedule-ssr-drawers";
import type { PageLoad } from "./$types";

function loadOptionalDrawer<T>(
  label: string,
  loader: () => Promise<{ readonly default: T }>,
): Promise<T | null> {
  return loader()
    .then((mod) => mod.default)
    .catch((caught: unknown) => {
      console.error(`Preloading optional schedule drawer "${label}" failed:`, caught);
      return null;
    });
}

export const load: PageLoad = async ({ data }) => {
  const needsBookingForm = Boolean(data.queryPrefill.openBooking);
  const needsDetailPanel = data.selectedSlotState.kind === "loaded";

  const [bookingForm, detailPanel] = await Promise.all([
    needsBookingForm
      ? loadOptionalDrawer(
          "booking form",
          () => import("$lib/components/schedule/SlotBookingForm.svelte"),
        )
      : Promise.resolve(null),
    needsDetailPanel
      ? loadOptionalDrawer(
          "slot detail panel",
          () => import("$lib/components/schedule/SlotDetailPanel.svelte"),
        )
      : Promise.resolve(null),
  ]);

  const preloadedDrawers: ScheduleDrawerMap = {
    bookingForm,
    detailPanel,
  };

  return {
    ...data,
    preloadedDrawers,
  };
};
