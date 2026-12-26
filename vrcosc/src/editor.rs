//! Writing one message: the text with its variables coloured in, suggestions while typing `{{`,
//! and how the result reads in VRChat.

use crate::emoji::{insert_at_cursor, wrap_selection};
use crate::model::{MAX_CHARS, MAX_LINES, MIN_CLIP, Project, Settings};
use crate::palette::Palette;
use crate::template::{self, Source, Token, VARIABLES, VarInfo};
use crate::theme;
use eframe::egui::{
    self, Align, Area, Color32, DragValue, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Order, Popup, Rect,
    RectAlign, Response, RichText, ScrollArea, Stroke, TextEdit,
    text::{CCursor, CCursorRange, LayoutJob, TextFormat},
};

const SUGGESTIONS: usize = 7;

#[derive(Default)]
pub struct Editor {
    /// Give the text box keyboard focus on the next frame.
    pub focus: bool,
    highlighted: usize,
    /// Where the suggestion list was drawn last frame.
    popup: Option<Rect>,
}

pub enum Action {
    Delete,
    Duplicate,
    /// Hide the selected text while a variable in it has no data.
    Optional,
}

/// Everything you can do to a message besides writing it. Also the right-click menu on the timeline.
pub fn options(ui: &mut egui::Ui, project: &mut Project, id: u64) -> Option<Action> {
    let (lo, hi) = project.neighbour_bounds(id);
    let clip = project.get_mut(id)?;
    ui.horizontal(|ui| {
        ui.label(RichText::new("From").color(theme::MUTED));
        let latest = (hi - clip.duration).max(lo);
        ui.add(DragValue::new(&mut clip.start).range(lo..=latest).speed(0.05).max_decimals(2).suffix(" s"));
        ui.label(RichText::new("for").color(theme::MUTED));
        let longest = (hi - clip.start).max(MIN_CLIP);
        ui.add(DragValue::new(&mut clip.duration).range(MIN_CLIP..=longest).speed(0.05).max_decimals(2).suffix(" s"));
    });
    ui.separator();
    let mut action = None;
    if theme::menu_item(ui, true, "Hide selected text when empty", "[[ ]]") {
        action = Some(Action::Optional);
    }
    if theme::menu_item(ui, true, "Duplicate", "Ctrl+D") {
        action = Some(Action::Duplicate);
    }
    if theme::menu_item(ui, true, "Delete", "Del") {
        action = Some(Action::Delete);
    }
    action
}

/// Why a source has nothing to show.
fn missing(source: Source, settings: &Settings) -> &'static str {
    match source {
        Source::Music => "No song is playing.",
        Source::Weather if settings.weather_location.trim().is_empty() => "The weather needs your city.",
        Source::Weather => "There's no weather yet.",
        Source::Heart if !settings.uses(source) => "Heart rate is turned off.",
        Source::Heart => "There's no heart rate yet.",
        Source::Trackers => "No SlimeVR trackers found.",
        Source::Headset => "There's no headset battery yet.",
        Source::Time | Source::Computer => "Your computer doesn't report all of this.",
    }
}

fn text_id(clip: u64) -> Id {
    Id::unique(("clip_text", clip))
}

/// The unfinished variable name before the cursor: where it starts (in characters) and what's typed so far.
fn unfinished(text: &str, cursor: usize) -> Option<(usize, String)> {
    let before: String = text.chars().take(cursor).collect();
    let open = before.rfind("{{")? + 2;
    let typed = &before[open..];
    typed.chars().all(char::is_alphanumeric).then(|| (before[..open].chars().count(), typed.to_owned()))
}

/// Variables matching what's typed, names starting with it first. Kinds that aren't used only show up when nothing else
/// matches.
fn suggestions(typed: &str, uses: impl Fn(Source) -> bool) -> Vec<&'static VarInfo> {
    let typed = typed.to_lowercase();
    let mut found: Vec<_> = VARIABLES.iter().filter(|v| v.name.to_lowercase().contains(&typed) || v.label.to_lowercase().contains(&typed)).collect();
    if found.iter().any(|v| uses(v.source)) {
        found.retain(|v| uses(v.source));
    }
    found.sort_by_key(|v| !v.name.to_lowercase().starts_with(&typed));
    found.truncate(SUGGESTIONS);
    found
}

