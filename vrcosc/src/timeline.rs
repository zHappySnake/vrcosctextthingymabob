//! Layered timeline: drag clips to move them in time or to another layer, drag edges to resize, drag the ruler to scrub,
//! drag the loop marker to change length, double-click empty space to add a clip.
//! Scroll to pan, Ctrl+scroll to zoom, hold Shift to disable snapping.

use crate::model::{LAYERS, MIN_CLIP, MIN_LENGTH, Project};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2, ecolor::Hsva,
};

const RULER_H: f32 = 24.0;
/// Height of one layer.
const LAYER_H: f32 = 48.0;
const EDGE_PX: f32 = 7.0;
const SNAP: f64 = 0.25;
const NEW_CLIP_LEN: f64 = 5.0;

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
    drag: Option<Drag>,
}

impl Default for Timeline {
    fn default() -> Self {
        Self { px_per_sec: 30.0, scroll: 0.0, selected: None, drag: None }
    }
}

pub struct Output {
    pub seek: Option<f64>,
    pub changed: bool,
}

fn clip_color(id: u64) -> Hsva {
    // Golden-ratio hue spread so neighbouring clips differ.
    let h = (id as f32 * 0.618_034).fract();
    Hsva::new(h, 0.45, 0.55, 1.0)
}

pub fn format_time(t: f64) -> String {
    let t = t.max(0.0);
    let m = (t / 60.0).floor() as u64;
    let s = t - m as f64 * 60.0;
    if s.fract().abs() < 1e-6 { format!("{m}:{:02}", s as u64) } else { format!("{m}:{s:04.1}") }
}

impl Timeline {
    pub fn show(&mut self, ui: &mut egui::Ui, project: &mut Project, playhead: f64) -> Output {
        let mut out = Output { seek: None, changed: false };
        let width = ui.available_width();
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(width, RULER_H + LAYER_H * LAYERS as f32), Sense::click_and_drag());
        let ruler = Rect::from_min_size(rect.min, Vec2::new(width, RULER_H));
        let track = Rect::from_min_max(Pos2::new(rect.min.x, ruler.max.y), rect.max);

        let x_of = |t: f64, scroll: f64, pps: f32| rect.min.x + ((t - scroll) as f32) * pps;
        let t_of = |x: f32, scroll: f64, pps: f32| scroll + ((x - rect.min.x) / pps) as f64;

        // The top layer is drawn first.
        let layer_top = |layer: usize| track.min.y + (LAYERS - 1).saturating_sub(layer) as f32 * LAYER_H;
        let layer_at = |y: f32| LAYERS - 1 - (((y - track.min.y) / LAYER_H).max(0.0) as usize).min(LAYERS - 1);

