import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { debugLog } from "./debugLog";
import { registerTauriListener } from "./listenerRegistry";
import type {
  NotchSettings,
  PowerState,
  PrivacyState,
  TimerSnapshot,
  Track,
  WeatherLocation,
  WeatherSnapshot,
} from "./types";

type AppSettings = {
  notch: NotchSettings;
  notesFolder: string | null;
  calendarAccounts: unknown[];
  timerCustomTimes: number[];
  timerDurationMs: number;
  timerLastCustomMs: number | null;
  timerSound: boolean;
};

/** Last value read from disk, so unrelated fields survive a notch-only save. */
let lastLoaded: AppSettings | null = null;

async function loadRaw(): Promise<AppSettings> {
  const settings = await invoke<AppSettings>("settings_get");
  lastLoaded = settings;
  return settings;
}

async function load(): Promise<NotchSettings> {
  return (await loadRaw()).notch;
}

async function save(settings: NotchSettings): Promise<void> {
  const base = lastLoaded ?? (await loadRaw());
  const next: AppSettings = { ...base, notch: settings };
  await invoke("settings_set", { settings: next });
  lastLoaded = next;
}

export const settingsService = { load, save };

/** Rust emits `power-state` only on AC/percent changes, never at startup. */
let powerStarted: Promise<void> | null = null;
const powerListeners = new Set<(state: PowerState) => void>();

function ensurePowerStarted(): Promise<void> {
  if (!powerStarted) {
    powerStarted = registerTauriListener(
      listen<PowerState>("power-state", (event) => {
        for (const listener of powerListeners) listener(event.payload);
      }),
    ).then(() => {
      debugLog("[ui] listener registered: power-state");
    });
  }
  return powerStarted;
}

export const powerService = {
  subscribe: async (handler: (state: PowerState) => void): Promise<() => void> => {
    await ensurePowerStarted();
    powerListeners.add(handler);
    return () => {
      powerListeners.delete(handler);
    };
  },
  /** One-shot startup reading; events only arrive on a later change. */
  snapshot: async (): Promise<PowerState | null> => {
    try {
      return await invoke<PowerState | null>("power_snapshot");
    } catch (error) {
      debugLog(`[power] snapshot failed: ${String(error)}`);
      return null;
    }
  },
};

/** Rust emits `privacy-state` only for new mic/camera usage starts. */
let privacyStarted: Promise<void> | null = null;
const privacyListeners = new Set<(state: PrivacyState) => void>();

function ensurePrivacyStarted(): Promise<void> {
  if (!privacyStarted) {
    privacyStarted = registerTauriListener(
      listen<PrivacyState>("privacy-state", (event) => {
        for (const listener of privacyListeners) listener(event.payload);
      }),
    ).then(() => {
      debugLog("[ui] listener registered: privacy-state");
    });
  }
  return privacyStarted;
}

export const privacyService = {
  subscribe: async (handler: (state: PrivacyState) => void): Promise<() => void> => {
    await ensurePrivacyStarted();
    privacyListeners.add(handler);
    return () => {
      privacyListeners.delete(handler);
    };
  },
};

/** Rust `media-state` / `media_snapshot` payload (docs/ARCHITECTURE.md). */
type MediaPayload = {
  title: string;
  artist: string;
  source: string;
  playing: boolean;
  playbackRate: number;
  positionMs: number;
  durationMs: number | null;
  artDataUrl: string | null;
  isMusicApp: boolean;
  isBrowser: boolean;
  albumTitle: string | null;
  capturedAtMs: number;
};

let mediaStarted: Promise<void> | null = null;
let mediaEventSeen = false;
let currentTrack: Track | null = null;
const mediaListeners = new Set<(track: Track | null) => void>();

function toTrack(payload: MediaPayload): Track {
  return {
    id: `${payload.title}|${payload.artist}|${payload.source}`,
    title: payload.title,
    artist: payload.artist,
    source: payload.source,
    // `durationMs: null` means "unknown"; MusicCard hides the bar for it.
    duration: payload.durationMs == null ? 0 : payload.durationMs / 1000,
    durationMs: payload.durationMs,
    colors: ["#3a3a3a", "#242424", "#141414"],
    artDataUrl: payload.artDataUrl,
    isMusicApp: payload.isMusicApp,
    isBrowser: payload.isBrowser,
    albumTitle: payload.albumTitle,
    playing: payload.playing,
    playbackRate: payload.playbackRate,
    positionMs: payload.positionMs,
    capturedAtMs: payload.capturedAtMs,
  };
}

