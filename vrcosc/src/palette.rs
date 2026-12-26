//! The Add live info and Emoji menus: everything that can go into a message, with its value right now. Each source's
//! setup and connection state sits above its variables.

use crate::emoji::EmojiPicker;
use crate::model::Settings;
use crate::template::{self, Source, VARIABLES, VarInfo};
use crate::{api, headset, heart, music, slimevr, theme, weather, ytmdesktop};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, ScrollArea, Sense, TextEdit, Vec2, WidgetInfo,
    Role, text::{LayoutJob, TextFormat},
};

const ROW_H: f32 = 27.0;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Source(Source),
    /// Choosing which of the others to show.
    More,
}

/// Shown only after "Show all", so the usual ones are easy to find.
const RARE: [&str; 28] = [
    "Condition", "FeelsLike", "TempHigh", "TempLow", "Humidity", "Wind", "Sunrise", "Sunset", "WeatherPlace", "Album",
    "SongElapsed", "SongLength", "SongRemaining", "SongProgress", "SongStatus", "CPUName", "RAMUsed", "RAMFree", "RAMTotal",
    "SwapUsed", "SwapTotal", "SwapPercent", "GPUName", "VRAMUsed", "VRAMFree", "VRAMTotal", "VRAMPercent", "TrackersTotal",
];

pub struct Palette {
    tab: Tab,
    show_all: bool,
    search: String,
    emoji: EmojiPicker,
    emoji_search: String,
}

impl Default for Palette {
    fn default() -> Self {
        Self { tab: Tab::Source(Source::Time), show_all: false, search: String::new(), emoji: EmojiPicker::default(), emoji_search: String::new() }
    }
}

/// Connection state of a source: a line of text and its colour.
fn status(source: Source) -> Option<(String, Color32)> {
    let waiting = |s: &str| (s.to_owned(), theme::MUTED);
    Some(match source {
        Source::Time | Source::Computer => return None,
        Source::Weather => match weather::get(None) {
            None => waiting("Type your city above to use these."),
            Some(weather::Entry::Loading) => waiting("Fetching the weather…"),
            Some(weather::Entry::Ready(w)) => (format!("Weather for {}", w.place), theme::OK),
            Some(weather::Entry::Failed(e)) => (e, theme::WARN),
        },
        Source::Music => match (music::song(), api::listening()) {
            (Some(song), _) => {
                let state = if song.update.playing { "Playing" } else { "Paused" };
                (format!("{state}: {}", song.update.title), theme::OK)
            }
            (None, Some(Err(e))) => (format!("Can't listen for the Spotify extension: {e}"), theme::WARN),
            (None, _) => waiting("Nothing playing. Needs the Spotify extension in Chrome, or YTMDesktop."),
        },
        Source::Heart => match heart::status() {
            heart::Status::Off => waiting("Off"),
            heart::Status::Searching => waiting("Looking for a sensor. With an Apple Watch, start broadcasting in HeartCast."),
            heart::Status::Connecting(name) => (format!("Connecting to {name}…"), theme::MUTED),
            heart::Status::Connected(name) => match heart::bpm() {
                Some(_) => (format!("Connected to {name}"), theme::OK),
                None => (format!("Connected to {name}, waiting for a reading…"), theme::MUTED),
            },
            heart::Status::Failed(e) => (e, theme::WARN),
        },
        Source::Trackers => match slimevr::trackers() {
            Some(t) => (format!("SlimeVR: {} of {} trackers active", t.active, t.total), theme::OK),
            None => waiting("Start SlimeVR Server on this computer. It connects by itself."),
        },
        Source::Headset => match headset::headset() {
            Some(headset::Headset { runtime, battery: Some(_) }) => (format!("Connected to {runtime}"), theme::OK),
            Some(headset::Headset { runtime, .. }) => {
                waiting(&format!("Connected to {runtime}, but this headset doesn't report its battery."))
            }
            None if cfg!(target_os = "linux") => waiting("Start SteamVR, WiVRn or Monado. It connects by itself."),
            None => waiting("Start SteamVR. It connects by itself."),
        },
    })
}

impl Palette {
    pub fn open(&mut self, source: Source) {
        self.search.clear();
        self.tab = Tab::Source(source);
    }

