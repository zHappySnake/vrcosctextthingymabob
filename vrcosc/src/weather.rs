//! Current weather from Open-Meteo (free, no API key), fetched on a background thread.
//!
//! Templates ask for a location (the default from settings, or `{{Temp|Tokyo}}`); the
//! first ask registers it, the thread fetches it, and later renders read the cache.
//! Locations nobody has asked for in a while stop being refreshed.

use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(10 * 60);
const RETRY_AFTER_ERROR: Duration = Duration::from_secs(60);
const FORGET_AFTER: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Units {
    #[default]
    Metric,
    Imperial,
}

#[derive(Clone, Debug)]
pub struct Weather {
    /// Resolved place name, e.g. "Berlin, Germany".
    pub place: String,
    pub temp_c: f64,
    pub feels_c: f64,
    pub high_c: f64,
    pub low_c: f64,
    pub humidity: f64,
    pub wind_kmh: f64,
    pub code: u32,
    pub is_day: bool,
    /// Local time at the location, "HH:MM".
    pub sunrise: String,
    pub sunset: String,
}

#[derive(Clone, Debug)]
pub enum Entry {
    Loading,
    Ready(Weather),
    Failed(String),
}

struct Slot {
    entry: Entry,
    fetched_at: Option<Instant>,
    asked_at: Instant,
}

struct State {
    default_location: String,
    units: Units,
    slots: BTreeMap<String, Slot>,
    started: bool,
}

static STATE: Mutex<State> =
    Mutex::new(State { default_location: String::new(), units: Units::Metric, slots: BTreeMap::new(), started: false });
static WAKE: Condvar = Condvar::new();

/// Called by the UI whenever settings may have changed (cheap when nothing did).
pub fn configure(default_location: &str, units: Units) {
    let mut s = STATE.lock().unwrap();
    if s.default_location != default_location.trim() {
        s.default_location = default_location.trim().to_string();
    }
    s.units = units;
}

pub fn units() -> Units {
    STATE.lock().unwrap().units
}

/// Weather for `location`, or the default location when `None`. `None` means no location is set.
pub fn get(location: Option<&str>) -> Option<Entry> {
    let mut s = STATE.lock().unwrap();
    let loc = location.map(str::trim).unwrap_or(&s.default_location).to_string();
    if loc.is_empty() {
        return None;
    }
    let key = loc.to_lowercase();
    if !s.started {
        s.started = true;
        std::thread::Builder::new().name("weather".into()).spawn(run).expect("spawn weather thread");
    }
    let slot = s.slots.entry(key).or_insert_with(|| {
        WAKE.notify_one();
        Slot { entry: Entry::Loading, fetched_at: None, asked_at: Instant::now() }
    });
    slot.asked_at = Instant::now();
    Some(slot.entry.clone())
}

fn run() {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).build().into();
    let mut places: HashMap<String, Place> = HashMap::new();

    loop {
        // Pick one location that is due, without holding the lock while fetching.
        let due = {
            let mut s = STATE.lock().unwrap();
            s.slots.retain(|_, slot| slot.asked_at.elapsed() < FORGET_AFTER);
            let due = s.slots.iter().find_map(|(key, slot)| {
                let wait = match slot.entry {
                    Entry::Failed(_) => RETRY_AFTER_ERROR,
                    _ => REFRESH,
                };
                slot.fetched_at.is_none_or(|t| t.elapsed() >= wait).then(|| key.clone())
            });
            if due.is_none() {
                let _ = WAKE.wait_timeout(s, Duration::from_secs(5)).unwrap();
                continue;
            }
            due
        };
        let Some(key) = due else { continue };

        let result = match places.get(&key) {
            Some(p) => Ok(p.clone()),
            None => geocode(&agent, &key).inspect(|p| {
                places.insert(key.clone(), p.clone());
            }),
        }
        .and_then(|place| forecast(&agent, &place));

        let mut s = STATE.lock().unwrap();
        if let Some(slot) = s.slots.get_mut(&key) {
            slot.fetched_at = Some(Instant::now());
            slot.entry = match result {
                Ok(w) => Entry::Ready(w),
                // Keep showing the last good reading through a temporary network error.
                Err(e) => match &slot.entry {
                    Entry::Ready(_) if e.starts_with("network") => slot.entry.clone(),
                    _ => Entry::Failed(e),
                },
            };
        }
    }
}

#[derive(Clone, Debug)]
struct Place {
    name: String,
    lat: f64,
    lon: f64,
}

#[derive(Deserialize)]
struct GeoResponse {
    #[serde(default)]
    results: Vec<GeoResult>,
}

#[derive(Deserialize)]
struct GeoResult {
    name: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    country: String,
    #[serde(default)]
    country_code: String,
    #[serde(default)]
    admin1: String,
}