        // ---- Pan & zoom ----
        if resp.hovered() {
            let (zoom, scroll_delta, pointer) =
                ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
            if zoom != 1.0 {
                let anchor_x = pointer.map(|p| p.x).unwrap_or(rect.center().x);
                let anchor_t = t_of(anchor_x, self.scroll, self.px_per_sec);
                self.px_per_sec = (self.px_per_sec * zoom).clamp(4.0, 400.0);
                self.scroll = anchor_t - ((anchor_x - rect.min.x) / self.px_per_sec) as f64;
            }
            let d = if scroll_delta.x.abs() > scroll_delta.y.abs() { scroll_delta.x } else { scroll_delta.y };
            self.scroll -= (d / self.px_per_sec) as f64;
        }
        let visible = (width / self.px_per_sec) as f64;
        let max_scroll = (project.length + 2.0 - visible).max(0.0);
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
                        if len != project.length {
                            project.length = len;
                            out.changed = true;
                        }
                    }
                    (kind, Some(id)) => {
                        if let DragKind::Move { grab_offset } = kind
                            && project.get(id).is_some_and(|c| c.layer != layer_at(p.y))
                        {
                            out.changed |= project.move_to_layer(id, layer_at(p.y), snap(t - grab_offset));
                        }
                        let (lo, hi) = project.neighbour_bounds(id);
                        if let Some(c) = project.get_mut(id) {
                            let before = (c.start, c.duration);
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
                            out.changed |= before != (c.start, c.duration);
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

        if resp.clicked() {
            match hovered_hit {
                Some(Drag { clip: Some(id), .. }) => self.selected = Some(id),
                Some(Drag { kind: DragKind::Playhead, .. }) => {
                    if let Some(p) = pointer {
                        out.seek = Some(t_of(p.x, scroll, pps).clamp(0.0, project.length - 1e-3));
                    }
                }
                _ => self.selected = None,
            }
        }

        if resp.double_clicked() && hovered_hit.is_none() {
            if let Some(p) = pointer.filter(|p| track.contains(*p)) {
                let t = snap(t_of(p.x, scroll, pps));
                if let Some((lo, hi)) = project.gap_at(layer_at(p.y), t) {
                    let dur = NEW_CLIP_LEN.min(hi - lo);
                    if dur >= MIN_CLIP {
                        let start = t.clamp(lo, hi - dur);
                        self.selected = Some(project.add_clip(layer_at(p.y), start, dur, "New clip".into()));
                        out.changed = true;
                    }
                }
            }
        }

        // ---- Paint ----
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let bg = visuals.extreme_bg_color;

        let weak = visuals.weak_text_color();
        painter.rect_filled(rect, 0.0, bg);
        painter.rect_filled(ruler, 0.0, visuals.faint_bg_color);

        // Region beyond loop end
        let loop_x = x_of(project.length, scroll, pps);
        if loop_x < rect.max.x {
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(loop_x, rect.min.y), rect.max),
                0.0,
                Color32::from_black_alpha(90),
            );
        }

        // Ticks: pick a labelled step that is at least ~70px apart.
        let steps = [0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0];
        let major = *steps.iter().find(|&&s| s as f32 * pps >= 70.0).unwrap_or(&600.0);
        let minor = major / 5.0;
        let t_end = scroll + visible;
        let mut t = (scroll / minor).floor() * minor;
        while t <= t_end {
            let x = x_of(t, scroll, pps);
            let is_major = ((t / major).round() * major - t).abs() < 1e-6;
            let h = if is_major { 10.0 } else { 4.0 };
            painter.line_segment(
                [Pos2::new(x, ruler.max.y - h), Pos2::new(x, ruler.max.y)],
                Stroke::new(1.0, weak),
            );
            if is_major {
                painter.text(
                    Pos2::new(x + 3.0, ruler.min.y + 2.0),
                    Align2::LEFT_TOP,
                    format_time(t),
                    FontId::monospace(11.0),
                    weak,
                );
                painter.line_segment(
                    [Pos2::new(x, track.min.y), Pos2::new(x, track.max.y)],
                    Stroke::new(1.0, Color32::from_white_alpha(8)),
                );
            }
            t += minor;
        }

        // Layer names and dividers
        for layer in 0..LAYERS {
            let y = layer_top(layer);
            painter.line_segment([Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)], Stroke::new(1.0, Color32::from_white_alpha(20)));
            let name = if layer == LAYERS - 1 { "Top layer" } else { "Bottom layer" };
            painter.text(Pos2::new(rect.min.x + 6.0, y + LAYER_H / 2.0), Align2::LEFT_CENTER, name, FontId::proportional(11.0), weak);
        }

        // Clips
        for c in &project.clips {
            let r = Rect::from_min_max(
                Pos2::new(x_of(c.start, scroll, pps), layer_top(c.layer) + 4.0),
                Pos2::new(x_of(c.end(), scroll, pps), layer_top(c.layer) + LAYER_H - 4.0),
            );
            if r.max.x < rect.min.x || r.min.x > rect.max.x {
                continue;
            }
            let selected = self.selected == Some(c.id);
            let mut col = clip_color(c.id);
            if selected {
                col.v = 0.68;
            }
            let radius = CornerRadius::same(4);
            painter.rect_filled(r, radius, col);
            painter.rect_stroke(
                r,
                radius,
                if selected { Stroke::new(2.0, Color32::WHITE) } else { Stroke::new(1.0, Color32::from_black_alpha(80)) },
                StrokeKind::Inside,
            );
            // Resize grips
            for gx in [r.min.x + 3.0, r.max.x - 3.0] {
                painter.line_segment(
                    [Pos2::new(gx, r.center().y - 6.0), Pos2::new(gx, r.center().y + 6.0)],
                    Stroke::new(1.5, Color32::from_white_alpha(70)),
                );
            }
            let label = c.text.lines().next().unwrap_or("").to_owned();
            painter.with_clip_rect(r.shrink2(Vec2::new(8.0, 2.0)).intersect(rect)).text(
                Pos2::new(r.min.x + 9.0, r.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.0),
                Color32::WHITE,
            );
        }

        // Loop marker: line + flag handle in the ruler
        let gold = Color32::from_rgb(240, 190, 60);
        painter.line_segment([Pos2::new(loop_x, rect.min.y), Pos2::new(loop_x, rect.max.y)], Stroke::new(2.0, gold));
        painter.add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(loop_x, ruler.min.y + 3.0),
                Pos2::new(loop_x, ruler.min.y + 15.0),
                Pos2::new(loop_x - 10.0, ruler.min.y + 9.0),
            ],
            gold,
            Stroke::NONE,
        ));

        // Playhead
        let px = x_of(playhead, scroll, pps);
        let red = Color32::from_rgb(235, 70, 70);
        painter.line_segment([Pos2::new(px, rect.min.y), Pos2::new(px, rect.max.y)], Stroke::new(2.0, red));
        painter.add(egui::Shape::convex_polygon(
            vec![Pos2::new(px - 5.0, rect.min.y), Pos2::new(px + 5.0, rect.min.y), Pos2::new(px, rect.min.y + 7.0)],
            red,
            Stroke::NONE,
        ));

        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color), StrokeKind::Inside);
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
        let mut timeline = Timeline::default();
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
