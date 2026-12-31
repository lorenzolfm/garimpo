import { isValidProjectSlug } from "$lib/fuzz";
import {
  MUTATION_SHARD_COUNT_MAX,
  MUTATION_SHARD_COUNT_MIN,
  SCHEDULE_DURATION_SECONDS_MAX,
  SCHEDULE_DURATION_SECONDS_MIN,
  WEEKDAY_KEYS,
  everyNightDays,
  hasAnyDaySelected,
  isValidCapacityUnit,
  isValidIanaTimeZone,
  isValidMutationShardCount,
  isValidUuid,
  localDateKey,
  localDateTimeToUtcMs,
  parseDateKey,
  parseScheduleQueryPrefill,
  parseTimeOfDayToMinute,
  startOfWeekDateKey,
  type BatchKindName,
  type CiScheduleRunsView,
  type CiScheduleView,
  type DaysOfWeekValue,
  type IdleRunView,
  type RepeatMode,
  type ScheduleQueryPrefill,
  type SlotView,
  type ScheduleView,
  type SelectedSlotState,
} from "$lib/schedule";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  bookSlot,
  cancelSlot,
  createSchedule,
  getSlotDetail,
  listCiScheduleRunsForWeek,
  listCiSchedules,
  listProjectOptions,
  listRecentIdleRuns,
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

const INVALID_MACHINE_MESSAGE =
  "Machine name must use lowercase letters, digits, '-', or '_', and start and end with a " +
  "letter or digit.";

function bookingIdentity({ capacityUnit, projectSlug, kind }: SlotView | ScheduleView) {
  return { capacityUnit, projectSlug, kind };
}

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

function parseEnabledSwitch(raw: string): boolean | null {
  const trimmed = raw.trim();
  if (trimmed === "true") {
    return true;
  }
  if (trimmed === "false") {
    return false;
  }
  return null;
}

function parseMutationShardCount(raw: string): number | null {
  const trimmed = raw.trim();
  if (!/^[1-9][0-9]?$/.test(trimmed)) {
    return null;
  }
  const value = Number(trimmed);
  return isValidMutationShardCount(value) ? value : null;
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
  const rawEnabled = readFormString(form, "enabled").trim();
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
    enabled: rawEnabled !== "false",
    shardCount: readFormString(form, "shardCount"),
  };
}

type CapturedBookingValues = ReturnType<typeof captureBookingValues>;

type CommonBookingParseResult =
  | {
      ok: true;
      kind: BatchKindName;
      capacityUnit: string;
      startMinute: number;
      durationMinutes: number;
      timeZone: string;
    }
  | { ok: false; problem: string };

function parseCommonBookingFields(values: CapturedBookingValues): CommonBookingParseResult {
  const kind = parseBatchKind(values.kind);
  if (!kind) {
    return { ok: false, problem: "Choose fuzz or mutation." };
  }
  const capacityUnit = values.capacityUnit.trim();
  if (!isValidCapacityUnit(capacityUnit)) {
    return { ok: false, problem: INVALID_MACHINE_MESSAGE };
  }
  const startMinute = parseTimeOfDayToMinute(values.startTime);
  if (startMinute === null) {
    return { ok: false, problem: "Enter a valid start time in HH:MM format." };
  }
  const durationMinutes = parseDurationMinutes(values.durationMinutes);
  if (durationMinutes === null) {
    return { ok: false, problem: "Duration must be between 1 minute and 24 hours." };
  }
  const timeZone = values.timeZone.trim();
  if (!isValidIanaTimeZone(timeZone)) {
    return { ok: false, problem: "Choose a valid IANA time zone." };
  }
  return { ok: true, kind, capacityUnit, startMinute, durationMinutes, timeZone };
}

