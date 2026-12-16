import {
  SCHEDULE_DURATION_SECONDS_MAX,
  SCHEDULE_DURATION_SECONDS_MIN,
  WEEKDAY_KEYS,
  everyNightDays,
  hasAnyDaySelected,
  isValidCapacityUnit,
  isValidIanaTimeZone,
  isValidUuid,
  localDateKey,
  localDateTimeToUtcMs,
  parseDateKey,
  parseTimeOfDayToMinute,
  startOfWeekDateKey,
  type BatchKindName,
  type DaysOfWeekValue,
  type RepeatMode,
  type SlotDetailView,
} from "$lib/schedule";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  bookSlot,
  cancelSlot,
  createSchedule,
  getSlotDetail,
  listProjectOptions,
  listSchedules,
  listSlotsForWeekAndHorizon,
  listWorkerOptions,
  scheduleProblem,
  setScheduleEnabled,
  startSlotNow,
  updateSchedule,
  updateSlot,
} from "$lib/server/schedule";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

function parseBatchKind(raw: string): BatchKindName | null {
  if (raw === "fuzz" || raw === "mutation") {
    return raw;
  }
  return null;
}

function parseRepeatMode(raw: string): RepeatMode | null {
  if (raw === "once" || raw === "every_night" || raw === "chosen_days") {
    return raw;
  }
  return null;
}

function parseDurationMinutes(raw: string): number | null {
  const trimmed = raw.trim();
  if (!/^[1-9][0-9]{0,3}$/.test(trimmed)) {
    return null;
  }
  const minutes = Number(trimmed);
  const seconds = minutes * 60;
  if (
    !Number.isInteger(minutes) ||
    seconds < SCHEDULE_DURATION_SECONDS_MIN ||
    seconds > SCHEDULE_DURATION_SECONDS_MAX
  ) {
    return null;
  }
  return minutes;
}

function parseDaysOfWeek(form: FormData, repeat: RepeatMode): DaysOfWeekValue {
  if (repeat === "every_night") {
    return everyNightDays();
  }
  return {
    monday: form.get("day_monday") === "on",
    tuesday: form.get("day_tuesday") === "on",
    wednesday: form.get("day_wednesday") === "on",
    thursday: form.get("day_thursday") === "on",
    friday: form.get("day_friday") === "on",
    saturday: form.get("day_saturday") === "on",
    sunday: form.get("day_sunday") === "on",
  };
}

function captureBookingValues(form: FormData) {
  const days: Record<string, boolean> = {};
  for (const key of WEEKDAY_KEYS) {
    days[key] = form.get(`day_${key}`) === "on";
  }
  return {
    projectPublicId: readFormString(form, "projectPublicId"),
    kind: readFormString(form, "kind"),
    capacityUnit: readFormString(form, "capacityUnit"),
    repeat: readFormString(form, "repeat"),
    startDate: readFormString(form, "startDate"),
    startTime: readFormString(form, "startTime"),
    durationMinutes: readFormString(form, "durationMinutes"),
    timeZone: readFormString(form, "timeZone"),
    daysOfWeek: days as DaysOfWeekValue,
    schedulePublicId: readFormString(form, "schedulePublicId"),
    slotPublicId: readFormString(form, "slotPublicId"),
    enabled: form.get("enabled") !== "false",
  };
}

