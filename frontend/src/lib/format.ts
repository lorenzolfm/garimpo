export function formatDuration(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds) || seconds < 0) {
    return "—";
  }
  const whole = Math.round(seconds);
  if (whole < 60) {
    return `${whole}s`;
  }
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor((whole % 3600) / 60);
  const remSeconds = whole % 60;
  const parts: string[] = [];
  if (hours > 0) {
    parts.push(`${hours}h`);
  }
  if (minutes > 0) {
    parts.push(`${minutes}m`);
  }
  if (remSeconds > 0) {
    parts.push(`${remSeconds}s`);
  }
  return parts.join(" ");
}

const formatters = new Map<string, Intl.DateTimeFormat>();

function getTimestampFormatter(zone: string): Intl.DateTimeFormat {
  let formatter = formatters.get(zone);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat("en-US", {
      timeZone: zone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hourCycle: "h23",
      timeZoneName: "shortOffset",
    });
    formatters.set(zone, formatter);
  }
  return formatter;
}

export function formatTimeZoneSuffix(iso: string, zone: string): string {
  if (zone === "UTC") {
    return "UTC";
  }
  const date = new Date(iso);
  if (!Number.isFinite(date.getTime())) {
    return zone;
  }
  const parts = getTimestampFormatter(zone).formatToParts(date);
  return parts.find(({ type }) => type === "timeZoneName")?.value ?? zone;
}

export interface TimestampParts {
  readonly year: string;
  readonly month: string;
  readonly day: string;
  readonly hour: string;
  readonly minute: string;
  readonly second: string;
  readonly millisecond: string;
  readonly suffix: string;
}

export function formatTimestampParts(iso: string, zone: string): TimestampParts | null {
  const date = new Date(iso);
  if (!Number.isFinite(date.getTime())) {
    return null;
  }
  const formatter = getTimestampFormatter(zone);
  const { year, month, day, hour, minute, second, timeZoneName } = Object.fromEntries(
    formatter.formatToParts(date).map(({ type, value }) => [type, value]),
  );
  return {
    year,
    month,
    day,
    hour,
    minute,
    second,
    millisecond: date.getMilliseconds().toString().padStart(3, "0"),
    suffix: zone === "UTC" ? "UTC" : timeZoneName,
  };
}

export function formatTimestamp(
  iso: string,
  zone: string,
  style: "full" | "log" | "clock" = "full",
): string {
  const parts = formatTimestampParts(iso, zone);
  if (parts === null) {
    return "—";
  }
  const clock = `${parts.hour}:${parts.minute}:${parts.second}`;
  if (style === "clock") {
    return clock;
  }
  if (style === "log") {
    return `${clock}.${parts.millisecond} ${parts.suffix}`;
  }
  return `${parts.year}-${parts.month}-${parts.day} ${clock} ${parts.suffix}`;
}

export const EXACT_ZONE = "America/Sao_Paulo";

export function exactTime(iso: string): string {
  return formatTimestamp(iso, EXACT_ZONE);
}

export function utcTitle(iso: string): string {
  return new Date(iso)
    .toISOString()
    .replace("T", " ")
    .replace(/(?:\.000)?Z$/, " UTC");
}

export function utcFullTitle(iso: string): string {
  const date = new Date(iso);
  if (!Number.isFinite(date.getTime())) {
    return "—";
  }
  return date.toISOString().replace("T", " ").replace(/Z$/, " UTC");
}

export function shortId(id: string): string {
  if (id.length <= 16) {
    return id;
  }
  return `${id.slice(0, 8)}…${id.slice(-6)}`;
}
