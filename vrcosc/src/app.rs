//! Main window: puts the preview, messages, editor and settings together, plus shortcuts, undo and autosave.

use crate::editor::{self, Editor};
use crate::messages::{self, Messages};
use crate::model::{Clip, MIN_LENGTH, Project, SaveFile, Shared};
use crate::palette::Palette;
use crate::timeline::{NEW_CLIP_LEN, Timeline};
use crate::tour::{self, Places, Progress, Tour};
use crate::{heart, palette, stage, template, theme, update, weather};
use eframe::egui::{self, Align2, Area, Frame, Margin, Order, Popup, util::undoer::Undoer};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the note after deleting a message stays.
const DELETED_NOTE: Duration = Duration::from_secs(8);

pub struct App {
    shared: Arc<Mutex<Shared>>,
    /// Also keeps which message is selected when the list is showing.
    timeline: Timeline,
    messages: Messages,
    /// When a message was deleted, and the project right after. The note goes away once anything else changes.
    deleted: Option<(Instant, Project)>,
    /// Asking before a project that needs the timeline is turned into a list.
    ask_line_up: bool,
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
    let mut file: SaveFile = save_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    file.settings.guess_uses(&file.project);
    file
}

impl App {
    pub fn new(shared: Arc<Mutex<Shared>>) -> Self {
        let mut tour = Tour::default();
        let last_saved = {
            let s = shared.lock().unwrap();
            if s.settings.tour_seen < tour::VERSION {
                tour.start();
            }
            serialize(&s)
        };
        Self {
            shared,
            timeline: Timeline::default(),
            messages: Messages::default(),
            deleted: None,
            ask_line_up: false,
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
    fn settings(&mut self, ui: &mut egui::Ui, s: &mut Shared) {
        self.undo_items(ui, &mut s.project);
        ui.separator();
        ui.checkbox(&mut s.settings.notify_sound, "Play VRChat's sound for each message");
        let mut timeline = s.settings.timeline;
        if ui
            .checkbox(&mut timeline, "Use the timeline")
            .on_hover_text("For messages that overlap, pauses and exact times. The simple list is enough for most.")
            .changed()
        {
            if timeline || s.project.is_list() {
                s.settings.timeline = timeline;
                self.ask_line_up = false;
            } else {
                self.ask_line_up = true;
            }
        }
        if self.ask_line_up {
            let question = "The list plays messages one after another. Pauses go away, and messages that overlap take turns instead.";
            theme::paragraph(ui, egui::RichText::new(question).color(theme::WARN));
            ui.horizontal(|ui| {
                if ui.button("Switch to the list").clicked() {
                    self.history.add_undo(&s.project);
                    s.project.line_up();
                    s.settings.timeline = false;
                    self.ask_line_up = false;
                }
                if ui.button("Cancel").clicked() {
                    self.ask_line_up = false;
                }
            });
        }
        ui.separator();
        ui.collapsing("What I use", |ui| palette::choices(ui, &mut s.settings));
        ui.collapsing("Not showing up in VRChat?", |ui| stage::troubleshooting(ui, &mut s.settings));
        ui.collapsing("Updates", |ui| stage::update_settings(ui, &mut s.settings));
        ui.collapsing("Advanced", |ui| stage::connection_settings(ui, &mut s.settings));
        ui.separator();
        if theme::menu_item(ui, true, "Show the welcome tour", "") {
            self.tour.start();
        }
    }

    fn undo_items(&mut self, ui: &mut egui::Ui, project: &mut Project) {
        if theme::menu_item(ui, self.history.has_undo(project), "Undo", "Ctrl+Z") {
            self.undo(project);
        }
        if theme::menu_item(ui, self.history.has_redo(project), "Redo", "Ctrl+Shift+Z") {
            self.redo(project);
        }
    }

    /// The right-click menu on empty space in the timeline.
    fn loop_items(&mut self, ui: &mut egui::Ui, s: &mut Shared, pos: f64) {
        let project = &mut s.project;
        if theme::menu_item(ui, true, "Add message", "") {
            self.add(project, pos, true);
        }
        self.undo_items(ui, project);
        if theme::menu_item(ui, true, "Back to the start", "Home") {
            s.playback.seek(0.0);
        }
        if theme::menu_item(ui, !self.timeline.fit, "Show whole loop", "Ctrl+scroll") {
            self.timeline.fit = true;
        }
    }

    /// The buttons above the timeline.
    fn timeline_bar(&mut self, ui: &mut egui::Ui, project: &mut Project, pos: f64) {
        ui.horizontal(|ui| {
            if ui.button("Add message").clicked() {
                self.add(project, pos, true);
            }
            ui.add_space(8.0);
            ui.label("Starts over after");
            let shortest = project.last_end().max(MIN_LENGTH);
            let length = theme::seconds(&mut project.length).range(shortest..=3600.0).speed(0.25);
            ui.add(length);
            if !self.timeline.fit && ui.button("Show everything").clicked() {
                self.timeline.fit = true;
            }
        });
    }

    fn list_action(&mut self, s: &mut Shared, action: messages::Action) {
        use messages::Action;
        let project = &mut s.project;
        match action {
            Action::Add => self.add(project, 0.0, false),
            Action::Select(id) => {
                self.timeline.selected = Some(id);
                self.editor.focus = true;
            }
            Action::Move { id, down } => {
                self.timeline.selected = Some(id);
                project.list_move(id, down);
            }
            Action::Seconds(id, seconds) => project.list_set_duration(id, seconds),
            Action::Duplicate(id) => {
                self.timeline.selected = Some(id);
                self.duplicate(project, false);
            }
            Action::Delete(id) => {
                let keep = self.timeline.selected.filter(|&selected| selected != id);
                self.timeline.selected = Some(id);
                self.delete(project, false);
                self.timeline.selected = keep.or(self.timeline.selected);
            }
        }
    }

    /// Says a message was deleted and offers to bring it back.
    fn deleted_note(&mut self, ctx: &egui::Context, project: &mut Project) {
        if self.deleted.as_ref().is_some_and(|(at, after)| at.elapsed() > DELETED_NOTE || after != project) {
            self.deleted = None;
        }
        if self.deleted.is_none() {
            return;
        }
        let at = ctx.content_rect().center_bottom() - egui::vec2(0.0, 14.0);
        let note = Area::new(egui::Id::unique("deleted")).order(Order::Foreground).pivot(Align2::CENTER_BOTTOM).fixed_pos(at);
        let undo = note.show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Message deleted");
                    ui.button("Undo").clicked()
                })
                .inner
            })
            .inner
        });
        if undo.inner {
            self.undo(project);
        }
    }

    fn act(&mut self, ctx: &egui::Context, project: &mut Project, action: Option<editor::Action>) {
        match action {
            Some(editor::Action::Delete) => self.delete(project, true),
            Some(editor::Action::Duplicate) => self.duplicate(project, true),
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

    /// Add an empty message: near `pos` on the timeline, or at the end of the list.
    fn add(&mut self, project: &mut Project, pos: f64, timeline: bool) {
        self.timeline.selected = Some(if timeline {
            let near = (pos * 4.0).ceil() / 4.0;
            project.add_clip_near(0, near, NEW_CLIP_LEN, String::new())
        } else {
            project.list_add(project.clips.len(), messages::NEW_SECONDS, String::new())
        });
        self.editor.focus = true;
    }

    fn duplicate(&mut self, project: &mut Project, timeline: bool) {
        if let Some(c) = self.timeline.selected.and_then(|id| project.get(id)).cloned() {
            self.timeline.selected = Some(if timeline {
                project.add_clip_near(c.layer, c.end(), c.duration, c.text)
            } else {
                project.list_add(project.index(c.id).map_or(usize::MAX, |i| i + 1), c.duration, c.text)
            });
        }
    }

    fn delete(&mut self, project: &mut Project, timeline: bool) {
        let Some(id) = self.timeline.selected.take() else { return };
        let Some(index) = project.index(id) else { return };
        // So that undo brings back exactly this, however recent the last change was.
        self.history.add_undo(project);
        if timeline {
            project.remove(id);
        } else {
            project.list_remove(id);
            // The one that took its place, or the last one.
            self.timeline.selected = project.clips.get(index).or(project.clips.last()).map(|c| c.id);
        }
        self.deleted = Some((Instant::now(), project.clone()));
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

        // Undo and older files can bring back something the list can't show.
        s.settings.timeline |= !s.project.is_list();
        let timeline_view = s.settings.timeline;

        heart::set_enabled(s.settings.uses(template::Source::Heart));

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
                self.duplicate(&mut s.project, timeline_view);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                if s.playback.playing {
                    s.playback.set_playing(false, s.project.length);
                } else {
                    s.playback.start(true, s.project.length);
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                self.delete(&mut s.project, timeline_view);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Home)) {
                s.playback.seek(0.0);
            }
        }

        let height = ui.available_height();
        let stage = if timeline_view { (height * 0.33).clamp(150.0, 300.0) } else { (height * 0.32).clamp(150.0, 280.0) };
        let stage = egui::Panel::top("stage").exact_size(stage).frame(Frame::new()).show_separator_line(false);
        let stage = stage.show(ui, |ui| stage::show(ui, s, pos)).inner;
        let menu = theme::menu(Popup::from_toggle_button_response(&stage.settings));
        // Scrolls when a small window can't fit all of it.
        let fits = ctx.content_rect().height() - 70.0;
        let scroll = egui::ScrollArea::vertical().max_height(fits);
        if menu.show(|ui| scroll.show(ui, |ui| self.settings(ui, s))).is_none() {
            self.ask_line_up = false;
        }

        // ---- The messages ----
        let frame = Frame::new().fill(theme::GROUND).inner_margin(Margin { left: 18, right: 18, top: 6, bottom: 4 });
        let before = self.timeline.selected;
        if timeline_view {
            egui::Panel::top("loop").frame(frame).show_separator_line(false).show(ui, |ui| {
                self.timeline_bar(ui, &mut s.project, pos);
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
        } else {
            // Leaves room to write, and scrolls when there are more messages than fit.
            let room = ui.available_height();
            let list = (messages::full_height(s.project.clips.len()) + 10.0).min((room - 184.0).min(room * 0.6)).max(96.0);
            egui::Panel::top("messages").exact_size(list).frame(frame).show_separator_line(false).show(ui, |ui| {
                let playhead = s.playback.playing.then_some(pos);
                if let Some(action) = self.messages.show(ui, &s.project, self.timeline.selected, playhead) {
                    self.list_action(s, action);
                }
            });
        }

        // There is always something to edit: what you picked, else what's nearest the playhead.
        if self.timeline.selected.is_none_or(|id| s.project.get(id).is_none()) {
            let distance = |c: &Clip| (c.start - pos).max(pos - c.end()).max(0.0);
            let nearest = s.project.clips.iter().min_by(|a, b| distance(a).total_cmp(&distance(b)));
            self.timeline.selected = nearest.map(|c| c.id);
        }
        // While stopped, the preview follows what you pick. The list has no other way to choose what it shows.
        if (!timeline_view || self.timeline.selected != before && before.is_some())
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
                ui.label("Add a message to start writing.");
                return;
            };
            let number = if timeline_view { None } else { s.project.index(id).map(|i| i + 1) };
            let on_stage = template::render_layers(&s.project.texts_at(pos));
            let action = self.editor.show(ui, &mut s.project, &mut s.settings, &mut self.palette, id, number, &on_stage);
            self.act(&ctx, &mut s.project, action);
            if timeline_view {
                s.project.sort();
            }
        });
        self.deleted_note(&ctx, &mut s.project);

        // Without the empty space at the bottom.
        let mut text = writing.response.rect.shrink(6.0);
        text.max.y = text.max.y.min(text.min.y + 190.0);
        let places = Places { text, start: stage.start };
        let progress = Progress::of(s);
        self.tour.show(&ctx, &places, progress, &mut s.settings);
        if touring && !self.tour.running() {
            s.settings.tour_seen = tour::VERSION;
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
        if s.playback.sending() {
            if let Ok(sender) = crate::osc::Sender::new() {
                let _ = sender.chatbox(&s.settings.target(), "", false);
            }
        }
    }
}