/// Replace the unfinished name with the whole variable, reusing a `}}` that's already there.
fn complete(ctx: &egui::Context, id: Id, text: &mut String, start: usize, typed: &str, name: &str) {
    let byte = |text: &str, i: usize| text.char_indices().nth(i).map_or(text.len(), |(b, _)| b);
    let (from, to) = (byte(text, start), byte(text, start + typed.chars().count()));
    let close = if text[to..].starts_with("}}") { "" } else { "}}" };
    text.replace_range(from..to, &format!("{name}{close}"));
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let after = CCursor::new(start + name.chars().count() + 2);
    state.cursor.set_char_range(Some(CCursorRange::one(after)));
    state.store(ctx, id);
}

fn highlight(text: &str, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (range, token) in template::tokens(text) {
        let mut format = TextFormat::simple(FontId::proportional(size), theme::TEXT);
        match token {
            Token::Text => {}
            Token::Variable(source) => format.color = theme::source(source),
            Token::Unknown => {
                format.color = theme::WARN;
                format.underline = Stroke::new(1.0, theme::WARN);
            }
            Token::Bracket => format.color = theme::MUTED,
        }
        job.append(&text[range], 0.0, format);
    }
    job
}

impl Editor {
    /// Insert into a clip's text at the cursor and keep typing after it.
    pub fn insert(&mut self, ctx: &egui::Context, project: &mut Project, clip: u64, s: &str) {
        if let Some(c) = project.get_mut(clip) {
            insert_at_cursor(ctx, text_id(clip), &mut c.text, s);
            self.focus = true;
        }
    }

    /// Hide the selected part of a clip's text while a variable in it has no data.
    pub fn make_optional(&mut self, ctx: &egui::Context, project: &mut Project, clip: u64) {
        if let Some(c) = project.get_mut(clip) {
            wrap_selection(ctx, text_id(clip), &mut c.text, "[[", "]]");
            self.focus = true;
        }
    }

