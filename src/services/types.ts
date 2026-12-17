export type Track = {
  id: string;
  title: string;
  artist: string;
  source: string;
  duration: number;
  colors: [string, string, string];
  /** Real SMTC fields (absent on mock tracks). */
  artDataUrl?: string | null;
  playing?: boolean;
  playbackRate?: number;
  positionMs?: number;
  durationMs?: number | null;
  capturedAtMs?: number;
  /** Compact-bar gate from Rust; the full panel still shows any media. */
  isMusicApp: boolean;
  /** SMTC source is a browser; compact bar needs the browser-media setting. */
  isBrowser: boolean;
  albumTitle: string | null;
};

export type TimerStatus = "idle" | "running" | "paused" | "done";

/**
 * Rust `timer-state` payload. Times are milliseconds; `endsAtMs` exists only
 * while running so the frontend can count down locally.
 */
export type TimerSnapshot = {
  state: TimerStatus;
  durationMs: number;
  totalMs: number;
  remainingMs: number;
  capturedAtMs: number;
  endsAtMs?: number;
  /** Last non-preset duration that was started, if any. */
  lastCustomMs: number | null;
};

export type PowerTransition = "plugged" | "unplugged" | "none";

/** Rust `power-state` payload. `percent: null` when Windows reports 255. */
export type PowerState = {
  pluggedIn: boolean;
  charging: boolean;
  percent: number | null;
  transition: PowerTransition;
};

/** Rust `privacy-state` payload: local HKCU usage-timestamp starts only. */
export type PrivacyState = {
  kinds: ("microphone" | "camera")[];
  app: string;
};

export type CalendarEvent = {
  id: string;
  accountId: string;
  title: string;
  detail: string;
  time: string;
  color: string;
  startsAt: number;
  location?: string;
  description?: string;
  live?: boolean;
};

export type CalendarProvider = "google" | "outlook" | "icloud" | "ics";

export type CalendarAccount = {
  id: string;
  provider: CalendarProvider;
  name: string;
  email: string;
  color: string;
  visible: boolean;
  status: "synced" | "error";
};

/**
 * Canonical provider kinds (`ProviderKind` in Rust). Kept separate from the
 * mock-only `CalendarProvider` until the calendar UI is rewired.
 */
export type CalendarProviderKind = "local" | "ics" | "google" | "outlook";

/** Runtime-only sync status (`SyncStatus` in Rust). Never persisted. */
export type CalendarSyncStatus =
  | "connecting"
  | "syncing"
  | "synced"
  | "error"
  | "needsAuth";

export type CalendarEventStatus = "confirmed" | "tentative" | "cancelled";

export type CalendarTransparency = "opaque" | "transparent";

export type CalendarEventVisibility = "public" | "private" | "confidential";

export type MeetingProvider = "googleMeet" | "zoom" | "teams" | "webex";

export type OriginalDateTimeKind =
  | "utc"
  | "namedTz"
  | "floating"
  | "dateOnly";

export type OriginalDateTime = {
  raw: string;
  kind: OriginalDateTimeKind;
  timezone: string | null;
  offsetMinutes: number | null;
};

export type EventMoment = {
  instantMs: number;
  original: OriginalDateTime;
};

/** serde tag `kind`; all-day dates are ISO `YYYY-MM-DD` strings. */
export type EventTiming =
  | { kind: "timed"; start: EventMoment; end: EventMoment }
  | {
      kind: "allDay";
      startDate: string;
      endDateExclusive: string;
      calendarTimezone: string | null;
    };

export type RecurrenceIdentity = {
  seriesId: string | null;
  recurrenceId: OriginalDateTime | null;
  isException: boolean;
  sequence: number | null;
  rrule: string | null;
  rdates: string[];
  exdates: string[];
};

export type RecurrenceView = {
  seriesId: string | null;
  recurrenceId: string | null;
  isException: boolean;
};

export type MeetingInfo = {
  url: string;
  provider: MeetingProvider;
};

