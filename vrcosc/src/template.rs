//! `{{Variable}}` substitution and `[[optional sections]]`. Add new variables to `VARIABLES`
//! and `lookup`.

use crate::model::{MAX_CHARS, MAX_LINES};
use crate::{headset, heart, music, slimevr, sysstats, weather};
use std::ops::Range;

/// Where a variable gets its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Source {
    Time,
    Weather,
    Music,
    Heart,
    Trackers,
    Headset,
    Computer,
}

impl Source {
    pub const ALL: [Self; 7] =
        [Self::Time, Self::Weather, Self::Music, Self::Heart, Self::Trackers, Self::Headset, Self::Computer];

    pub fn label(self) -> &'static str {
        match self {
            Self::Time => "Time",
            Self::Weather => "Weather",
            Self::Music => "Music",
            Self::Heart => "Heart rate",
            Self::Trackers => "Trackers",
            Self::Headset => "Headset",
            Self::Computer => "Computer",
        }
    }

    /// What it's for, and what it needs.
    pub fn about(self) -> &'static str {
        match self {
            Self::Time => "The time, date and day of the week",
            Self::Weather => "The weather in your city",
            Self::Music => "Your song from Spotify in Chrome, or YTMDesktop",
            Self::Heart => "Your pulse, from an Apple Watch or chest strap",
            Self::Trackers => "Battery and number of your SlimeVR trackers",
            Self::Headset => "Battery of your VR headset",
            Self::Computer => "How busy your computer is",
        }
    }
}

pub struct VarInfo {
    pub name: &'static str,
    /// What it's called in the app.
    pub label: &'static str,
    pub source: Source,
    pub description: &'static str,
}

