//! The messages as a numbered list, played from top to bottom. Each row has everything you can do to a message
//! besides writing it.

use crate::model::{Clip, MIN_CLIP, Project};
use crate::theme::{self, mix};
use crate::template;
use eframe::egui::{
    self, Align, Align2, Button, Color32, FontId, Label, Layout, Pos2, Rect, Response, Role, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
};

const ROW_H: f32 = 40.0;
const GAP: f32 = 4.0;
/// The line with the Add button.
const FOOTER_H: f32 = 38.0;
/// How long a new message stays, in seconds.
pub const NEW_SECONDS: f64 = 10.0;

pub enum Action {
    Add,
    Select(u64),
    Move { id: u64, down: bool },
    Seconds(u64, f64),
    Duplicate(u64),
    Delete(u64),
}

#[derive(Default)]
pub struct Messages {
    /// What was selected last frame, to scroll to it when that changes.
    selected: Option<u64>,
}

/// Height that fits every message.
pub fn full_height(count: usize) -> f32 {
    count as f32 * (ROW_H + GAP) + FOOTER_H
}

impl Messages {
    /// `playhead` is where the loop is, while it plays.
    pub fn show(&mut self, ui: &mut Ui, project: &Project, selected: Option<u64>, playhead: Option<f64>) -> Option<Action> {
        let mut action = None;
        let scroll_to = selected.filter(|_| self.selected != selected);
        self.selected = selected;
        ui.spacing_mut().item_spacing.y = GAP;
        let height = (ui.available_height() - FOOTER_H).max(ROW_H);
        ScrollArea::vertical().id_salt("messages").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            let count = project.clips.len();
            for (i, clip) in project.clips.iter().enumerate() {
                let row = row(ui, i, count, clip, selected == Some(clip.id), playhead, &mut action);
                if scroll_to == Some(clip.id) {
                    row.scroll_to_me(None);
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.add(Button::new("Add message").min_size(Vec2::new(0.0, 30.0))).clicked() {
                action = Some(Action::Add);
            }
            let hint = match project.clips.len() {
                0 => "No messages yet.",
                1 => "This one stays up the whole time. Add another to take turns.",
                _ => "They play from top to bottom, then start again.",
            };
            ui.add(Label::new(RichText::new(hint).small().color(theme::MUTED)).truncate());
        });
        action
    }
}