    /// `number` is the message's place in the list, or `None` with the timeline, which has the message's options in a
    /// menu here. `on_stage` is the text the preview shows, so it isn't repeated.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        project: &mut Project,
        settings: &mut Settings,
        palette: &mut Palette,
        id: u64,
        number: Option<usize>,
        on_stage: &str,
    ) -> Option<Action> {
        if let Some(number) = number {
            ui.label(RichText::new(format!("Write message {number}")).font(theme::medium(14.0)));
        }
        // A long message scrolls, so what's under it stays in view.
        let height = (ui.available_height() * 0.6).max(84.0);
        let clip = project.get_mut(id)?;
        let text_rect = ScrollArea::vertical()
            .id_salt(("text", id))
            .max_height(height)
            .show(ui, |ui| self.text_box(ui, id, &mut clip.text, settings))
            .inner_rect;

        let rendered = template::render(&clip.text);
        let kept = template::clamp_to_chatbox(&rendered);
        let (chars, lines) = (rendered.chars().count(), rendered.lines().count());
        let over = chars > MAX_CHARS || lines > MAX_LINES;
        let text = clip.text.clone();

        let row = ui.horizontal(|ui| {
            let live = ui.button("Add live info").on_hover_text("The time, your song, the weather and more");
            let emoji = ui.button("Emoji");
            // Above the text, so you can see what you're adding to.
            let above = |button: &Response| {
                theme::menu(Popup::from_toggle_button_response(button))
                    .anchor(text_rect)
                    .align(RectAlign::TOP_START)
                    .layout(Layout::top_down(Align::Min))
                    .width(400.0)
            };
            let size = |ui: &mut egui::Ui| {
                ui.set_width(400.0);
                ui.set_height(290.0);
            };
            let info = above(&live).show(|ui| {
                size(ui);
                let picked = palette.live(ui, settings);
                if picked.is_some() {
                    ui.close();
                }
                picked
            });
            // Emoji often come in twos and threes, so those leave it open.
            let face = above(&emoji).show(|ui| {
                size(ui);
                palette.emoji(ui)
            });
            let picked = info.and_then(|r| r.inner).or(face.and_then(|r| r.inner));

            let action = ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let action = if number.is_none() {
                        let button = ui.button("Options");
                        theme::menu(Popup::from_toggle_button_response(&button)).show(|ui| options(ui, project, id)).and_then(|r| r.inner)
                    } else {
                        None
                    };
                    let mut count = format!("{chars} of {MAX_CHARS} characters");
                    if lines + 1 >= MAX_LINES {
                        count += &format!(", {lines} of {MAX_LINES} lines");
                    }
                    ui.label(RichText::new(count).small().color(if over { theme::WARN } else { theme::MUTED }));
                    action
                })
                .inner;
            (Popup::default_response_id(&live), picked, action)
        });
        let (live_menu, picked, action) = row.inner;
        if let Some(s) = picked {
            self.insert(ui.ctx(), project, id, &s);
        }

        ScrollArea::vertical().id_salt("result").auto_shrink([false, false]).show(ui, |ui| {
            for source in without_data(&text) {
                ui.horizontal_wrapped(|ui| {
                    let hide = template::hide_missing(&text, source);
                    let mut why = missing(source, settings).to_owned();
                    if hide.is_none() {
                        why += " That part stays hidden until there is.";
                    }
                    ui.label(RichText::new(why).small().color(theme::WARN));
                    if source != Source::Computer && ui.small_button("Set up").clicked() {
                        settings.set_uses(source, true);
                        palette.open(source);
                        Popup::open_id(ui.ctx(), live_menu);
                    }
                    if let Some(hidden) = hide
                        && ui.small_button("Hide this line when empty").clicked()
                        && let Some(c) = project.get_mut(id)
                    {
                        c.text = hidden;
                    }
                });
            }
            // Only when the preview shows something else, or part of it gets lost.
            if rendered.trim().is_empty() || (kept == on_stage && !over) {
                return;
            }
            let title = if over { "VRChat cuts off the crossed-out part" } else { "This message will say" };
            ui.label(RichText::new(title).small().color(if over { theme::WARN } else { theme::MUTED }));
            Frame::new().fill(theme::BUBBLE).corner_radius(12.0).inner_margin(Margin::symmetric(16, 9)).show(ui, |ui| {
                let mut job = LayoutJob::default();
                let format = |color| TextFormat::simple(FontId::proportional(15.0), color);
                job.append(&kept, 0.0, format(Color32::WHITE));
                let mut cut = format(theme::WARN);
                cut.strikethrough = Stroke::new(1.0, theme::WARN);
                job.append(rendered.strip_prefix(kept.as_str()).unwrap_or_default(), 0.0, cut);
                ui.label(job);
            });
        });
        action
    }

    fn text_box(&mut self, ui: &mut egui::Ui, clip: u64, text: &mut String, settings: &mut Settings) {
        let id = text_id(clip);
        let ctx = ui.ctx().clone();

        // The list stays up while the pointer is on it, since pressing there takes focus from the text.
        let on_popup = self.popup.is_some_and(|r| ctx.pointer_latest_pos().is_some_and(|p| r.contains(p)));
        let focused = ctx.memory(|m| m.has_focus(id));
        let cursor = TextEdit::load_state(&ctx, id).and_then(|s| s.cursor.char_range()).filter(|r| r.is_empty());
        let open = cursor.filter(|_| focused || on_popup).and_then(|r| unfinished(text, r.primary.index.0));
        let found = open.as_ref().map(|(_, typed)| suggestions(typed, |s| settings.uses(s))).unwrap_or_default();
        if found.is_empty() {
            self.highlighted = 0;
            self.popup = None;
        } else {
            self.highlighted = self.highlighted.min(found.len() - 1);
            // Taken before the text box sees them.
            let key = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            if key(Key::ArrowDown) {
                self.highlighted = (self.highlighted + 1) % found.len();
            }
            if key(Key::ArrowUp) {
                self.highlighted = (self.highlighted + found.len() - 1) % found.len();
            }
            if key(Key::Enter)
                && let Some((start, typed)) = &open
            {
                let v = found[self.highlighted];
                settings.set_uses(v.source, true);
                complete(&ctx, id, text, *start, typed, v.name);
                self.highlighted = 0;
                self.popup = None;
                return self.text_box(ui, clip, text, settings);
            }
        }

        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, width: f32| {
            let mut job = highlight(buf.as_str(), 16.0);
            job.wrap.max_width = width;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let out = TextEdit::multiline(text)
            .id(id)
            .desired_width(f32::INFINITY)
            .desired_rows(3)
            .margin(Margin::symmetric(12, 9))
            .hint_text("Type your message here")
            .layouter(&mut layouter)
            .show(ui);
        if std::mem::take(&mut self.focus) {
            out.response.request_focus();
        }

        let (Some((start, typed)), false) = (open, found.is_empty()) else { return };
        let at = out.galley_pos + out.galley.pos_from_cursor(CCursor::new(start)).left_bottom().to_vec2();
        let area = Area::new(id.with("suggestions")).order(Order::Foreground).fixed_pos(at + egui::vec2(-12.0, 6.0)).show(&ctx, |ui| {
            Frame::popup(ui.style()).inner_margin(5.0).show(ui, |ui| {
                ui.set_width(300.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                let mut picked = None;
                for (i, v) in found.iter().enumerate() {
                    let mut job = LayoutJob::default();
                    job.append(v.label, 0.0, TextFormat::simple(FontId::proportional(14.0), theme::source(v.source)));
                    let value = template::value(v.name).unwrap_or_else(|| "nothing right now".into());
                    job.append(&value, 12.0, TextFormat::simple(FontId::proportional(13.0), theme::MUTED));
                    let fill = if i == self.highlighted { theme::RAISED_HOVER } else { Color32::TRANSPARENT };
                    let row = ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                        ui.add(egui::Button::new(job).fill(fill).truncate())
                    });
                    if row.inner.on_hover_text(v.description).clicked() {
                        picked = Some(*v);
                    }
                }
                picked
            })
        });
        self.popup = Some(area.response.rect);
        if let Some(v) = area.inner.inner {
            settings.set_uses(v.source, true);
            complete(&ctx, id, text, start, &typed, v.name);
            self.focus = true;
            self.popup = None;
        }
    }
}