    /// Live info. Returns the text to insert, if something was clicked.
    pub fn live(&mut self, ui: &mut egui::Ui, settings: &mut Settings) -> Option<String> {
        ui.add(TextEdit::singleline(&mut self.search).hint_text("Search, for example: song").desired_width(f32::INFINITY));
        ui.add_space(2.0);

        let picked = self.pick(ui, settings)?;
        // Search finds everything, so picking something is also a way to start using it.
        settings.set_uses(picked.source, true);
        self.open(picked.source);
        Some(format!("{{{{{}}}}}", picked.name))
    }

    fn pick(&mut self, ui: &mut egui::Ui, settings: &mut Settings) -> Option<&'static VarInfo> {
        let query = self.search.trim().to_lowercase();
        if !query.is_empty() {
            let has = |text: &str| text.to_lowercase().contains(&query);
            let found: Vec<_> = VARIABLES.iter().filter(|v| has(v.name) || has(v.label) || has(v.description)).collect();
            if found.is_empty() {
                ui.label(RichText::new("Nothing with that name.").small().color(theme::MUTED));
            }
            return list(ui, "found", found.into_iter());
        }

        let used: Vec<_> = Source::ALL.into_iter().filter(|&s| settings.uses(s)).collect();
        if let Tab::Source(s) = self.tab
            && !used.contains(&s)
        {
            self.tab = used.first().map_or(Tab::More, |&s| Tab::Source(s));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
            let more = (used.len() < Source::ALL.len() || self.tab == Tab::More).then_some(Tab::More);
            for tab in used.into_iter().map(Tab::Source).chain(more) {
                let (label, color) = match tab {
                    Tab::More => ("More…", theme::TEXT),
                    Tab::Source(s) => (s.label(), theme::source(s)),
                };
                let on = self.tab == tab;
                let text = RichText::new(label).color(if on { theme::WELL } else { color });
                let button = egui::Button::new(text).fill(if on { color } else { Color32::TRANSPARENT });
                if ui.add(button).clicked() {
                    self.tab = tab;
                }
            }
        });
        ui.add_space(4.0);

        match self.tab {
            Tab::More => {
                ScrollArea::vertical().id_salt("more").auto_shrink([false, false]).show(ui, |ui| choices(ui, settings));
                None
            }
            Tab::Source(source) => {
                setup(ui, source, settings);
                let rare = |v: &VarInfo| RARE.contains(&v.name);
                let all = || VARIABLES.iter().filter(move |v| v.source == source);
                let show_all = &mut self.show_all;
                ScrollArea::vertical().id_salt(source.label()).auto_shrink([false, false]).show(ui, |ui| {
                    let picked = rows(ui, all().filter(|v| *show_all || !rare(v)));
                    if all().any(rare) {
                        ui.add_space(6.0);
                        if ui.button(if *show_all { "Show fewer" } else { "Show all" }).clicked() {
                            *show_all = !*show_all;
                        }
                    }
                    picked
                })
                .inner
            }
        }
    }

    /// Returns the emoji that was clicked, if any.
    pub fn emoji(&mut self, ui: &mut egui::Ui) -> Option<String> {
        ui.add(TextEdit::singleline(&mut self.emoji_search).hint_text("Search emoji").desired_width(f32::INFINITY));
        ui.add_space(2.0);
        let query = self.emoji_search.trim().to_lowercase();
        let picked = if query.is_empty() { self.emoji.show(ui) } else { self.emoji.search(ui, &query) };
        picked.map(str::to_owned)
    }
}

/// Which kinds of live info to use. What isn't ticked stays out of the way.
pub fn choices(ui: &mut egui::Ui, settings: &mut Settings) {
    for source in Source::ALL {
        let mut on = settings.uses(source);
        let mut label = LayoutJob::default();
        label.append(source.label(), 0.0, TextFormat::simple(FontId::proportional(14.0), theme::source(source)));
        label.append(&format!("\n{}", source.about()), 0.0, TextFormat::simple(FontId::proportional(12.0), theme::MUTED));
        if ui.checkbox(&mut on, label).changed() {
            settings.set_uses(source, on);
        }
    }
}

fn list(ui: &mut egui::Ui, id: &str, vars: impl Iterator<Item = &'static VarInfo>) -> Option<&'static VarInfo> {
    ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| rows(ui, vars)).inner
}