pub const VARIABLES: &[VarInfo] = &[
    VarInfo { name: "Time", label: "Time", source: Source::Time, description: "Local time, 24h (14:05). Time|Europe/Berlin for another zone" },
    VarInfo { name: "Time12", label: "Time (AM/PM)", source: Source::Time, description: "Local time, 12h (2:05 PM). Accepts |Zone too" },
    VarInfo { name: "Date", label: "Date", source: Source::Time, description: "Local date (2026-11-29). Accepts |Zone too" },
    VarInfo { name: "Weekday", label: "Day of the week", source: Source::Time, description: "Day of the week (Sunday). Accepts |Zone too" },
    VarInfo { name: "Weather", label: "Weather", source: Source::Weather, description: "Conditions and temperature (Partly cloudy, 12°C). Weather|Tokyo for another place" },
    VarInfo { name: "WeatherIcon", label: "Weather emoji", source: Source::Weather, description: "Weather emoji (⛅)" },
    VarInfo { name: "Condition", label: "Conditions", source: Source::Weather, description: "Weather conditions (Partly cloudy)" },
    VarInfo { name: "Temp", label: "Temperature", source: Source::Weather, description: "Temperature (12°C)" },
    VarInfo { name: "FeelsLike", label: "Feels like", source: Source::Weather, description: "Feels-like temperature (9°C)" },
    VarInfo { name: "TempHigh", label: "Today's high", source: Source::Weather, description: "Today's high (14°C)" },
    VarInfo { name: "TempLow", label: "Today's low", source: Source::Weather, description: "Today's low (6°C)" },
    VarInfo { name: "Humidity", label: "Humidity in %", source: Source::Weather, description: "Relative humidity in % (65)" },
    VarInfo { name: "Wind", label: "Wind", source: Source::Weather, description: "Wind speed (12 km/h)" },
    VarInfo { name: "Sunrise", label: "Sunrise", source: Source::Weather, description: "Sunrise at the place, local time (07:58)" },
    VarInfo { name: "Sunset", label: "Sunset", source: Source::Weather, description: "Sunset at the place, local time (16:02)" },
    VarInfo { name: "WeatherPlace", label: "City", source: Source::Weather, description: "The place the weather is for (Berlin, Germany)" },
    VarInfo { name: "Heartbeat", label: "Heart rate", source: Source::Heart, description: "Heart rate in bpm (72), from an Apple Watch via HeartCast" },
    VarInfo { name: "TrackerBattery", label: "Tracker battery in %", source: Source::Trackers, description: "Average SlimeVR tracker charge in % (78)" },
    VarInfo { name: "TrackersActive", label: "Trackers on", source: Source::Trackers, description: "SlimeVR trackers sending data (5)" },
    VarInfo { name: "TrackersTotal", label: "Trackers in total", source: Source::Trackers, description: "SlimeVR trackers seen since the server started (6)" },
    VarInfo { name: "HMDBattery", label: "Headset battery in %", source: Source::Headset, description: "VR headset charge in % (64), from SteamVR, WiVRn or Monado" },
    VarInfo { name: "Uptime", label: "Computer on for", source: Source::Computer, description: "Time since boot (3h 12m)" },
    VarInfo { name: "CPU", label: "Processor (CPU) use in %", source: Source::Computer, description: "CPU usage in % (23)" },
    VarInfo { name: "CPUTemp", label: "Processor (CPU) heat in °C", source: Source::Computer, description: "CPU temperature in °C (54)" },
    VarInfo { name: "CPUName", label: "Processor (CPU) name", source: Source::Computer, description: "CPU model" },
    VarInfo { name: "RAMUsed", label: "Memory (RAM) used, GB", source: Source::Computer, description: "RAM in use, GB (12.3)" },
    VarInfo { name: "RAMFree", label: "Memory (RAM) free, GB", source: Source::Computer, description: "RAM available, GB (19.0)" },
    VarInfo { name: "RAMTotal", label: "Memory (RAM) size, GB", source: Source::Computer, description: "Installed RAM, GB (31.3)" },
    VarInfo { name: "RAMPercent", label: "Memory (RAM) use in %", source: Source::Computer, description: "RAM in use, % (39)" },
    VarInfo { name: "SwapUsed", label: "Swap used, GB", source: Source::Computer, description: "Swap in use, GB (0.5)" },
    VarInfo { name: "SwapTotal", label: "Swap size, GB", source: Source::Computer, description: "Swap size, GB (8.0)" },
    VarInfo { name: "SwapPercent", label: "Swap use in %", source: Source::Computer, description: "Swap in use, % (6)" },
    VarInfo { name: "GPU", label: "Graphics card (GPU) use in %", source: Source::Computer, description: "GPU usage in % (87)" },
    VarInfo { name: "GPUName", label: "Graphics card (GPU) name", source: Source::Computer, description: "GPU model" },
    VarInfo { name: "VRAMUsed", label: "Graphics memory used, GB", source: Source::Computer, description: "VRAM in use, GB (5.1)" },
    VarInfo { name: "VRAMFree", label: "Graphics memory free, GB", source: Source::Computer, description: "VRAM free, GB (2.9)" },
    VarInfo { name: "VRAMTotal", label: "Graphics memory size, GB", source: Source::Computer, description: "VRAM size, GB (8.0)" },
    VarInfo { name: "VRAMPercent", label: "Graphics memory use in %", source: Source::Computer, description: "VRAM in use, % (64)" },
    VarInfo { name: "CurrentSong", label: "Song and artist", source: Source::Music, description: "Artist – Title from Spotify or YTMDesktop. Empty when nothing plays" },
    VarInfo { name: "Song", label: "Song title", source: Source::Music, description: "Song title" },
    VarInfo { name: "Artist", label: "Artist", source: Source::Music, description: "Song artist(s)" },
    VarInfo { name: "Album", label: "Album", source: Source::Music, description: "Song album" },
    VarInfo { name: "SongElapsed", label: "Time into the song", source: Source::Music, description: "Time into the song (1:23)" },
    VarInfo { name: "SongLength", label: "Song length", source: Source::Music, description: "Song length (3:45)" },
    VarInfo { name: "SongRemaining", label: "Time left in the song", source: Source::Music, description: "Time left (2:22)" },
    VarInfo { name: "SongProgress", label: "Song progress in %", source: Source::Music, description: "Progress in % (37)" },
    VarInfo { name: "SongBar", label: "Song progress bar", source: Source::Music, description: "Progress bar (━━━●──────). SongBar|20 for a longer one" },
    VarInfo { name: "SongStatus", label: "Play or pause symbol", source: Source::Music, description: "▶ when playing, ⏸ when paused" },
];

/// Shown for a stat the system doesn't report (no GPU, no temperature sensor, ...).
const NA: &str = "N/A";
/// Shown while the first value is still loading.
const LOADING: &str = "…";

