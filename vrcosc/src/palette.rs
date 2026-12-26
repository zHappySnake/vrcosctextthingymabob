//! The Insert menu: everything that can go into a message, with its value right now. Each source's
//! setup and connection state sits above its variables.

use crate::emoji::EmojiPicker;
use crate::model::Settings;
use crate::template::{self, Source, VARIABLES, VarInfo};
use crate::{api, headset, heart, music, slimevr, theme, weather, ytmdesktop};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, ScrollArea, Sense, TextEdit, Vec2, WidgetInfo,
    Role,
};

const ROW_H: f32 = 27.0;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Source(Source),
    Emoji,
}

pub struct Palette {
    tab: Tab,
    search: String,
    emoji: EmojiPicker,
}

impl Default for Palette {
    fn default() -> Self {
        Self { tab: Tab::Source(Source::Time), search: String::new(), emoji: EmojiPicker::default() }
    }
}

/// Connection state of a source: a line of text and its colour.
fn status(source: Source, settings: &Settings) -> Option<(String, Color32)> {
    let waiting = |s: &str| (s.to_owned(), theme::MUTED);
    Some(match source {
        Source::Time | Source::Computer => return None,
        Source::Weather => match weather::get(None) {
            None => waiting("Set a location to use these."),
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
        Source::Heart if !settings.heart_rate => waiting("Bluetooth is off."),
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

    /// Returns the text to insert, if something was clicked.
    pub fn show(&mut self, ui: &mut egui::Ui, settings: &mut Settings) -> Option<String> {
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut self.search).hint_text("Search live values and emoji").desired_width(f32::INFINITY));
        });
        ui.add_space(2.0);

        let query = self.search.trim().to_lowercase();
        if !query.is_empty() {
            return self.results(ui, &query);
        }

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
            let tabs = Source::ALL.map(Tab::Source).into_iter().chain([Tab::Emoji]);
            for tab in tabs {
                let (label, color) = match tab {
                    Tab::Source(s) => (s.label(), theme::source(s)),
                    Tab::Emoji => ("Emoji", theme::TEXT),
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
            Tab::Emoji => self.emoji.show(ui).map(str::to_owned),
            Tab::Source(source) => {
                setup(ui, source, settings);
                ScrollArea::vertical()
                    .id_salt(source.label())
                    .auto_shrink([false, false])
                    .show(ui, |ui| rows(ui, VARIABLES.iter().filter(|v| v.source == source)))
                    .inner
            }
        }
    }

    fn results(&mut self, ui: &mut egui::Ui, query: &str) -> Option<String> {
        let found: Vec<_> = VARIABLES
            .iter()
            .filter(|v| v.name.to_lowercase().contains(query) || v.description.to_lowercase().contains(query))
            .collect();
        let mut picked = None;
        if !found.is_empty() {
            let height = (found.len() as f32 * ROW_H).min(ui.available_height() * 0.6);
            picked = ScrollArea::vertical()
                .id_salt("found")
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| rows(ui, found.iter().copied()))
                .inner;
            ui.add_space(6.0);
        }
        picked.or(self.emoji.search(ui, query).map(str::to_owned))
    }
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
        Source::Heart => {
            if ui.checkbox(&mut settings.heart_rate, "Receive over Bluetooth").changed() {
                heart::set_enabled(settings.heart_rate);
            }
        }
        Source::Music => ytmdesktop_setup(ui),
        _ => {}
    }
    let tip = match source {
        Source::Time => Some("For another time zone, write {{Time|Europe/Berlin}}."),
        Source::Computer => Some("Numbers come without units, so add your own."),
        _ => None,
    };
    if let Some((text, color)) = status(source, settings).or(tip.map(|t| (t.to_owned(), theme::MUTED))) {
        ui.add(egui::Label::new(RichText::new(text).small().color(color)).wrap());
    }
    ui.add_space(4.0);
}

/// Connect button for YTMDesktop, and how that's going.
fn ytmdesktop_setup(ui: &mut egui::Ui) {
    use ytmdesktop::Status;
    let status = ytmdesktop::status();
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
fn rows<'a>(ui: &mut egui::Ui, vars: impl Iterator<Item = &'a VarInfo>) -> Option<String> {
    let mut picked = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    for v in vars {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), format!("Insert {}", v.name)));
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let painter = ui.painter_at(rect);
        if resp.hovered() || resp.has_focus() {
            painter.rect_filled(rect, CornerRadius::same(theme::RADIUS), theme::RAISED);
        }
        let y = rect.center().y;
        let name =
            painter.text(Pos2::new(rect.min.x + 8.0, y), Align2::LEFT_CENTER, v.name, FontId::proportional(14.0), theme::source(v.source));
        let (value, color) = match template::value(v.name) {
            Some(value) => (value, theme::TEXT),
            None => ("no data".to_owned(), theme::MUTED),
        };
        let room = Rect::from_min_max(Pos2::new(name.max.x + 16.0, rect.min.y), rect.max - Vec2::new(8.0, 0.0));
        let galley = one_line(ui, &value, color, room.width());
        painter.galley(Pos2::new(room.max.x - galley.size().x, y - galley.size().y / 2.0), galley, color);
        if resp.on_hover_text(v.description).clicked() {
            picked = Some(format!("{{{{{}}}}}", v.name));
        }
    }
    picked
}

fn one_line(ui: &egui::Ui, text: &str, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), FontId::proportional(13.0), color, width.max(20.0));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    ui.painter().layout_job(job)
}