/// Accepts "Berlin", "Paris, US", "Springfield, Illinois" or "52.52, 13.41".
fn geocode(agent: &ureq::Agent, query: &str) -> Result<Place, String> {
    if let Some((a, b)) = query.split_once(',')
        && let (Ok(lat), Ok(lon)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>())
    {
        return Ok(Place { name: format!("{lat:.2}, {lon:.2}"), lat, lon });
    }
    let (name, qualifier) = match query.split_once(',') {
        Some((n, q)) => (n.trim(), Some(q.trim().to_lowercase())),
        None => (query.trim(), None),
    };
    let resp: GeoResponse = agent
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query("name", name)
        .query("count", "10")
        .query("language", "en")
        .call()
        .map_err(|e| format!("network: {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("bad geocoding reply: {e}"))?;
    let hit = resp
        .results
        .into_iter()
        .find(|r| {
            qualifier.as_deref().is_none_or(|q| {
                r.country_code.eq_ignore_ascii_case(q) || r.country.to_lowercase() == q || r.admin1.to_lowercase() == q
            })
        })
        .ok_or_else(|| format!("place not found: {query}"))?;
    let name = if hit.country.is_empty() { hit.name } else { format!("{}, {}", hit.name, hit.country) };
    Ok(Place { name, lat: hit.latitude, lon: hit.longitude })
}

#[derive(Deserialize)]
struct ForecastResponse {
    current: Current,
    daily: Daily,
}

#[derive(Deserialize)]
struct Current {
    temperature_2m: f64,
    apparent_temperature: f64,
    relative_humidity_2m: f64,
    wind_speed_10m: f64,
    weather_code: u32,
    is_day: u8,
}

#[derive(Deserialize)]
struct Daily {
    temperature_2m_max: Vec<f64>,
    temperature_2m_min: Vec<f64>,
    sunrise: Vec<String>,
    sunset: Vec<String>,
}

fn forecast(agent: &ureq::Agent, place: &Place) -> Result<Weather, String> {
    let r: ForecastResponse = agent
        .get("https://api.open-meteo.com/v1/forecast")
        .query("latitude", place.lat.to_string())
        .query("longitude", place.lon.to_string())
        .query("current", "temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day")
        .query("daily", "temperature_2m_max,temperature_2m_min,sunrise,sunset")
        .query("timezone", "auto")
        .query("forecast_days", "1")
        .call()
        .map_err(|e| format!("network: {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("bad forecast reply: {e}"))?;
    let first = |v: &[f64]| v.first().copied().unwrap_or(f64::NAN);
    // "2026-12-03T07:58" -> "07:58"
    let hhmm = |v: &[String]| v.first().and_then(|s| s.split_once('T')).map(|(_, t)| t.to_string()).unwrap_or_default();
    Ok(Weather {
        place: place.name.clone(),
        temp_c: r.current.temperature_2m,
        feels_c: r.current.apparent_temperature,
        high_c: first(&r.daily.temperature_2m_max),
        low_c: first(&r.daily.temperature_2m_min),
        humidity: r.current.relative_humidity_2m,
        wind_kmh: r.current.wind_speed_10m,
        code: r.current.weather_code,
        is_day: r.current.is_day != 0,
        sunrise: hhmm(&r.daily.sunrise),
        sunset: hhmm(&r.daily.sunset),
    })
}

/// WMO weather code -> (short description, emoji).
pub fn describe(code: u32, is_day: bool) -> (&'static str, &'static str) {
    match code {
        0 => ("Clear", if is_day { "☀️" } else { "🌙" }),
        1 => ("Mostly clear", if is_day { "🌤️" } else { "🌙" }),
        2 => ("Partly cloudy", "⛅"),
        3 => ("Overcast", "☁️"),
        45 | 48 => ("Fog", "🌫️"),
        51 | 53 | 55 => ("Drizzle", "🌦️"),
        56 | 57 => ("Freezing drizzle", "🌧️"),
        61 | 63 => ("Rain", "🌧️"),
        65 => ("Heavy rain", "🌧️"),
        66 | 67 => ("Freezing rain", "🌧️"),
        71 | 73 => ("Snow", "🌨️"),
        75 => ("Heavy snow", "❄️"),
        77 => ("Snow grains", "🌨️"),
        80 | 81 => ("Showers", "🌦️"),
        82 => ("Heavy showers", "⛈️"),
        85 | 86 => ("Snow showers", "🌨️"),
        95 => ("Thunderstorm", "⛈️"),
        96 | 99 => ("Thunderstorm, hail", "⛈️"),
        _ => ("Unknown", "🌡️"),
    }
}

pub fn temp(c: f64, units: Units) -> String {
    match units {
        // `+ 0.0` turns a rounded -0 into 0.
        Units::Metric => format!("{}°C", c.round() + 0.0),
        Units::Imperial => format!("{}°F", (c * 9.0 / 5.0 + 32.0).round() + 0.0),
    }
}

pub fn wind(kmh: f64, units: Units) -> String {
    match units {
        Units::Metric => format!("{kmh:.0} km/h"),
        Units::Imperial => format!("{:.0} mph", kmh / 1.609_344),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(temp(-0.3, Units::Metric), "0°C");
        assert_eq!(temp(21.6, Units::Metric), "22°C");
        assert_eq!(temp(0.0, Units::Imperial), "32°F");
        assert_eq!(wind(16.09344, Units::Imperial), "10 mph");
        assert_eq!(describe(0, false).1, "🌙");
    }

    #[test]
    fn coordinates_skip_geocoding() {
        let agent = ureq::Agent::new_with_defaults();
        let p = geocode(&agent, "52.52, 13.41").unwrap();
        assert_eq!((p.lat, p.lon), (52.52, 13.41));
    }

    /// Hits the real API: `cargo test -- --ignored weather_live --nocapture`
    #[test]
    #[ignore]
    fn weather_live() {
        let agent = ureq::Agent::new_with_defaults();
        for q in ["Berlin", "Paris, US", "Springfield, Illinois", "Nowhereville Xyz"] {
            match geocode(&agent, q).and_then(|p| forecast(&agent, &p)) {
                Ok(w) => println!("{q:24} -> {} | {} {} | feels {} | {}..{} | {}% | {} | sun {}-{}",
                    w.place, describe(w.code, w.is_day).1, temp(w.temp_c, Units::Metric), temp(w.feels_c, Units::Metric),
                    temp(w.low_c, Units::Metric), temp(w.high_c, Units::Metric), w.humidity, wind(w.wind_kmh, Units::Metric), w.sunrise, w.sunset),
                Err(e) => println!("{q:24} -> error: {e}"),
            }
        }
    }
}
