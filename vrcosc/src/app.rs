use crate::{api, heart, slimevr, weather};
use crate::emoji::{self, EmojiPicker};
use crate::model::{MAX_CHARS, MAX_LINES, MIN_CLIP, SaveFile, Shared};
use crate::template::{self, VARIABLES};
use crate::timeline::{Timeline, format_time};
use eframe::egui::{self, Color32, RichText};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct App {
    shared: Arc<Mutex<Shared>>,
    timeline: Timeline,
    save_path: Option<PathBuf>,
    last_saved: String,
    last_save_check: Instant,
    emoji: EmojiPicker,
    /// Location text and when it last changed, so typing doesn't geocode every prefix.
    weather_edit: (String, Instant),
}

fn save_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("vrcosc").join("project.json"))
}

pub fn load() -> SaveFile {
    save_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

impl App {
    pub fn new(shared: Arc<Mutex<Shared>>) -> Self {
        let last_saved = {
            let s = shared.lock().unwrap();
            serialize(&s)
        };
        Self {
            shared,
            timeline: Timeline::default(),
            save_path: save_path(),
            last_saved,
            last_save_check: Instant::now(),
            emoji: EmojiPicker::default(),
            weather_edit: (String::new(), Instant::now()),
        }
    }

    fn autosave(&mut self, force: bool) {
        if !force && self.last_save_check.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_save_check = Instant::now();
        let json = serialize(&self.shared.lock().unwrap());
        if json == self.last_saved {
            return;
        }
        if let Some(path) = &self.save_path {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // Write-then-rename so a crash never leaves a truncated file.
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, &json).is_ok() && std::fs::rename(&tmp, path).is_ok() {
                self.last_saved = json;
            }
        }
    }
}

