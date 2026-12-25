//! Layered timeline: drag clips to move them in time or to another layer, drag edges to resize, drag the ruler to scrub,
//! drag the loop marker to change length, click empty space to add a clip. Clips show what they say right now.
//! The whole loop fits the window until you zoom in with Ctrl+scroll. Hold Shift to disable snapping.

use crate::model::{LAYERS, MIN_CLIP, MIN_LENGTH, Project};
use crate::template::{self, Token};
use crate::theme::{self, mix};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
    text::LayoutJob,
};

const RULER_H: f32 = 24.0;
/// Height of one layer.
const LAYER_H: f32 = 66.0;
pub const HEIGHT: f32 = RULER_H + LAYER_H * LAYERS as f32;
/// Room kept after the loop end, for its handle.
const END_PAD: f32 = 28.0;
const EDGE_PX: f32 = 7.0;
const SNAP: f64 = 0.25;
pub const NEW_CLIP_LEN: f64 = 5.0;

#[derive(Clone, Copy, PartialEq)]
enum DragKind {
    Move { grab_offset: f64 },
    ResizeLeft,
    ResizeRight,
    Playhead,
    LoopEnd,
}

#[derive(Clone, Copy)]
struct Drag {
    kind: DragKind,
    clip: Option<u64>,
}

pub struct Timeline {
    pub px_per_sec: f32,
    /// Horizontal scroll, in seconds.
    pub scroll: f64,
    pub selected: Option<u64>,
    /// Keep the whole loop in view.
    pub fit: bool,
    /// The clip that was right-clicked last, if it wasn't empty space.
    pub menu_clip: Option<u64>,
    drag: Option<Drag>,
}

impl Default for Timeline {
    fn default() -> Self {
        Self { px_per_sec: 30.0, scroll: 0.0, selected: None, fit: true, menu_clip: None, drag: None }
    }
}

pub struct Output {
    pub response: egui::Response,
    pub seek: Option<f64>,
    /// A clip was added and should be written next.
    pub added: bool,
}

/// Clips take the colour of the first live value in them; plain text is grey.
fn clip_color(text: &str) -> Color32 {
    let source = template::tokens(text).into_iter().find_map(|(_, t)| match t {
        Token::Variable(s) => Some(s),
        _ => None,
    });
    source.map_or(theme::RAISED_HOVER, |s| mix(theme::GROUND, theme::source(s), 0.3))
}

pub fn format_time(t: f64) -> String {
    let t = t.max(0.0);
    let m = (t / 60.0).floor() as u64;
    let s = t - m as f64 * 60.0;
    if s.fract().abs() < 1e-6 { format!("{m}:{:02}", s as u64) } else { format!("{m}:{s:04.1}") }
}

impl Timeline {
    pub fn show(&mut self, ui: &mut egui::Ui, project: &mut Project, playhead: f64) -> Output {
                let width = ui.available_width();
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::click_and_drag());
        let mut out = Output { response: resp.clone(), seek: None, added: false };
        let ruler = Rect::from_min_size(rect.min, Vec2::new(width, RULER_H));
        let track = Rect::from_min_max(Pos2::new(rect.min.x, ruler.max.y), rect.max);

        let x_of = |t: f64, scroll: f64, pps: f32| rect.min.x + ((t - scroll) as f32) * pps;
        let t_of = |x: f32, scroll: f64, pps: f32| scroll + ((x - rect.min.x) / pps) as f64;

        // The top layer is drawn first.
        let layer_top = |layer: usize| track.min.y + (LAYERS - 1).saturating_sub(layer) as f32 * LAYER_H;
        let layer_at = |y: f32| LAYERS - 1 - (((y - track.min.y) / LAYER_H).max(0.0) as usize).min(LAYERS - 1);

