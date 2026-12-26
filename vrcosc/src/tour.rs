//! The welcome tour: walks through sending a first message by really doing it. Dims the window except for the part
//! that's being used, which keeps working. Runs once on first launch, and again from Settings.

use crate::model::{Settings, Shared};
use crate::palette;
use crate::template::{self, Token};
use crate::theme;
use eframe::egui::{
    self, Align, Align2, Area, Button, Color32, Frame, Id, Key, Label, Layout, Margin, Modifiers, Order, Popup, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Vec2,
};

/// Raise this when the tour changes enough that everyone should see it again.
pub const VERSION: u32 = 2;

const CARD_W: f32 = 340.0;

/// Where the parts of the window are this frame.
pub struct Places {
    pub text: Rect,
    pub start: Rect,
}

/// What the steps ask for, to notice when it happens.
#[derive(Clone, PartialEq)]
pub struct Progress {
    texts: Vec<String>,
    live_info: usize,
    sending: bool,
}

impl Progress {
    pub fn of(s: &Shared) -> Self {
        let texts: Vec<_> = s.project.clips.iter().map(|c| c.text.clone()).collect();
        let is_live = |t: &(std::ops::Range<usize>, Token)| matches!(t.1, Token::Variable(_));
        let live_info = texts.iter().map(|t| template::tokens(t).iter().filter(|t| is_live(t)).count()).sum();
        Self { texts, live_info, sending: s.playback.sending() }
    }
}

struct Step {
    title: &'static str,
    text: &'static str,
    /// Shown once it's done.
    praise: &'static str,
    /// Compares how things were when the step began with how they are.
    done: fn(&Progress, &Progress) -> bool,
    /// What stays usable, or `None` for a card in the middle.
    place: fn(&Places) -> Option<Rect>,
}

const CHOOSE: usize = 0;
const LIVE_INFO: usize = 2;

const STEPS: [Step; 5] = [
    Step {
        title: "What do you want to show?",
        text: "Tick what you'd use. The app leaves out the rest. For just your own words, untick everything. You can change \
               this any time.",
        praise: "",
        done: |_, _| false,
        place: |_| None,
    },
    Step {
        title: "Write a message",
        text: "This is what people will see over your head. Click the text box and change it to anything you like.",
        praise: "Nice! That's your message.",
        done: |from, now| from.texts != now.texts,
        place: |p| Some(p.text),
    },
    Step {
        title: "Add live info",
        text: "Click Add live info and pick one. It keeps itself up to date.",
        praise: "Added! It updates by itself.",
        done: |from, now| now.live_info > from.live_info,
        place: |p| Some(p.text),
    },
    Step {
        title: "Turn on OSC in VRChat",
        text: "VRChat only listens to this app when OSC is on. You do this once, inside VRChat:\n\n\
               1. Open the Action Menu\n2. Choose Options\n3. Choose OSC\n4. Choose Enabled",
        praise: "",
        done: |_, _| false,
        place: |_| None,
    },
    Step {
        title: "Press Start sending",
        text: "Your messages show up over your head in VRChat, one after another, until you press Stop.",
        praise: "You're sending! If nothing shows up in VRChat, press \u{201c}Not showing up?\u{201d} below the button.",
        done: |_, now| now.sending,
        place: |p| Some(p.start),
    },
];

#[derive(Default)]
pub struct Tour {
    step: Option<usize>,
    /// How things were when this step began.
    from: Option<Progress>,
    /// Only their own words, so the step about live info is left out.
    only_words: bool,
}

impl Tour {
    pub fn start(&mut self) {
        self.go(Some(0));
    }

    pub fn running(&self) -> bool {
        self.step.is_some()
    }

    fn go(&mut self, step: Option<usize>) {
        self.step = step;
        self.from = None;
    }

    /// The steps that matter to this person.
    fn steps(&self) -> impl Iterator<Item = usize> + use<> {
        let only_words = self.only_words;
        (0..STEPS.len()).filter(move |&i| i != LIVE_INFO || !only_words)
    }

    fn next(&mut self) {
        self.go(self.step.and_then(|i| self.steps().find(|&n| n > i)));
    }

    fn back(&mut self) {
        self.go(self.step.map(|i| self.steps().filter(|&n| n < i).last().unwrap_or(0)));
    }

