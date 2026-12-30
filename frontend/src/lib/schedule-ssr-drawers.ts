import { assertInvariant } from "$lib/invariant";

export type SlotBookingFormComponent =
  typeof import("$lib/components/schedule/SlotBookingForm.svelte").default;
export type SlotDetailPanelComponent =
  typeof import("$lib/components/schedule/SlotDetailPanel.svelte").default;

export type PreloadedScheduleDrawer =
  | { readonly kind: "none" }
  | { readonly kind: "booking-form"; readonly component: SlotBookingFormComponent }
  | { readonly kind: "detail-panel"; readonly component: SlotDetailPanelComponent };

export interface ScheduleDrawerMap {
  readonly bookingForm: SlotBookingFormComponent | null;
  readonly detailPanel: SlotDetailPanelComponent | null;
}

function assertValidDrawerComponent(value: unknown, label: string): void {
  assertInvariant(
    value !== null &&
      value !== undefined &&
      (typeof value === "function" || typeof value === "object"),
    `SSR schedule drawer "${label}" must resolve to a valid component`,
  );
}

export const ssrScheduleDrawers: ScheduleDrawerMap = import.meta.env.SSR
  ? await Promise.all([
      import("$lib/components/schedule/SlotBookingForm.svelte"),
      import("$lib/components/schedule/SlotDetailPanel.svelte"),
    ]).then(([bookingForm, detailPanel]) => {
      assertValidDrawerComponent(bookingForm.default, "booking form");
      assertValidDrawerComponent(detailPanel.default, "slot detail panel");
      return Object.freeze({
        bookingForm: bookingForm.default,
        detailPanel: detailPanel.default,
      });
    })
  : Object.freeze({
      bookingForm: null,
      detailPanel: null,
    });