        // ---- Pan & zoom ----
        let fit_pps = (width - END_PAD) / project.length as f32;
        // The scale holds still during a drag, or the loop end would run from the pointer.
        if self.fit && self.drag.is_none() {
            self.px_per_sec = fit_pps;
            self.scroll = 0.0;
        }
        if resp.hovered() {
            let (zoom, scroll_delta, pointer) =
                ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
            if zoom != 1.0 {
                let anchor_x = pointer.map(|p| p.x).unwrap_or(rect.center().x);
                let anchor_t = t_of(anchor_x, self.scroll, self.px_per_sec);
                self.px_per_sec = (self.px_per_sec * zoom).clamp(fit_pps.min(400.0), 400.0);
                self.fit = self.px_per_sec <= fit_pps;
                self.scroll = anchor_t - ((anchor_x - rect.min.x) / self.px_per_sec) as f64;
            }
            let d = if scroll_delta.x.abs() > scroll_delta.y.abs() { scroll_delta.x } else { scroll_delta.y };
            self.scroll -= (d / self.px_per_sec) as f64;
        }
        let visible = (width / self.px_per_sec) as f64;
        let max_scroll = (project.length + (END_PAD / self.px_per_sec) as f64 - visible).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max_scroll);

        let (scroll, pps) = (self.scroll, self.px_per_sec);
        let snap_on = !ui.input(|i| i.modifiers.shift);
        let snap = |t: f64| if snap_on { (t / SNAP).round() * SNAP } else { t };

        // ---- Hit testing ----
        let hit = |p: Pos2| -> Option<Drag> {
            let loop_x = x_of(project.length, scroll, pps);
            if (p.x - loop_x).abs() <= EDGE_PX {
                return Some(Drag { kind: DragKind::LoopEnd, clip: None });
            }
            if ruler.contains(p) {
                return Some(Drag { kind: DragKind::Playhead, clip: None });
            }
            if !track.contains(p) {
                return None;
            }
            let t = t_of(p.x, scroll, pps);
            for c in project.clips.iter().filter(|c| c.layer == layer_at(p.y)) {
                let (x0, x1) = (x_of(c.start, scroll, pps), x_of(c.end(), scroll, pps));
                if p.x < x0 - 1.0 || p.x > x1 + 1.0 {
                    continue;
                }
                let edge = EDGE_PX.min((x1 - x0) / 3.0);
                let kind = if p.x - x0 <= edge {
                    DragKind::ResizeLeft
                } else if x1 - p.x <= edge {
                    DragKind::ResizeRight
                } else {
                    DragKind::Move { grab_offset: t - c.start }
                };
                return Some(Drag { kind, clip: Some(c.id) });
            }
            None
        };

        let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
        let hovered_hit = pointer.and_then(hit);

        // Cursor feedback
        let cursor_kind = self.drag.map(|d| d.kind).or(hovered_hit.map(|h| h.kind));
        if resp.hovered() || self.drag.is_some() {
            match cursor_kind {
                Some(DragKind::ResizeLeft | DragKind::ResizeRight | DragKind::LoopEnd) => {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal)
                }
                Some(DragKind::Move { .. }) if self.drag.is_some() => {
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing)
                }
                Some(DragKind::Move { .. }) => ui.ctx().set_cursor_icon(CursorIcon::Grab),
                _ => {}
            }
        }

        // ---- Click / drag ----
        if resp.drag_started() {
            // Use press origin so a fast drag still grabs what was under the cursor.
            let origin = ui.input(|i| i.pointer.press_origin()).or(pointer);
            self.drag = origin.and_then(hit);
            if let Some(Drag { clip: Some(id), .. }) = self.drag {
                self.selected = Some(id);
            }
        }

        if let (Some(drag), Some(p)) = (self.drag, pointer) {
            if resp.dragged() {
                let t = t_of(p.x, scroll, pps);
                match (drag.kind, drag.clip) {
                    (DragKind::Playhead, _) => out.seek = Some(t.clamp(0.0, project.length - 1e-3)),
                    (DragKind::LoopEnd, _) => {
                        let min = project.last_end().max(MIN_LENGTH);
                        let len = snap(t).max(min);
                        project.length = len;
                    }
                    (kind, Some(id)) => {
                        if let DragKind::Move { grab_offset } = kind
                            && project.get(id).is_some_and(|c| c.layer != layer_at(p.y))
                        {
                            project.move_to_layer(id, layer_at(p.y), snap(t - grab_offset));
                        }
                        let (lo, hi) = project.neighbour_bounds(id);
                        if let Some(c) = project.get_mut(id) {
                            match kind {
                                DragKind::Move { grab_offset } => {
                                    let s = snap(t - grab_offset);
                                    c.start = s.clamp(lo, (hi - c.duration).max(lo));
                                }
                                DragKind::ResizeLeft => {
                                    let end = c.end();
                                    let s = snap(t).clamp(lo, end - MIN_CLIP);
                                    c.start = s;
                                    c.duration = end - s;
                                }
                                DragKind::ResizeRight => {
                                    let e = snap(t).clamp(c.start + MIN_CLIP, hi);
                                    c.duration = e - c.start;
                                }
                                _ => {}
                            }
                        }
                        project.sort();
                    }
                    _ => {}
                }
            }
        }
        if resp.drag_stopped() {
            self.drag = None;
        }

        if resp.secondary_clicked() {
            self.menu_clip = hovered_hit.and_then(|h| h.clip);
            self.selected = self.menu_clip.or(self.selected);
        }

        // Where a click on empty space would put a new clip: layer, start, duration.
        let new_clip = resp.hover_pos().filter(|p| self.drag.is_none() && hovered_hit.is_none() && track.contains(*p)).and_then(|p| {
            let t = snap(t_of(p.x, scroll, pps));
            let (lo, hi) = project.gap_at(layer_at(p.y), t)?;
            let dur = NEW_CLIP_LEN.min(hi - lo);
            (dur >= MIN_CLIP).then(|| (layer_at(p.y), t.clamp(lo, hi - dur), dur))
        });

        if resp.clicked() {
            match hovered_hit {
                Some(Drag { clip: Some(id), .. }) => self.selected = Some(id),
                Some(Drag { kind: DragKind::Playhead, .. }) => {
                    if let Some(p) = pointer {
                        out.seek = Some(t_of(p.x, scroll, pps).clamp(0.0, project.length - 1e-3));
                    }
                }
                _ => {
                    if let Some((layer, start, dur)) = new_clip {
                        self.selected = Some(project.add_clip(layer, start, dur, String::new()));
                        out.added = true;
                    }
                }
            }
        }

        // ---- Paint ----
        let painter = ui.painter_at(rect);
        painter.rect_filled(track, 0.0, theme::WELL);
        let loop_x = x_of(project.length, scroll, pps);

        // Ticks: pick a labelled step that is at least ~70px apart.
        let steps = [0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0];
        let major = *steps.iter().find(|&&s| s as f32 * pps >= 70.0).unwrap_or(&600.0);
        let minor = major / 5.0;
        let t_end = (scroll + visible).min(project.length);
        let mut t = (scroll / minor).floor() * minor;
        while t <= t_end {
            let x = x_of(t, scroll, pps);
            let is_major = ((t / major).round() * major - t).abs() < 1e-6;
            let h = if is_major { 8.0 } else { 3.0 };
            painter.line_segment([Pos2::new(x, ruler.max.y - h), Pos2::new(x, ruler.max.y)], Stroke::new(1.0, theme::RAISED_HOVER));
            // Leave the end of the ruler to the loop handle.
            if is_major && (x + 40.0 < loop_x || t == 0.0) {
                painter.text(Pos2::new(x + 9.0, ruler.min.y + 3.0), Align2::LEFT_TOP, format_time(t), FontId::proportional(12.0), theme::MUTED);
                painter.line_segment([Pos2::new(x, track.min.y), Pos2::new(x, track.max.y)], Stroke::new(1.0, theme::GROUND));
            }
            t += minor;
        }

        for layer in 0..LAYERS {
            let y = layer_top(layer);
            if layer != LAYERS - 1 {
                painter.line_segment([Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)], Stroke::new(1.0, theme::LINE));
            }
            if layer > 0 && !project.clips.iter().any(|c| c.layer == layer) {
                painter.text(
                    Pos2::new(rect.min.x + 12.0, y + LAYER_H / 2.0),
                    Align2::LEFT_CENTER,
                    "Messages up here cover the ones below",
                    FontId::proportional(13.0),
                    theme::MUTED,
                );
            }
        }

        let clip_rect = |layer: usize, start: f64, end: f64| {
            Rect::from_min_max(
                Pos2::new(x_of(start, scroll, pps) + 1.0, layer_top(layer) + 4.0),
                Pos2::new(x_of(end, scroll, pps) - 1.0, layer_top(layer) + LAYER_H - 4.0),
            )
        };
        let radius = CornerRadius::same(theme::RADIUS);

        if let Some((layer, start, dur)) = new_clip {
            let r = clip_rect(layer, start, start + dur);
            painter.rect_filled(r, radius, theme::GROUND);
            painter.rect_stroke(r, radius, Stroke::new(1.0, theme::MUTED), StrokeKind::Inside);
            painter.with_clip_rect(r).text(r.center(), Align2::CENTER_CENTER, "Add here", FontId::proportional(13.0), theme::TEXT);
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        // What each clip says now. One that says nothing doesn't cover the layer below.
        let said: Vec<String> = project.clips.iter().map(|c| template::render(&c.text)).collect();
        let blank = |i: usize| said[i].trim().is_empty();
        let shown = (0..project.clips.len())
            .filter(|&i| !blank(i) && project.clips[i].start <= playhead && playhead < project.clips[i].end())
            .max_by_key(|&i| project.clips[i].layer);

        for (i, c) in project.clips.iter().enumerate() {
            let r = clip_rect(c.layer, c.start, c.end());
            if r.max.x < rect.min.x || r.min.x > rect.max.x {
                continue;
            }
            let selected = self.selected == Some(c.id);
            let color = clip_color(&c.text);
            let text_color = if blank(i) {
                painter.rect_stroke(r, radius, Stroke::new(1.0, mix(color, theme::MUTED, 0.3)), StrokeKind::Inside);
                theme::MUTED
            } else {
                let fill = if shown == Some(i) { mix(color, Color32::WHITE, 0.14) } else { color };
                painter.rect_filled(r, radius, fill);
                theme::TEXT
            };

            let label = match said[i].trim() {
                "" if c.text.trim().is_empty() => "Empty",
                "" => "Nothing to say right now",
                text => text,
            };
            let inner = r.shrink2(Vec2::new(9.0, 5.0));
            if inner.width() > 8.0 {
                let mut job = LayoutJob::simple(label.to_owned(), FontId::proportional(13.0), text_color, inner.width());
                job.wrap.max_rows = 3;
                let galley = painter.layout_job(job);
                painter.with_clip_rect(inner.expand2(Vec2::new(2.0, 4.0)).intersect(rect)).galley(inner.min, galley, text_color);
            }

            // Shade the parts hidden behind a clip on a higher layer.
            for (_, over) in project.clips.iter().enumerate().filter(|&(j, o)| o.layer > c.layer && !blank(j)) {
                let (from, to) = (over.start.max(c.start), over.end().min(c.end()));
                if from < to {
                    let hidden = clip_rect(c.layer, from, to).intersect(r);
                    painter.rect_filled(hidden, 0.0, theme::WELL.gamma_multiply(0.72));
                }
            }
            if selected {
                painter.rect_stroke(r, radius, Stroke::new(2.0, theme::TEXT), StrokeKind::Outside);
            }
            // Grips on the clip under the pointer.
            if hovered_hit.is_some_and(|h| h.clip == Some(c.id)) {
                for x in [r.min.x + 3.5, r.max.x - 3.5] {
                    let y = r.center().y;
                    painter.line_segment([Pos2::new(x, y - 9.0), Pos2::new(x, y + 9.0)], Stroke::new(2.0, theme::TEXT));
                }
            }
        }

        // Loop end: a line with a handle in the ruler.
        let hot = matches!(cursor_kind, Some(DragKind::LoopEnd));
        let end_color = if hot { theme::TEXT } else { theme::MUTED };
        painter.line_segment([Pos2::new(loop_x, ruler.min.y + 4.0), Pos2::new(loop_x, rect.max.y)], Stroke::new(2.0, end_color));
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(loop_x, ruler.center().y), Vec2::new(8.0, 14.0)),
            CornerRadius::same(2),
            end_color,
        );

        // Playhead
        let x = x_of(playhead, scroll, pps);
        // At 0:00 half of the handle is outside the track.
        let painter = ui.painter().with_clip_rect(if x > rect.min.x - 1.0 { rect.expand(8.0) } else { rect });
        painter.line_segment([Pos2::new(x, ruler.center().y), Pos2::new(x, rect.max.y)], Stroke::new(2.0, theme::SKY));
        painter.circle_filled(Pos2::new(x, ruler.center().y + 2.0), 6.0, theme::SKY);

        if hot && resp.hovered() {
            resp.on_hover_text_at_pointer("Drag to change the loop length");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput};

    /// Drive the widget with a real drag: pick up a clip and drop it one layer higher.
    #[test]
    fn drags_a_clip_to_another_layer() {
        let ctx = egui::Context::default();
        let mut timeline = Timeline { fit: false, ..Default::default() };
        let mut project = Project { length: 30.0, clips: vec![], next_id: 1 };
        let id = project.add_clip(0, 0.0, 5.0, "a".into());
        let mut origin = Pos2::ZERO;
        let mut time = 0.0;
        let mut frame = |events: Vec<Event>, project: &mut Project| {
            time += 0.1;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 300.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                origin = ui.next_widget_position();
                timeline.show(ui, project, 0.0);
            });
            output.textures_delta.clear();
            origin
        };
        let origin = frame(vec![], &mut project);
        let row = |from_top: f32| origin.y + RULER_H + LAYER_H * (from_top + 0.5);
        // 2 s into the clip, at 30 px per second; dropped 10 s later.
        let (from, to) = (Pos2::new(origin.x + 60.0, row(1.0)), Pos2::new(origin.x + 360.0, row(0.0)));
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(vec![Event::PointerMoved(from)], &mut project);
        frame(vec![button(from, true)], &mut project);
        frame(vec![Event::PointerMoved(from.lerp(to, 0.5))], &mut project);
        frame(vec![Event::PointerMoved(to)], &mut project);
        frame(vec![button(to, false)], &mut project);

        let c = project.get(id).unwrap();
        assert_eq!((c.layer, c.start), (1, 10.0));
    }
}
