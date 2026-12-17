import { isMockMode } from "./env";
import { createMockCalendarReadService } from "./mockCalendarReadService";
import * as mock from "./mockServices";
import { calendarService as tauriCalendarService } from "./tauriCalendarService";
import {
  mediaService as tauriMediaService,
  powerService as tauriPowerService,
  privacyService as tauriPrivacyService,
  settingsService as tauriSettingsService,
  timerService as tauriTimerService,
  notesService as tauriNotesService,
  weatherService as tauriWeatherService,
} from "./tauriServices";

export * from "./types";
export { performanceService } from "./performanceService";

// Settings, now-playing, power and timer events have real implementations so
// far; the rest stay mock until their phases land.
export const mediaService = isMockMode ? mock.mediaService : tauriMediaService;
export const powerService = isMockMode ? mock.powerService : tauriPowerService;
export const privacyService = isMockMode ? mock.privacyService : tauriPrivacyService;
// Legacy UI still calls the mock facade until Phase 6B rewires the components.
export const calendarService = mock.calendarService;

/** Canonical Calendar read model; mock mode keeps the demo fixtures. */
export const calendarReadService = isMockMode
  ? createMockCalendarReadService()
  : tauriCalendarService;
export const timerService = isMockMode ? mock.timerService : tauriTimerService;
export const captureService = mock.captureService;
export const noteService = isMockMode ? mock.noteService : tauriNotesService;
export const weatherService = isMockMode ? mock.weatherService : tauriWeatherService;

export const settingsService = isMockMode ? mock.settingsService : tauriSettingsService;
