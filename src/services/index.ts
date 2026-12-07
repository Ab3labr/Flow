import { isMockMode } from "./env";
import * as mock from "./mockServices";
import {
  mediaService as tauriMediaService,
  powerService as tauriPowerService,
  privacyService as tauriPrivacyService,
  settingsService as tauriSettingsService,
  timerService as tauriTimerService,
  notesService as tauriNotesService,
} from "./tauriServices";

export * from "./types";
export { performanceService } from "./performanceService";

// Settings, now-playing, power and timer events have real implementations so
// far; the rest stay mock until their phases land.
export const mediaService = isMockMode ? mock.mediaService : tauriMediaService;
export const powerService = isMockMode ? mock.powerService : tauriPowerService;
export const privacyService = isMockMode ? mock.privacyService : tauriPrivacyService;
export const calendarService = mock.calendarService;
export const timerService = isMockMode ? mock.timerService : tauriTimerService;
export const captureService = mock.captureService;
export const noteService = isMockMode ? mock.noteService : tauriNotesService;

export const settingsService = isMockMode ? mock.settingsService : tauriSettingsService;
