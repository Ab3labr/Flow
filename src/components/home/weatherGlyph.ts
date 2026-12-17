/**
 * Weather condition mapping for the Home card.
 * WMO weather interpretation codes (Open-Meteo) -> a small icon kind.
 */

export type WeatherGlyphKind =
  | "clear-day"
  | "clear-night"
  | "partly-day"
  | "partly-night"
  | "cloudy"
  | "fog"
  | "drizzle"
  | "rain"
  | "snow"
  | "thunderstorm"
  | "unknown";

/** Human-readable condition, used for the icon title and tests. */
export const WEATHER_GLYPH_LABELS: Record<WeatherGlyphKind, string> = {
  "clear-day": "Clear sky",
  "clear-night": "Clear night",
  "partly-day": "Partly cloudy",
  "partly-night": "Partly cloudy at night",
  cloudy: "Cloudy",
  fog: "Fog",
  drizzle: "Drizzle",
  rain: "Rain",
  snow: "Snow",
  thunderstorm: "Thunderstorm",
  unknown: "Weather",
};

/**
 * WMO weather interpretation codes used by Open-Meteo, grouped into the
 * conditions the card can draw. Unknown or missing codes fall back to cloud.
 */
export function weatherGlyphKind(code: number | null, isDay: boolean): WeatherGlyphKind {
  if (code == null || !Number.isFinite(code)) return "unknown";
  if (code === 0) return isDay ? "clear-day" : "clear-night";
  if (code === 1) return isDay ? "clear-day" : "clear-night";
  if (code === 2) return isDay ? "partly-day" : "partly-night";
  if (code === 3) return "cloudy";
  if (code === 45 || code === 48) return "fog";
  if (code >= 51 && code <= 57) return "drizzle";
  if (code >= 61 && code <= 67) return "rain";
  if (code >= 71 && code <= 77) return "snow";
  if (code >= 80 && code <= 82) return "rain";
  if (code === 85 || code === 86) return "snow";
  if (code >= 95 && code <= 99) return "thunderstorm";
  return "unknown";
}

export const WEATHER_GLYPH_KINDS: WeatherGlyphKind[] = [
  "clear-day",
  "clear-night",
  "partly-day",
  "partly-night",
  "cloudy",
  "fog",
  "drizzle",
  "rain",
  "snow",
  "thunderstorm",
  "unknown",
];