/** Persisted account metadata (`CalendarAccountMeta` in Rust). */
export type CalendarAccountMeta = {
  id: string;
  provider: CalendarProviderKind;
  name: string;
  email: string | null;
  color: string;
  visible: boolean;
  calendarVisibility: Record<string, boolean>;
  calendarNames: Record<string, string>;
  sourceRef: string | null;
};

export type CalendarRuntimeInfo = {
  id: string;
  name: string;
  color: string;
  visible: boolean;
};

/** Runtime-only account state (`CalendarAccountState` in Rust). */
export type CalendarAccountState = {
  id: string;
  status: CalendarSyncStatus;
  lastSyncedAt: number | null;
  error: string | null;
  calendars: CalendarRuntimeInfo[];
};

/**
 * Canonical event as stored in `calendar/local.json` or `calendar/cache.json`.
 * Display-only fields (`time`, `detail`, `live`, `isEditable`) are never
 * persisted.
 */
export type StoredCalendarEvent = {
  id: string;
  accountId: string;
  calendarId: string;
  provider: CalendarProviderKind;
  sourceId: string;
  title: string;
  description: string | null;
  location: string | null;
  url: string | null;
  status: CalendarEventStatus;
  transparency: CalendarTransparency;
  visibility: CalendarEventVisibility;
  timing: EventTiming;
  recurrence: RecurrenceIdentity;
  meeting: MeetingInfo | null;
  sourceUpdatedAt: number | null;
};

/** Derived display event (`CalendarEventView` in Rust). Never persisted. */
export type CalendarEventView = {
  id: string;
  accountId: string;
  calendarId: string;
  title: string;
  detail: string;
  time: string;
  startsAt: number;
  endsAt: number;
  allDay: boolean;
  timezone: string | null;
  color: string;
  location: string | null;
  meetingUrl: string | null;
  meetingProvider: MeetingProvider | null;
  status: CalendarEventStatus;
  live: boolean;
  isEditable: boolean;
  recurrence: RecurrenceView;
};

/** File-scoped storage corruption (`CalendarRuntimeError` in Rust). */
export type CalendarRuntimeError = {
  code: string;
  message: string;
  fileName: string;
  quarantineFileName: string | null;
};

/** Snapshot DTO matching Rust. Rust does not include a version or timestamp. */
export type CalendarSnapshot = {
  accounts: CalendarAccountState[];
  events: CalendarEventView[];
  nextEvent: CalendarEventView | null;
  storageErrors: CalendarRuntimeError[];
};

/** Rust `LocalEventDraft` for local create/update commands. */
export type LocalEventDraft = {
  title: string;
  startMs: number;
  endMs: number;
  allDay?: boolean;
  description?: string | null;
  location?: string | null;
};

/** Rust `ReminderCandidate`; `null` clears the compact-bar reminder. */
export type CalendarReminder = {
  eventId: string;
  title: string;
  startsAt: number;
  activityId: string;
};

/** React-facing calendar contract shared by mock and Tauri implementations. */
export type CalendarService = {
  getState(): Promise<CalendarSnapshot>;
  subscribe(listener: (snapshot: CalendarSnapshot) => void): () => void;
  subscribeReminder(listener: (reminder: CalendarReminder | null) => void): () => void;
  refresh(): Promise<void>;
  addEvent(draft: LocalEventDraft): Promise<void>;
  updateEvent(id: string, draft: LocalEventDraft): Promise<void>;
  deleteEvent(id: string): Promise<void>;
  setAccountVisible(id: string, visible: boolean): Promise<void>;
  setCalendarVisible(accountId: string, calendarId: string, visible: boolean): Promise<void>;
  importLocalIcs(): Promise<void>;
  removeLocalImport(calendarId: string): Promise<void>;
  join(url: string): Promise<void>;
};

export type Note = {
  id: string;
  title: string;
  body: string;
  updatedAt: number;
};

export type OverlayPosition = "topLeft" | "topRight" | "topCenter" | "bottomLeft" | "bottomRight";

export type FpsStatus =
  | "disabled" | "unavailable" | "starting" | "running"
  | "noFrames" | "permissionRequired" | "notInstalled";