/// Sources of the variables in this text that have nothing to show right now.
fn without_data(text: &str) -> Vec<Source> {
    let mut out = Vec::new();
    for (range, token) in template::tokens(text) {
        if let Token::Variable(source) = token
            && !out.contains(&source)
            && template::value(text[range].trim_matches(['{', '}']).trim()).is_none()
        {
            out.push(source);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_only_inside_an_open_variable() {
        assert_eq!(unfinished("é {{Ti", 6), Some((4, "Ti".into())));
        assert_eq!(unfinished("{{", 2), Some((2, String::new())));
        assert_eq!(unfinished("{{Time}} x", 10), None);
        assert_eq!(unfinished("plain", 5), None);
        // Cursor before the braces.
        assert_eq!(unfinished("ab {{Ti", 2), None);
    }

    #[test]
    fn best_match_comes_first() {
        assert_eq!(suggestions("temp", |_| true)[0].name, "Temp");
        assert_eq!(suggestions("song", |_| true)[0].name, "Song");
        assert_eq!(suggestions("processor", |_| true)[0].name, "CPU");
        assert!(suggestions("zzz", |_| true).is_empty());
        // Only what's used, unless nothing used matches.
        let time_only = |s| s == Source::Time;
        assert!(suggestions("", time_only).iter().all(|v| v.source == Source::Time));
        assert_eq!(suggestions("gpu", time_only)[0].name, "GPU");
    }

    #[test]
    fn completing_closes_the_variable_once() {
        let ctx = egui::Context::default();
        let id = Id::unique("complete");
        let mut text = String::from("é {{Ti now");
        complete(&ctx, id, &mut text, 4, "Ti", "Time");
        assert_eq!(text, "é {{Time}} now");
        let mut text = String::from("{{Ti}}");
        complete(&ctx, id, &mut text, 2, "Ti", "Time12");
        insert_at_cursor(&ctx, id, &mut text, "!");
        assert_eq!(text, "{{Time12}}!");
    }

    #[test]
    fn names_sources_without_data_once() {
        assert_eq!(without_data("{{Weekday}} {{Heartbeat}} {{Heartbeat}}"), [Source::Heart]);
    }
}