fn setup(ui: &mut egui::Ui, source: Source, settings: &mut Settings) {
    match source {
        Source::Weather => {
            ui.horizontal(|ui| {
                let field = TextEdit::singleline(&mut settings.weather_location).hint_text("City, or City, Country");
                ui.add(field.desired_width((ui.available_width() - 90.0).max(80.0)))
                    .on_hover_text("Berlin, or Paris, US, or 52.52, 13.41. Data by Open-Meteo.com, refreshed every 10 minutes.");
                ui.selectable_value(&mut settings.weather_units, weather::Units::Metric, "°C").on_hover_text("°C and km/h");
                ui.selectable_value(&mut settings.weather_units, weather::Units::Imperial, "°F").on_hover_text("°F and mph");
            });
        }
        Source::Music => ytmdesktop_setup(ui),
        _ => {}
    }
    let tip = match source {
        Source::Time => Some("For another time zone, add it like this: {{Time|Europe/Berlin}}."),
        Source::Computer => Some("Only the number is added, so type % or GB after it yourself."),
        _ => None,
    };
    if let Some((text, color)) = status(source).or(tip.map(|t| (t.to_owned(), theme::MUTED))) {
        ui.add(egui::Label::new(RichText::new(text).small().color(color)).wrap());
    }
    ui.add_space(4.0);
}

/// Connect button for YTMDesktop, and how that's going.
fn ytmdesktop_setup(ui: &mut egui::Ui) {
    let status = ytmdesktop::status();
    // Out of the way for everyone who doesn't use it.
    let used = status != ytmdesktop::Status::Off;
    egui::CollapsingHeader::new("I use YTMDesktop").default_open(used).show(ui, |ui| ytmdesktop_connection(ui, status));
}

fn ytmdesktop_connection(ui: &mut egui::Ui, status: ytmdesktop::Status) {
    use ytmdesktop::Status;
    let (text, color) = match &status {
        Status::Off => (
            "In YTMDesktop's settings, under Integrations, turn on Companion server and Enable companion authorization.".into(),
            theme::MUTED,
        ),
        Status::Waiting => ("YTMDesktop: not running, or its companion server is off.".into(), theme::MUTED),
        Status::Asking(None) => ("Asking YTMDesktop…".into(), theme::MUTED),
        Status::Asking(Some(code)) => (format!("Allow access in YTMDesktop if it shows the code {code}."), theme::TEXT),
        Status::Connected => ("Connected to YTMDesktop".into(), theme::OK),
        Status::Failed(e) => (e.clone(), theme::WARN),
    };
    ui.horizontal(|ui| match status {
        Status::Off => {
            if ui.button("Connect YTMDesktop").clicked() {
                ytmdesktop::connect();
            }
        }
        Status::Failed(_) => {
            if ui.button("Connect YTMDesktop").clicked() {
                ytmdesktop::connect();
            }
            if ui.button("Forget").clicked() {
                ytmdesktop::disconnect();
            }
        }
        Status::Asking(_) => {
            if ui.button("Cancel").clicked() {
                ytmdesktop::disconnect();
            }
        }
        Status::Waiting | Status::Connected => {
            if ui.button("Disconnect YTMDesktop").clicked() {
                ytmdesktop::disconnect();
            }
        }
    });
    ui.add(egui::Label::new(RichText::new(text).small().color(color)).wrap());
}

/// One clickable line per variable: its name, and what it would show now.
fn rows(ui: &mut egui::Ui, vars: impl Iterator<Item = &'static VarInfo>) -> Option<&'static VarInfo> {
    let mut picked = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    for v in vars {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), format!("Add {}", v.label)));
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let painter = ui.painter_at(rect);
        if resp.hovered() || resp.has_focus() {
            painter.rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::RAISED);
        }
        let y = rect.center().y;
        let name =
            painter.text(Pos2::new(rect.min.x + 8.0, y), Align2::LEFT_CENTER, v.label, FontId::proportional(14.0), theme::source(v.source));
        let (value, color) = match template::value(v.name) {
            Some(value) => (value, theme::TEXT),
            None => ("nothing right now".to_owned(), theme::MUTED),
        };
        let room = Rect::from_min_max(Pos2::new(name.max.x + 16.0, rect.min.y), rect.max - Vec2::new(8.0, 0.0));
        let galley = one_line(ui, &value, color, room.width());
        painter.galley(Pos2::new(room.max.x - galley.size().x, y - galley.size().y / 2.0), galley, color);
        if resp.on_hover_text(v.description).clicked() {
            picked = Some(v);
        }
    }
    picked
}

fn one_line(ui: &egui::Ui, text: &str, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), FontId::proportional(13.0), color, width.max(20.0));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    ui.painter().layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rare_ones_exist() {
        assert!(RARE.iter().all(|name| VARIABLES.iter().any(|v| v.name == *name)));
    }
}