/// Resolve `Name` or `Name|arg`. `None` leaves the `{{placeholder}}` in place.
fn lookup(expr: &str) -> Option<String> {
    let (name, arg) = match expr.split_once('|') {
        Some((n, a)) => (n.trim(), Some(a.trim())),
        None => (expr, None),
    };
    match name {
        "Time" | "Time12" | "Date" | "Weekday" => {
            let fmt = match name {
                "Time" => "%H:%M",
                "Time12" => "%-I:%M %p",
                "Date" => "%Y-%m-%d",
                _ => "%A",
            };
            match arg {
                None => Some(chrono::Local::now().format(fmt).to_string()),
                // An unknown zone leaves the placeholder visible so the typo is obvious.
                Some(zone) => {
                    let tz: chrono_tz::Tz = zone.parse().ok()?;
                    Some(chrono::Utc::now().with_timezone(&tz).format(fmt).to_string())
                }
            }
        }
        "SongBar" => {
            let width = match arg {
                None => 10,
                Some(a) => a.parse::<usize>().ok().filter(|w| (2..=40).contains(w))?,
            };
            Some(music::song().and_then(|s| Some(progress_bar(s.position_ms()?, s.update.duration_ms?, width))).unwrap_or_default())
        }
        "Weather" | "WeatherIcon" | "Condition" | "Temp" | "FeelsLike" | "TempHigh" | "TempLow" | "Humidity"
        | "Wind" | "Sunrise" | "Sunset" | "WeatherPlace" => Some(weather_var(name, arg)),
        _ if arg.is_some() => None,
        "Heartbeat" => Some(heart::bpm().map_or_else(|| NA.into(), |b| b.to_string())),
        "TrackerBattery" => Some(tracker_stat(|t| t.battery.map(usize::from))),
        "TrackersActive" => Some(tracker_stat(|t| Some(t.active))),
        "TrackersTotal" => Some(tracker_stat(|t| Some(t.total))),
        "HMDBattery" => Some(headset::headset().and_then(|h| h.battery).map_or_else(|| NA.into(), |b| b.to_string())),
        _ => song_var(name).or_else(|| stat(name)),
    }
}

fn has_data(value: &str) -> bool {
    !(value.is_empty() || value == NA || value == LOADING)
}

/// Current value of `Name` or `Name|arg`, or `None` if it has no data right now or doesn't exist.
pub fn value(expr: &str) -> Option<String> {
    lookup(expr).filter(|v| has_data(v))
}

/// The sources of the variables in a text, each once.
pub fn sources(template: &str) -> Vec<Source> {
    let mut out = Vec::new();
    for (_, token) in tokens(template) {
        if let Token::Variable(source) = token
            && !out.contains(&source)
        {
            out.push(source);
        }
    }
    out
}

/// What a stretch of clip text is, for highlighting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Text,
    Variable(Source),
    /// `{{Something}}` that isn't a variable and will be sent as written.
    Unknown,
    /// The `[[` or `]]` around an optional section.
    Bracket,
}

/// Split clip text into consecutive byte ranges that cover all of it.
pub fn tokens(template: &str) -> Vec<(Range<usize>, Token)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some((before, section, after)) = next_section(&template[at..]) {
        let open = at + before.len();
        let inner = open + 2..open + 2 + section.len();
        let bracket = if render_variables(section).has_variable { Token::Bracket } else { Token::Text };
        variable_tokens(template, at..open, &mut out);
        out.push((open..inner.start, bracket));
        variable_tokens(template, inner.clone(), &mut out);
        out.push((inner.end..inner.end + 2, bracket));
        at = template.len() - after.len();
    }
    variable_tokens(template, at..template.len(), &mut out);
    out
}

fn variable_tokens(template: &str, range: Range<usize>, out: &mut Vec<(Range<usize>, Token)>) {
    let mut at = range.start;
    while let Some(open) = template[at..range.end].find("{{").map(|i| at + i) {
        let Some(close) = template[open..range.end].find("}}").map(|i| open + i + 2) else { break };
        if open > at {
            out.push((at..open, Token::Text));
        }
        let expr = template[open + 2..close - 2].trim();
        let name = expr.split('|').next().unwrap_or(expr).trim();
        let known = VARIABLES.iter().find(|v| v.name == name).filter(|_| lookup(expr).is_some());
        out.push((open..close, known.map_or(Token::Unknown, |v| Token::Variable(v.source))));
        at = close;
    }
    if at < range.end {
        out.push((at..range.end, Token::Text));
    }
}

