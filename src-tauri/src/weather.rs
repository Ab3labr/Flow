use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// Shown in the card and required by Open-Meteo's CC BY 4.0 attribution.
pub const ATTRIBUTION: &str = "Weather data by Open-Meteo";
pub const PROVIDER_URL: &str = "https://open-meteo.com/";

const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast";
const GEOCODE_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
/// Automatic refresh budget; a manual refresh bypasses it.
pub const CACHE_TTL_MS: i64 = 60 * 60 * 1000;
const MAX_HOURLY: usize = 4;
const MAX_RESULTS: usize = 5;

/// A place the person explicitly selected from geocoding results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherLocation {
  pub name: String,
  pub latitude: f64,
  pub longitude: f64,
  pub timezone: String,
  #[serde(default)]
  pub country: Option<String>,
  #[serde(default)]
  pub admin1: Option<String>,
}

impl WeatherLocation {
  /// Rejects hand-edited coordinates before they reach an outbound request.
  pub fn is_usable(&self) -> bool {
    !self.name.trim().is_empty()
      && self.name.chars().count() <= 120
      && self.latitude.is_finite()
      && (-90.0..=90.0).contains(&self.latitude)
      && self.longitude.is_finite()
      && (-180.0..=180.0).contains(&self.longitude)
      && !self.timezone.trim().is_empty()
      && self.timezone.chars().count() <= 80
  }