export type PerformanceMetrics = {
  cpuPercent: number | null;
  cpuTempC: number | null;
  gpuPercent: number | null;
  gpuTempC: number | null;
  ramPercent: number | null;
  ramUsedBytes: number | null;
  ramTotalBytes: number | null;
  netDownBytesPerSec: number | null;
  netUpBytesPerSec: number | null;
  gatewayLatencyMs: number | null;
  fps: number | null;
  fpsStatus: FpsStatus;
  capturedAtMs: number;
};

export type PerformanceSnapshot = {
  visible: boolean;
  position: OverlayPosition;
  metrics: PerformanceMetrics | null;
};

export type HomeMiniBoxId = "calendar" | "events" | "weather" | "battery";

/** A place the person explicitly selected from the Open-Meteo geocoder. */
export type WeatherLocation = {
  name: string;
  latitude: number;
  longitude: number;
  timezone: string;
  country: string | null;
  admin1: string | null;
};

/** One hourly forecast entry, already mapped to a readable summary in Rust. */
export type WeatherHour = {
  time: string;
  temperature: number | null;
  weatherCode: number | null;
  summary: string;
  isDay: boolean;
  precipitationProbability: number | null;
};

/** Rust `WeatherSnapshot`; attribution is always the Open-Meteo credit. */
export type WeatherSnapshot = {
  locationName: string;
  temperature: number | null;
  apparentTemperature: number | null;
  weatherCode: number | null;
  summary: string;
  isDay: boolean;
  hourly: WeatherHour[];
  fetchedAtMs: number;
  attribution: string;
};

export type WeatherService = {
  search(query: string): Promise<WeatherLocation[]>;
  get(force?: boolean): Promise<WeatherSnapshot>;
  openAttribution(): Promise<void>;
};

export type NotchSettings = {
  topEdge: boolean;
  altAlt: boolean;
  hideInFullscreen: boolean;
  launchAtStartup: boolean;
  upcomingEvent: boolean;
  noCalendars: boolean;
  compactBar: boolean;
  compactMusic: boolean;
  compactTimer: boolean;
  compactRecording: boolean;
  compactCharging: boolean;
  compactPrivacy: boolean;
  /** Show browser-owned SMTC sessions (e.g. YouTube) in the compact bar. */
  compactBrowserMedia: boolean;
  shortcut: string;
  hotkeysEnabled: boolean;
  hotkeyNotes: string;
  hotkeyNext: string;
  hotkeyPrev: string;
  /** Minutes before Notes opens a fresh draft; 0 = never. */
  notesNewAfterMinutes: number;
  /** Last note shown, used to reopen it after a restart. */
  notesLastId: string | null;
  /** Last edit timestamp for `notesLastId`. */
  notesLastEditedMs: number;
  performanceBar: boolean;
  performanceGameDetection: boolean;
  performanceCreativeDetection: boolean;
  performanceFps: boolean;
  performancePosition: OverlayPosition;
  /** Default Home mini-box on startup. */
  homeMiniBox?: HomeMiniBoxId;
  /** Opt-in Open-Meteo weather; off for every existing install. */
  weatherEnabled: boolean;
  /** Place chosen from geocoding search; null until the person picks one. */
  weatherLocation: WeatherLocation | null;
};

export const DEFAULT_NOTCH_SETTINGS: NotchSettings = {
  topEdge: true,
  altAlt: true,
  hideInFullscreen: true,
  launchAtStartup: true,
  upcomingEvent: true,
  noCalendars: false,
  compactBar: true,
  compactMusic: true,
  compactTimer: true,
  compactRecording: true,
  compactCharging: true,
  compactPrivacy: true,
  compactBrowserMedia: false,
  shortcut: "Alt Alt",
  hotkeysEnabled: true,
  hotkeyNotes: "Alt+N",
  hotkeyNext: "Alt+C",
  hotkeyPrev: "Alt+Z",
  notesNewAfterMinutes: 720,
  notesLastId: null,
  notesLastEditedMs: 0,
  performanceBar: false,
  performanceGameDetection: false,
  performanceCreativeDetection: false,
  performanceFps: false,
  performancePosition: "topRight",
  homeMiniBox: "calendar",
  weatherEnabled: false,
  weatherLocation: null,
};
