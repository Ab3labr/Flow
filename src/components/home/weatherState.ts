import type { WeatherLocation, WeatherSnapshot } from "../../services/types";

/** Which body the Weather card renders. Pure so the Notch stays thin. */
export type WeatherCardMode = "off" | "setup" | "loading" | "ready" | "error";

export function shouldLoadWeather(
  enabled: boolean,
  location: WeatherLocation | null | undefined,
): boolean {
  return enabled && location != null;
}

export function weatherCardMode({
  enabled,
  location,
  snapshot,
  loading,
  error,
}: {
  enabled: boolean;
  location: WeatherLocation | null;
  snapshot: WeatherSnapshot | null;
  loading: boolean;
  error: string | null;
}): WeatherCardMode {
  if (!enabled) return "off";
  if (!location) return "setup";
  if (error && !snapshot && !loading) return "error";
  if (snapshot) return "ready";
  return "loading";
}

/** Missing or non-finite readings render as an em dash, never `NaN`. */
export function formatWeatherTemperature(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value)) return "--°";
  return `${Math.round(value)}°`;
}

/** `2026-12-10T15:00` -> `15:00`; anything unexpected stays hidden. */
export function formatWeatherHour(time: string): string {
  const match = /T(\d{2}):(\d{2})/.exec(time);
  return match ? `${match[1]}:${match[2]}` : "";
}

export const WEATHER_OFF_COPY = "Weather is off";
export const WEATHER_SETUP_COPY = "Set up Weather in Settings";
export const WEATHER_ERROR_COPY = "Weather unavailable";
export const WEATHER_DISCLOSURE =
  "Searching and loading weather sends the city you type or the saved coordinates to Open-Meteo. Nothing else leaves your PC.";