/// "N/A" while SlimeVR Server isn't running.
fn tracker_stat(get: impl Fn(slimevr::Trackers) -> Option<usize>) -> String {
    slimevr::trackers().and_then(get).map_or_else(|| NA.into(), |v| v.to_string())
}

fn stat(name: &str) -> Option<String> {
    let s = sysstats::snapshot();
    let v = live_stat(name, &s)?;
    Some(match name {
        "Uptime" | "CPUName" | "GPUName" => v,
        _ if s.unavailable => NA.into(),
        // CPU usage needs two samples; show a placeholder for the first second.
        _ if !s.ready => LOADING.into(),
        _ => v,
    })
}

fn live_stat(name: &str, s: &sysstats::Snapshot) -> Option<String> {
    let na = || NA.to_string();
    let gpu = s.gpu.as_ref();
    let vram = gpu.and_then(|g| Some((g.vram_used?, g.vram_total?)));
    Some(match name {
        "Uptime" => s.uptime.map(fmt_duration).unwrap_or_else(na),
        "CPUName" => non_empty(&s.cpu_name),
        "GPUName" => gpu.map(|g| g.name.clone()).unwrap_or_else(na),
        "CPU" => format!("{:.0}", s.cpu_usage),
        "CPUTemp" => s.cpu_temp.map(|t| format!("{t:.0}")).unwrap_or_else(na),
        "RAMUsed" => gb(s.ram_used),
        "RAMFree" => gb(s.ram_available),
        "RAMTotal" => gb(s.ram_total),
        "RAMPercent" => percent(s.ram_used, s.ram_total),
        "SwapUsed" => gb(s.swap_used),
        "SwapTotal" => gb(s.swap_total),
        "SwapPercent" => percent(s.swap_used, s.swap_total),
        "GPU" => gpu.and_then(|g| g.usage).map(|u| format!("{u:.0}")).unwrap_or_else(na),
        "VRAMUsed" => vram.map(|(u, _)| gb(u)).unwrap_or_else(na),
        "VRAMFree" => vram.map(|(u, t)| gb(t.saturating_sub(u))).unwrap_or_else(na),
        "VRAMTotal" => vram.map(|(_, t)| gb(t)).unwrap_or_else(na),
        "VRAMPercent" => vram.map(|(u, t)| percent(u, t)).unwrap_or_else(na),
        _ => return None,
    })
}

/// Song variables are empty when nothing is playing, so a clip like "🎵 {{CurrentSong}}" degrades quietly.
fn song_var(name: &str) -> Option<String> {
    const NAMES: &[&str] =
        &["CurrentSong", "Song", "Artist", "Album", "SongElapsed", "SongLength", "SongRemaining", "SongProgress", "SongStatus"];
    if !NAMES.contains(&name) {
        return None;
    }
    let Some(s) = music::song() else { return Some(String::new()) };
    let u = &s.update;
    let pos = s.position_ms();
    let opt = |v: Option<String>| v.unwrap_or_default();
    Some(match name {
        "CurrentSong" => {
            let artist = s.artist();
            if artist.is_empty() { u.title.clone() } else { format!("{artist} – {}", u.title) }
        }
        "Song" => u.title.clone(),
        "Artist" => s.artist(),
        "Album" => opt(u.album.clone()),
        "SongElapsed" => opt(pos.map(fmt_ms)),
        "SongLength" => opt(u.duration_ms.map(fmt_ms)),
        "SongRemaining" => opt(pos.zip(u.duration_ms).map(|(p, d)| fmt_ms(d.saturating_sub(p)))),
        "SongProgress" => opt(pos.zip(u.duration_ms).map(|(p, d)| percent(p, d))),
        _ => (if u.playing { "▶" } else { "⏸" }).into(),
    })
}

/// "…" while the first fetch runs, "N/A" with no location set or when the fetch failed
/// (the settings panel shows why).
fn weather_var(name: &str, location: Option<&str>) -> String {
    let w = match weather::get(location) {
        Some(weather::Entry::Ready(w)) => w,
        Some(weather::Entry::Loading) => return LOADING.into(),
        _ => return NA.into(),
    };
    let u = weather::units();
    let (condition, icon) = weather::describe(w.code, w.is_day);
    match name {
        "Weather" => format!("{condition}, {}", weather::temp(w.temp_c, u)),
        "WeatherIcon" => icon.into(),
        "Condition" => condition.into(),
        "Temp" => weather::temp(w.temp_c, u),
        "FeelsLike" => weather::temp(w.feels_c, u),
        "TempHigh" => weather::temp(w.high_c, u),
        "TempLow" => weather::temp(w.low_c, u),
        "Humidity" => format!("{:.0}", w.humidity),
        "Wind" => weather::wind(w.wind_kmh, u),
        "Sunrise" => w.sunrise,
        "Sunset" => w.sunset,
        _ => w.place,
    }
}

