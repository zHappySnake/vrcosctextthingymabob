//! The welcome tour: dims the window except for one part at a time and says what it's for.
//! Runs once on first launch, and again from the menu.

use crate::theme;
use eframe::egui::{
    self, Align, Align2, Area, Button, Color32, Frame, Id, Key, Layout, Margin, Modifiers, Order, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
};

const CARD_W: f32 = 320.0;

/// Where the parts of the window are this frame.
pub struct Places {
    pub stage: Rect,
    pub timeline: Rect,
    pub text: Rect,
    pub menu: Rect,
}

struct Step {
    title: &'static str,
    text: &'static str,
    place: fn(&Places) -> Rect,
}

const STEPS: [Step; 4] = [
    Step {
        title: "This is your chatbox",
        text: "Start sends it to VRChat, and the sky lights up while it's sending. Turn on OSC in VRChat first: \
               Action Menu, Options, OSC, Enabled.",
        place: |p| p.stage,
    },
    Step {
        title: "Your messages play in a loop",
        text: "Click empty space to add one. Drag a message to move it, or its edges to change how long it stays. \
               The top row covers the bottom one.",
        place: |p| p.timeline,
    },
    Step {
        title: "Write the message here",
        text: "Type {{ to add something live, like the time or your current song. Insert has the full list, and emoji.",
        place: |p| p.text,
    },
    Step {
        title: "The rest is in here",
        text: "Undo, loop length, connection settings and this tour. You can also right-click a message for its options.",
        place: |p| p.menu,
    },
];

#[derive(Default)]
pub struct Tour {
    step: Option<usize>,
}

impl Tour {
    pub fn start(&mut self) {
        self.step = Some(0);
    }

    pub fn running(&self) -> bool {
        self.step.is_some()
    }

    fn next(&mut self) {
        self.step = self.step.map(|i| i + 1).filter(|&i| i < STEPS.len());
    }

    fn back(&mut self) {
        self.step = self.step.map(|i| i.saturating_sub(1));
    }

    /// Call before drawing the window, so nothing under the tour gets these keys.
    pub fn keys(&mut self, ctx: &egui::Context) {
        if !self.running() {
            return;
        }
        let key = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if key(Key::Escape) {
            self.step = None;
        } else if key(Key::Enter) || key(Key::ArrowRight) {
            self.next();
        } else if key(Key::ArrowLeft) {
            self.back();
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, places: &Places) {
        let Some(i) = self.step else { return };
        let step = &STEPS[i];
        let screen = ctx.content_rect();
        let target = (step.place)(places).expand(4.0).intersect(screen);

        // Covers the window, so clicks don't reach what's under it.
        Area::new(Id::unique("tour shade")).order(Order::Foreground).fixed_pos(screen.min).constrain(false).show(ctx, |ui| {
            ui.allocate_rect(screen, Sense::click_and_drag());
            let shade = Color32::from_black_alpha(165);
            let painter = ui.painter();
            for r in [
                Rect::from_min_max(screen.min, Pos2::new(screen.max.x, target.min.y)),
                Rect::from_min_max(Pos2::new(screen.min.x, target.max.y), screen.max),
                Rect::from_min_max(Pos2::new(screen.min.x, target.min.y), target.left_bottom()),
                Rect::from_min_max(target.right_top(), Pos2::new(screen.max.x, target.max.y)),
            ] {
                painter.rect_filled(r, 0.0, shade);
            }
            painter.rect_stroke(target, theme::RADIUS, Stroke::new(2.0, theme::SKY), StrokeKind::Inside);
        });

        // Under the part it's about, or above when that's in the lower half.
        let x = target.center().x.clamp(screen.min.x + CARD_W / 2.0 + 18.0, screen.max.x - CARD_W / 2.0 - 18.0);
        let (pivot, y) = if target.center().y < screen.center().y + 40.0 {
            (Align2::CENTER_TOP, target.max.y + 12.0)
        } else {
            (Align2::CENTER_BOTTOM, target.min.y - 12.0)
        };
        let card = Area::new(Id::unique(("tour card", i))).order(Order::Tooltip).pivot(pivot).fixed_pos(Pos2::new(x, y));
        card.show(ctx, |ui| {
            Frame::popup(ui.style()).inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.set_width(CARD_W - 32.0);
                ui.label(RichText::new(step.title).font(theme::medium(17.0)));
                ui.label(step.text);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let last = i + 1 == STEPS.len();
                    if !last && ui.add(Button::new("Skip").frame_when_inactive(false)).clicked() {
                        self.step = None;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = RichText::new(if last { "Done" } else { "Next" }).color(theme::WELL);
                        if ui.add(Button::new(label).fill(theme::TEXT).min_size(Vec2::new(64.0, 0.0))).clicked() {
                            self.next();
                        }
                        if i > 0 && ui.button("Back").clicked() {
                            self.back();
                        }
                        ui.label(RichText::new(format!("{} of {}", i + 1, STEPS.len())).small().color(theme::MUTED));
                    });
                });
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_and_ends() {
        let mut tour = Tour::default();
        assert!(!tour.running());
        tour.start();
        tour.back();
        assert_eq!(tour.step, Some(0));
        for _ in 1..STEPS.len() {
            tour.next();
            assert!(tour.running());
        }
        tour.next();
        assert!(!tour.running());
    }
}
