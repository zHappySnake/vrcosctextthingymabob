//! Main window: puts the stage, loop, editor and menus together, plus shortcuts, undo and autosave.

use crate::editor::{self, Editor};
use crate::model::{Clip, MIN_LENGTH, Project, SaveFile, Shared};
use crate::palette::Palette;
use crate::timeline::{NEW_CLIP_LEN, Timeline};
use crate::tour::{Places, Tour};
use crate::{heart, stage, template, theme, update, weather};
use eframe::egui::{self, Frame, Margin, Popup, util::undoer::Undoer};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct App {
    shared: Arc<Mutex<Shared>>,
    timeline: Timeline,
    save_path: Option<PathBuf>,
    last_saved: String,
    last_save_check: Instant,
    editor: Editor,
    palette: Palette,
    history: Undoer<Project>,
    tour: Tour,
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
        let mut tour = Tour::default();
        let last_saved = {
            let s = shared.lock().unwrap();
            if !s.settings.tour_done {
                tour.start();
            }
            serialize(&s)
        };
        Self {
            shared,
            timeline: Timeline::default(),
            save_path: save_path(),
            last_saved,
            last_save_check: Instant::now(),
            editor: Editor::default(),
            palette: Palette::default(),
            history: Undoer::default(),
            tour,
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

impl App {
    /// Everything that isn't needed all the time.
    fn menu(&mut self, ui: &mut egui::Ui, s: &mut Shared, pos: f64) {
        self.loop_items(ui, s, pos);
        ui.separator();
        ui.checkbox(&mut s.settings.enabled, "Send to VRChat")
            .on_hover_text("Turn off to try the loop out without anyone seeing it.");
        ui.collapsing("Connection", |ui| stage::connection_settings(ui, &mut s.settings));
        ui.collapsing("Updates", |ui| stage::update_settings(ui, &mut s.settings));
        ui.separator();
        if theme::menu_item(ui, true, "Welcome tour", "") {
            self.tour.start();
        }
    }

    fn loop_items(&mut self, ui: &mut egui::Ui, s: &mut Shared, pos: f64) {
        let project = &mut s.project;
        if theme::menu_item(ui, true, "Add message", "") {
            self.add(project, pos);
        }
        if theme::menu_item(ui, self.history.has_undo(project), "Undo", "Ctrl+Z") {
            self.undo(project);
        }
        if theme::menu_item(ui, self.history.has_redo(project), "Redo", "Ctrl+Shift+Z") {
            self.redo(project);
        }
        if theme::menu_item(ui, true, "Back to the start", "Home") {
            s.playback.seek(0.0);
        }
        if theme::menu_item(ui, !self.timeline.fit, "Show whole loop", "Ctrl+scroll") {
            self.timeline.fit = true;
        }
        ui.horizontal(|ui| {
            ui.add_space(ui.spacing().button_padding.x);
            ui.label("Loop length");
            let shortest = project.last_end().max(MIN_LENGTH);
            ui.add(egui::DragValue::new(&mut project.length).range(shortest..=3600.0).speed(0.25).max_decimals(2).suffix(" s"));
        });
    }

    fn act(&mut self, ctx: &egui::Context, project: &mut Project, action: Option<editor::Action>) {
        match action {
            Some(editor::Action::Delete) => self.delete(project),
            Some(editor::Action::Duplicate) => self.duplicate(project),
            Some(editor::Action::Optional) => {
                if let Some(id) = self.timeline.selected {
                    self.editor.make_optional(ctx, project, id);
                }
            }
            None => {}
        }
    }

    fn undo(&mut self, project: &mut Project) {
        if let Some(p) = self.history.undo(project).cloned() {
            self.restore(project, p);
        }
    }

    fn redo(&mut self, project: &mut Project) {
        if let Some(p) = self.history.redo(project).cloned() {
            self.restore(project, p);
        }
    }

    /// Go to another state of the project and select the message that changed.
    fn restore(&mut self, project: &mut Project, to: Project) {
        if let Some(c) = to.clips.iter().find(|c| project.get(c.id) != Some(*c)) {
            self.timeline.selected = Some(c.id);
        }
        *project = to;
    }

    fn add(&mut self, project: &mut Project, pos: f64) {
        let near = (pos * 4.0).ceil() / 4.0;
        self.timeline.selected = Some(project.add_clip_near(0, near, NEW_CLIP_LEN, String::new()));
        self.editor.focus = true;
    }

    fn duplicate(&mut self, project: &mut Project) {
        if let Some(c) = self.timeline.selected.and_then(|id| project.get(id)).cloned() {
            self.timeline.selected = Some(project.add_clip_near(c.layer, c.end(), c.duration, c.text));
        }
    }

    fn delete(&mut self, project: &mut Project) {
        if let Some(id) = self.timeline.selected.take() {
            project.remove(id);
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

        let touring = self.tour.running();
        self.tour.keys(&ctx);

        // ---- Keyboard shortcuts (only when not typing) ----
        if !touring && !ctx.egui_wants_keyboard_input() {
            let command = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key));
            let redo = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z));
            if redo || command(egui::Key::Y) {
                self.redo(&mut s.project);
            }
            if command(egui::Key::Z) {
                self.undo(&mut s.project);
            }
            if command(egui::Key::D) {
                self.duplicate(&mut s.project);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                let playing = !s.playback.playing;
                s.playback.set_playing(playing, s.project.length);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)) {
                self.delete(&mut s.project);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Home)) {
                s.playback.seek(0.0);
            }
        }

        let height = ui.available_height();
        let stage = egui::Panel::top("stage").exact_size((height * 0.36).clamp(150.0, 300.0));
        let stage = stage.frame(Frame::new()).show_separator_line(false).show(ui, |ui| stage::show(ui, s, pos));
        let menu = stage.inner;
        theme::menu(Popup::from_toggle_button_response(&menu)).show(|ui| self.menu(ui, s, pos));

        // ---- The loop ----
        let frame = Frame::new().fill(theme::GROUND).inner_margin(Margin { left: 18, right: 18, top: 4, bottom: 4 });
        let before = self.timeline.selected;
        let timeline = egui::Panel::top("loop").frame(frame).show_separator_line(false).show(ui, |ui| {
            let out = self.timeline.show(ui, &mut s.project, pos);
            if let Some(t) = out.seek {
                s.playback.seek(t);
            }
            self.editor.focus |= out.added;
            theme::menu(Popup::context_menu(&out.response)).show(|ui| match self.timeline.menu_clip {
                Some(id) => {
                    let action = editor::options(ui, &mut s.project, id);
                    self.act(&ctx, &mut s.project, action);
                }
                None => self.loop_items(ui, s, pos),
            });
        });

        // There is always something to edit: what you picked, else what's nearest the playhead.
        if self.timeline.selected.is_none_or(|id| s.project.get(id).is_none()) {
            let distance = |c: &Clip| (c.start - pos).max(pos - c.end()).max(0.0);
            let nearest = s.project.clips.iter().min_by(|a, b| distance(a).total_cmp(&distance(b)));
            self.timeline.selected = nearest.map(|c| c.id);
        }
        // While stopped, the preview follows what you pick.
        if self.timeline.selected != before
            && before.is_some()
            && !s.playback.playing
            && let Some(c) = self.timeline.selected.and_then(|id| s.project.get(id))
            && !(c.start..c.end()).contains(&pos)
        {
            s.playback.seek(c.start);
        }

        // ---- Writing ----
        let frame = Frame::new().fill(theme::GROUND).inner_margin(Margin { left: 18, right: 18, top: 8, bottom: 10 });
        let writing = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let Some(id) = self.timeline.selected else {
                if ui.button("Add a message").clicked() {
                    self.add(&mut s.project, pos);
                }
                return;
            };
            let on_stage = template::render_layers(&s.project.texts_at(pos));
            let action = self.editor.show(ui, &mut s.project, &mut s.settings, &mut self.palette, id, &on_stage);
            self.act(&ctx, &mut s.project, action);
            s.project.sort();
        });

        let mut text = writing.response.rect;
        text.max.y = text.max.y.min(text.min.y + 124.0);
        let places = Places { stage: stage.response.rect, timeline: timeline.response.rect, text, menu: menu.rect };
        self.tour.show(&ctx, &places);
        if touring && !self.tour.running() {
            s.settings.tour_done = true;
        }

        self.history.feed_state(ctx.input(|i| i.time), &s.project);
        drop(guard);
        self.autosave(false);

        // `main` starts the new version once the window is closed.
        if update::install_status() == update::Install::Done {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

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