  fn cache_key(&self) -> String {
    format!("{:.5},{:.5}", self.latitude, self.longitude)
  }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherHour {
  pub time: String,
  pub temperature: Option<f64>,
  pub weather_code: Option<i64>,
  pub summary: String,
  pub is_day: bool,
  pub precipitation_probability: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherSnapshot {
  pub location_name: String,
  pub temperature: Option<f64>,
  pub apparent_temperature: Option<f64>,
  pub weather_code: Option<i64>,
  pub summary: String,
  pub is_day: bool,
  pub hourly: Vec<WeatherHour>,
  pub fetched_at_ms: i64,
  pub attribution: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherError {
  Disabled,
  NotConfigured,
  InvalidQuery,
  Unavailable,
}

impl WeatherError {
  /// Fixed copy only: transport and parsing details never reach the webview.
  pub fn message(self) -> &'static str {
    match self {
      Self::Disabled => "Weather is off",
      Self::NotConfigured => "Choose a city in Settings",
      Self::InvalidQuery => "Enter a city to search",
      Self::Unavailable => "Weather unavailable",
    }
  }
}

/// One HTTP GET with a hard timeout. Injected so parsing and gating are testable.
pub trait HttpGet {
  fn get(&self, url: &str) -> Result<String, String>;
}

/// Production client. Only the Windows build performs network I/O.
pub struct NetHttpGet;

#[cfg(windows)]
impl HttpGet for NetHttpGet {
  fn get(&self, url: &str) -> Result<String, String> {
    use std::sync::OnceLock;
    use std::time::Duration;

    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let agent = AGENT.get_or_init(|| {
      ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .tls_config(
          ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .build(),
        )
        .build()
        .into()
    });
    let mut response = agent.get(url).call().map_err(|error| error.to_string())?;
    response.body_mut().read_to_string().map_err(|error| error.to_string())
  }
}

#[cfg(not(windows))]
impl HttpGet for NetHttpGet {
  fn get(&self, _url: &str) -> Result<String, String> {
    Err("weather network is unsupported on this platform".to_string())
  }
}

#[derive(Deserialize)]
struct GeocodeResponse {
  #[serde(default)]
  results: Option<Vec<GeocodeResult>>,
}

#[derive(Deserialize)]
struct GeocodeResult {
  #[serde(default)]
  name: Option<String>,
  #[serde(default)]
  latitude: Option<f64>,
  #[serde(default)]
  longitude: Option<f64>,
  #[serde(default)]
  timezone: Option<String>,
  #[serde(default)]
  country: Option<String>,
  #[serde(default)]
  admin1: Option<String>,
}

#[derive(Deserialize)]
struct ForecastResponse {
  #[serde(default)]
  current: Option<CurrentBlock>,
  #[serde(default)]
  hourly: Option<HourlyBlock>,
}

#[derive(Deserialize)]
struct CurrentBlock {
  #[serde(default)]
  time: Option<String>,
  #[serde(default)]
  temperature_2m: Option<f64>,
  #[serde(default)]
  apparent_temperature: Option<f64>,
  #[serde(default)]
  weather_code: Option<i64>,
  #[serde(default)]
  is_day: Option<i64>,
}

#[derive(Deserialize, Default)]
struct HourlyBlock {
  #[serde(default)]
  time: Option<Vec<String>>,
  #[serde(default)]
  temperature_2m: Option<Vec<Option<f64>>>,
  #[serde(default)]
  weather_code: Option<Vec<Option<i64>>>,
  #[serde(default)]
  is_day: Option<Vec<Option<i64>>>,
  #[serde(default)]
  precipitation_probability: Option<Vec<Option<i64>>>,
}

/// Percent-encodes user input for the geocoding query string.
pub fn encode_query(value: &str) -> String {
  let mut encoded = String::with_capacity(value.len());
  for byte in value.as_bytes() {
    match byte {
      b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
        encoded.push(*byte as char)
      }
      b' ' => encoded.push_str("%20"),
      _ => encoded.push_str(&format!("%{byte:02X}")),
    }
  }
  encoded
}

pub fn geocode_url(query: &str) -> String {
  format!(
    "{GEOCODE_URL}?name={}&count={MAX_RESULTS}&language=en&format=json",
    encode_query(query.trim())
  )
}

/// `timezone=auto` keeps the response in the selected city's local time.
pub fn forecast_url(location: &WeatherLocation) -> String {
  format!(
    "{FORECAST_URL}?latitude={:.5}&longitude={:.5}&current=temperature_2m,apparent_temperature,weather_code,is_day&hourly=temperature_2m,weather_code,is_day,precipitation_probability&forecast_days=2&timezone=auto",
    location.latitude, location.longitude
  )
}

pub fn parse_geocode(body: &str) -> Result<Vec<WeatherLocation>, WeatherError> {
  let response: GeocodeResponse = serde_json::from_str(body).map_err(|_| WeatherError::Unavailable)?;
  let places = response
    .results
    .unwrap_or_default()
    .into_iter()
    .filter_map(|result| {
      let place = WeatherLocation {
        name: result.name?.trim().to_string(),
        latitude: result.latitude?,
        longitude: result.longitude?,
        timezone: result
          .timezone
          .filter(|value| !value.trim().is_empty())
          .unwrap_or_else(|| "UTC".to_string()),
        country: result.country.filter(|value| !value.trim().is_empty()),
        admin1: result.admin1.filter(|value| !value.trim().is_empty()),
      };
      place.is_usable().then_some(place)
    })
    .take(MAX_RESULTS)
    .collect();
  Ok(places)
}

/// WMO weather interpretation codes used by Open-Meteo.
pub fn weather_summary(code: Option<i64>, is_day: bool) -> String {
  let summary = match code {
    Some(0) => {
      if is_day {
        "Clear sky"
      } else {
        "Clear night"
      }
    }
    Some(1) => "Mainly clear",
    Some(2) => "Partly cloudy",
    Some(3) => "Overcast",
    Some(45) | Some(48) => "Fog",
    Some(51) => "Light drizzle",
    Some(53) => "Drizzle",
    Some(55) => "Heavy drizzle",
    Some(56) | Some(57) => "Freezing drizzle",
    Some(61) => "Light rain",
    Some(63) => "Rain",
    Some(65) => "Heavy rain",
    Some(66) | Some(67) => "Freezing rain",
    Some(71) => "Light snow",
    Some(73) => "Snow",
    Some(75) => "Heavy snow",
    Some(77) => "Snow grains",
    Some(80) => "Light showers",
    Some(81) => "Showers",
    Some(82) => "Heavy showers",
    Some(85) | Some(86) => "Snow showers",
    Some(95) => "Thunderstorm",
    Some(96) | Some(99) => "Thunderstorm with hail",
    _ => "Weather",
  };
  summary.to_string()
}

pub fn parse_forecast(
  body: &str,
  location: &WeatherLocation,
  fetched_at_ms: i64,
) -> Result<WeatherSnapshot, WeatherError> {
  let response: ForecastResponse =
    serde_json::from_str(body).map_err(|_| WeatherError::Unavailable)?;
  let current = response.current.ok_or(WeatherError::Unavailable)?;
  let hourly = response.hourly.unwrap_or_default();
  let times = hourly.time.unwrap_or_default();
  let temperatures = hourly.temperature_2m.unwrap_or_default();
  let codes = hourly.weather_code.unwrap_or_default();
  let days = hourly.is_day.unwrap_or_default();
  let probabilities = hourly.precipitation_probability.unwrap_or_default();

  let current_is_day = current.is_day.unwrap_or(1) != 0;
  let anchor = current
    .time
    .as_deref()
    .filter(|value| value.len() >= 13)
    .map(|value| &value[..13])
    .unwrap_or("");
  let mut entries = Vec::new();
  for (index, time) in times.iter().enumerate() {
    if !anchor.is_empty() && !time.starts_with(anchor) && time.as_str() < anchor {
      continue;
    }
    let code = codes.get(index).copied().flatten();
    let is_day = days.get(index).copied().flatten().unwrap_or(1) != 0;
    entries.push(WeatherHour {
      time: time.clone(),
      temperature: temperatures.get(index).copied().flatten(),
      weather_code: code,
      summary: weather_summary(code, is_day),
      is_day,
      precipitation_probability: probabilities.get(index).copied().flatten(),
    });
    if entries.len() == MAX_HOURLY {
      break;
    }
  }

  Ok(WeatherSnapshot {
    location_name: location.name.clone(),
    temperature: current.temperature_2m,
    apparent_temperature: current.apparent_temperature,
    weather_code: current.weather_code,
    summary: weather_summary(current.weather_code, current_is_day),
    is_day: current_is_day,
    hourly: entries,
    fetched_at_ms,
    attribution: ATTRIBUTION.to_string(),
  })
}

struct Cached {
  key: String,
  fetched_at_ms: i64,
  snapshot: WeatherSnapshot,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

fn cached(key: &str, now_ms: i64) -> Option<WeatherSnapshot> {
  let guard = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
  let entry = guard.as_ref()?;
  let age = now_ms.saturating_sub(entry.fetched_at_ms);
  (entry.key == key && age < CACHE_TTL_MS).then(|| entry.snapshot.clone())
}

fn store(key: String, now_ms: i64, snapshot: &WeatherSnapshot) {
  let mut guard = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
  *guard = Some(Cached {
    key,
    fetched_at_ms: now_ms,
    snapshot: snapshot.clone(),
  });
}

/// Geocoding runs only for an explicit search, and only while Weather is on.
pub fn search(
  http: &dyn HttpGet,
  enabled: bool,
  query: &str,
) -> Result<Vec<WeatherLocation>, WeatherError> {
  if !enabled {
    return Err(WeatherError::Disabled);
  }
  let query = query.trim();
  if query.is_empty() || query.chars().count() > 80 {
    return Err(WeatherError::InvalidQuery);
  }
  let body = http.get(&geocode_url(query)).map_err(|_| WeatherError::Unavailable)?;
  parse_geocode(&body)
}

/// Fetches the current conditions + a few hourly entries. A fresh cache entry is
/// reused unless `force` is set (the manual refresh action).
pub fn snapshot(
  http: &dyn HttpGet,
  enabled: bool,
  location: Option<WeatherLocation>,
  force: bool,
  now_ms: i64,
) -> Result<WeatherSnapshot, WeatherError> {
  if !enabled {
    return Err(WeatherError::Disabled);
  }
  let location = location.filter(WeatherLocation::is_usable).ok_or(WeatherError::NotConfigured)?;
  let key = location.cache_key();
  if !force {
    if let Some(snapshot) = cached(&key, now_ms) {
      return Ok(snapshot);
    }
  }
  let body = http
    .get(&forecast_url(&location))
    .map_err(|_| WeatherError::Unavailable)?;
  let snapshot = parse_forecast(&body, &location, now_ms)?;
  store(key, now_ms, &snapshot);
  Ok(snapshot)
}

#[cfg(test)]
mod tests {
  use super::*;

