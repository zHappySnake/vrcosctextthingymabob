use serde::{Deserialize, Serialize};
use std::time::Instant;

/// Shortest allowed clip. VRChat throttles chatbox spam, so very short clips wouldn't show anyway.
pub const MIN_CLIP: f64 = 1.5;
pub const MIN_LENGTH: f64 = 2.0;
/// VRChat chatbox limits.
pub const MAX_CHARS: usize = 144;
pub const MAX_LINES: usize = 9;

/// Timeline layers. Higher ones take priority.
pub const LAYERS: usize = 2;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: u64,
    /// 0 is the bottom layer, which is also where clips from older project files go.
    #[serde(default)]
    pub layer: usize,
    pub start: f64,
    pub duration: f64,
    pub text: String,
}

impl Clip {
    pub fn end(&self) -> f64 {
        self.start + self.duration
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Project {
    /// Loop length in seconds.
    pub length: f64,
    pub clips: Vec<Clip>,
    pub next_id: u64,
}

impl Default for Project {
    fn default() -> Self {
        let mut p = Self { length: 30.0, clips: Vec::new(), next_id: 1 };
        p.add_clip(0, 0.0, 10.0, "Hello from the timeline!".into());
        p.add_clip(0, 10.0, 10.0, "It's {{Time}} for me".into());
        p.add_clip(0, 20.0, 10.0, "Now playing: {{CurrentSong}}".into());
        p
    }
}

impl Project {
    pub fn add_clip(&mut self, layer: usize, start: f64, duration: f64, text: String) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.clips.push(Clip { id, layer, start, duration, text });
        self.sort();
        id
    }

    /// Add a clip in the first free spot on a layer at or after `near`, else anywhere earlier.
    /// Makes the loop longer when the layer is full.
    pub fn add_clip_near(&mut self, layer: usize, near: f64, duration: f64, text: String) -> u64 {
        let mut gaps = Vec::new();
        let mut from = 0.0;
        for c in self.clips.iter().filter(|c| c.layer == layer) {
            gaps.push((from, c.start));
            from = c.end();
        }
        gaps.push((from, self.length));

        let fits = |(lo, hi): (f64, f64)| hi - lo >= MIN_CLIP;
        let after = gaps.iter().map(|&(lo, hi)| (lo.max(near), hi)).find(|&g| fits(g));
        let (start, room) = match after.or_else(|| gaps.iter().copied().find(|&g| fits(g))) {
            Some((lo, hi)) => (lo, hi - lo),
            None => {
                self.length = self.length.max(from + duration);
                (from, duration)
            }
        };
        self.add_clip(layer, start, duration.min(room), text)
    }

    pub fn sort(&mut self) {
        self.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
    }

    pub fn get(&self, id: u64) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Clip> {
        self.clips.iter_mut().find(|c| c.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        self.clips.retain(|c| c.id != id);
    }

    pub fn clip_at(&self, layer: usize, t: f64) -> Option<&Clip> {
        self.clips.iter().find(|c| c.layer == layer && t >= c.start && t < c.end())
    }

    /// Texts of the clips at time `t`, top layer first.
    pub fn texts_at(&self, t: f64) -> Vec<String> {
        (0..LAYERS).rev().filter_map(|layer| self.clip_at(layer, t)).map(|c| c.text.clone()).collect()
    }

    /// Move a clip to another layer, starting at `start`. Does nothing if it would overlap there.
    pub fn move_to_layer(&mut self, id: u64, layer: usize, start: f64) -> bool {
        let Some(duration) = self.get(id).map(|c| c.duration) else { return false };
        let start = start.clamp(0.0, (self.length - duration).max(0.0));
        let end = start + duration;
        if self.clips.iter().any(|c| c.id != id && c.layer == layer && c.start < end && start < c.end()) {
            return false;
        }
        if let Some(c) = self.get_mut(id) {
            (c.layer, c.start) = (layer, start);
        }
        true
    }

    pub fn last_end(&self) -> f64 {
        self.clips.iter().map(Clip::end).fold(0.0, f64::max)
    }

    /// The free range a clip may occupy without overlapping neighbours on its layer: (prev_end, next_start).
    pub fn neighbour_bounds(&self, id: u64) -> (f64, f64) {
        let Some(me) = self.get(id) else { return (0.0, self.length) };
        let mut lo: f64 = 0.0;
        let mut hi = self.length;
        for c in &self.clips {
            if c.id == id || c.layer != me.layer {
                continue;
            }
            if c.start < me.start {
                lo = lo.max(c.end());
            } else {
                hi = hi.min(c.start);
            }
        }
        (lo, hi)
    }

    /// The empty gap on a layer containing time `t`, if any.
    pub fn gap_at(&self, layer: usize, t: f64) -> Option<(f64, f64)> {
        if t < 0.0 || t >= self.length || self.clip_at(layer, t).is_some() {
            return None;
        }
        let clips = || self.clips.iter().filter(|c| c.layer == layer);
        let lo = clips().map(Clip::end).filter(|&e| e <= t).fold(0.0, f64::max);
        let hi = clips().map(|c| c.start).filter(|&s| s > t).fold(self.length, f64::min);
        Some((lo, hi))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub host: String,
    pub port: u16,
    /// Master switch for sending OSC.
    pub enabled: bool,
    /// Play VRChat's notification sound when the text changes.
    pub notify_sound: bool,
    /// Minimum seconds between messages (VRChat spam protection).
    pub min_interval: f64,
    /// Re-send the current text this often so the bubble doesn't time out.
    pub keepalive: f64,
    /// Default place for weather variables ("Berlin", "Paris, US", "52.52, 13.41").
    pub weather_location: String,
    pub weather_units: crate::weather::Units,
    /// Receive heart rate over Bluetooth.
    pub heart_rate: bool,
    /// Look for a new version on start and once a day.
    pub check_updates: bool,
    /// The welcome tour was finished or skipped.
    pub tour_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 9000,
            enabled: true,
            notify_sound: false,
            min_interval: 1.5,
            keepalive: 10.0,
            weather_location: String::new(),
            weather_units: crate::weather::Units::Metric,
            heart_rate: true,
            check_updates: true,
            tour_done: false,
        }
    }
}

impl Settings {
    pub fn target(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

/// Playback clock. Position is derived from an anchor so it's exact regardless of tick rate.
pub struct Playback {
    pub playing: bool,
    anchor: Instant,
    anchor_pos: f64,
}

impl Default for Playback {
    fn default() -> Self {
        Self { playing: false, anchor: Instant::now(), anchor_pos: 0.0 }
    }
}

impl Playback {
    pub fn position(&self, length: f64) -> f64 {
        let raw = if self.playing {
            self.anchor_pos + self.anchor.elapsed().as_secs_f64()
        } else {
            self.anchor_pos
        };
        raw.rem_euclid(length.max(MIN_LENGTH))
    }

    pub fn seek(&mut self, pos: f64) {
        self.anchor_pos = pos;
        self.anchor = Instant::now();
    }

    pub fn set_playing(&mut self, playing: bool, length: f64) {
        let pos = self.position(length);
        self.playing = playing;
        self.seek(pos);
    }
}

#[derive(Default)]
pub struct Status {
    pub last_sent: Option<String>,
    pub last_sent_at: Option<Instant>,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SaveFile {
    pub project: Project,
    pub settings: Settings,
}

/// Everything shared between the UI thread and the OSC engine thread.
#[derive(Default)]
pub struct Shared {
    pub project: Project,
    pub settings: Settings,
    pub playback: Playback,
    pub status: Status,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proj() -> Project {
        let mut p = Project { length: 30.0, clips: vec![], next_id: 1 };
        p.add_clip(0, 0.0, 5.0, "a".into());
        p.add_clip(0, 10.0, 5.0, "b".into());
        p
    }

    #[test]
    fn clip_lookup_and_gaps() {
        let p = proj();
        assert_eq!(p.clip_at(0, 2.0).unwrap().text, "a");
        assert!(p.clip_at(0, 5.0).is_none());
        assert_eq!(p.gap_at(0, 7.0), Some((5.0, 10.0)));
        assert_eq!(p.gap_at(0, 20.0), Some((15.0, 30.0)));
        assert_eq!(p.gap_at(0, 2.0), None);
    }

    #[test]
    fn new_clips_find_room() {
        let mut p = proj();
        let spot = |p: &Project, id| p.get(id).map(|c| (c.start, c.duration)).unwrap();
        // Inside "a": the gap after it.
        let id = p.add_clip_near(0, 2.0, 10.0, "c".into());
        assert_eq!(spot(&p, id), (5.0, 5.0));
        // In the last gap, from where asked.
        let id = p.add_clip_near(0, 20.0, 10.0, "d".into());
        assert_eq!(spot(&p, id), (20.0, 10.0));
        // Nothing free later: go back to the earlier gap.
        let id = p.add_clip_near(0, 25.0, 5.0, "e".into());
        assert_eq!(spot(&p, id), (15.0, 5.0));
        // Full: the loop grows.
        let id = p.add_clip_near(0, 0.0, 5.0, "f".into());
        assert_eq!((spot(&p, id), p.length), ((30.0, 5.0), 35.0));
    }

    #[test]
    fn neighbour_bounds() {
        let p = proj();
        assert_eq!(p.neighbour_bounds(1), (0.0, 10.0));
        assert_eq!(p.neighbour_bounds(2), (5.0, 30.0));
    }

    #[test]
    fn layers_are_independent() {
        let mut p = proj();
        let top = p.add_clip(1, 3.0, 9.0, "top".into());
        assert_eq!(p.texts_at(2.0), ["a"]);
        assert_eq!(p.texts_at(4.0), ["top", "a"]);
        assert_eq!(p.texts_at(7.0), ["top"]);
        assert!(p.texts_at(20.0).is_empty());
        assert_eq!(p.neighbour_bounds(top), (0.0, 30.0));
        assert_eq!(p.neighbour_bounds(1), (0.0, 10.0));
        assert_eq!(p.gap_at(1, 2.0), Some((0.0, 3.0)));

        // Blocked by "b" at 10-15, fine after it, and kept inside the loop.
        assert!(!p.move_to_layer(top, 0, 5.0));
        assert_eq!((p.get(top).unwrap().layer, p.get(top).unwrap().start), (1, 3.0));
        assert!(p.move_to_layer(top, 0, 25.0));
        assert_eq!((p.get(top).unwrap().layer, p.get(top).unwrap().start), (0, 21.0));
    }

    #[test]
    fn clips_without_a_layer_load_at_the_bottom() {
        let clip: Clip = serde_json::from_str(r#"{"id":1,"start":0.0,"duration":5.0,"text":"a"}"#).unwrap();
        assert_eq!(clip.layer, 0);
    }

    #[test]
    fn playback_loops_and_pauses() {
        let mut p = Playback::default();
        p.seek(35.0);
        assert_eq!(p.position(30.0), 5.0);
        p.set_playing(true, 30.0);
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(p.position(30.0) > 5.0);
        p.set_playing(false, 30.0);
        assert_eq!(p.position(30.0), p.position(30.0));
    }

    #[test]
    fn save_file_round_trip_and_defaults() {
        let saved = serde_json::to_string(&SaveFile { project: proj(), settings: Settings::default() }).unwrap();
        let loaded: SaveFile = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.project.clips.len(), 2);
        // Settings missing from an older file get their defaults.
        let old: SaveFile = serde_json::from_str(r#"{"settings":{"port":9001}}"#).unwrap();
        assert_eq!(old.settings.target(), "127.0.0.1:9001");
        assert_eq!(old.settings.min_interval, 1.5);
    }
}