fn fmt_ms(ms: u64) -> String {
    let secs = ms / 1000;
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

fn progress_bar(pos: u64, dur: u64, width: usize) -> String {
    let filled = if dur == 0 { 0 } else { ((pos as f64 / dur as f64) * (width - 1) as f64).round() as usize };
    let filled = filled.min(width - 1);
    format!("{}●{}", "━".repeat(filled), "─".repeat(width - 1 - filled))
}

fn non_empty(s: &str) -> String {
    if s.is_empty() { NA.into() } else { s.into() }
}

fn gb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

fn percent(used: u64, total: u64) -> String {
    if total == 0 { "0".into() } else { format!("{:.0}", used as f64 * 100.0 / total as f64) }
}

fn fmt_duration(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs / 3_600 % 24, secs / 60 % 60);
    if d > 0 { format!("{d}d {h}h") } else if h > 0 { format!("{h}h {m}m") } else { format!("{m}m") }
}

/// Fill in variables. `[[sections]]` are left out while a variable inside has no data; a line
/// left blank by that is removed too.
pub fn render(template: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, section, after)) = next_section(rest) {
        out.push_str(&render_variables(before).text);
        rest = after;
        let r = render_variables(section);
        if !r.has_variable {
            // Not a section, just brackets (or a misspelled variable, which should stay visible).
            out.push_str("[[");
            out.push_str(&r.text);
            out.push_str("]]");
        } else if !r.missing {
            out.push_str(&r.text);
        } else {
            let line_start = out.rfind('\n').map_or(0, |i| i + 1);
            let (line_rest, next_line) = match rest.split_once('\n') {
                Some((line, next)) => (line, Some(next)),
                None => (rest, None),
            };
            if out[line_start..].trim().is_empty() && line_rest.trim().is_empty() {
                out.truncate(line_start);
                if next_line.is_none() && out.ends_with('\n') {
                    out.pop();
                }
                rest = next_line.unwrap_or("");
            }
        }
    }
    out.push_str(&render_variables(rest).text);
    out
}

/// Wrap what's written around each variable of `source` that has no data, up to the ends of its line or the
/// next section, in `[[ ]]`. `None` if everything without data is in a section already.
pub fn hide_missing(template: &str, source: Source) -> Option<String> {
    let wrap = |text: &str| -> String {
        let missing = |line: &str| {
            tokens(line).into_iter().any(|(range, token)| {
                token == Token::Variable(source) && value(line[range].trim_matches(['{', '}']).trim()).is_none()
            })
        };
        let lines = text.split('\n').map(|line| if missing(line) { format!("[[{line}]]") } else { line.to_owned() });
        lines.collect::<Vec<_>>().join("\n")
    };
    let mut out = String::new();
    let mut rest = template;
    while let Some((before, section, after)) = next_section(rest) {
        out += &format!("{}[[{section}]]", wrap(before));
        rest = after;
    }
    out += &wrap(rest);
    (out != template).then_some(out)
}

/// Split at the first `[[section]]` into the text before, inside and after it.
fn next_section(template: &str) -> Option<(&str, &str, &str)> {
    let (before, rest) = template.split_once("[[")?;
    let (section, after) = rest.split_once("]]")?;
    Some((before, section, after))
}

struct Rendered {
    text: String,
    /// Contains at least one known variable.
    has_variable: bool,
    /// One of them has no data.
    missing: bool,
}

