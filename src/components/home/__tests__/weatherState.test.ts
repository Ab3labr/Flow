import assert from "node:assert/strict";
import { test } from "node:test";
import {
  formatWeatherHour,
  formatWeatherTemperature,
  shouldLoadWeather,
  weatherCardMode,
} from "../weatherState.ts";
import type { WeatherLocation, WeatherSnapshot } from "../../../services/types.ts";

const location: WeatherLocation = {
  name: "Berlin",
  latitude: 52.52,
  longitude: 13.41,
  timezone: "Europe/Berlin",
  country: "Germany",
  admin1: null,
};

const snapshot: WeatherSnapshot = {
  locationName: "Berlin",
  temperature: 4.4,
  apparentTemperature: 2.1,
  weatherCode: 3,
  summary: "Overcast",
  isDay: true,
  hourly: [],
  fetchedAtMs: 1,
  attribution: "Weather data by Open-Meteo",
};

test("weather only loads when it is enabled and a city was chosen", () => {
  assert.equal(shouldLoadWeather(false, location), false);
  assert.equal(shouldLoadWeather(true, null), false);
  assert.equal(shouldLoadWeather(true, location), true);
});

test("the card never reports ready without a snapshot", () => {
  const base = { enabled: true, location, snapshot: null, loading: false, error: null };
  assert.equal(weatherCardMode(base), "loading");
  assert.equal(weatherCardMode({ ...base, error: "Weather unavailable" }), "error");
  assert.equal(weatherCardMode({ ...base, loading: true }), "loading");
  assert.equal(weatherCardMode({ ...base, snapshot }), "ready");
});

test("the card explains off and unconfigured states", () => {
  assert.equal(
    weatherCardMode({ enabled: false, location: null, snapshot: null, loading: false, error: null }),
    "off",
  );
  assert.equal(
    weatherCardMode({ enabled: true, location: null, snapshot: null, loading: false, error: null }),
    "setup",
  );
});

test("missing temperatures render as an em dash instead of NaN", () => {
  assert.equal(formatWeatherTemperature(null), "--°");
  assert.equal(formatWeatherTemperature(Number.NaN), "--°");
  assert.equal(formatWeatherTemperature(4.4), "4°");
  assert.equal(formatWeatherTemperature(-2.6), "-3°");
});

test("hourly labels come from the provider timestamp only", () => {
  assert.equal(formatWeatherHour("2026-12-10T15:00"), "15:00");
  assert.equal(formatWeatherHour("2026-12-10T07:00"), "07:00");
  assert.equal(formatWeatherHour("garbage"), "");
});
