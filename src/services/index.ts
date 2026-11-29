import { isMockMode } from "./env";
import * as mock from "./mockServices";
import {
  calendarService as tauriCalendarService,
  selectCalendarReadService,
} from "./tauriCalendarService";
import {
  mediaService as tauriMediaService,
  powerService as tauriPowerService,
  privacyService as tauriPrivacyService,
  settingsService as tauriSettingsService,
  timerService as tauriTimerService,
  notesService as tauriNotesService,
} from "./tauriServices";

export * from "./types";

// Settings, now-playing, power and timer events have real implementations so
// far; the rest stay mock until their phases land.
export const mediaService = isMockMode ? mock.mediaService : tauriMediaService;
export const powerService = isMockMode ? mock.powerService : tauriPowerService;
export const privacyService = isMockMode ? mock.privacyService : tauriPrivacyService;
// Legacy UI still calls the mock facade until Phase 6B rewires the components.
export const calendarService = mock.calendarService;

/** Phase 6A read model; Task 4B switches calendar consumers to this export. */
export const calendarReadService = selectCalendarReadService(
  isMockMode,
  mock.calendarService,
  tauriCalendarService,
);
export const timerService = isMockMode ? mock.timerService : tauriTimerService;
export const captureService = mock.captureService;
export const noteService = isMockMode ? mock.noteService : tauriNotesService;

export const settingsService = isMockMode ? mock.settingsService : tauriSettingsService;