function publishMedia(track: Track | null): void {
  currentTrack = track;
  for (const listener of mediaListeners) listener(track);
}

function isOlderThanCurrent(capturedAtMs: number | undefined): boolean {
  return (
    capturedAtMs != null &&
    currentTrack?.capturedAtMs != null &&
    capturedAtMs < currentTrack.capturedAtMs
  );
}

/** Listener first, then the initial snapshot, so no state change is missed. */
function ensureMediaStarted(): Promise<void> {
  if (mediaStarted) return mediaStarted;
  mediaStarted = (async () => {
    await registerTauriListener(
      listen<MediaPayload | null>("media-state", (event) => {
        // Pushed events are newer than any in-flight snapshot response.
        mediaEventSeen = true;
        if (!event.payload) {
          publishMedia(null);
          return;
        }
        if (isOlderThanCurrent(event.payload.capturedAtMs)) return;
        publishMedia(toTrack(event.payload));
      }),
    );
    debugLog("[ui] listener registered: media-state");

    try {
      const snapshot = await invoke<MediaPayload | null>("media_snapshot");
      // A `media-state` event may have landed while the command was in flight.
      if (mediaEventSeen) return;
      publishMedia(snapshot ? toTrack(snapshot) : null);
    } catch (error) {
      console.error("media_snapshot failed", error);
    }
  })();
  return mediaStarted;
}

export const mediaService = {
  /** Real mode never shows mock songs. */
  getTracks: (): Track[] => [],
  getSnapshot: async (): Promise<Track | null> => {
    await ensureMediaStarted();
    return currentTrack;
  },
  subscribe: async (handler: (track: Track | null) => void): Promise<() => void> => {
    await ensureMediaStarted();
    mediaListeners.add(handler);
    handler(currentTrack);
    return () => {
      mediaListeners.delete(handler);
    };
  },
  /** Rust runs these on the music thread and returns SMTC's bool result. */
  toggle: (): Promise<boolean> => command("media_toggle"),
  next: (): Promise<boolean> => command("media_next"),
  prev: (): Promise<boolean> => command("media_prev"),
  seek: (positionMs: number): Promise<boolean> =>
    command("media_seek", { positionMs: Math.round(positionMs) }),
};

async function command(name: string, args?: Record<string, unknown>): Promise<boolean> {
  try {
    return await invoke<boolean>(name, args);
  } catch (error) {
    console.error(`${name} failed`, error);
    return false;
  }
}

/**
 * Rust-authoritative timer. `timer-state` carries the full snapshot; commands
 * return the same payload, so whichever arrives last wins (`capturedAtMs`).
 */
const TIMER_PRESETS = [5, 10, 25];

let timerStarted: Promise<void> | null = null;
let timerSnapshot: TimerSnapshot | null = null;
const timerListeners = new Set<(snapshot: TimerSnapshot) => void>();

function publishTimer(snapshot: TimerSnapshot): void {
  if (timerSnapshot && snapshot.capturedAtMs < timerSnapshot.capturedAtMs) return;
  timerSnapshot = snapshot;
  for (const listener of timerListeners) listener(snapshot);
}

function ensureTimerStarted(): Promise<void> {
  if (timerStarted) return timerStarted;
  timerStarted = (async () => {
    await registerTauriListener(
      listen<TimerSnapshot>("timer-state", (event) => publishTimer(event.payload)),
    );
    debugLog("[ui] listener registered: timer-state");

    try {
      publishTimer(await invoke<TimerSnapshot>("timer_get"));
    } catch (error) {
      console.error("timer_get failed", error);
    }
  })();
  return timerStarted;
}

async function timerCommand(
  name: string,
  args?: Record<string, unknown>,
): Promise<TimerSnapshot | null> {
  try {
    const snapshot = await invoke<TimerSnapshot>(name, args);
    publishTimer(snapshot);
    return snapshot;
  } catch (error) {
    console.error(`${name} failed`, error);
    return null;
  }
}