fn serialize(s: &Shared) -> String {
    #[derive(serde::Serialize)]
    struct Ref<'a> {
        project: &'a crate::model::Project,
        settings: &'a crate::model::Settings,
    }
    serde_json::to_string_pretty(&Ref { project: &s.project, settings: &s.settings }).unwrap_or_default()
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let shared = self.shared.clone();
        let mut guard = shared.lock().unwrap();
        let s = &mut *guard;
        let pos = s.playback.position(s.project.length);

        if self.weather_edit.0 != s.settings.weather_location {
            self.weather_edit = (s.settings.weather_location.clone(), Instant::now());
        }
        if self.weather_edit.1.elapsed() >= Duration::from_millis(800) {
            weather::configure(&s.settings.weather_location, s.settings.weather_units);
        }

        // ---- Keyboard shortcuts (only when not typing) ----
        if !ctx.egui_wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                let playing = !s.playback.playing;
                s.playback.set_playing(playing, s.project.length);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)) {
                if let Some(id) = self.timeline.selected.take() {
                    s.project.remove(id);
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Home)) {
                s.playback.seek(0.0);
            }
        }

        // ---- Transport bar ----
        egui::Panel::top("transport").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let label = if s.playback.playing { "Pause" } else { "Play" };
                if ui.button(RichText::new(label).size(15.0)).on_hover_text("Space").clicked() {
                    let playing = !s.playback.playing;
                    s.playback.set_playing(playing, s.project.length);
                }
                if ui.button("Restart").on_hover_text("Back to start (Home)").clicked() {
                    s.playback.seek(0.0);
                }
                ui.label(
                    RichText::new(format!("{} / {}", format_time(pos), format_time(s.project.length)))
                        .monospace()
                        .size(15.0),
                );
                ui.separator();
                ui.label("Loop length");
                let min_len = s.project.last_end().max(crate::model::MIN_LENGTH);
                ui.add(
                    egui::DragValue::new(&mut s.project.length)
                        .range(min_len..=3600.0)
                        .speed(0.25)
                        .suffix(" s"),
                );
                ui.separator();
                ui.checkbox(&mut s.settings.enabled, "Send OSC");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (dot, text) = if let Some(err) = &s.status.error {
                        (Color32::from_rgb(235, 70, 70), format!("Error: {err}"))
                    } else if !s.settings.enabled {
                        (Color32::GRAY, "OSC off".to_owned())
                    } else if !s.playback.playing {
                        (Color32::GRAY, "Paused, bubble cleared".to_owned())
                    } else {
                        let ago = s.status.last_sent_at.map(|t| t.elapsed().as_secs_f32());
                        (
                            Color32::from_rgb(90, 200, 120),
                            match ago {
                                Some(a) => format!("Sending to {} · last {a:.0}s ago", s.settings.target()),
                                None => format!("Sending to {}", s.settings.target()),
                            },
                        )
                    };
                    ui.label(RichText::new(text).small());
                    let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.5, dot);
                });
            });
            ui.add_space(4.0);
        });

        // ---- Timeline ----
        egui::Panel::bottom("timeline").resizable(false).show(ui, |ui| {
            ui.add_space(6.0);
            let out = self.timeline.show(ui, &mut s.project, pos);
            if let Some(t) = out.seek {
                s.playback.seek(t);
            }
            ui.label(
                RichText::new(
                    "Double-click empty space to add a clip · drag clips or their edges · \
                     drag the ruler to scrub · drag the yellow marker for loop length · \
                     scroll to pan · Ctrl+scroll to zoom · Shift to disable snapping",
                )
                .small()
                .weak(),
            );
            ui.add_space(4.0);
        });

        // ---- Right: preview + settings ----
        egui::Panel::right("side").default_size(280.0).resizable(true).show(ui, |ui| {
            ui.add_space(6.0);
            ui.heading("Bubble preview");
            let live = s
                .project
                .clip_at(pos)
                .map(|c| template::clamp_to_chatbox(&template::render(&c.text)))
                .unwrap_or_default();
            egui::Frame::new()
                .fill(Color32::from_rgb(30, 34, 40))
                .corner_radius(10.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(60.0);
                    if live.is_empty() {
                        ui.label(RichText::new("(empty: no clip at playhead)").italics().color(Color32::GRAY));
                    } else {
                        ui.label(RichText::new(&live).color(Color32::WHITE).size(15.0));
                    }
                });

            ui.add_space(6.0);
            let (spotify, color) = match (api::listening(), api::song()) {
                (Some(Err(e)), _) => (format!("Spotify API off: {e}"), Color32::from_rgb(235, 150, 60)),
                (None, _) => ("Spotify API starting…".to_string(), ui.visuals().weak_text_color()),
                (_, Some(song)) => {
                    let state = if song.update.playing { "▶" } else { "⏸" };
                    (format!("Spotify {state} {} – {}", song.artist(), song.update.title), Color32::from_rgb(120, 200, 130))
                }
                (_, None) => (
                    format!("Spotify: waiting for the extension (127.0.0.1:{})", api::PORT),
                    ui.visuals().weak_text_color(),
                ),
            };
            ui.add(egui::Label::new(RichText::new(spotify).small().color(color)).truncate());
            let (slime, color) = match slimevr::trackers() {
                Some(t) => {
                    let battery = t.battery.map(|b| format!(", {b}% average charge")).unwrap_or_default();
                    (format!("SlimeVR: {}/{} trackers active{battery}", t.active, t.total), Color32::from_rgb(120, 200, 130))
                }
                None => ("SlimeVR: waiting for the server".to_string(), ui.visuals().weak_text_color()),
            };
            ui.add(egui::Label::new(RichText::new(slime).small().color(color)).truncate());

            ui.add_space(12.0);
            egui::CollapsingHeader::new("OSC settings").default_open(false).show(ui, |ui| {
                egui::Grid::new("settings").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Host");
                    ui.text_edit_singleline(&mut s.settings.host);
                    ui.end_row();
                    ui.label("Port");
                    ui.add(egui::DragValue::new(&mut s.settings.port).range(1..=65535));
                    ui.end_row();
                    ui.label("Min interval");
                    ui.add(egui::DragValue::new(&mut s.settings.min_interval).range(1.0..=30.0).speed(0.1).suffix(" s"))
                        .on_hover_text("Minimum gap between messages. VRChat rate-limits faster updates.");
                    ui.end_row();
                    ui.label("Keepalive");
                    ui.add(egui::DragValue::new(&mut s.settings.keepalive).range(2.0..=60.0).speed(0.5).suffix(" s"))
                        .on_hover_text("Re-send the current text this often so the bubble doesn't fade.");
                    ui.end_row();
                });
                ui.checkbox(&mut s.settings.notify_sound, "Play notification sound on change");
            });

            ui.add_space(8.0);
            egui::CollapsingHeader::new("Weather").default_open(false).show(ui, |ui| {
                egui::Grid::new("weather").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Location");
                    ui.add(egui::TextEdit::singleline(&mut s.settings.weather_location).hint_text("Berlin, or Paris, US"))
                        .on_hover_text("City name, \"City, country\" or \"latitude, longitude\". Used by {{Weather}}, {{Temp}} and the rest.");
                    ui.end_row();
                    ui.label("Units");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut s.settings.weather_units, weather::Units::Metric, "°C, km/h");
                        ui.selectable_value(&mut s.settings.weather_units, weather::Units::Imperial, "°F, mph");
                    });
                    ui.end_row();
                });
                let (msg, color) = match weather::get(None) {
                    None => ("Set a location to use the weather variables.".to_string(), ui.visuals().weak_text_color()),
                    Some(weather::Entry::Loading) => ("Fetching…".to_string(), ui.visuals().weak_text_color()),
                    Some(weather::Entry::Ready(w)) => {
                        let (cond, icon) = weather::describe(w.code, w.is_day);
                        (format!("{icon} {}: {cond}, {}", w.place, weather::temp(w.temp_c, s.settings.weather_units)), Color32::from_rgb(120, 200, 130))
                    }
                    Some(weather::Entry::Failed(e)) => (e, Color32::from_rgb(235, 150, 60)),
                };
                ui.add(egui::Label::new(RichText::new(msg).small().color(color)).wrap());
                ui.label(RichText::new("Data by Open-Meteo.com, refreshed every 10 minutes.").small().weak());
            });

            ui.add_space(8.0);
            egui::CollapsingHeader::new("Heart rate").default_open(false).show(ui, |ui| {
                if ui
                    .checkbox(&mut s.settings.heart_rate, "Receive over Bluetooth")
                    .on_hover_text("Connects to the first Bluetooth heart rate sensor in range. Used by {{Heartbeat}}.")
                    .changed()
                {
                    heart::set_enabled(s.settings.heart_rate);
                }
                let green = Color32::from_rgb(120, 200, 130);
                let weak = ui.visuals().weak_text_color();
                let (msg, color) = match heart::status() {
                    heart::Status::Off => ("Off".to_string(), weak),
                    heart::Status::Searching => ("Searching… Start broadcasting in HeartCast on your iPhone.".to_string(), weak),
                    heart::Status::Connecting(name) => (format!("Connecting to {name}…"), weak),
                    heart::Status::Connected(name) => match heart::bpm() {
                        Some(bpm) => (format!("❤ {bpm} bpm from {name}"), green),
                        None => (format!("Connected to {name}, waiting for a reading…"), weak),
                    },
                    heart::Status::Failed(e) => (e, Color32::from_rgb(235, 150, 60)),
                };
                ui.add(egui::Label::new(RichText::new(msg).small().color(color)).wrap());
            });

            ui.add_space(8.0);
            egui::CollapsingHeader::new("Variables").default_open(true).show(ui, |ui| {
                for v in VARIABLES {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{{{{{}}}}}", v.name)).monospace());
                        ui.label(RichText::new(v.description).small().weak());
                    });
                }
            });
        });

        // ---- Center: clip editor ----
        egui::CentralPanel::default().show(ui, |ui| {
            let sel = self.timeline.selected.filter(|id| s.project.get(*id).is_some());
            self.timeline.selected = sel;
            let Some(id) = sel else {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new("Select a clip on the timeline to edit it,\nor double-click empty space to add one.").weak());
                });
                return;
            };
            let (lo, hi) = s.project.neighbour_bounds(id);
            let project_len = s.project.length;
            let clip = s.project.get_mut(id).unwrap();

            ui.horizontal(|ui| {
                ui.heading("Clip");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Delete clip").clicked() {
                        self.timeline.selected = None;
                    }
                });
            });
            let deleted = self.timeline.selected.is_none();

            ui.horizontal(|ui| {
                ui.label("Start");
                let mut start = clip.start;
                if ui.add(egui::DragValue::new(&mut start).range(lo..=(hi - clip.duration).max(lo)).speed(0.05).suffix(" s")).changed() {
                    clip.start = start;
                }
                ui.label("Duration");
                let max_dur = (hi.min(project_len) - clip.start).max(MIN_CLIP);
                ui.add(egui::DragValue::new(&mut clip.duration).range(MIN_CLIP..=max_dur).speed(0.05).suffix(" s"));
            });

            let text_id = ui.make_persistent_id(("clip_text", id));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Insert:").small());
                let label = if self.emoji.open { "😀 Emoji ▲" } else { "😀 Emoji ▼" };
                if ui.small_button(label).on_hover_text("Show or hide the emoji picker").clicked() {
                    self.emoji.open = !self.emoji.open;
                }
                if ui
                    .small_button("[[ ]] Optional")
                    .on_hover_text("Hide this part while a variable inside has no data, e.g. [[❤ {{Heartbeat}} bpm]]. Wraps the selected text.")
                    .clicked()
                {
                    emoji::wrap_selection(ui.ctx(), text_id, &mut clip.text, "[[", "]]");
                }
                for v in VARIABLES {
                    if ui.small_button(v.name).on_hover_text(v.description).clicked() {
                        emoji::insert_at_cursor(ui.ctx(), text_id, &mut clip.text, &format!("{{{{{}}}}}", v.name));
                    }
                }
            });

            ui.add(
                egui::TextEdit::multiline(&mut clip.text)
                    .id(text_id)
                    .desired_width(f32::INFINITY)
                    .desired_rows(5)
                    .hint_text("Bubble text. Use {{Variables}} and [[optional parts]]."),
            );

            if self.emoji.open
                && let Some(e) = self.emoji.show(ui)
            {
                emoji::insert_at_cursor(ui.ctx(), text_id, &mut clip.text, e);
            }

            let rendered = template::render(&clip.text);
            let chars = rendered.chars().count();
            let lines = rendered.lines().count();
            let over = chars > MAX_CHARS || lines > MAX_LINES;
            ui.label(
                RichText::new(format!("{chars}/{MAX_CHARS} chars · {lines}/{MAX_LINES} lines (after variables)"))
                    .small()
                    .color(if over { Color32::from_rgb(235, 150, 60) } else { ui.visuals().weak_text_color() }),
            );
            if over {
                ui.label(RichText::new("Text past the limit will be cut off in VRChat.").small().color(Color32::from_rgb(235, 150, 60)));
            }

            if deleted {
                s.project.remove(id);
            } else {
                s.project.sort();
            }
        });

        drop(guard);
        self.autosave(false);

        // Keep the UI ticking: smooth while playing, once a second otherwise (for clock vars).
        let playing = self.shared.lock().unwrap().playback.playing;
        ctx.request_repaint_after(if playing { Duration::from_millis(33) } else { Duration::from_secs(1) });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.autosave(true);
        heart::shutdown();
        // Clear the bubble on exit.
        let s = self.shared.lock().unwrap();
        if s.settings.enabled && s.playback.playing {
            if let Ok(sender) = crate::osc::Sender::new() {
                let _ = sender.chatbox(&s.settings.target(), "", false);
            }
        }
    }
}
