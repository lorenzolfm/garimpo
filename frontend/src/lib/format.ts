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

export function formatTimestamp(iso: string, zone: string, style: "full" | "log" = "full"): string {
  const date = new Date(iso);
  if (!Number.isFinite(date.getTime())) return "—";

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
  const { year, month, day, hour, minute, second, timeZoneName } = Object.fromEntries(
    formatter.formatToParts(date).map(({ type, value }) => [type, value]),
  );
  const suffix = zone === "UTC" ? "UTC" : timeZoneName;
  const clock = `${hour}:${minute}:${second}`;
  if (style === "log") {
    return `${clock}.${date.getMilliseconds().toString().padStart(3, "0")} ${suffix}`;
  }
  return `${year}-${month}-${day} ${clock} ${suffix}`;
}

export function utcTitle(iso: string): string {
  return new Date(iso)
    .toISOString()
    .replace("T", " ")
    .replace(/(?:\.000)?Z$/, " UTC");
}

export function shortId(id: string): string {
  if (id.length <= 16) {
    return id;
  }
  return `${id.slice(0, 8)}…${id.slice(-6)}`;
}