/**
 * Weather lives entirely in Rust: the webview never contacts Open-Meteo and the
 * backend refuses both calls while Weather is off or no city is saved.
 */
export const weatherService = {
  search: (query: string): Promise<WeatherLocation[]> =>
    invoke<WeatherLocation[]>("weather_search", { query }),
  get: (force = false): Promise<WeatherSnapshot> =>
    invoke<WeatherSnapshot>("weather_snapshot", { force }),
  openAttribution: async (): Promise<void> => {
    await invoke<void>("weather_open_attribution");
  },
};

export const timerService = {
  getPresets: (): number[] => TIMER_PRESETS,
  get: async (): Promise<TimerSnapshot | null> => {
    await ensureTimerStarted();
    return timerSnapshot;
  },
  subscribe: async (handler: (snapshot: TimerSnapshot) => void): Promise<() => void> => {
    await ensureTimerStarted();
    if (timerSnapshot) handler(timerSnapshot);
    timerListeners.add(handler);
    return () => {
      timerListeners.delete(handler);
    };
  },
  set: (durationMs: number): Promise<TimerSnapshot | null> =>
    timerCommand("timer_set", { durationMs: Math.round(durationMs) }),
  start: (): Promise<TimerSnapshot | null> => timerCommand("timer_start"),
  pause: (): Promise<TimerSnapshot | null> => timerCommand("timer_pause"),
  resume: (): Promise<TimerSnapshot | null> => timerCommand("timer_resume"),
  reset: (): Promise<TimerSnapshot | null> => timerCommand("timer_reset"),
  adjust: (deltaMs: number): Promise<TimerSnapshot | null> =>
    timerCommand("timer_adjust", { deltaMs: Math.round(deltaMs) }),
  restart: (): Promise<TimerSnapshot | null> => timerCommand("timer_restart"),
};

/**
 * Notes are session-only: in-memory for this app launch, never read from or
 * written to disk. A fresh launch starts with an empty store. This avoids
 * stale disk watcher/autosave races and leaves no hidden retained notes.
 */
type SessionNote = { id: string; title: string; body: string; modifiedMs: number };
let sessionNotes: SessionNote[] = [];
let noteSeq = 0;
const notesListeners = new Set<(event: string) => void>();
function emitNotesChanged(): void {
  for (const listener of notesListeners) {
    try {
      listener("notes-changed");
    } catch {
      // Keep other listeners alive.
    }
  }
}

export const notesService = {
  subscribe: (handler: (event: string) => void): (() => void) => {
    notesListeners.add(handler);
    return () => {
      notesListeners.delete(handler);
    };
  },
  list: async (): Promise<Array<{ id: string; title: string; modifiedMs: number }>> =>
    [...sessionNotes]
      .sort((a, b) => b.modifiedMs - a.modifiedMs)
      .map(({ id, title, modifiedMs }) => ({ id, title, modifiedMs })),
  get: async (id: string): Promise<{ id: string; title: string; body: string; modifiedMs: number }> => {
    const note = sessionNotes.find((entry) => entry.id === id);
    if (!note) throw new Error("Note not found");
    return { ...note };
  },
  save: async (
    id: string | null,
    title: string,
    body: string,
  ): Promise<{ id: string | null; modifiedMs: number }> => {
    const modifiedMs = Date.now();
    const existing = id ? sessionNotes.find((entry) => entry.id === id) : null;
    if (existing) {
      existing.title = title;
      existing.body = body;
      existing.modifiedMs = modifiedMs;
      emitNotesChanged();
      return { id: existing.id, modifiedMs };
    }
    const created: SessionNote = { id: id ?? `session-note-${++noteSeq}`, title, body, modifiedMs };
    sessionNotes = [created, ...sessionNotes.filter((entry) => entry.id !== created.id)];
    emitNotesChanged();
    return { id: created.id, modifiedMs };
  },
  delete: async (id: string): Promise<void> => {
    sessionNotes = sessionNotes.filter((entry) => entry.id !== id);
    emitNotesChanged();
  },
  remove: async (id: string): Promise<void> => {
    sessionNotes = sessionNotes.filter((entry) => entry.id !== id);
    emitNotesChanged();
  },
  // Session-only: no persistent notes folder is exposed.
  openFolder: async (): Promise<void> => undefined,
  folderPath: async (): Promise<string> => "",
};