  struct MockHttp {
    response: Result<String, String>,
    urls: Mutex<Vec<String>>,
  }

  impl MockHttp {
    fn ok(body: &str) -> Self {
      Self {
        response: Ok(body.to_string()),
        urls: Mutex::new(Vec::new()),
      }
    }

    fn failing() -> Self {
      Self {
        response: Err("offline".to_string()),
        urls: Mutex::new(Vec::new()),
      }
    }

    fn calls(&self) -> Vec<String> {
      self.urls.lock().unwrap().clone()
    }
  }

  impl HttpGet for MockHttp {
    fn get(&self, url: &str) -> Result<String, String> {
      self.urls.lock().unwrap().push(url.to_string());
      self.response.clone()
    }
  }

  fn place(name: &str, lat: f64, lon: f64) -> WeatherLocation {
    WeatherLocation {
      name: name.to_string(),
      latitude: lat,
      longitude: lon,
      timezone: "Europe/Berlin".to_string(),
      country: Some("Germany".to_string()),
      admin1: None,
    }
  }

  const FORECAST: &str = r#"{
    "latitude": 52.52,
    "longitude": 13.41,
    "timezone": "Europe/Berlin",
    "current": {
      "time": "2026-12-10T14:30",
      "temperature_2m": 4.4,
      "apparent_temperature": 2.1,
      "weather_code": 3,
      "is_day": 1
    },
    "hourly": {
      "time": ["2026-12-10T13:00", "2026-12-10T14:00", "2026-12-10T15:00", "2026-12-10T16:00", "2026-12-10T17:00", "2026-12-10T18:00"],
      "temperature_2m": [4.8, 4.4, 4.1, 3.9, 3.5, 3.2],
      "weather_code": [3, 3, 61, 61, 71, null],
      "is_day": [1, 1, 1, 1, 0, 0],
      "precipitation_probability": [10, 20, 55, 60, 70, null]
    }
  }"#;

