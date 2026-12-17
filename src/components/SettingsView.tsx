import { Plus } from "lucide-react";
import { motion } from "motion/react";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import {
  noteService,
  weatherService,
  type CalendarProvider,
  type CalendarSnapshot,
  type NotchSettings,
  type WeatherLocation,
} from "../services";
import { isMockMode } from "../services/env";
import {
  formatPressedKey,
  shortcutConflictsWithHotkeys,
  validateHotkeys,
  type ShortcutField,
} from "../services/shortcuts";
import type { HotkeyFailures } from "../services/uiService";
import type { HomeMiniBoxId, OverlayPosition } from "../services/types";
import { normalizeHomeMiniBox } from "./home/miniBoxSelection";
import { WEATHER_DISCLOSURE } from "./home/weatherState";
import { CalendarAccountRow, CalendarConnectSheet } from "./CalendarConnect";

const HOME_MINI_BOX_CHOICES: { id: HomeMiniBoxId; label: string }[] = [
  { id: "calendar", label: "Calendar" },
  { id: "events", label: "Events" },
  { id: "weather", label: "Weather" },
  { id: "battery", label: "Battery" },
];

export type { NotchSettings };

const REMOVAL_ERROR = "That imported calendar could not be removed. Try again.";

/** Keep both ends of a long path readable in a narrow row. */
export function middleEllipsis(value: string, max = 42): string {
  if (value.length <= max) return value;
  const keep = Math.floor((max - 1) / 2);
  return `${value.slice(0, keep)}…${value.slice(-keep)}`;
}

function Toggle({ value: on, onChange }: { value: boolean; onChange: () => void }) {
  return (
    <motion.button
      type="button"
      whileTap={{ scale: 0.94 }}
      onClick={onChange}
      role="switch"
      aria-checked={on}
      className="relative box-border h-5 w-9 shrink-0 rounded-[10px] border outline-none transition-[filter] hover:brightness-110 focus-visible:ring-2 focus-visible:ring-white/70 focus-visible:ring-offset-2 focus-visible:ring-offset-[#121212]"
      style={{
        backgroundColor: on ? "#FFFFFF" : "#2A2A2A",
        borderColor: on ? "transparent" : "#444444",
      }}
    >
      <motion.span
        aria-hidden="true"
        className="absolute h-3.5 w-3.5 rounded-[7px]"
        style={{
          top: 2,
          left: 0,
          zIndex: 1,
          backgroundColor: on ? "#000000" : "#8A8A8A",
        }}
        animate={{ x: on ? 19 : 3 }}
        transition={{ type: "spring", stiffness: 500, damping: 32 }}
      />
    </motion.button>
  );
}

function ShortcutInput({
  label,
  value,
  error,
  onChange,
}: {
  label: string;
  value: string;
  error?: string | null;
  onChange: (value: string) => void;
}) {
  const capture = (event: KeyboardEvent<HTMLInputElement>) => {
    event.preventDefault();
    event.stopPropagation();
    onChange(formatPressedKey(event.key, event));
  };
  return (
    <input
      aria-label={label}
      title={error ?? undefined}
      value={value}
      readOnly
      onKeyDown={capture}
      className={`w-[72px] shrink-0 rounded-md border bg-[#1c1c1c] px-1 py-0.5 text-center text-[11px] outline-none focus-visible:ring-2 focus-visible:ring-white/70 ${
        error ? "border-[#ff453a] text-[#ff453a]" : "border-white/10 text-white/60"
      }`}
    />
  );
}

const HOTKEY_ROWS: { field: ShortcutField; label: string }[] = [
  { field: "hotkeyNotes", label: "Open Notes" },
  { field: "hotkeyNext", label: "Next track" },
  { field: "hotkeyPrev", label: "Previous track" },
];

const FAILURE_KEY: Record<ShortcutField, keyof HotkeyFailures> = {
  hotkeyNotes: "notes",
  hotkeyNext: "next",
  hotkeyPrev: "prev",
};

const POSITIONS: { value: OverlayPosition; label: string }[] = [
  { value: "topLeft", label: "Top left" },
  { value: "topRight", label: "Top right" },
  { value: "topCenter", label: "Top center" },
  { value: "bottomLeft", label: "Bottom left" },
  { value: "bottomRight", label: "Bottom right" },
];

