import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { Square } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import {
  DEFAULT_NOTCH_SETTINGS,
  calendarReadService,
  mediaService,
  noteService,
  powerService,
  privacyService,
  settingsService,
  weatherService,
  type CalendarEventView,
  type CalendarProvider,
  type HomeMiniBoxId,
  type LocalEventDraft,
  type NotchSettings,
  type PowerState,
  type Track,
  type WeatherSnapshot,
} from "../services";
import { buildCalendarActivity, buildReminderActivity } from "../live/calendarActivity";
import { powerActivity, reducePowerEvent } from "../live/powerActivity";
import { privacyActivity } from "../live/privacyActivity";
import { debugLog } from "../services/debugLog";
import { calendarSnapshotError } from "../services/calendarFormat";
import { isMockMode, isTauriApp } from "../services/env";
import {
  focusNotchWindow,
  getHotkeyStatus,
  isFullscreenAppActive,
  onCloseRequest,
  onHotkeyStatus,
  onOpenNotesRequest,
  onOpenRequest,
  uiReady,
  type HotkeyFailures,
} from "../services/uiService";
import {
  COMPACT_BAR_HEIGHT,
  COMPACT_BAR_MAX_WIDTH,
  COMPACT_BAR_MIN_WIDTH,
  CompactBar,
} from "../live/CompactBar";
import { IDLE_BAR_HEIGHT, IDLE_BAR_WIDTH } from "../live/geometry";
import { LIVE_PRIORITIES } from "../live/priorities";
import type { LiveActivity } from "../live/types";
import { useLiveActivities } from "../live/useLiveActivities";
import { useTimer } from "../live/useTimer";
import { useCalendarEvents, useCalendarReminder } from "../live/useCalendarEvents";
import { useWindowTransition } from "../live/useWindowTransition";
import { DEFAULT_PANEL_WIDTH, type Surface, type WindowTarget } from "../live/windowTransition";
import {
  HOVER_LEAVE_GRACE_MS,
  compactHoverActivity,
  pointerInside,
} from "../live/hoverIntent";
import { CONTENT_EASE, contentTransition, surfaceTransition } from "../live/motion";
import { CalendarView, type CalendarEditorState } from "./CalendarView";
import { CaptureView } from "./CaptureView";
import { ErrorBoundary } from "./ErrorBoundary";
import { HomeView } from "./home/HomeView";
import { HOME_PANEL_HEIGHT, HOME_PANEL_WIDTH } from "./home/homeLayout";
import {
  applyStartupMiniBox,
  initialMiniBoxSelection,
  selectMiniBox,
} from "./home/miniBoxSelection";
import { WEATHER_ERROR_COPY } from "./home/weatherState";
import { compactMediaEligible } from "../live/compactMedia";
import { NotesView } from "./NotesView";
import { useNoteSession } from "./useNoteSession";
import { SettingsView } from "./SettingsView";
import { TimerView } from "./TimerView";
import { TabId, TopBar } from "./TopBar";

const baseHeights: Record<Exclude<TabId, "notes">, number> = {
  home: HOME_PANEL_HEIGHT,
  timer: 190,
  calendar: 230,
  capture: 185,
  settings: 340,
};

const isTabId = (value: string): value is TabId =>
  (["home", "timer", "calendar", "notes", "capture", "settings"] as const).includes(value as TabId);

/** Real tracks may have an unknown duration (`durationMs: null`). */
function trackSeconds(track: Track): number {
  if (track.durationMs !== undefined) {
    return track.durationMs == null ? 0 : track.durationMs / 1000;
  }
  return track.duration;
}

/** Recording: `MM:SS`, or `H:MM:SS` once an hour has elapsed. */
function formatElapsed(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const remainder = total % 60;
  const tail = `${String(minutes).padStart(2, "0")}:${String(remainder).padStart(2, "0")}`;
  return hours > 0 ? `${hours}:${tail}` : tail;
}