  #[test]
  fn geocode_parsing_keeps_usable_places_and_skips_incomplete_ones() {
    let body = r#"{
      "results": [
        { "name": "Berlin", "latitude": 52.52, "longitude": 13.41, "timezone": "Europe/Berlin", "country": "Germany", "admin1": "Land Berlin" },
        { "name": "Bad place", "latitude": 999, "longitude": 13.41, "timezone": "Europe/Berlin" },
        { "name": "", "latitude": 1, "longitude": 2, "timezone": "UTC" },
        { "name": "No coordinates", "timezone": "UTC" }
      ]
    }"#;
    let places = parse_geocode(body).unwrap();
    assert_eq!(places.len(), 1);
    assert_eq!(places[0].name, "Berlin");
    assert_eq!(places[0].timezone, "Europe/Berlin");
    assert_eq!(places[0].admin1.as_deref(), Some("Land Berlin"));
  }

  #[test]
  fn geocode_parsing_accepts_an_empty_or_missing_result_list() {
    assert!(parse_geocode(r#"{ "results": [] }"#).unwrap().is_empty());
    assert!(parse_geocode("{}").unwrap().is_empty());
    assert!(parse_geocode("not json").is_err());
  }

  #[test]
  fn geocode_url_encodes_the_typed_city() {
    assert_eq!(encode_query("New York"), "New%20York");
    assert_eq!(encode_query("Zürich"), "Z%C3%BCrich");
    assert_eq!(encode_query("a&b"), "a%26b");
    assert!(geocode_url("New York").contains("name=New%20York&count=5"));
  }

  #[test]
  fn forecast_parsing_uses_current_values_and_only_upcoming_hours() {
    let snapshot = parse_forecast(FORECAST, &place("Berlin", 52.52, 13.41), 1_000).unwrap();
    assert_eq!(snapshot.location_name, "Berlin");
    assert_eq!(snapshot.temperature, Some(4.4));
    assert_eq!(snapshot.apparent_temperature, Some(2.1));
    assert_eq!(snapshot.weather_code, Some(3));
    assert_eq!(snapshot.summary, "Overcast");
    assert!(snapshot.is_day);
    assert_eq!(snapshot.fetched_at_ms, 1_000);
    assert_eq!(snapshot.attribution, ATTRIBUTION);
    assert_eq!(
      snapshot.hourly.iter().map(|hour| hour.time.as_str()).collect::<Vec<_>>(),
      [
        "2026-12-10T14:00",
        "2026-12-10T15:00",
        "2026-12-10T16:00",
        "2026-12-10T17:00"
      ]
    );
    assert_eq!(snapshot.hourly[1].summary, "Light rain");
    assert_eq!(snapshot.hourly[2].summary, "Light rain");
    assert_eq!(snapshot.hourly[3].summary, "Light snow");
    assert!(!snapshot.hourly[3].is_day);
    assert_eq!(snapshot.hourly[2].precipitation_probability, Some(60));
  }

  #[test]
  fn forecast_parsing_keeps_missing_values_as_none() {
    let body = r#"{
      "current": { "time": "2026-12-10T14:30", "temperature_2m": null, "weather_code": null, "is_day": null },
      "hourly": {
        "time": ["2026-12-10T14:00", "2026-12-10T15:00"],
        "temperature_2m": [null],
        "weather_code": [],
        "is_day": [0]
      }
    }"#;
    let snapshot = parse_forecast(body, &place("Berlin", 52.52, 13.41), 2_000).unwrap();
    assert_eq!(snapshot.temperature, None);
    assert_eq!(snapshot.weather_code, None);
    assert_eq!(snapshot.summary, "Weather");
    assert!(snapshot.is_day);
    assert_eq!(snapshot.hourly.len(), 2);
    assert_eq!(snapshot.hourly[0].temperature, None);
    assert_eq!(snapshot.hourly[1].summary, "Weather");
    assert_eq!(snapshot.hourly[1].precipitation_probability, None);
  }

  #[test]
  fn forecast_parsing_needs_a_current_block() {
    assert_eq!(
      parse_forecast("{}", &place("Berlin", 52.52, 13.41), 0),
      Err(WeatherError::Unavailable)
    );
    assert_eq!(
      parse_forecast("nonsense", &place("Berlin", 52.52, 13.41), 0),
      Err(WeatherError::Unavailable)
    );
  }

  #[test]
  fn weather_codes_map_to_readable_descriptions() {
    assert_eq!(weather_summary(Some(0), true), "Clear sky");
    assert_eq!(weather_summary(Some(0), false), "Clear night");
    assert_eq!(weather_summary(Some(2), true), "Partly cloudy");
    assert_eq!(weather_summary(Some(45), true), "Fog");
    assert_eq!(weather_summary(Some(51), true), "Light drizzle");
    assert_eq!(weather_summary(Some(57), true), "Freezing drizzle");
    assert_eq!(weather_summary(Some(63), true), "Rain");
    assert_eq!(weather_summary(Some(75), true), "Heavy snow");
    assert_eq!(weather_summary(Some(82), true), "Heavy showers");
    assert_eq!(weather_summary(Some(95), true), "Thunderstorm");
    assert_eq!(weather_summary(Some(99), true), "Thunderstorm with hail");
    assert_eq!(weather_summary(Some(1234), true), "Weather");
    assert_eq!(weather_summary(None, true), "Weather");
  }

  #[test]
  fn disabled_weather_never_makes_a_request() {
    let http = MockHttp::ok(FORECAST);
    assert_eq!(
      snapshot(&http, false, Some(place("Berlin", 52.52, 13.41)), true, 0),
      Err(WeatherError::Disabled)
    );
    assert_eq!(search(&http, false, "Berlin"), Err(WeatherError::Disabled));
    assert!(http.calls().is_empty());
  }

  #[test]
  fn missing_location_never_makes_a_request() {
    let http = MockHttp::ok(FORECAST);
    assert_eq!(
      snapshot(&http, true, None, true, 0),
      Err(WeatherError::NotConfigured)
    );
    let invalid = place("", 52.52, 13.41);
    assert_eq!(
      snapshot(&http, true, Some(invalid), true, 0),
      Err(WeatherError::NotConfigured)
    );
    assert!(http.calls().is_empty());
  }

  #[test]
  fn snapshot_is_cached_for_an_hour_and_force_bypasses_the_cache() {
    let http = MockHttp::ok(FORECAST);
    // Unique coordinates keep this test independent of the global cache.
    let location = place("Cache town", 48.11, 11.11);
    let first = snapshot(&http, true, Some(location.clone()), false, 10_000).unwrap();
    let second = snapshot(&http, true, Some(location.clone()), false, 10_000 + CACHE_TTL_MS - 1).unwrap();
    assert_eq!(first, second);
    assert_eq!(http.calls().len(), 1);

    snapshot(&http, true, Some(location.clone()), true, 10_000 + 5).unwrap();
    assert_eq!(http.calls().len(), 2);

    snapshot(&http, true, Some(location), false, 10_000 + CACHE_TTL_MS * 2).unwrap();
    assert_eq!(http.calls().len(), 3);
  }

  #[test]
  fn network_failure_is_reported_as_unavailable() {
    let http = MockHttp::failing();
    assert_eq!(
      snapshot(&http, true, Some(place("Berlin", 52.52, 13.41)), true, 0),
      Err(WeatherError::Unavailable)
    );
    assert_eq!(search(&http, true, "Berlin"), Err(WeatherError::Unavailable));
  }

  #[test]
  fn forecast_url_contains_the_selected_coordinates() {
    let url = forecast_url(&place("Berlin", 52.52437, 13.41053));
    assert!(url.starts_with("https://api.open-meteo.com/v1/forecast?"));
    assert!(url.contains("latitude=52.52437"));
    assert!(url.contains("longitude=13.41053"));
    assert!(url.contains("timezone=auto"));
    assert!(url.contains("current=temperature_2m"));
  }
}