export const load: PageServerLoad = async ({ url, locals, depends }) => {
  requireAuthenticatedSession(locals);
  depends("app:schedule");

  const now = new Date();
  const rawWeek = url.searchParams.get("week");
  const todayUtc = localDateKey(now, "UTC");
  const weekStart = parseDateKey(rawWeek)
    ? startOfWeekDateKey(rawWeek!.trim())
    : startOfWeekDateKey(todayUtc);

  const rawSlot = url.searchParams.get("slot");
  const selectedSlotId = isValidUuid(rawSlot) ? rawSlot.trim() : null;
  const machineFilter = url.searchParams.get("machine")?.trim() || null;

  try {
    const [projects, workers, schedules, slots, selectedSlot] = await Promise.all([
      listProjectOptions(),
      listWorkerOptions().catch((caught) => {
        console.error("ListWorkers failed on schedule page:", caught);
        return [];
      }),
      listSchedules(),
      listSlotsForWeekAndHorizon(weekStart, now),
      selectedSlotId
        ? getSlotDetail(selectedSlotId).catch((caught) => {
            console.error("GetSlot failed on schedule page:", caught);
            return null;
          })
        : Promise.resolve<SlotDetailView | null>(null),
    ]);

    return {
      pageTitle: "Schedule",
      problem: null as string | null,
      loadedAt: now.toISOString(),
      weekStart,
      machineFilter,
      selectedSlotId,
      selectedSlotMissing: selectedSlotId !== null && selectedSlot === null,
      selectedSlot,
      projects,
      workers,
      schedules,
      slots,
    };
  } catch (caught) {
    console.error("Loading schedule page failed:", caught);
    const { message } = scheduleProblem(caught);
    return {
      pageTitle: "Schedule",
      problem: message,
      loadedAt: now.toISOString(),
      weekStart,
      machineFilter,
      selectedSlotId,
      selectedSlotMissing: false,
      selectedSlot: null as SlotDetailView | null,
      projects: [],
      workers: [],
      schedules: [],
      slots: [],
    };
  }
};