/** Timer compact label: `M:SS`, or `H:MM:SS` from one hour. */
function formatTimer(remainingMs: number): string {
  const total = Math.max(0, Math.ceil(remainingMs / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = String(total % 60).padStart(2, "0");
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${seconds}` : `${minutes}:${seconds}`;
}

/** FLOAT_DEBUG=1 (Rust also sets window.FLOAT_DEBUG) enables stage timings. */
function powerDebugEnabled(): boolean {
  if (import.meta.env.VITE_FLOAT_DEBUG === "1") return true;
  const flag = (window as Window & { FLOAT_DEBUG?: unknown }).FLOAT_DEBUG;
  return flag === "1" || flag === true;
}

export function Notch() {
  const reducedMotion = useReducedMotion();
  const [expanded, setExpanded] = useState(false);
  const [pinned, setPinned] = useState(false);
  const [tab, setTab] = useState<TabId>("home");
  const mockTracks = useMemo(() => (isMockMode ? mediaService.getTracks() : []), []);
  const [trackIndex, setTrackIndex] = useState(0);
  const [playing, setPlaying] = useState(true);
  const [progress, setProgress] = useState(108);
  const [scrubbing, setScrubbing] = useState(false);
  const [realTrack, setRealTrack] = useState<Track | null>(null);
  const [mediaReady, setMediaReady] = useState(isMockMode);
  const [volume, setVolume] = useState(68);
  const timer = useTimer();
  const [recording, setRecording] = useState(false);
  const [recordingTime, setRecordingTime] = useState(0);
  const [notesHeight, setNotesHeight] = useState(172);
  const [hotkeyFailures, setHotkeyFailures] = useState<HotkeyFailures>({
    notes: null,
    next: null,
    prev: null,
  });
  const {
    snapshot: rawCalendarSnapshot,
    events: rawCalendarEvents,
    upcoming: rawUpcomingEvents,
    nextEvent: rawNextEvent,
    error: rawCalendarError,
    refresh: refreshCalendar,
  } = useCalendarEvents();
  const [settings, setSettings] = useState<NotchSettings>(DEFAULT_NOTCH_SETTINGS);
  const [miniBoxSelection, setMiniBoxSelection] = useState(initialMiniBoxSelection);
  const activeMiniBox = miniBoxSelection.active;
  const [powerState, setPowerState] = useState<PowerState | null>(null);
  const [weatherSnapshot, setWeatherSnapshot] = useState<WeatherSnapshot | null>(null);
  const [weatherLoading, setWeatherLoading] = useState(false);
  const [weatherError, setWeatherError] = useState<string | null>(null);
  const weatherRequest = useRef(0);
  const [calendarEditor, setCalendarEditor] = useState<CalendarEditorState>({
    open: false,
    event: null,
  });
  // True while the editor was opened from Home, so a confirmed save returns.
  const editorFromHome = useRef(false);
  const [eventNotice, setEventNotice] = useState<{
    kind: "success" | "error";
    text: string;
  } | null>(null);
  const eventNoticeTimer = useRef<number | undefined>(undefined);
  const reminder = useCalendarReminder(settings.compactBar);
  const [settingsReady, setSettingsReady] = useState(false);
  const hoverTimer = useRef<number | undefined>(undefined);
  const leaveTimer = useRef<number | undefined>(undefined);
  const focusTimer = useRef<number | undefined>(undefined);
  const dissolveTimer = useRef<number | undefined>(undefined);
  const reminderEventRef = useRef<CalendarEventView | null>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const expandedRef = useRef(false);
  const pinnedRef = useRef(false);
  const pointerRef = useRef<{ x: number; y: number } | null>(null);
  const tabRef = useRef<TabId>("home");
  const notesFlushRef = useRef<() => Promise<void>>(() => Promise.resolve());
  const registerNotesFlush = useCallback((flush: () => Promise<void>) => {
    notesFlushRef.current = flush;
  }, []);
  const setNotesPanelHeight = useCallback((height: number) => {
    setNotesHeight(Math.max(172, Math.min(340, height)));
  }, []);
  const changeTab = useCallback((next: TabId) => {
    if (tabRef.current === "notes" && next !== "notes") void notesFlushRef.current();
    // A tab click is an explicit interaction, not a transient hover. Without
    // this, a pending hover-close can win while Motion is changing the panel
    // height, which makes the notch look as if it closed on a tab switch.
    if (expandedRef.current) {
      window.clearTimeout(leaveTimer.current);
      setPinned(true);
    }
    setTab(next);
  }, []);
  const handlePickerStart = useCallback(() => {
    window.clearTimeout(hoverTimer.current);
    window.clearTimeout(leaveTimer.current);
    setPinned(true);
  }, []);
  // The selection lives here, not in HomeView, so it survives tab changes and
  // notch collapse. A click also wins over a still-pending settings load.
  const handleSelectMiniBox = useCallback((id: HomeMiniBoxId) => {
    setMiniBoxSelection((current) => selectMiniBox(current, id));
  }, []);
  const settingsRef = useRef<NotchSettings>(DEFAULT_NOTCH_SETTINGS);
  const settingsSaveSequence = useRef(0);

  /**
   * Weather is fetched only after an opt-in and a selected city. The backend
   * repeats both checks, so a stray call can never reach Open-Meteo.
   */
  const refreshWeather = useCallback(async (force: boolean) => {
    const current = settingsRef.current;
    if (!current.weatherEnabled || !current.weatherLocation) return;
    const request = ++weatherRequest.current;
    setWeatherLoading(true);
    setWeatherError(null);
    try {
      const snapshot = await weatherService.get(force);
      if (request === weatherRequest.current) setWeatherSnapshot(snapshot);
    } catch {
      // Safe copy only: provider and transport details never reach the card.
      if (request === weatherRequest.current) setWeatherError(WEATHER_ERROR_COPY);
    } finally {
      if (request === weatherRequest.current) setWeatherLoading(false);
    }
  }, []);
  const track = isMockMode ? mockTracks[trackIndex] : realTrack;
  const { top: topActivity, register, update, remove, clear } = useLiveActivities();
  const [barWidth, setBarWidth] = useState(COMPACT_BAR_MIN_WIDTH);
  const [fullscreenActive, setFullscreenActive] = useState(false);
  const musicRegistered = useRef(false);
  const musicRemoveTimer = useRef<number | undefined>(undefined);
  const powerHideTimer = useRef<number | undefined>(undefined);
  const powerVisible = useRef(false);
  const powerStage = useRef({ receivedAt: 0, registeredAt: 0, visibleLogged: false });
  // Demo-only override; real mode never mutates the Rust snapshot.
  const calendarSnapshot = settings.noCalendars ? null : rawCalendarSnapshot;
  const events = settings.noCalendars ? [] : rawCalendarEvents;
  const upcomingEvents = settings.noCalendars ? [] : rawUpcomingEvents;
  const nextEvent =
    settings.noCalendars || !settings.upcomingEvent || !rawNextEvent
      ? null
      : upcomingEvents.some((event) => event.id === rawNextEvent.id)
        ? rawNextEvent
        : null;
  const recordingDisplay = formatElapsed(recordingTime);
  const timerRunning = timer.state === "running";
  const timerActive = timer.state === "running" || timer.state === "paused";
  const timerComplete = timer.state === "done";
  const timerDisplay = formatTimer(timer.remainingMs);
  const timerProgress = timer.totalMs > 0 ? timer.remainingMs / timer.totalMs : 0;
  const upcomingEvent = settings.upcomingEvent ? upcomingEvents[0] : undefined;

  const joinMeeting = useCallback((url: string | null) => {
    if (!url) return;
    void calendarReadService.join(url).catch(() => debugLog("calendar join failed"));
  }, []);
  const calendarActivity = useMemo(
    () => (settings.compactBar ? buildCalendarActivity(nextEvent) : null),
    [nextEvent, settings.compactBar],
  );
  const reminderEvent = reminder
    ? ((calendarSnapshot?.events ?? []).find((event) => event.id === reminder.eventId) ?? null)
    : null;
  reminderEventRef.current = reminderEvent;
  const joinReminder = useCallback(() => {
    joinMeeting(reminderEventRef.current?.meetingUrl ?? null);
  }, [joinMeeting]);
  const reminderActivity = useMemo(
    () =>
      settings.compactBar
        ? buildReminderActivity(reminder, reminderEvent, joinReminder)
        : null,
    [reminder, reminderEvent, joinReminder, settings.compactBar],
  );

  const musicActivity = useMemo<LiveActivity | null>(() => {
    if (!track) return null;
    if (
      !compactMediaEligible(track, settings.compactBrowserMedia) ||
      !settings.compactBar ||
      !settings.compactMusic
    )
      return null;
    return {
      id: "music",
      kind: "music",
      mode: "persistent",
      priority: LIVE_PRIORITIES.music,
      leading: track.artDataUrl
        ? { type: "image", url: track.artDataUrl }
        : {
            type: "initial",
            text: track.source.trim().charAt(0).toUpperCase() || "?",
            colors: track.colors,
          },
      label: track.title,
      trailing: "equalizer",
      playing,
      hover: "expand",
      expandTab: "home",
    };
  }, [track, playing, settings.compactBar, settings.compactMusic, settings.compactBrowserMedia]);

  const recordingActivity = useMemo<LiveActivity | null>(() => {
    if (!recording || !settings.compactBar || !settings.compactRecording) return null;
    return {
      id: "recording",
      kind: "recording",
      mode: "persistent",
      priority: LIVE_PRIORITIES.recording,
      accent: "#ff453a",
      leading: { type: "recordingDot", color: "#ff453a" },
      label: recordingDisplay,
      hover: "actions",
      expandTab: "capture",
      actions: [
        {
          id: "stop",
          label: "Stop recording",
          icon: (
            <span className="grid h-4 w-4 place-items-center rounded-full bg-white/15 text-white hover:bg-white/25">
              <Square className="h-2.5 w-2.5 fill-current" strokeWidth={2} />
            </span>
          ),
          onClick: () => setRecording(false),
        },
      ],
    };
  }, [recording, recordingDisplay, settings.compactBar, settings.compactRecording]);

  /** Derived from the real timer state (useTimer). Activity exists only while
   *  the timer is running; paused/idle/done remove it. Leading: small progress
   *  ring; label: remaining time counted locally from endsAtMs. */
  const timerActivity = useMemo<LiveActivity | null>(() => {
    if (timer.state !== "running") return null;
    if (!settings.compactBar) return null;
    if (!timer.endsAtMs) return null;
    const remainingMs = timer.remainingMs;
    const totalMs = timer.totalMs;
    const progress = totalMs > 0 ? remainingMs / totalMs : 0;
    return {
      id: "timer",
      kind: "timer",
      mode: "persistent",
      priority: LIVE_PRIORITIES.timer,
      leading: { type: "ring", progress },
      label: formatTimer(remainingMs),
      trailing: "none",
      playing: true,
      hover: "expand",
      expandTab: "timer",
      maxWidth: 170,
    };
  }, [timer.state, settings.compactBar, timer.remainingMs, timer.totalMs]);

  const timerDoneActivity = useMemo<LiveActivity | null>(() => {
    if (!timerComplete) return null;
    return {
      id: "timer-done",
      kind: "timer-done",
      mode: "transient",
      ttlMs: 5000,
      priority: LIVE_PRIORITIES.timerDone,
      leading: { type: "pulse", name: "timer", color: "#f09ab7" },
      label: "Timer done",
      hover: "none",
    };
  }, [timerComplete]);

  const compact = Boolean(
    settings.compactBar &&
    !expanded &&
    topActivity &&
    !(settings.hideInFullscreen && fullscreenActive),
  );
  const panelWidth = tab === "home" ? HOME_PANEL_WIDTH : DEFAULT_PANEL_WIDTH;
  const panelHeight = tab === "notes" ? notesHeight : baseHeights[tab];
  const surface: Surface = expanded ? "open" : compact ? "compact" : "idle";
  const prevSurfaceRef = useRef(surface);
  useEffect(() => {
    const prev = prevSurfaceRef.current;
    if (prev !== surface) {
      const stack = new Error().stack?.split("\n").slice(0, 6).join(" | ") ?? "";
      debugLog(`[ui] surface ${prev} -> ${surface} expanded=${expanded} pinned=${pinned} compact=${compact} tab=${tabRef.current}`);
      if (surface === "idle" && prev !== "idle") {
        debugLog(`[ui] collapse->idle stack=${stack}`);
      }
      prevSurfaceRef.current = surface;
    }
  }, [surface, expanded, pinned, compact]);
  const windowTarget = useMemo<WindowTarget>(
    () => ({
      surface,
      geometry: { panelWidth, panelHeight, barWidth, barHeight: COMPACT_BAR_HEIGHT },
    }),
    [surface, panelWidth, panelHeight, barWidth],
  );
  const { transitioning, resend } = useWindowTransition(
    windowTarget,
    pinned,
    Boolean(reducedMotion),
  );

  useEffect(() => {
    expandedRef.current = expanded;
  }, [expanded]);

  useEffect(() => {
    pinnedRef.current = pinned;
  }, [pinned]);

  useEffect(() => {
    tabRef.current = tab;
  }, [tab]);

  useEffect(() => {
    let cancelled = false;
    void settingsService
      .load()
      .then((loaded) => {
        if (cancelled) return;
        settingsRef.current = loaded;
        setSettings(loaded);
        // Applies the saved startup card exactly once; a click made while the
        // file was loading, or a later preference change, is never overwritten.
        setMiniBoxSelection((current) => applyStartupMiniBox(current, loaded.homeMiniBox));
        setSettingsReady(true);
      })
      .catch((error) => {
        console.error("failed to load settings", error);
        if (!cancelled) setSettingsReady(true);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // One fetch after settings load, then at most an hourly automatic refresh.
  // Nothing runs while Weather is off or no city is saved, and the interval is
  // cleared on disable so Home never waits on the provider.
  useEffect(() => {
    weatherRequest.current += 1;
    setWeatherSnapshot(null);
    setWeatherError(null);
    setWeatherLoading(false);
    if (!settings.weatherEnabled || !settings.weatherLocation) return;
    void refreshWeather(false);
    const interval = window.setInterval(() => void refreshWeather(false), 60 * 60 * 1000);
    return () => window.clearInterval(interval);
  }, [settings.weatherEnabled, settings.weatherLocation, refreshWeather]);

  useEffect(
    () => () => {
      window.clearTimeout(eventNoticeTimer.current);
    },
    [],
  );

  // Global hotkey registration failures are reported by Rust at startup and
  // after every settings change; keep the latest state for the Settings tab.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void getHotkeyStatus()
      .then((status) => {
        if (!disposed) setHotkeyFailures(status);
      })
      .catch((error) => console.error("failed to load hotkey status", error));
    void onHotkeyStatus((status) => {
      if (!disposed) setHotkeyFailures(status);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // Real now-playing: `media-state` (state changes only) + the initial
  // `media_snapshot`. Null is the idle home; no fake tracks in real mode.
  useEffect(() => {
    if (isMockMode) return;
    let disposed = false;
    let unsubscribe: (() => void) | undefined;

    const apply = (next: Track | null) => {
      if (disposed) return;
      setRealTrack(next);
      setPlaying(next?.playing ?? false);
      setProgress(next?.positionMs != null ? next.positionMs / 1000 : 0);
      setMediaReady(true);
    };

    void mediaService
      .subscribe(apply)
      .then((stop) => {
        if (disposed) stop();
        else unsubscribe = stop;
      })
      .catch((error) => {
        console.error("media subscribe failed", error);
        if (!disposed) setMediaReady(true);
      });

    return () => {
      disposed = true;
      unsubscribe?.();
    };
  }, []);

  // Paint the new value immediately, then persist; revert if the write fails.
  const updateSettings = useCallback((next: NotchSettings) => {
    const previous = settingsRef.current;
    settingsRef.current = next;
    setSettings(next);
    const sequence = ++settingsSaveSequence.current;
    void settingsService.save(next).catch((error) => {
      console.error("failed to save settings", error);
      if (settingsSaveSequence.current !== sequence) return;
      settingsRef.current = previous;
      setSettings(previous);
    });
  }, []);

  // Session pointers live in settings.json so the same note reopens after a
  // restart. The session itself (text, queue, caret, scroll) lives above tabs.
  // Notes are session-only; do not persist last-note pointers across launches.
  const persistNoteSession = useCallback((_lastId: string | null, _lastEditedMs: number) => {
    // intentionally no-op
  }, []);
  const noteSession = useNoteSession({
    getSettings: () => settingsRef.current,
    persist: persistNoteSession,
    service: noteService,
  });

  // Opening/reopening Notes applies the "last note vs fresh draft" rule.
  useEffect(() => {
    if (!settingsReady || !expanded || tab !== "notes") return;
    void noteSession.openForTab();
  }, [expanded, tab, settingsReady, noteSession]);

  // Music activity: only `isMusicApp` sessions register, and only while
  // playing; a pause keeps it (flat bars) for 3 s so the bar does not flicker
  // during a quick resume.
  useEffect(() => {
    window.clearTimeout(musicRemoveTimer.current);
    musicRemoveTimer.current = undefined;
    if (!musicActivity) {
      if (musicRegistered.current) remove("music");
      musicRegistered.current = false;
      return;
    }
    if (musicActivity.playing) {
      register(musicActivity);
      musicRegistered.current = true;
      return;
    }
    if (!musicRegistered.current) return;
    update("music", { ...musicActivity, playing: false });
    musicRemoveTimer.current = window.setTimeout(() => {
      remove("music");
      musicRegistered.current = false;
    }, 3000);
  }, [musicActivity, register, remove, update]);

  useEffect(
    () => () => {
      window.clearTimeout(musicRemoveTimer.current);
      window.clearTimeout(dissolveTimer.current);
      clear();
    },
    [clear],
  );

  useEffect(() => {
    if (!recordingActivity) {
      remove("recording");
      return;
    }
    register(recordingActivity);
  }, [recordingActivity, register, remove]);

  useEffect(() => {
    if (!timerActivity) {
      remove("timer");
      return;
    }
    register(timerActivity);
  }, [timerActivity, register, remove]);

  useEffect(() => {
    if (!timerDoneActivity) {
      remove("timer-done");
      return;
    }
    register(timerDoneActivity);
  }, [timerDoneActivity, register, remove]);

  useEffect(() => {
    if (!calendarActivity) {
      remove("calendar-upcoming");
      return;
    }
    register(calendarActivity);
  }, [calendarActivity, register, remove]);

  useEffect(() => {
    if (!reminderActivity) {
      remove("meeting");
      return;
    }
    register(reminderActivity);
  }, [reminderActivity, register, remove]);

  // A transition starts a fresh 4 s slot; percent updates only refresh the
  // visible slot, so they never restart the store's TTL timer. The subscription
  // itself always runs so the Home battery card stays current even when the
  // compact charging slot is disabled.
  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    const compactPower = settings.compactBar && settings.compactCharging;

    const stopPower = () => {
      powerVisible.current = false;
      window.clearTimeout(powerHideTimer.current);
      powerHideTimer.current = undefined;
      remove("charging");
    };

    if (!compactPower) stopPower();

    // Startup on the event channel is silent, so read the current state once.
    void powerService
      .snapshot()
      .then((state) => {
        if (disposed || !state) return;
        // A real event that arrived first must not be replaced by the snapshot.
        setPowerState((current) => current ?? state);
      })
      .catch((error) => debugLog(`[power] snapshot failed: ${String(error)}`));

    void powerService
      .subscribe((state) => {
        if (disposed) return;
        setPowerState(state);
        if (!compactPower) return;
        const debug = powerDebugEnabled();

        if (debug) {
          powerStage.current.receivedAt = performance.now();
          console.info(
            `[power] stage 3 received t=${Math.round(powerStage.current.receivedAt)}ms transition=${state.transition}`,
          );
        }

        // A percent-only drain must not create the bar (BUG 2).
        const action = reducePowerEvent(state, powerVisible.current);
        if (action === "ignore") {
          if (debug) console.info("[power] ignored: no visible slot");
          return;
        }

        const activity = powerActivity(state);
        if (action === "register") {
          register(activity);
          powerVisible.current = true;
          powerStage.current.visibleLogged = false;
          window.clearTimeout(powerHideTimer.current);
          powerHideTimer.current = window.setTimeout(stopPower, 4_000);
          if (debug) {
            powerStage.current.registeredAt = performance.now();
            console.info(
              `[power] stage 4 registered delta=${Math.round(
                powerStage.current.registeredAt - powerStage.current.receivedAt,
              )}ms`,
            );
          }
          return;
        }

        update("charging", {
          accent: activity.accent,
          leading: activity.leading,
          label: activity.label,
          trailing: activity.trailing,
        });
        if (debug) console.info("[power] updated percent (timer unchanged)");
      })
      .then((unsubscribe) => {
        if (disposed) unsubscribe();
        else stop = unsubscribe;
      })
      .catch((error) => console.error("power subscribe failed", error));

    return () => {
      disposed = true;
      stop?.();
      stopPower();
    };
  }, [settings.compactBar, settings.compactCharging, register, remove, update]);

  // New mic/camera usage is read locally by Rust from HKCU usage timestamps.
  // While the full panel is open the indicator is suppressed entirely so it
  // cannot pop the compact bar back up underneath the panel.
  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;

    if (expanded || !settings.compactBar || !settings.compactPrivacy) {
      remove("privacy");
      return;
    }

    void privacyService
      .subscribe((state) => {
        if (disposed || expandedRef.current) return;
        // Replace the previous slot so every new start gets a fresh 4 s TTL.
        remove("privacy");
        register(privacyActivity(state));
      })
      .then((unsubscribe) => {
        if (disposed) unsubscribe();
        else stop = unsubscribe;
      })
      .catch((error) => console.error("privacy subscribe failed", error));

    return () => {
      disposed = true;
      stop?.();
      remove("privacy");
    };
  }, [expanded, settings.compactBar, settings.compactPrivacy, register, remove]);

  // Debug-only: time from activity registration to the bar becoming visible.
  useEffect(() => {
    if (!powerDebugEnabled()) return;
    if (surface !== "compact" || topActivity?.id !== "charging") return;
    if (powerStage.current.visibleLogged || powerStage.current.registeredAt === 0) return;
    powerStage.current.visibleLogged = true;
    const delta = performance.now() - powerStage.current.registeredAt;
    console.info(
      `[power] stage 5 bar visible delta=${Math.round(delta)}ms${delta > 150 ? " (>150ms)" : ""}`,
    );
  }, [surface, topActivity]);

  // Fullscreen suppression mirrors the Rust hover trigger.
  useEffect(() => {
    if (!isTauriApp || !settings.compactBar || !settings.hideInFullscreen || expanded) {
      setFullscreenActive(false);
      return;
    }
    let cancelled = false;
    const check = () => {
      void isFullscreenAppActive().then((active) => {
        if (!cancelled) setFullscreenActive(active);
      });
    };
    check();
    const id = window.setInterval(check, 1000);
    return () => {
      cancelled = true;
      window.clearInterval(id);
    };
  }, [settings.compactBar, settings.hideInFullscreen, expanded]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void onOpenRequest((request) => {
      window.clearTimeout(hoverTimer.current);
      window.clearTimeout(leaveTimer.current);
      // Rust decides pinning: hover is unpinned, keyboard/tray are pinned.
      setPinned(request.pinned ?? request.source !== "hover");
      setExpanded(true);
      if (request.tab && isTabId(request.tab)) changeTab(request.tab);
      if (request.source === "alt") {
        // Best effort: Esc works without focus because Rust owns the hook.
        window.clearTimeout(focusTimer.current);
        focusTimer.current = window.setTimeout(focusNotchWindow, 80);
      }
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [changeTab]);

  const close = useCallback((reason: string = "unknown") => {
    debugLog(`[ui] close() reason=${reason} expanded=${expandedRef.current} pinned=${pinnedRef.current} tab=${tabRef.current}`);
    if (tabRef.current === "notes") void notesFlushRef.current();
    window.clearTimeout(focusTimer.current);
    window.clearTimeout(dissolveTimer.current);
    dissolveTimer.current = undefined;
    setPinned(false);
    setExpanded(false);
  }, []);

  // Global Alt+N is a toggle with one destination: Notes. A closed panel opens
  // pinned on the note chosen by the open rule; an open Notes tab flushes and
  // closes; any other open tab switches to Notes. It never creates a note.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void onOpenNotesRequest((request) => {
      window.clearTimeout(hoverTimer.current);
      window.clearTimeout(leaveTimer.current);
      const pinned = request.pinned ?? true;
      if (expandedRef.current && tabRef.current === "notes") {
        close("open-notes-toggle");
        return;
      }
      void notesFlushRef.current();
      setPinned(pinned);
      setExpanded(true);
      setTab("notes");
      window.clearTimeout(focusTimer.current);
      focusTimer.current = window.setTimeout(focusNotchWindow, 80);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [close]);

  /** Start/Record collapse the panel into the live bar after a short beat. */
  const collapseIntoBar = useCallback(() => {
    window.clearTimeout(dissolveTimer.current);
    dissolveTimer.current = window.setTimeout(() => close("dissolve-timer"), 450);
  }, [close]);

  /** Start/Restart only collapse when the compact timer bar is enabled. */
  const handleTimerStarted = useCallback(() => {
    const current = settingsRef.current;
    if (current.compactBar && current.compactTimer) collapseIntoBar();
  }, [collapseIntoBar]);

  // Pausing, resetting or finishing cancels a pending start-collapse.
  useEffect(() => {
    if (timer.state === "running") return;
    window.clearTimeout(dissolveTimer.current);
    dissolveTimer.current = undefined;
  }, [timer.state]);

  // Rust is the source of truth: double-Alt, Esc and outside clicks arrive as
  // close-request. The frontend obeys and clears the pin (close does both).
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void onCloseRequest((request) => {
      debugLog(`[ui] close-request handler source=${request?.source ?? "?"} expanded=${expandedRef.current} pinned=${pinnedRef.current}`);
      close(`close-request:${request?.source ?? "unknown"}`);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
      window.clearTimeout(focusTimer.current);
    };
  }, [close]);

  // Mock playback advances locally (browser prototype).
  useEffect(() => {
    if (!isMockMode || !playing || !track || scrubbing) return;
    const duration = trackSeconds(track);
    const id = window.setInterval(() => {
      setProgress((current) => {
        if (duration > 0 && current + 0.1 >= duration) {
          setTrackIndex((index) => (mockTracks.length ? (index + 1) % mockTracks.length : 0));
          return 0;
        }
        return current + 0.1;
      });
    }, 100);
    return () => window.clearInterval(id);
  }, [playing, track, mockTracks.length, scrubbing]);

  // Real playback: interpolate from the last state change (positionMs is only
  // sent when the track/status changes, not on every poll tick).
  useEffect(() => {
    if (isMockMode || !realTrack?.playing || scrubbing) return;
    const base = realTrack.positionMs ?? 0;
    const capturedAt = realTrack.capturedAtMs ?? Date.now();
    const rate = realTrack.playbackRate ?? 1;
    const duration = trackSeconds(realTrack);
    const id = window.setInterval(() => {
      const next = (base + (Date.now() - capturedAt) * rate) / 1000;
      setProgress(duration > 0 ? Math.min(next, duration) : next);
    }, 100);
    return () => window.clearInterval(id);
  }, [realTrack, scrubbing]);

  useEffect(() => {
    if (!recording) return;
    const id = window.setInterval(() => setRecordingTime((time) => time + 1), 1000);
    return () => window.clearInterval(id);
  }, [recording]);

  useEffect(() => {
    let lastAlt = 0;
    const toggleFromKeyboard = () => {
      if (expandedRef.current) {
        close();
      } else {
        window.clearTimeout(leaveTimer.current);
        setExpanded(true);
        setPinned(true);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Alt") {
        // The real app uses the Rust WH_KEYBOARD_LL hook; the JS sequence is
        // only for the browser prototype.
        if (isTauriApp) return;
        event.preventDefault();
        if (event.repeat || !settings.altAlt || settings.shortcut !== "Alt Alt") return;
        const now = Date.now();
        if (now - lastAlt <= 350) {
          toggleFromKeyboard();
          lastAlt = 0;
        } else {
          lastAlt = now;
        }
        return;
      }
      lastAlt = 0;
      if (event.key === "Escape") close("escape-key");
      if (!settings.altAlt || settings.shortcut === "Alt Alt" || event.repeat) return;
      const key =
        event.key === " "
          ? "Space"
          : event.key.length === 1
            ? event.key.toUpperCase()
            : event.key.replace("Control", "Ctrl");
      const pressed = [
        event.ctrlKey && key !== "Ctrl" ? "Ctrl" : "",
        event.altKey && key !== "Alt" ? "Alt" : "",
        event.shiftKey && key !== "Shift" ? "Shift" : "",
        event.metaKey && key !== "Meta" ? "Meta" : "",
        key,
      ]
        .filter(Boolean)
        .join(" + ");
      if (pressed === settings.shortcut) {
        event.preventDefault();
        toggleFromKeyboard();
      }
    };
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.key === "Alt") event.preventDefault();
    };
    const onPointer = (event: PointerEvent) => {
      if (
        expandedRef.current &&
        panelRef.current &&
        !panelRef.current.contains(event.target as Node)
      ) {
        debugLog(`[ui] pointerdown outside panel target=${(event.target as HTMLElement)?.tagName ?? "?"} pinned=${pinnedRef.current}`);
        close("pointerdown-outside");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("pointerdown", onPointer);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("pointerdown", onPointer);
    };
  }, [close, settings.altAlt, settings.shortcut]);

  // Runs after every listener effect above. Rust stays closed and queues
  // triggers until this fires, then the first plan is force-sent so both
  // sides start from the same state (startup notch bug).
  useEffect(() => {
    let cancelled = false;
    debugLog(`[ui] ready effect mounted visibility=${document.visibilityState}`);
    void uiReady()
      .then(() => {
        if (!cancelled) resend();
      })
      .catch((error) => console.error("ui_ready failed", error));
    return () => {
      cancelled = true;
    };
  }, [resend]);

  const openFromEdge = () => {
    // The real app opens from the Rust hot-zone poll; this 1 px strip only
    // drives the browser prototype.
    if (isTauriApp || !settingsRef.current.topEdge) return;
    window.clearTimeout(leaveTimer.current);
    window.clearTimeout(hoverTimer.current);
    hoverTimer.current = window.setTimeout(() => setExpanded(true), 180);
  };

  const enterPanel = (event?: ReactPointerEvent<HTMLDivElement>) => {
    if (event) pointerRef.current = { x: event.clientX, y: event.clientY };
    window.clearTimeout(leaveTimer.current);
    window.clearTimeout(hoverTimer.current);
    const hoverActivity = compactHoverActivity(topActivity, compact, expanded);
    if (hoverActivity) {
      changeTab(hoverActivity.expandTab ?? "home");
      setExpanded(true);
    }
  };

  const openPinnedFromBar = () => {
    window.clearTimeout(hoverTimer.current);
    window.clearTimeout(leaveTimer.current);
    changeTab(topActivity?.expandTab ?? "home");
    setPinned(true);
    setExpanded(true);
  };

  const barMaxWidth = topActivity?.maxWidth ?? COMPACT_BAR_MAX_WIDTH;
  const handleBarWidth = useCallback(
    (width: number) => {
      if (!compact) return;
      const next = Math.max(COMPACT_BAR_MIN_WIDTH, Math.min(barMaxWidth, width));
      setBarWidth((current) => (current === next ? current : next));
    },
    [barMaxWidth, compact],
  );

  const leaveTarget = (point?: { x: number; y: number }, source = "pointerleave") => {
    window.clearTimeout(hoverTimer.current);
    if (pinnedRef.current) return;
    if (point) pointerRef.current = point;
    window.clearTimeout(leaveTimer.current);
    leaveTimer.current = window.setTimeout(() => {
      if (pinnedRef.current) return;
      // A native resize can emit pointerleave while the cursor still sits
      // over the panel; only close when the pointer really ended up outside.
      const panel = panelRef.current;
      const last = pointerRef.current;
      if (panel && last && pointerInside(panel.getBoundingClientRect(), last)) return;
      debugLog(`[ui] leaveTarget collapse source=${source} expanded=${expandedRef.current} pinned=${pinnedRef.current} hasPoint=${Boolean(last)}`);
      setPinned(false);
      setExpanded(false);
    }, HOVER_LEAVE_GRACE_MS);
  };

  const skip = (direction: number) => {
    if (isMockMode) {
      if (mockTracks.length === 0) return;
      setTrackIndex((index) => (index + direction + mockTracks.length) % mockTracks.length);
      setProgress(0);
      return;
    }
    void (direction < 0 ? mediaService.prev() : mediaService.next());
  };

  const togglePlayback = (nextPlaying: boolean) => {
    // Optimistic; the next media-state is authoritative.
    setPlaying(nextPlaying);
    if (!isMockMode) void mediaService.toggle();
  };

  const scrub = (value: number) => {
    setScrubbing(true);
    setProgress(value);
  };

  const commitScrub = (value: number) => {
    setScrubbing(false);
    setProgress(value);
    if (isMockMode) return;
    // Keep interpolating from the dropped handle until the next event arrives.
    setRealTrack((current) =>
      current
        ? {
            ...current,
            positionMs: Math.round(value * 1000),
            capturedAtMs: Date.now(),
          }
        : current,
    );
    void mediaService.seek(Math.round(value * 1000));
  };

  const connectCalendar = (_provider: CalendarProvider) => {
    updateSettings({ ...settingsRef.current, noCalendars: false });
  };

  const disconnectCalendar = () => {
    updateSettings({ ...settingsRef.current, noCalendars: true });
  };

  const toggleCalendar = (accountId: string, calendarId: string, visible: boolean) => {
    void calendarReadService.setCalendarVisible(accountId, calendarId, visible);
  };

  const showEventNotice = (kind: "success" | "error", text: string) => {
    setEventNotice({ kind, text });
    window.clearTimeout(eventNoticeTimer.current);
    eventNoticeTimer.current = window.setTimeout(() => setEventNotice(null), 4000);
  };

  const openEventEditor = (event: CalendarEventView | null, fromHome: boolean) => {
    editorFromHome.current = fromHome;
    setCalendarEditor({ open: true, event });
  };

  /** Never reports success before the backend persisted and republished. */
  const saveCalendarEvent = async (id: string | null, draft: LocalEventDraft) => {
    if (id) await calendarReadService.updateEvent(id, draft);
    else await calendarReadService.addEvent(draft);
    await refreshCalendar();
    if (editorFromHome.current) {
      editorFromHome.current = false;
      showEventNotice("success", id ? "Event updated" : "Event saved");
      changeTab("home");
    }
  };

  const deleteCalendarEvent = async (event: CalendarEventView) => {
    await calendarReadService.deleteEvent(event.id);
    await refreshCalendar();
    if (editorFromHome.current) {
      editorFromHome.current = false;
      showEventNotice("success", "Event deleted");
      changeTab("home");
    }
  };

  const addEventFromHome = () => {
    openEventEditor(null, true);
    changeTab("calendar");
  };

  const editEventFromHome = (event: CalendarEventView) => {
    if (!event.isEditable) return;
    openEventEditor(event, true);
    changeTab("calendar");
  };

  const weather = {
    enabled: settings.weatherEnabled,
    location: settings.weatherLocation,
    snapshot: weatherSnapshot,
    loading: weatherLoading,
    error: weatherError,
  };

  const joinCalendarEvent = (event: CalendarEventView) => {
    joinMeeting(event.meetingUrl);
  };

  const musicActive = isMockMode ? playing : mediaReady && realTrack != null;

  const home = (
    <HomeView
      musicActive={musicActive}
      track={track}
      playing={playing}
      progress={progress}
      volume={volume}
      activeMiniBox={activeMiniBox}
      onSelectMiniBox={handleSelectMiniBox}
      events={upcomingEvents}
      calendarLoading={rawCalendarSnapshot === null && rawCalendarError === null}
      calendarError={rawCalendarError ?? calendarSnapshotError(rawCalendarSnapshot)}
      eventNotice={eventNotice}
      power={powerState}
      weather={weather}
      onPlayingChange={togglePlayback}
      onSkip={skip}
      onScrub={scrub}
      onScrubCommit={commitScrub}
      onVolumeChange={setVolume}
      onAddEvent={addEventFromHome}
      onJoinEvent={joinCalendarEvent}
      onEditEvent={editEventFromHome}
      onRefreshWeather={() => void refreshWeather(true)}
      onSetupWeather={() => changeTab("settings")}
      onWeatherAttribution={() =>
        void weatherService.openAttribution().catch(() => debugLog("weather link failed"))
      }
    />
  );

  const content: Record<TabId, React.ReactNode> = {
    home: <ErrorBoundary tab="Home">{home}</ErrorBoundary>,
    timer: (
      <ErrorBoundary tab="Timer">
        <TimerView timer={timer} onStarted={handleTimerStarted} />
      </ErrorBoundary>
    ),
    calendar: (
      <ErrorBoundary tab="Calendar">
        <CalendarView
          snapshot={calendarSnapshot}
          events={events}
          onAdd={() => {
            editorFromHome.current = false;
          }}
          onConnect={connectCalendar}
          onEdit={() => {
            editorFromHome.current = false;
          }}
          onSave={saveCalendarEvent}
          onDelete={deleteCalendarEvent}
          onToggleCalendar={toggleCalendar}
          onRefresh={() => void refreshCalendar()}
          onJoin={joinCalendarEvent}
          onImportStart={handlePickerStart}
          realMode={!isMockMode}
          editor={calendarEditor}
          onEditorChange={(next) => {
            if (!next.open) editorFromHome.current = false;
            setCalendarEditor(next);
          }}
        />
      </ErrorBoundary>
    ),
    notes: (
      <ErrorBoundary
        tab="Notes"
        showOpenNotesFolder
        onHeightChange={setNotesPanelHeight}
      >
        <NotesView
          session={noteSession}
          onHeightChange={setNotesPanelHeight}
          onFlushReady={registerNotesFlush}
        />
      </ErrorBoundary>
    ),
    capture: (
      <ErrorBoundary tab="Capture">
        <CaptureView
          recording={recording}
          elapsed={recordingTime}
          onRecordingChange={(value) => {
            setRecording(value);
            if (value) {
              setRecordingTime(0);
              if (settings.compactBar && settings.compactRecording) collapseIntoBar();
            } else {
              window.clearTimeout(dissolveTimer.current);
              dissolveTimer.current = undefined;
            }
          }}
        />
      </ErrorBoundary>
    ),
    settings: (
      <ErrorBoundary tab="Settings">
        <SettingsView
          settings={settings}
          snapshot={calendarSnapshot}
          hotkeyFailures={hotkeyFailures}
          onChange={updateSettings}
          onConnect={connectCalendar}
          onDisconnect={disconnectCalendar}
          onReconnect={() => updateSettings({ ...settingsRef.current, noCalendars: false })}
          onToggleCalendar={toggleCalendar}
          onRefresh={() => void refreshCalendar()}
          onRemoveImport={(calendarId) => calendarReadService.removeLocalImport(calendarId)}
          onImportStart={handlePickerStart}
          realMode={!isMockMode}
          onWeatherAttribution={() =>
            void weatherService.openAttribution().catch(() => debugLog("weather link failed"))
          }
        />
      </ErrorBoundary>
    ),
  };

  return (
    <div className="pointer-events-none fixed inset-x-0 top-0 z-50 h-0">
      {settings.topEdge && surface === "idle" && !transitioning && (
        <div
          aria-label="Open notch"
          className="pointer-events-auto absolute left-1/2 top-0 h-1 w-60 -translate-x-1/2"
          onPointerEnter={openFromEdge}
          onPointerLeave={() => leaveTarget()}
        />
      )}
      <motion.div
        ref={panelRef}
        role={expanded ? "dialog" : undefined}
        aria-label={expanded ? "Windows notch utility" : undefined}
        className={`absolute left-1/2 top-0 -translate-x-1/2 overflow-visible bg-black ${
          surface === "idle" ? "pointer-events-none" : "pointer-events-auto"
        } ${surface === "idle" ? "" : "shadow-[0_12px_34px_rgba(0,0,0,.36)]"}`}
        onPointerEnter={enterPanel}
        onPointerMove={(event) => {
          pointerRef.current = { x: event.clientX, y: event.clientY };
        }}
        onPointerLeave={(event) => leaveTarget({ x: event.clientX, y: event.clientY })}
        animate={{
          width:
            surface === "open"
              ? tab === "home"
                ? HOME_PANEL_WIDTH
                : DEFAULT_PANEL_WIDTH
              : surface === "compact"
                ? barWidth
                : IDLE_BAR_WIDTH,
          height:
            surface === "open"
              ? panelHeight
              : surface === "compact"
                ? COMPACT_BAR_HEIGHT
                : IDLE_BAR_HEIGHT,
          opacity: surface === "idle" ? 0 : 1,
          borderBottomLeftRadius: surface === "open" ? 22 : surface === "compact" ? 15 : 2,
          borderBottomRightRadius: surface === "open" ? 22 : surface === "compact" ? 15 : 2,
        }}
        transition={{
          width: surfaceTransition(reducedMotion),
          height: surfaceTransition(reducedMotion),
          borderBottomLeftRadius: surfaceTransition(reducedMotion),
          borderBottomRightRadius: surfaceTransition(reducedMotion),
          opacity: reducedMotion ? { duration: 0.15 } : { duration: 0.22, ease: CONTENT_EASE },
        }}
      >
        <AnimatePresence initial={false}>
          {surface === "open" ? (
            <motion.div
              key="panel"
              className="absolute inset-0 flex flex-col overflow-hidden px-2.5 pt-2.5"
              style={{
                borderBottomLeftRadius: "inherit",
                borderBottomRightRadius: "inherit",
              }}
              initial={reducedMotion ? { opacity: 0 } : { opacity: 0, y: 6, scale: 0.985 }}
              animate={reducedMotion ? { opacity: 1 } : { opacity: 1, y: 0, scale: 1 }}
              exit={
                reducedMotion
                  ? { opacity: 0, transition: { duration: 0.15 } }
                  : { opacity: 0, scale: 0.985, transition: { duration: 0.12 } }
              }
              transition={{ delay: reducedMotion ? 0 : 0.1, ...contentTransition(reducedMotion) }}
              onClick={(event) => {
                event.stopPropagation();
                if (!(event.target as HTMLElement).closest("button, input, textarea"))
                  setPinned(true);
              }}
            >
              <div className="shrink-0">
                <TopBar active={tab} onChange={changeTab} />
              </div>
              <div className="relative mt-1.5 min-h-0 flex-1">
                <AnimatePresence initial={false}>
                  <motion.div
                    key={tab}
                    className="absolute inset-x-0 top-0"
                    initial={{ opacity: 0 }}
                    animate={{ opacity: 1 }}
                    exit={{ opacity: 0 }}
                    transition={contentTransition(reducedMotion)}
                  >
                    {content[tab]}
                  </motion.div>
                </AnimatePresence>
              </div>
            </motion.div>
          ) : surface === "compact" && topActivity ? (
            <motion.div
              key="compact"
              className="absolute inset-x-0 top-0 flex h-[30px] justify-center"
              initial={reducedMotion ? { opacity: 0 } : { opacity: 0, scale: 1.03 }}
              animate={reducedMotion ? { opacity: 1 } : { opacity: 1, scale: 1 }}
              exit={
                reducedMotion
                  ? { opacity: 0, transition: { duration: 0.15 } }
                  : { opacity: 0, scale: 1.03, transition: { duration: 0.16 } }
              }
              transition={{ delay: reducedMotion ? 0 : 0.06, ...contentTransition(reducedMotion) }}
            >
              <CompactBar
                activity={topActivity}
                onWidthChange={handleBarWidth}
                onClick={openPinnedFromBar}
              />
            </motion.div>
          ) : null}
        </AnimatePresence>
      </motion.div>
    </div>
  );
}
