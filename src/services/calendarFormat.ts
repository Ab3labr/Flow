import type {
  CalendarEventView,
  CalendarRuntimeError,
  CalendarSnapshot,
  MeetingProvider,
} from "./types.ts";

type ClockParts = {
  clock: string;
  meridiem: string;
};

const providerLabels: Record<MeetingProvider, string> = {
  googleMeet: "Google Meet",
  zoom: "Zoom",
  teams: "Teams",
  webex: "Webex",
};

const providerMarks: Record<MeetingProvider, string> = {
  googleMeet: "G",
  zoom: "Z",
  teams: "T",
  webex: "W",
};

function asDate(value: Date | number): Date {
  return value instanceof Date ? value : new Date(value);
}

function clockParts(ms: number, hour12: boolean, timeZone?: string): ClockParts {
  const parts = new Intl.DateTimeFormat("en-US", {
    hour: "numeric",
    minute: "2-digit",
    hour12,
    timeZone,
  }).formatToParts(new Date(ms));
  const hour = parts.find((part) => part.type === "hour")?.value ?? "";
  const minute = parts.find((part) => part.type === "minute")?.value ?? "";
  return {
    clock: `${hour}:${minute}`,
    meridiem: parts.find((part) => part.type === "dayPeriod")?.value ?? "",
  };
}

function dateKey(value: Date | number, timeZone?: string): string {
  const parts = new Intl.DateTimeFormat("en-US", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    timeZone,
  }).formatToParts(asDate(value));
  const part = (type: Intl.DateTimeFormatPartTypes) =>
    parts.find((item) => item.type === type)?.value ?? "";
  return `${part("year")}-${part("month")}-${part("day")}`;
}

/** Design date label, e.g. `WED, 4 NOV`. */
export function formatEventDate(now: Date | number, timeZone?: string): string {
  const parts = new Intl.DateTimeFormat("en-GB", {
    weekday: "short",
    day: "numeric",
    month: "short",
    timeZone,
  }).formatToParts(asDate(now));
  const part = (type: Intl.DateTimeFormatPartTypes) =>
    parts.find((item) => item.type === type)?.value ?? "";
  return `${part("weekday")}, ${part("day")} ${part("month")}`.toUpperCase();
}

/** Uses the Rust all-day label verbatim and derives timed labels from instants. */
export function formatEventTime(
  event: Pick<CalendarEventView, "startsAt" | "endsAt" | "allDay" | "time">,
  options: { hour12?: boolean; timeZone?: string } = {},
): string {
  if (event.allDay) return event.time || "All day";
  const hour12 = options.hour12 ?? false;
  const start = clockParts(event.startsAt, hour12, options.timeZone);
  const end = clockParts(event.endsAt, hour12, options.timeZone);
  if (!hour12) return `${start.clock} - ${end.clock}`;
  if (start.meridiem === end.meridiem) {
    return `${start.clock} – ${end.clock} ${end.meridiem}`.trim();
  }
  return `${start.clock} ${start.meridiem} – ${end.clock} ${end.meridiem}`.trim();
}

export function formatMeetingProvider(provider: MeetingProvider | null): string | null {
  return provider ? providerLabels[provider] : null;
}

export function meetingMark(provider: MeetingProvider | null): string | null {
  return provider ? providerMarks[provider] : null;
}

/** The Join control is shown only for HTTPS links; Rust still enforces the boundary. */
export function hasJoinableMeeting(event: Pick<CalendarEventView, "meetingUrl">): boolean {
  if (!event.meetingUrl) return false;
  try {
    return new URL(event.meetingUrl).protocol === "https:";
  } catch {
    return false;
  }
}

/** Deliberately excludes Rust's message, which may contain local paths. */
export function storageErrorCopy(error: CalendarRuntimeError): string {
  return `Calendar error: ${error.code} (${error.fileName})`;
}

/** The first file-scoped storage error, or null when the snapshot is healthy. */
export function calendarSnapshotError(
  snapshot: Pick<CalendarSnapshot, "storageErrors"> | null,
): string | null {
  const first = snapshot?.storageErrors[0];
  return first ? storageErrorCopy(first) : null;
}

/** Filters by the user's local calendar day without reordering snapshot events. */
export function eventsForToday(
  events: CalendarEventView[],
  now: Date | number = Date.now(),
  timeZone?: string,
): CalendarEventView[] {
  const today = dateKey(now, timeZone);
  return events.filter((event) => dateKey(event.startsAt, timeZone) === today);
}

/** UTC midnight ordinal for a local calendar day, so DST never shifts the diff. */
function dayOrdinal(value: Date | number, timeZone?: string): number {
  const [year, month, day] = dateKey(value, timeZone).split("-").map(Number);
  return Date.UTC(year, month - 1, day);
}

/**
 * Events that have not ended yet, in chronological order. This is the Home
 * Events period: everything from now onward, not just today.
 */
export function upcomingEvents(
  events: CalendarEventView[],
  now: Date | number = Date.now(),
): CalendarEventView[] {
  const nowMs = asDate(now).getTime();
  return events
    .filter((event) => event.endsAt > nowMs)
    .sort(
      (left, right) =>
        left.startsAt - right.startsAt ||
        Number(right.allDay) - Number(left.allDay) ||
        left.title.localeCompare(right.title),
    );
}

/** True when both instants fall on the same local calendar day. */
export function sameLocalDay(
  left: Date | number,
  right: Date | number,
  timeZone?: string,
): boolean {
  return dayOrdinal(left, timeZone) === dayOrdinal(right, timeZone);
}

/**
 * Short heading for the next event: TODAY, TOMORROW, or the design date label
 * (`WED, 11 DEC`) so a future event never masquerades as today's.
 */
export function eventDateHeading(
  event: Pick<CalendarEventView, "startsAt"> | null,
  now: Date | number = Date.now(),
  timeZone?: string,
): string {
  const target = event ? event.startsAt : now;
  const days = Math.round(
    (dayOrdinal(target, timeZone) - dayOrdinal(now, timeZone)) / 86_400_000,
  );
  if (days === 0) return "TODAY";
  if (days === 1) return "TOMORROW";
  if (days === -1) return "YESTERDAY";
  return formatEventDate(target, timeZone);
}