fn render_variables(template: &str) -> Rendered {
    let (mut has_variable, mut missing) = (false, false);
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        match after.find("}}") {
            Some(close) => {
                let name = after[..close].trim();
                match lookup(name) {
                    Some(v) => {
                        has_variable = true;
                        missing |= !has_data(&v);
                        out.push_str(&v);
                    }
                    None => out.push_str(&rest[open..open + 2 + close + 2]),
                }
                rest = &after[close + 2..];
            }
            None => {
                out.push_str(&rest[open..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    Rendered { text: out, has_variable, missing }
}

/// What to show for the clips at one moment, top layer first: the first one that isn't blank
/// once its variables are filled in.
pub fn render_layers(templates: &[String]) -> String {
    templates.iter().map(|t| clamp_to_chatbox(&render(t))).find(|t| !t.trim().is_empty()).unwrap_or_default()
}

/// Clamp text to VRChat's chatbox limits (144 chars, 9 lines).
pub fn clamp_to_chatbox(text: &str) -> String {
    let lines: Vec<&str> = text.lines().take(MAX_LINES).collect();
    lines.join("\n").chars().take(MAX_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api;

    #[test]
    fn keeps_unknown_and_plain_text() {
        assert_eq!(render("hi {{Nope}} there"), "hi {{Nope}} there");
        assert_eq!(render("no vars"), "no vars");
        assert_eq!(render("broken {{Time"), "broken {{Time");
    }

    #[test]
    fn hides_only_lines_without_data() {
        let hide = |text| hide_missing(text, Source::Heart);
        assert_eq!(hide("hi\n❤ {{Heartbeat}} bpm\n{{Weekday}}").unwrap(), "hi\n[[❤ {{Heartbeat}} bpm]]\n{{Weekday}}");
        // Sections can't be nested, so the ones already there stay as they are.
        assert_eq!(hide("❤ {{Heartbeat}}[[ {{TrackerBattery}}%]]").unwrap(), "[[❤ {{Heartbeat}}]][[ {{TrackerBattery}}%]]");
        assert_eq!(hide("[[{{Heartbeat}}]] {{TrackerBattery}}"), None);
        assert_eq!(render(&hide("hi\n{{Heartbeat}}").unwrap()), "hi");
    }

    #[test]
    fn tokens_cover_the_text_and_name_the_source() {
        let text = "é {{Time}} [[❤ {{Heartbeat}}]] {{Nope}} [[x]] {{Ti";
        let t = tokens(text);
        assert_eq!(t.iter().map(|(r, _)| &text[r.clone()]).collect::<String>(), text);
        let kinds: Vec<_> = t.iter().filter(|(_, k)| *k != Token::Text).map(|(r, k)| (&text[r.clone()], *k)).collect();
        assert_eq!(
            kinds,
            [
                ("{{Time}}", Token::Variable(Source::Time)),
                ("[[", Token::Bracket),
                ("{{Heartbeat}}", Token::Variable(Source::Heart)),
                ("]]", Token::Bracket),
                ("{{Nope}}", Token::Unknown),
            ]
        );
    }

    #[test]
    fn substitutes_known() {
        let r = render("[{{ Weekday }}]");
        assert!(!r.contains("{{"), "{r}");
    }

    /// `{{Heartbeat}}` has no sensor in tests, `{{Weekday}}` always has a value.
    #[test]
    fn optional_sections() {
        let day = render("{{Weekday}}");
        assert_eq!(render("[[on {{Weekday}}]]!"), format!("on {day}!"));
        assert_eq!(render("hi[[ ❤️ {{Heartbeat}} bpm]]!"), "hi!");
        // One missing value hides the whole section.
        assert_eq!(render("[[{{Weekday}} {{Heartbeat}}]]"), "");
        assert_eq!(render("[[{{Heartbeat}}]][[{{Weekday}}]]"), day);
        // Only variables with no data hide it; outside a section nothing changes.
        assert_eq!(render("{{Heartbeat}}"), NA);
    }

    #[test]
    fn hidden_sections_take_their_line_along() {
        assert_eq!(render("a\n[[{{Heartbeat}}]]\nb"), "a\nb");
        assert_eq!(render("[[{{Heartbeat}}]]\nb"), "b");
        assert_eq!(render("a\n[[{{Heartbeat}}]]"), "a");
        assert_eq!(render("a\n[[{{Heartbeat}}]] [[{{Heartbeat}}]]\nb"), "a\nb");
        assert_eq!(render("a\n[[x\n{{Heartbeat}}]]\nb"), "a\nb");
        // Blank lines written on purpose stay, and so do lines with other text.
        assert_eq!(render("a\n\n[[{{Heartbeat}}]]\nb"), "a\n\nb");
        assert_eq!(render("a [[{{Heartbeat}}]]\nb"), "a \nb");
    }

    #[test]
    fn blank_layers_fall_through() {
        let show = |layers: &[&str]| render_layers(&layers.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(show(&["top", "bottom"]), "top");
        assert_eq!(show(&["[[{{Heartbeat}} bpm]]", "bottom"]), "bottom");
        assert_eq!(show(&[" \n", "bottom"]), "bottom");
        assert_eq!(show(&["", ""]), "");
        assert_eq!(show(&[]), "");
    }

    #[test]
    fn plain_brackets_stay() {
        for text in ["[[hi]]", "[[{{Nope}}]]", "[[open", "a ]] b", "[one]", "[[]]"] {
            assert_eq!(render(text), text);
        }
        assert_eq!(render("[[open {{Heartbeat}}"), "[[open N/A");
    }

    #[test]
    fn timezones() {
        assert_ne!(render("{{Time|Europe/Berlin}}"), "{{Time|Europe/Berlin}}");
        assert_ne!(render("{{ Date | Asia/Tokyo }}"), "{{ Date | Asia/Tokyo }}");
        assert_eq!(render("{{Time|Not/AZone}}"), "{{Time|Not/AZone}}");
        let utc = chrono::Utc::now().format("%H:%M").to_string();
        assert_eq!(render("{{Time|UTC}}"), utc);
    }

    #[test]
    fn stats_resolve() {
        for v in ["CPU", "RAMUsed", "RAMPercent", "VRAMTotal", "Uptime"] {
            let r = render(&format!("{{{{{v}}}}}"));
            assert!(!r.contains("{{"), "{v}: {r}");
        }
        assert_eq!(render("{{CPU|x}}"), "{{CPU|x}}");
        // No sensor in tests.
        assert_eq!(render("{{Heartbeat}}"), NA);
        assert_eq!(render("{{TrackerBattery}} {{TrackersActive}}/{{TrackersTotal}}"), "N/A N/A/N/A");
        assert_eq!(render("{{HMDBattery}}"), NA);
    }

    #[test]
    fn song_helpers() {
        let _guard = api::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(fmt_ms(83_000), "1:23");
        assert_eq!(fmt_ms(3_723_000), "1:02:03");
        assert_eq!(progress_bar(0, 100, 5), "●────");
        assert_eq!(progress_bar(50, 100, 5), "━━●──");
        assert_eq!(progress_bar(100, 100, 5), "━━━━●");
        // No song in tests: song variables are empty, unknown widths stay as written.
        assert_eq!(render("[{{CurrentSong}}]"), "[]");
        assert_eq!(render("{{SongBar|x}}"), "{{SongBar|x}}");
    }

    #[test]
    fn song_variables() {
        let _guard = api::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        api::set_test_song(Some(api::SongUpdate {
            title: "Title".into(),
            artists: vec!["A".into(), "B".into()],
            duration_ms: Some(200_000),
            position_ms: Some(50_000),
            ..Default::default()
        }));
        let r = render("{{CurrentSong}} {{SongElapsed}}/{{SongLength}} -{{SongRemaining}} {{SongProgress}}% {{SongBar|5}} {{SongStatus}}[{{Album}}]");
        api::set_test_song(None);
        assert_eq!(r, "A, B – Title 0:50/3:20 -2:30 25% ━●─── ⏸[]");
    }

    #[test]
    fn stat_formatting() {
        const GB: u64 = 1024 * 1024 * 1024;
        let s = sysstats::Snapshot { ram_used: 12 * GB, ram_total: 32 * GB, uptime: Some(11_520), ..Default::default() };
        let stat = |name| live_stat(name, &s).unwrap();
        assert_eq!(stat("RAMUsed"), "12.0");
        assert_eq!(stat("RAMPercent"), "38");
        assert_eq!(stat("SwapPercent"), "0");
        assert_eq!(stat("Uptime"), "3h 12m");
        assert_eq!(stat("CPUTemp"), NA);
        assert_eq!(stat("GPUName"), NA);
        assert_eq!(fmt_duration(90_000), "1d 1h");
    }

    /// Every variable offered in the UI must resolve to something.
    #[test]
    fn listed_variables_resolve() {
        for v in VARIABLES {
            assert!(lookup(v.name).is_some(), "{}", v.name);
        }
    }

    #[test]
    fn clamps() {
        let long = "x".repeat(200);
        assert_eq!(clamp_to_chatbox(&long).chars().count(), MAX_CHARS);
        let many = "a\n".repeat(20);
        assert_eq!(clamp_to_chatbox(&many).lines().count(), MAX_LINES);
    }
}