fn row(
    ui: &mut Ui,
    i: usize,
    count: usize,
    clip: &Clip,
    selected: bool,
    playhead: Option<f64>,
    action: &mut Option<Action>,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
    let said = template::render(&clip.text);
    let label = match said.trim() {
        "" if clip.text.trim().is_empty() => "Empty",
        "" => "Nothing to show right now",
        text => text,
    };
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, format!("Message {}: {label}", i + 1)));
    if resp.clicked() {
        *action = Some(Action::Select(clip.id));
    }

    let painter = ui.painter_at(rect);
    let fill = if selected {
        theme::RAISED
    } else if resp.contains_pointer() {
        mix(theme::WELL, theme::RAISED, 0.5)
    } else {
        theme::WELL
    };
    painter.rect_filled(rect, theme::RADIUS, fill);
    if selected || resp.has_focus() {
        painter.rect_stroke(rect, theme::RADIUS, Stroke::new(1.5, theme::TEXT), StrokeKind::Inside);
    }
    // On screen now: the number lights up, and a line shows how long is left.
    let now = playhead.filter(|t| (clip.start..clip.end()).contains(t));
    let number = if now.is_some() { theme::SKY } else { theme::MUTED };
    painter.text(Pos2::new(rect.min.x + 20.0, rect.center().y), Align2::CENTER_CENTER, i + 1, theme::medium(15.0), number);
    if let Some(t) = now {
        let done = ((t - clip.start) / clip.duration) as f32;
        let bar = Rect::from_min_size(Pos2::new(rect.min.x + 6.0, rect.max.y - 4.0), Vec2::new((rect.width() - 12.0) * done, 2.0));
        painter.rect_filled(bar, 1.0, theme::SKY);
    }

    let inner = Rect::from_min_max(rect.min + Vec2::new(38.0, 0.0), rect.max - Vec2::new(6.0, 0.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if icon(ui, Icon::Delete, true, "Delete").clicked() {
            *action = Some(Action::Delete(clip.id));
        }
        if icon(ui, Icon::Duplicate, true, "Duplicate").clicked() {
            *action = Some(Action::Duplicate(clip.id));
        }
        if icon(ui, Icon::Down, i + 1 < count, "Move down").clicked() {
            *action = Some(Action::Move { id: clip.id, down: true });
        }
        if icon(ui, Icon::Up, i > 0, "Move up").clicked() {
            *action = Some(Action::Move { id: clip.id, down: false });
        }
        ui.add_space(8.0);
        let mut seconds = clip.duration;
        let field = theme::seconds(&mut seconds).range(MIN_CLIP..=3600.0).speed(0.1);
        if ui.add(field).on_hover_text("Click to type a number, or drag left and right").changed() {
            *action = Some(Action::Seconds(clip.id, seconds));
        }
        ui.add_space(6.0);
        ui.add(Label::new(RichText::new("Show for").color(theme::MUTED)).selectable(false));
        ui.add_space(12.0);

        // What it says, in the room that's left.
        let room = ui.available_rect_before_wrap();
        let color = if said.trim().is_empty() { theme::MUTED } else { theme::TEXT };
        let one_line = label.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut job = egui::text::LayoutJob::simple(one_line, FontId::proportional(14.0), color, room.width().max(20.0));
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(Pos2::new(room.min.x, room.center().y - galley.size().y / 2.0), galley, color);
    });
    resp
}

#[derive(Clone, Copy)]
enum Icon {
    Up,
    Down,
    Duplicate,
    Delete,
}

/// A small button with a drawn icon, since the fonts don't have matching ones.
fn icon(ui: &mut Ui, icon: Icon, enabled: bool, name: &str) -> Response {
    let resp = ui.add_enabled_ui(enabled, |ui| ui.allocate_response(Vec2::new(29.0, 30.0), Sense::click())).inner;
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    let color = if !enabled {
        theme::RAISED_HOVER
    } else if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(resp.rect.shrink(1.0), theme::RADIUS, theme::RAISED_HOVER);
        Color32::WHITE
    } else {
        theme::MUTED
    };
    let c = resp.rect.center();
    let at = |x: f32, y: f32| c + Vec2::new(x, y);
    let stroke = Stroke::new(1.5, color);
    let line = |points: &[Pos2]| {
        ui.painter().line(points.to_vec(), stroke);
    };
    match icon {
        Icon::Up | Icon::Down => {
            let s = if matches!(icon, Icon::Up) { 1.0 } else { -1.0 };
            line(&[at(0.0, 6.0 * s), at(0.0, -6.0 * s)]);
            line(&[at(-4.5, -1.5 * s), at(0.0, -6.0 * s), at(4.5, -1.5 * s)]);
        }
        Icon::Duplicate => {
            let front = Rect::from_min_max(at(-2.5, -2.5), at(6.0, 6.0));
            ui.painter().rect_stroke(front, 1.5, stroke, StrokeKind::Middle);
            line(&[at(-2.5, 2.5), at(-6.0, 2.5), at(-6.0, -6.0), at(2.5, -6.0), at(2.5, -2.5)]);
        }
        Icon::Delete => {
            line(&[at(-6.0, -4.0), at(6.0, -4.0)]);
            line(&[at(-2.0, -4.0), at(-2.0, -6.5), at(2.0, -6.5), at(2.0, -4.0)]);
            line(&[at(-4.5, -4.0), at(-3.8, 6.5), at(3.8, 6.5), at(4.5, -4.0)]);
        }
    }
    resp.on_hover_text(name)
}
