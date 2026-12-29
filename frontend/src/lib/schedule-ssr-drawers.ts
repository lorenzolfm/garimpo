export type SlotBookingFormComponent =
  typeof import("$lib/components/schedule/SlotBookingForm.svelte").default;
export type SlotDetailPanelComponent =
  typeof import("$lib/components/schedule/SlotDetailPanel.svelte").default;

export interface ScheduleDrawerMap {
  readonly bookingForm: SlotBookingFormComponent | null;
  readonly detailPanel: SlotDetailPanelComponent | null;
}

export const ssrScheduleDrawers: ScheduleDrawerMap = import.meta.env.SSR
  ? await Promise.all([
      import("$lib/components/schedule/SlotBookingForm.svelte"),
      import("$lib/components/schedule/SlotDetailPanel.svelte"),
    ]).then(([bookingForm, detailPanel]) =>
      Object.freeze({
        bookingForm: bookingForm.default,
        detailPanel: detailPanel.default,
      }),
    )
  : Object.freeze({
      bookingForm: null,
      detailPanel: null,
    });