export function SettingsView({
  settings,
  snapshot,
  hotkeyFailures,
  onChange,
  onConnect,
  onToggleAccount,
  onDisconnect,
  onReconnect,
  onToggleCalendar,
  onRefresh,
  onRemoveImport,
  onImportStart,
  realMode = false,
  searchWeather = weatherService.search,
  onWeatherAttribution,
}: {
  settings: NotchSettings;
  snapshot: CalendarSnapshot | null;
  hotkeyFailures: HotkeyFailures;
  onChange: (settings: NotchSettings) => void;
  onConnect: (provider: CalendarProvider) => void;
  onToggleAccount?: (id: string) => void;
  onDisconnect?: (id: string) => void;
  onReconnect?: (id: string) => void;
  onToggleCalendar: (accountId: string, calendarId: string, visible: boolean) => void;
  onRefresh: () => void;
  onRemoveImport?: (calendarId: string) => Promise<void> | void;
  onImportStart?: () => void;
  realMode?: boolean;
  /** Injected so tests never reach the network. */
  searchWeather?: (query: string) => Promise<WeatherLocation[]>;
  onWeatherAttribution?: () => void;
}) {
  const [connectOpen, setConnectOpen] = useState(false);
  const [removalError, setRemovalError] = useState<string | null>(null);
  const removingRef = useRef(new Set<string>());
  const [weatherQuery, setWeatherQuery] = useState("");
  const [weatherResults, setWeatherResults] = useState<WeatherLocation[]>([]);
  const [weatherSearching, setWeatherSearching] = useState(false);
  const [weatherError, setWeatherError] = useState<string | null>(null);
  const [notesFolder, setNotesFolder] = useState<string | null>(null);
  const [captureErrors, setCaptureErrors] = useState<
    Partial<Record<ShortcutField | "shortcut", string>>
  >({});
  const accounts = snapshot?.accounts ?? [];
  const calendarRows = accounts.flatMap((account) =>
    account.calendars.map((calendar) => ({ account, calendar })),
  );
  const validation = validateHotkeys(settings);
  const rows: { key: keyof NotchSettings; label: string; description?: string; demo?: boolean }[] = [
    {
      key: "topEdge",
      label: "Open on hover",
      description: "Automatically expand Float when the pointer enters its activation area.",
    },
    {
      key: "altAlt",
      label: "Double-Alt shortcut",
      description: "Expand or collapse Float by pressing Alt twice.",
    },
    { key: "hideInFullscreen", label: "Hide in fullscreen apps" },
    { key: "launchAtStartup", label: "Launch at startup" },
    { key: "upcomingEvent", label: "Demo: upcoming event", demo: true },
    { key: "noCalendars", label: "Demo: no calendars connected", demo: true },
  ];
  const compactRows: {
    key:
      | "compactMusic"
      | "compactTimer"
      | "compactRecording"
      | "compactCharging"
      | "compactPrivacy"
      | "compactBrowserMedia";
    label: string;
  }[] = [
    { key: "compactMusic", label: "Music" },
    { key: "compactTimer", label: "Timer countdown" },
    { key: "compactRecording", label: "Recording" },
    { key: "compactCharging", label: "Charging" },
    { key: "compactPrivacy", label: "Mic & camera" },
    { key: "compactBrowserMedia", label: "Show browser media in compact bar" },
  ];

  // Show the real folder path; the tooltip keeps the full value readable.
  useEffect(() => {
    let cancelled = false;
    void Promise.resolve(noteService.folderPath?.())
      .then((path) => {
        if (!cancelled && typeof path === "string" && path) setNotesFolder(path);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);

  const openNotesFolder = () => {
    try {
      void Promise.resolve(noteService.openFolder?.()).catch(() => undefined);
    } catch {
      // Ignore shell failures; settings stays usable.
    }
  };

  const removeImport = async (calendarId: string) => {
    if (!onRemoveImport || removingRef.current.has(calendarId)) return;
    removingRef.current.add(calendarId);
    try {
      await onRemoveImport(calendarId);
      setRemovalError(null);
    } catch {
      // Fixed copy only: a rejected message may carry a local path.
      setRemovalError(REMOVAL_ERROR);
    } finally {
      removingRef.current.delete(calendarId);
    }
  };

  /** Explicit search only: nothing is sent until the button is pressed. */
  const searchWeatherLocation = async () => {
    if (!settings.weatherEnabled || weatherSearching) return;
    const query = weatherQuery.trim();
    if (!query) {
      setWeatherResults([]);
      setWeatherError("Enter a city to search");
      return;
    }
    setWeatherSearching(true);
    setWeatherError(null);
    try {
      const results = await searchWeather(query);
      setWeatherResults(results);
      if (results.length === 0) setWeatherError("No matching city");
    } catch {
      // Safe copy: transport and provider details never reach the UI.
      setWeatherResults([]);
      setWeatherError("Search unavailable");
    } finally {
      setWeatherSearching(false);
    }
  };

  const setCaptureError = (field: ShortcutField | "shortcut", message: string | null) => {
    setCaptureErrors((current) => ({ ...current, [field]: message ?? undefined }));
  };

  const captureHotkey = (field: ShortcutField, value: string) => {
    const next = { ...settings, [field]: value };
    const error = validateHotkeys(next)[field];
    if (error) {
      setCaptureError(field, error);
      return;
    }
    setCaptureError(field, null);
    onChange(next);
  };

  const captureDoubleAlt = (value: string) => {
    if (shortcutConflictsWithHotkeys(value, settings)) {
      setCaptureError("shortcut", "Shortcut already used");
      return;
    }
    setCaptureError("shortcut", null);
    onChange({ ...settings, shortcut: value });
  };

  const hotkeyError = (field: ShortcutField): string | null =>
    hotkeyFailures[FAILURE_KEY[field]] ?? captureErrors[field] ?? validation[field] ?? null;

  return (
    <div className="relative h-[288px] overflow-hidden">
      <div className="notch-scroll h-full overflow-y-auto pr-1">
        <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-[.08em] text-white/40">
          Notch settings
        </p>
        <div className="mb-3 overflow-hidden rounded-[14px] border border-[#1f1f1f] bg-[#121212] px-2.5 py-2">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] text-white">Default Home mini-box</span>
            <div
              className="flex items-center gap-1 rounded-[9px] bg-[#1c1c1c] p-0.5"
              role="group"
              aria-label="Default Home mini-box"
            >
              {HOME_MINI_BOX_CHOICES.map(({ id, label }) => {
                const selected = normalizeHomeMiniBox(settings.homeMiniBox) === id;
                return (
                  <button
                    key={id}
                    type="button"
                    aria-pressed={selected}
                    onClick={() => onChange({ ...settings, homeMiniBox: id })}
                    className={`rounded-[7px] px-2 py-0.5 text-[10px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white/60 ${
                      selected
                        ? "bg-white text-black"
                        : "text-white/55 hover:text-white"
                    }`}
                  >
                    {label}
                  </button>
                );
              })}
            </div>
          </div>
          <p className="mt-1 text-[10px] leading-3.5 text-white/40">
            Chosen card when Float starts. Switching cards in Home stays active for the current session.
          </p>
        </div>

        <p className="mb-1.5 mt-3 text-[11px] font-semibold uppercase tracking-[.08em] text-white/40">
          Weather
        </p>
        <div className="mb-3 overflow-hidden rounded-[14px] border border-[#1f1f1f] bg-[#121212] px-2.5 py-2">
          <div className="flex items-center justify-between gap-2">
            <span
              className={`text-[11px] transition-colors ${
                settings.weatherEnabled ? "text-white" : "text-white/50"
              }`}
            >
              Show weather
            </span>
            <Toggle
              value={settings.weatherEnabled}
              onChange={() =>
                onChange({ ...settings, weatherEnabled: !settings.weatherEnabled })
              }
            />
          </div>

          <div className="mt-2 flex items-center justify-between gap-2">
            <span className="min-w-0 truncate text-[11px] text-white/85">
              {settings.weatherLocation
                ? [
                    settings.weatherLocation.name,
                    settings.weatherLocation.admin1 ?? settings.weatherLocation.country,
                  ]
                    .filter(Boolean)
                    .join(", ")
                : "No city chosen"}
            </span>
            {settings.weatherLocation && (
              <button
                type="button"
                onClick={() => onChange({ ...settings, weatherLocation: null })}
                className="shrink-0 text-[10px] text-white/45 hover:text-white"
              >
                Clear
              </button>
            )}
          </div>

          <form
            className="mt-2 flex items-center gap-1.5"
            onSubmit={(event) => {
              event.preventDefault();
              void searchWeatherLocation();
            }}
          >
            <input
              aria-label="Search city"
              value={weatherQuery}
              onChange={(event) => setWeatherQuery(event.target.value)}
              placeholder="Search for a city"
              disabled={!settings.weatherEnabled}
              className="h-7 min-w-0 flex-1 rounded-lg border border-white/10 bg-[#1c1c1c] px-2 text-[11px] text-white outline-none placeholder:text-white/30 focus-visible:ring-2 focus-visible:ring-white/70 disabled:opacity-50"
            />
            <button
              type="submit"
              disabled={!settings.weatherEnabled || weatherSearching}
              className="h-7 shrink-0 rounded-full bg-white px-3 text-[11px] font-semibold text-black hover:bg-white/85 disabled:opacity-50"
            >
              {weatherSearching ? "Searching…" : "Search"}
            </button>
          </form>

          {weatherResults.length > 0 && (
            <div className="mt-1.5 overflow-hidden rounded-lg border border-white/[0.06]">
              {weatherResults.map((place) => (
                <button
                  key={`${place.latitude},${place.longitude},${place.name}`}
                  type="button"
                  onClick={() => {
                    onChange({ ...settings, weatherLocation: place });
                    setWeatherResults([]);
                    setWeatherError(null);
                  }}
                  className="flex w-full items-center justify-between gap-2 border-b border-white/[0.06] px-2 py-1 text-left last:border-0 hover:bg-white/[0.06]"
                >
                  <span className="min-w-0 truncate text-[11px] text-white">
                    {place.name}
                  </span>
                  <span className="shrink-0 truncate text-[10px] text-white/40">
                    {[place.admin1, place.country].filter(Boolean).join(", ")}
                  </span>
                </button>
              ))}
            </div>
          )}

          {weatherError && (
            <p role="alert" className="mt-1 text-[10px] text-[#ff453a]">
              {weatherError}
            </p>
          )}

          <p className="mt-2 text-[10px] leading-3.5 text-white/35">{WEATHER_DISCLOSURE}</p>
          <button
            type="button"
            onClick={onWeatherAttribution}
            className="mt-1 text-[10px] text-white/45 underline-offset-2 hover:text-white hover:underline"
          >
            Weather data by Open-Meteo
          </button>
        </div>
        <p className="mb-1.5 mt-3 text-[11px] font-semibold uppercase tracking-[.08em] text-white/40">
          General
        </p>
        <div className="overflow-hidden rounded-[14px] border border-[#1f1f1f] bg-[#121212]">
          {rows
            .filter((row) => !row.demo || isMockMode)
            .map(({ key, label, description }) => (
              <div
                key={key}
                className={`flex items-center justify-between gap-3 border-b border-white/[0.06] px-2.5 last:border-0 ${
                  description ? "min-h-11 py-1.5" : "h-8"
                }`}
              >
                <div className="min-w-0">
                  <span
                    className={`block text-[11px] transition-colors ${
                      settings[key] ? "text-white" : "text-white/50"
                    }`}
                  >
                    {label}
                  </span>
                  {description && (
                    <span className="block text-[10px] leading-3 text-white/35">{description}</span>
                  )}
                </div>
                <div className="flex items-center gap-2">
                  {key === "altAlt" && settings.altAlt && (
                    <ShortcutInput
                      label="Open shortcut"
                      value={settings.shortcut}
                      error={captureErrors.shortcut}
                      onChange={captureDoubleAlt}
                    />
                  )}
                  <Toggle
                    value={settings[key] as boolean}
                    onChange={() => onChange({ ...settings, [key]: !settings[key] })}
                  />
                </div>
              </div>
            ))}
        </div>

        <p className="mb-1.5 mt-3 text-[11px] font-semibold uppercase tracking-[.08em] text-white/40">
          Shortcuts
        </p>
        <div className="overflow-hidden rounded-[14px] border border-[#1f1f1f] bg-[#121212]">
          <div className="flex h-8 items-center justify-between border-b border-white/[0.06] px-2.5">
            <span
              className={`text-[11px] transition-colors ${
                settings.hotkeysEnabled ? "text-white" : "text-white/50"
              }`}
            >
              Global shortcuts
            </span>
            <Toggle
              value={settings.hotkeysEnabled}
              onChange={() => onChange({ ...settings, hotkeysEnabled: !settings.hotkeysEnabled })}
            />
          </div>
          {HOTKEY_ROWS.map(({ field, label }) => {
            const error = hotkeyError(field);
            return (
              <div
                key={field}
                className={`flex min-h-8 items-center justify-between gap-2 border-b border-white/[0.06] px-2.5 py-1 last:border-0 ${
                  settings.hotkeysEnabled ? "" : "opacity-50"
                }`}
              >
                <div className="min-w-0">
                  <span className="block text-[11px] text-white">{label}</span>
                  {error && <span className="block text-[10px] text-[#ff453a]">{error}</span>}
                </div>
                <ShortcutInput
                  label={`${label} shortcut`}
                  value={settings[field]}
                  error={error}
                  onChange={(value) => captureHotkey(field, value)}
                />
              </div>
            );
          })}
        </div>
        <p className="mb-1.5 mt-1.5 text-[10px] text-white/35">
          Click a shortcut, then press a modifier and key. Held keys fire once.
        </p>

<p className="mb-1.5 mt-3 text-[11px] font-semibold uppercase tracking-[.08em] text-white/40">
          Performance bar
        </p>
        <div className="overflow-hidden rounded-[14px] border border-[#1f1f1f] bg-[#121212]">
          <div className="flex h-8 items-center justify-between border-b border-white/[0.06] px-2.5">
            <span
              className={`text-[11px] transition-colors ${
                settings.performanceBar ? "text-white" : "text-white/50"
              }`}
            >
              Show over games &amp; creative apps
            </span>
            <Toggle
              value={settings.performanceBar}
              onChange={() => onChange({ ...settings, performanceBar: !settings.performanceBar })}
            />
          </div>
          <div
            className={`flex h-8 items-center justify-between border-b border-white/[0.06] pl-6 pr-2.5 ${
              settings.performanceBar ? "" : "opacity-50"
            }`}
          >
            <span
              className={`text-[11px] transition-colors ${
                settings.performanceBar && settings.performanceGameDetection
                  ? "text-white"
                  : "text-white/50"
              }`}
            >
              Games
            </span>
            <Toggle
              value={settings.performanceBar && settings.performanceGameDetection}
              onChange={() =>
                onChange({
                  ...settings,
                  performanceGameDetection: !settings.performanceGameDetection,
                })
              }
            />
          </div>
          <div
            className={`flex h-8 items-center justify-between border-b border-white/[0.06] pl-6 pr-2.5 ${
              settings.performanceBar ? "" : "opacity-50"
            }`}
          >
            <span
              className={`text-[11px] transition-colors ${
                settings.performanceBar && settings.performanceCreativeDetection
                  ? "text-white"
                  : "text-white/50"
              }`}
            >
              Creative apps
            </span>
            <Toggle
              value={settings.performanceBar && settings.performanceCreativeDetection}
              onChange={() =>
                onChange({
                  ...settings,
                  performanceCreativeDetection: !settings.performanceCreativeDetection,
                })
              }
            />
          </div>
          <div
            className={`flex h-8 items-center justify-between border-b border-white/[0.06] pl-6 pr-2.5 ${
              settings.performanceBar ? "" : "opacity-50"
            }`}
          >
            <span
              className={`text-[11px] transition-colors ${
                settings.performanceBar && settings.performanceFps ? "text-white" : "text-white/50"
              }`}
            >
              FPS for games
            </span>
            <Toggle
              value={settings.performanceBar && settings.performanceFps}
              onChange={() =>
                onChange({
                  ...settings,
                  performanceFps: !settings.performanceFps,
                })
              }
            />
          </div>
        {settings.performanceBar && settings.performanceFps && (
          <p className="mx-2.5 my-2 rounded-md border border-white/[0.06] bg-white/[0.03] p-2 text-[9.5px] leading-relaxed text-white/45">
            FPS is enabled and available.
          </p>
        )}

        {settings.performanceBar && !settings.performanceFps && (
          <p className="mx-2.5 my-2 rounded-md border border-white/[0.06] bg-white/[0.03] p-2 text-[9.5px] leading-relaxed text-white/45">
            FPS for games
          </p>
        )}

        {settings.performanceBar && settings.performanceFps && !settings.performanceGameDetection && (
          <p className="mx-2.5 my-2 rounded-md border border-white/[0.06] bg-white/[0.03] p-2 text-[9.5px] leading-relaxed text-white/45">
            FPS for games requires foreground game detection to be enabled.
          </p>
        )}

          <div
            className={`flex h-9 items-center justify-between pl-6 pr-2.5 ${
              settings.performanceBar ? "" : "opacity-50"
            }`}
          >
            <span className="text-[11px] text-white/50">Position</span>
            <select
              aria-label="Performance bar position"
              value={settings.performancePosition}
              disabled={!settings.performanceBar}
              onChange={(event) =>
                onChange({
                  ...settings,
                  performancePosition: event.target.value as OverlayPosition,
                })
              }
              className="rounded-md border border-white/10 bg-[#1c1c1c] px-1.5 py-0.5 text-[11px] text-white/70 outline-none focus-visible:ring-2 focus-visible:ring-white/70 disabled:opacity-60"
            >
              {POSITIONS.map(({ value, label }) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </select>
          </div>
        </div>

        <p className="mb-1.5 mt-3 text-[11px] font-semibold uppercase tracking-[.08em] text-white/40">
          Compact bar
        </p>
        <p className="mb-1.5 text-[11px] text-white/50">
          Turn a row off to keep it out of the bar.
        </p>
        <div className="overflow-hidden rounded-[14px] border border-[#1f1f1f] bg-[#121212]">
          <div className="flex h-8 items-center justify-between border-b border-white/[0.06] px-2.5">
            <span
              className={`text-[11px] transition-colors ${
                settings.compactBar ? "text-white" : "text-white/50"
              }`}
            >
              Show compact bar
            </span>
            <Toggle
              value={settings.compactBar}
              onChange={() => onChange({ ...settings, compactBar: !settings.compactBar })}
            />
          </div>
          {compactRows.map(({ key, label }) => (
            <div
              key={key}
              className={`flex h-8 items-center justify-between border-b border-white/[0.06] pl-6 pr-2.5 last:border-0 ${
                settings.compactBar ? "" : "opacity-50"
              }`}
            >
              <span
                className={`text-[11px] transition-colors ${
                  settings.compactBar && settings[key] ? "text-white" : "text-white/50"
                }`}
              >
                {label}
              </span>
              <Toggle
                value={settings.compactBar && settings[key]}
                onChange={() => onChange({ ...settings, [key]: !settings[key] })}
              />
            </div>
          ))}
        </div>
        <p className="mt-1 px-0.5 text-[10px] leading-3.5 text-white/35">
          Browser media shows only when the browser exposes a media session to
          Windows (for example YouTube in Chrome or Edge). Native music apps
          keep priority.
        </p>

        <div className="mb-1.5 mt-3 flex items-center justify-between">
          <p className="text-[11px] font-semibold uppercase tracking-[.08em] text-white/40">
            Calendars
          </p>
          <button
            onClick={() => setConnectOpen(true)}
            className="flex items-center gap-1 text-[11px] text-white/55 hover:text-white"
          >
            <Plus className="h-3 w-3" /> Add
          </button>
        </div>
        <div className="space-y-1.5">
          {calendarRows.length ? (
            calendarRows.map(({ account, calendar }) => (
              <CalendarAccountRow
                key={`${account.id}-${calendar.id}`}
                accountId={account.id}
                calendar={calendar}
                status={account.status}
                providerIsLocal={realMode || account.id === "local"}
                onToggle={() =>
                  onToggleCalendar(account.id, calendar.id, !calendar.visible)
                }
                onDisconnect={() => onDisconnect?.(account.id)}
                onReconnect={() => {
                  onReconnect?.(account.id);
                  onRefresh();
                }}
                onRemove={
                  realMode && account.id === "local" && calendar.id.startsWith("ics-import-")
                    ? () => void removeImport(calendar.id)
                    : undefined
                }
              />
            ))
          ) : (
            <button
              onClick={() => setConnectOpen(true)}
              className="h-12 w-full rounded-xl bg-[#121212] text-[11px] text-white/50 hover:text-white"
            >
              Connect calendar
            </button>
          )}
        </div>
        {removalError && (
          <p className="mt-1.5 text-[10px] text-[#ff453a]">{removalError}</p>
        )}

        <div className="mt-2 flex h-9 items-center justify-between rounded-xl bg-[#121212] px-2.5">
          <div className="min-w-0">
            <p className="text-[11px] text-white/80">Notes</p>
            <p
              className="truncate text-[11px] text-white/40"
              title={notesFolder ?? "Session only"}
            >
              {notesFolder ? middleEllipsis(notesFolder) : "This session only"}
            </p>
          </div>
          {notesFolder && (
            <button
              onClick={openNotesFolder}
              className="rounded-full bg-[#1c1c1c] px-2.5 py-1 text-[11px] text-white/65 hover:bg-white/15"
            >
              Open folder
            </button>
          )}
        </div>
      </div>
      <CalendarConnectSheet
        open={connectOpen}
        accountCount={accounts.length}
        onClose={() => setConnectOpen(false)}
        onConnected={onConnect}
        onImportStart={onImportStart}
        realMode={realMode}
      />
    </div>
  );
}