    /// Call before drawing the window, so nothing else gets these keys. While writing or in a menu they work as usual.
    pub fn keys(&mut self, ctx: &egui::Context) {
        if !self.running() || ctx.egui_wants_keyboard_input() || Popup::is_any_open(ctx) {
            return;
        }
        let key = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if key(Key::Escape) {
            self.go(None);
        } else if key(Key::Enter) || key(Key::ArrowRight) {
            self.next();
        } else if key(Key::ArrowLeft) {
            self.back();
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, places: &Places, now: Progress, settings: &mut Settings) {
        self.only_words = settings.uses.as_ref().is_none_or(|u| u.is_empty());
        let Some(i) = self.step else { return };
        let step = &STEPS[i];
        let done = (step.done)(self.from.get_or_insert_with(|| now.clone()), &now);
        let screen = ctx.content_rect();
        let target = (step.place)(places).map(|r| r.expand(4.0).intersect(screen));

        // Covers everything but the target, so only that can be clicked. Menus open above this.
        let shades = match target {
            None => vec![screen],
            Some(t) => vec![
                Rect::from_min_max(screen.min, Pos2::new(screen.max.x, t.min.y)),
                Rect::from_min_max(Pos2::new(screen.min.x, t.max.y), screen.max),
                Rect::from_min_max(Pos2::new(screen.min.x, t.min.y), t.left_bottom()),
                Rect::from_min_max(t.right_top(), Pos2::new(screen.max.x, t.max.y)),
            ],
        };
        for (n, r) in shades.into_iter().enumerate().filter(|(_, r)| r.is_positive()) {
            Area::new(Id::unique(("tour shade", n))).order(Order::Middle).fixed_pos(r.min).constrain(false).show(ctx, |ui| {
                ui.allocate_rect(r, Sense::click_and_drag());
                ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(165));
            });
        }
        if let Some(t) = target {
            let painter = ctx.layer_painter(egui::LayerId::new(Order::Middle, Id::unique("tour outline")));
            painter.rect_stroke(t, theme::RADIUS, Stroke::new(2.0, theme::SKY), StrokeKind::Outside);
        }

        // A menu needs the room, and is what to look at.
        if Popup::is_any_open(ctx) {
            return;
        }
        // Under the part it's about, or above when that's in the lower half.
        let (pivot, at) = match target {
            None => (Align2::CENTER_CENTER, screen.center()),
            Some(t) => {
                let x = t.center().x.clamp(screen.min.x + CARD_W / 2.0 + 18.0, screen.max.x - CARD_W / 2.0 - 18.0);
                if t.center().y < screen.center().y {
                    (Align2::CENTER_TOP, Pos2::new(x, t.max.y + 12.0))
                } else {
                    (Align2::CENTER_BOTTOM, Pos2::new(x, t.min.y - 12.0))
                }
            }
        };
        let card = Area::new(Id::unique(("tour card", i))).order(Order::Foreground).pivot(pivot).fixed_pos(at);
        card.show(ctx, |ui| {
            Frame::popup(ui.style()).inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.set_width(CARD_W - 32.0);
                ui.label(RichText::new(step.title).font(theme::medium(17.0)));
                ui.add(Label::new(step.text).wrap());
                if i == CHOOSE {
                    ui.add_space(4.0);
                    palette::choices(ui, settings);
                }
                if done {
                    ui.add(Label::new(RichText::new(step.praise).color(theme::OK)).wrap());
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let last = i + 1 == STEPS.len();
                    if !last && ui.add(Button::new("Skip tour").frame_when_inactive(false)).clicked() {
                        self.go(None);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = RichText::new(if last { "Finish" } else { "Next" }).color(theme::WELL);
                        if ui.add(Button::new(label).fill(theme::TEXT).min_size(Vec2::new(64.0, 0.0))).clicked() {
                            self.next();
                        }
                        if i > 0 && ui.button("Back").clicked() {
                            self.back();
                        }
                        ui.label(RichText::new(format!("{} of {}", self.steps().filter(|&n| n <= i).count(), self.steps().count())).small().color(theme::MUTED));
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

    #[test]
    fn leaves_out_live_info_for_just_words() {
        let mut tour = Tour { only_words: true, ..Tour::default() };
        tour.start();
        tour.next();
        tour.next();
        assert_eq!(tour.step, Some(LIVE_INFO + 1));
        tour.back();
        assert_eq!(tour.step, Some(LIVE_INFO - 1));
    }

    #[test]
    fn notices_what_was_done() {
        let mut s = Shared::default();
        let from = Progress::of(&s);
        let done = |s: &Shared| STEPS.iter().map(|step| (step.done)(&from, &Progress::of(s))).collect::<Vec<_>>();
        assert_eq!(done(&s), [false; 5]);
        s.project.clips[0].text = "hi".into();
        assert_eq!(done(&s), [false, true, false, false, false]);
        s.project.clips[0].text = "hi {{Time}}".into();
        // A preview isn't sending.
        s.playback.start(false, 20.0);
        assert_eq!(done(&s), [false, true, true, false, false]);
        s.playback.start(true, 20.0);
        assert_eq!(done(&s), [false, true, true, false, true]);
    }
}