async function loadSelectedSlotState(selectedSlotId: string | null): Promise<SelectedSlotState> {
  if (selectedSlotId === null) {
    return { kind: "none" };
  }
  try {
    const detail = await getSlotDetail(selectedSlotId);
    if (detail === null) {
      return { kind: "missing" };
    }
    return { kind: "loaded", detail };
  } catch (caught) {
    console.error("GetSlot failed on schedule page:", caught);
    const { message } = scheduleProblem(caught);
    return { kind: "error", message };
  }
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
  const rawMachine = url.searchParams.get("machine")?.trim() ?? "";
  const machineFilter = isValidCapacityUnit(rawMachine) ? rawMachine : null;
  const rawProject = url.searchParams.get("project")?.trim().toLowerCase() ?? "";
  const rawKind = url.searchParams.get("kind")?.trim().toLowerCase() ?? "";
  const kindFilter = parseBatchKind(rawKind);

  try {
    let ciSchedulesProblem: string | null = null;
    let ciScheduleRunsProblem: string | null = null;
    let idleRunsProblem: string | null = null;
    const [
      projects,
      workers,
      schedules,
      ciSchedules,
      ciScheduleRuns,
      slots,
      idleRuns,
      selectedSlotState,
    ] = await Promise.all([
      listProjectOptions(),
      listWorkerOptions().catch((caught) => {
        console.error("ListWorkers failed on schedule page:", caught);
        return [];
      }),
      listSchedules(),
      listCiSchedules().catch((caught): CiScheduleView[] => {
        console.error("ListCiSchedules failed on schedule page:", caught);
        ciSchedulesProblem = scheduleProblem(caught).message;
        return [];
      }),
      listCiScheduleRunsForWeek(weekStart).catch((caught): CiScheduleRunsView[] => {
        console.error("ListCiScheduleRuns failed on schedule page:", caught);
        ciScheduleRunsProblem = scheduleProblem(caught).message;
        return [];
      }),
      listSlotsForWeekAndHorizon(weekStart, now),
      listRecentIdleRuns().catch((caught): IdleRunView[] => {
        console.error("ListRuns(idle) failed on schedule page:", caught);
        idleRunsProblem = scheduleProblem(caught).message;
        return [];
      }),
      loadSelectedSlotState(selectedSlotId),
    ]);

    let projectFilter = isValidProjectSlug(rawProject) ? rawProject : null;
    if (isValidUuid(rawProject)) {
      const knownSlug =
        projects.some((project) => project.slug === rawProject) ||
        schedules.some((schedule) => schedule.projectSlug === rawProject) ||
        ciSchedules.some((schedule) => schedule.projectSlug === rawProject) ||
        ciScheduleRuns.some((schedule) => schedule.projectSlug === rawProject) ||
        slots.some((slot) => slot.projectSlug === rawProject);
      if (!knownSlug) {
        projectFilter =
          projects.find((project) => project.publicId.toLowerCase() === rawProject)?.slug ??
          schedules.find((schedule) => schedule.projectPublicId.toLowerCase() === rawProject)
            ?.projectSlug ??
          ciSchedules.find((schedule) => schedule.projectPublicId.toLowerCase() === rawProject)
            ?.projectSlug ??
          ciScheduleRuns.find((schedule) => schedule.projectPublicId.toLowerCase() === rawProject)
            ?.projectSlug ??
          slots.find((slot) => slot.projectPublicId.toLowerCase() === rawProject)?.projectSlug ??
          null;
      }
    }

    const queryPrefill = parseScheduleQueryPrefill(url.searchParams, projects);

    return {
      problem: null as string | null,
      ciSchedulesProblem,
      ciScheduleRunsProblem,
      idleRunsProblem,
      loadedAt: now.toISOString(),
      weekStart,
      machineFilter,
      projectFilter,
      kindFilter,
      selectedSlotId,
      selectedSlotState,
      queryPrefill,
      projects,
      workers,
      schedules,
      ciSchedules,
      ciScheduleRuns,
      slots,
      idleRuns,
    };
  } catch (caught) {
    console.error("Loading schedule page failed:", caught);
    const { message } = scheduleProblem(caught);
    const emptyPrefill: ScheduleQueryPrefill = { openBooking: false };
    const fallbackProjectFilter =
      rawProject.length > 0 && !isValidUuid(rawProject) && isValidProjectSlug(rawProject)
        ? rawProject
        : null;
    return {
      problem: message,
      ciSchedulesProblem: message,
      ciScheduleRunsProblem: null as string | null,
      idleRunsProblem: null as string | null,
      loadedAt: now.toISOString(),
      weekStart,
      machineFilter,
      projectFilter: fallbackProjectFilter,
      kindFilter,
      selectedSlotId,
      selectedSlotState: { kind: "none" } as SelectedSlotState,
      queryPrefill: emptyPrefill,
      projects: [],
      workers: [],
      schedules: [],
      ciSchedules: [] as CiScheduleView[],
      ciScheduleRuns: [] as CiScheduleRunsView[],
      slots: [],
      idleRuns: [] as IdleRunView[],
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
    const repeat = parseRepeatMode(values.repeat);
    if (!repeat) {
      return fail(400, { action: "book", problem: "Choose how often this slot repeats.", values });
    }
    const common = parseCommonBookingFields(values);
    if (!common.ok) {
      return fail(400, { action: "book", problem: common.problem, values });
    }

    const durationSeconds = common.durationMinutes * 60;
    try {
      if (repeat === "once") {
        const startMs = localDateTimeToUtcMs(values.startDate, common.startMinute, common.timeZone);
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
          kind: common.kind,
          capacityUnit: common.capacityUnit,
          startsAt,
          endsAt,
        });
        return {
          action: "book",
          ok: true as const,
          slotPublicId: slot.publicId,
          slotStartsAt: slot.startsAt,
          booking: bookingIdentity(slot),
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
      let shardCount: number | null = null;
      if (common.kind === "mutation") {
        shardCount = parseMutationShardCount(values.shardCount);
        if (shardCount === null) {
          return fail(400, {
            action: "book",
            problem:
              `Shard count must be a whole number between ` +
              `${MUTATION_SHARD_COUNT_MIN} and ${MUTATION_SHARD_COUNT_MAX}.`,
            values,
          });
        }
      }
      const { schedule, materializedSlots } = await createSchedule(session.token, {
        projectPublicId: values.projectPublicId.trim(),
        kind: common.kind,
        capacityUnit: common.capacityUnit,
        daysOfWeek,
        startMinuteOfDay: common.startMinute,
        timeZone: common.timeZone,
        durationSeconds,
        enabled: true,
        shardCount,
      });
      return {
        action: "book",
        ok: true as const,
        slotPublicId: materializedSlots[0]?.publicId ?? null,
        slotStartsAt: materializedSlots[0]?.startsAt ?? null,
        booking: bookingIdentity(schedule),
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
    const enabled = parseEnabledSwitch(readFormString(form, "enabled"));
    if (enabled === null) {
      return fail(400, {
        action: "updateSchedule",
        problem: "Invalid schedule switch state.",
        values,
      });
    }
    const common = parseCommonBookingFields(values);
    if (!common.ok) {
      return fail(400, { action: "updateSchedule", problem: common.problem, values });
    }
    let shardCount: number | null = null;
    if (common.kind === "mutation") {
      shardCount = parseMutationShardCount(values.shardCount);
      if (shardCount === null) {
        return fail(400, {
          action: "updateSchedule",
          problem:
            `Shard count must be a whole number between ` +
            `${MUTATION_SHARD_COUNT_MIN} and ${MUTATION_SHARD_COUNT_MAX}.`,
          values,
        });
      }
    }

    try {
      const { schedule, materializedSlots } = await updateSchedule(session.token, {
        publicId: values.schedulePublicId.trim(),
        kind: common.kind,
        capacityUnit: common.capacityUnit,
        daysOfWeek,
        startMinuteOfDay: common.startMinute,
        timeZone: common.timeZone,
        durationSeconds: common.durationMinutes * 60,
        enabled,
        shardCount,
      });
      return {
        action: "updateSchedule",
        ok: true as const,
        slotPublicId: materializedSlots[0]?.publicId ?? null,
        slotStartsAt: materializedSlots[0]?.startsAt ?? null,
        booking: bookingIdentity(schedule),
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
    const common = parseCommonBookingFields(values);
    if (!common.ok) {
      return fail(400, { action: "updateSlot", problem: common.problem, values });
    }
    const startMs = localDateTimeToUtcMs(values.startDate, common.startMinute, common.timeZone);
    if (startMs === null) {
      return fail(400, { action: "updateSlot", problem: "Choose a valid start date.", values });
    }
    const startsAt = new Date(startMs);
    const endsAt = new Date(startMs + common.durationMinutes * 60_000);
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
        kind: common.kind,
        capacityUnit: common.capacityUnit,
        startsAt,
        endsAt,
      });
      return {
        action: "updateSlot",
        ok: true as const,
        slotPublicId: slot.publicId,
        slotStartsAt: slot.startsAt,
        booking: bookingIdentity(slot),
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
    const enabled = parseEnabledSwitch(readFormString(form, "enabled"));
    if (!isValidUuid(publicId)) {
      return fail(400, { action: "setScheduleEnabled", problem: "Invalid schedule ID." });
    }
    if (enabled === null) {
      return fail(400, { action: "setScheduleEnabled", problem: "Invalid schedule switch state." });
    }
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