export const actions = {
  book: async ({ request, locals }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const values = captureBookingValues(form);

    if (!isValidUuid(values.projectPublicId)) {
      return fail(400, { action: "book", problem: "Choose a project.", values });
    }
    const kind = parseBatchKind(values.kind);
    if (!kind) {
      return fail(400, { action: "book", problem: "Choose fuzz or mutation.", values });
    }
    const capacityUnit = values.capacityUnit.trim();
    if (!isValidCapacityUnit(capacityUnit)) {
      return fail(400, {
        action: "book",
        problem: "Enter a valid machine name (letters, numbers, ., _, :, -).",
        values,
      });
    }
    const repeat = parseRepeatMode(values.repeat);
    if (!repeat) {
      return fail(400, { action: "book", problem: "Choose how often this slot repeats.", values });
    }
    const startMinute = parseTimeOfDayToMinute(values.startTime);
    if (startMinute === null) {
      return fail(400, {
        action: "book",
        problem: "Enter a valid start time in HH:MM format.",
        values,
      });
    }
    const durationMinutes = parseDurationMinutes(values.durationMinutes);
    if (durationMinutes === null) {
      return fail(400, {
        action: "book",
        problem: "Duration must be between 1 minute and 24 hours.",
        values,
      });
    }
    const timeZone = values.timeZone.trim() || "UTC";
    if (!isValidIanaTimeZone(timeZone)) {
      return fail(400, { action: "book", problem: "Choose a valid IANA time zone.", values });
    }

    const durationSeconds = durationMinutes * 60;
    try {
      if (repeat === "once") {
        const startMs = localDateTimeToUtcMs(values.startDate, startMinute, timeZone);
        if (startMs === null) {
          return fail(400, { action: "book", problem: "Choose a valid start date.", values });
        }
        const startsAt = new Date(startMs);
        const endsAt = new Date(startMs + durationSeconds * 1000);
        if (endsAt.getTime() <= Date.now()) {
          return fail(400, {
            action: "book",
            problem: "This slot window has already ended. Choose a future start time.",
            values,
          });
        }
        const slot = await bookSlot(session.token, {
          projectPublicId: values.projectPublicId.trim(),
          kind,
          capacityUnit,
          startsAt,
          endsAt,
        });
        return {
          action: "book",
          ok: true as const,
          slotPublicId: slot.publicId,
          slotStartsAt: slot.startsAt,
          schedulePublicId: null as string | null,
          summary: `Booked one-off ${slot.projectSlug} ${slot.kind} slot on ${slot.capacityUnit}.`,
        };
      }

      const daysOfWeek = parseDaysOfWeek(form, repeat);
      if (!hasAnyDaySelected(daysOfWeek)) {
        return fail(400, {
          action: "book",
          problem: "Select at least one day of the week.",
          values,
        });
      }
      const { schedule, materializedSlots } = await createSchedule(session.token, {
        projectPublicId: values.projectPublicId.trim(),
        kind,
        capacityUnit,
        daysOfWeek,
        startMinuteOfDay: startMinute,
        timeZone,
        durationSeconds,
        enabled: true,
      });
      return {
        action: "book",
        ok: true as const,
        slotPublicId: materializedSlots[0]?.publicId ?? null,
        slotStartsAt: materializedSlots[0]?.startsAt ?? null,
        schedulePublicId: schedule.publicId,
        summary:
          `Scheduled ${schedule.projectSlug} ${schedule.kind} on ${schedule.capacityUnit} ` +
          `(${materializedSlots.length} upcoming ` +
          `${materializedSlots.length === 1 ? "slot" : "slots"}).`,
      };
    } catch (caught) {
      const { status, message } = scheduleProblem(caught);
      return fail(status, { action: "book", problem: message, values });
    }
  },

  updateSchedule: async ({ request, locals }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const values = captureBookingValues(form);

    if (!isValidUuid(values.schedulePublicId)) {
      return fail(400, { action: "updateSchedule", problem: "Invalid schedule ID.", values });
    }
    const kind = parseBatchKind(values.kind);
    if (!kind) {
      return fail(400, { action: "updateSchedule", problem: "Choose fuzz or mutation.", values });
    }
    const capacityUnit = values.capacityUnit.trim();
    if (!isValidCapacityUnit(capacityUnit)) {
      return fail(400, {
        action: "updateSchedule",
        problem: "Enter a valid machine name.",
        values,
      });
    }
    const repeat = parseRepeatMode(values.repeat);
    if (!repeat || repeat === "once") {
      return fail(400, {
        action: "updateSchedule",
        problem: "Choose every night or specific days.",
        values,
      });
    }
    const daysOfWeek = parseDaysOfWeek(form, repeat);
    if (!hasAnyDaySelected(daysOfWeek)) {
      return fail(400, {
        action: "updateSchedule",
        problem: "Select at least one day of the week.",
        values,
      });
    }
    const startMinute = parseTimeOfDayToMinute(values.startTime);
    if (startMinute === null) {
      return fail(400, {
        action: "updateSchedule",
        problem: "Enter a valid start time in HH:MM format.",
        values,
      });
    }
    const durationMinutes = parseDurationMinutes(values.durationMinutes);
    if (durationMinutes === null) {
      return fail(400, {
        action: "updateSchedule",
        problem: "Duration must be between 1 minute and 24 hours.",
        values,
      });
    }
    const timeZone = values.timeZone.trim() || "UTC";
    if (!isValidIanaTimeZone(timeZone)) {
      return fail(400, {
        action: "updateSchedule",
        problem: "Choose a valid IANA time zone.",
        values,
      });
    }

    try {
      const { schedule, materializedSlots } = await updateSchedule(session.token, {
        publicId: values.schedulePublicId.trim(),
        kind,
        capacityUnit,
        daysOfWeek,
        startMinuteOfDay: startMinute,
        timeZone,
        durationSeconds: durationMinutes * 60,
        enabled: values.enabled,
      });
      return {
        action: "updateSchedule",
        ok: true as const,
        slotPublicId: materializedSlots[0]?.publicId ?? null,
        slotStartsAt: materializedSlots[0]?.startsAt ?? null,
        schedulePublicId: schedule.publicId,
        summary: `Updated schedule for ${schedule.projectSlug} ${schedule.kind}.`,
      };
    } catch (caught) {
      const { status, message } = scheduleProblem(caught);
      return fail(status, { action: "updateSchedule", problem: message, values });
    }
  },

  updateSlot: async ({ request, locals }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const values = captureBookingValues(form);

    if (!isValidUuid(values.slotPublicId)) {
      return fail(400, { action: "updateSlot", problem: "Invalid slot ID.", values });
    }
    const kind = parseBatchKind(values.kind);
    if (!kind) {
      return fail(400, { action: "updateSlot", problem: "Choose fuzz or mutation.", values });
    }
    const capacityUnit = values.capacityUnit.trim();
    if (!isValidCapacityUnit(capacityUnit)) {
      return fail(400, { action: "updateSlot", problem: "Enter a valid machine name.", values });
    }
    const startMinute = parseTimeOfDayToMinute(values.startTime);
    if (startMinute === null) {
      return fail(400, {
        action: "updateSlot",
        problem: "Enter a valid start time in HH:MM format.",
        values,
      });
    }
    const durationMinutes = parseDurationMinutes(values.durationMinutes);
    if (durationMinutes === null) {
      return fail(400, {
        action: "updateSlot",
        problem: "Duration must be between 1 minute and 24 hours.",
        values,
      });
    }
    const timeZone = values.timeZone.trim() || "UTC";
    if (!isValidIanaTimeZone(timeZone)) {
      return fail(400, { action: "updateSlot", problem: "Choose a valid IANA time zone.", values });
    }
    const startMs = localDateTimeToUtcMs(values.startDate, startMinute, timeZone);
    if (startMs === null) {
      return fail(400, { action: "updateSlot", problem: "Choose a valid start date.", values });
    }
    const startsAt = new Date(startMs);
    const endsAt = new Date(startMs + durationMinutes * 60_000);
    if (endsAt.getTime() <= Date.now()) {
      return fail(400, {
        action: "updateSlot",
        problem: "This slot window has already ended. Choose a future start time.",
        values,
      });
    }

    try {
      const slot = await updateSlot(session.token, {
        publicId: values.slotPublicId.trim(),
        kind,
        capacityUnit,
        startsAt,
        endsAt,
      });
      return {
        action: "updateSlot",
        ok: true as const,
        slotPublicId: slot.publicId,
        slotStartsAt: slot.startsAt,
        summary: `Updated slot for ${slot.projectSlug} ${slot.kind}.`,
      };
    } catch (caught) {
      const { status, message } = scheduleProblem(caught);
      return fail(status, { action: "updateSlot", problem: message, values });
    }
  },

  setScheduleEnabled: async ({ request, locals }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const publicId = readFormString(form, "schedulePublicId").trim();
    const rawEnabled = readFormString(form, "enabled").trim();
    if (!isValidUuid(publicId)) {
      return fail(400, { action: "setScheduleEnabled", problem: "Invalid schedule ID." });
    }
    if (rawEnabled !== "true" && rawEnabled !== "false") {
      return fail(400, { action: "setScheduleEnabled", problem: "Invalid schedule switch state." });
    }
    const enabled = rawEnabled === "true";
    try {
      const schedule = await setScheduleEnabled(session.token, publicId, enabled);
      return {
        action: "setScheduleEnabled",
        ok: true as const,
        schedulePublicId: schedule.publicId,
        summary: enabled
          ? `Resumed ${schedule.projectSlug} ${schedule.kind} schedule.`
          : `Paused ${schedule.projectSlug} ${schedule.kind} schedule.`,
      };
    } catch (caught) {
      const { status, message } = scheduleProblem(caught);
      return fail(status, { action: "setScheduleEnabled", problem: message });
    }
  },

  cancelSlot: async ({ request, locals }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const publicId = readFormString(form, "slotPublicId").trim();
    if (!isValidUuid(publicId)) {
      return fail(400, { action: "cancelSlot", problem: "Invalid slot ID." });
    }
    try {
      const slot = await cancelSlot(session.token, publicId);
      return {
        action: "cancelSlot",
        ok: true as const,
        slotPublicId: slot.publicId,
        summary: `Cancelled ${slot.projectSlug} ${slot.kind} slot.`,
      };
    } catch (caught) {
      const { status, message } = scheduleProblem(caught);
      return fail(status, { action: "cancelSlot", problem: message });
    }
  },

  startSlotNow: async ({ request, locals }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const publicId = readFormString(form, "slotPublicId").trim();
    if (!isValidUuid(publicId)) {
      return fail(400, { action: "startSlotNow", problem: "Invalid slot ID." });
    }
    try {
      const result = await startSlotNow(session.token, publicId);
      return {
        action: "startSlotNow",
        ok: true as const,
        slotPublicId: result.slot.publicId,
        runId: result.run.id,
        summary:
          `Started ${result.slot.projectSlug} ${result.slot.kind} slot now ` +
          `(${result.jobs.length} ${result.jobs.length === 1 ? "job" : "jobs"}).`,
      };
    } catch (caught) {
      const { status, message } = scheduleProblem(caught);
      return fail(status, { action: "startSlotNow", problem: message });
    }
  },
} satisfies Actions;
