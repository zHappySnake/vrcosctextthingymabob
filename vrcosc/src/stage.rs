//! The top of the window: the bubble as it is over your head right now, the buttons that play it, and Settings.
//! The sky is lit while messages are going out and dark while they aren't.

use crate::model::{Settings, Shared};
use crate::theme::{self, mix};
use crate::template;
use crate::update;
use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, DragValue, FontId, Layout, Mesh, Popup, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, UiBuilder, Vec2, text::LayoutJob,
};

/// Width of the controls on each side of the bubble.
const SIDE: f32 = 136.0;
/// How far down the horizon is.
const HORIZON: f32 = 0.8;

pub struct Output {
    /// The settings button.
    pub settings: Response,
    /// Where Start and the button below it are.
    pub start: Rect,
}

pub fn show(ui: &mut egui::Ui, s: &mut Shared, pos: f64) -> Output {
    let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let sending = s.playback.sending();
    let previewing = s.playback.playing && !sending;
    let error = s.status.error.clone().filter(|_| sending);
    let light = ui.ctx().animate_bool_with_time(ui.scope_id().with("sky"), sending && error.is_none(), 0.4);
    sky(ui, rect, light);

    let inner = rect.shrink2(Vec2::new(18.0, 14.0));
    let start = Rect::from_min_size(inner.min, Vec2::new(SIDE, 40.0));
    let label = RichText::new(if sending { "Stop sending" } else { "Start sending" }).font(theme::medium(16.0)).color(theme::WELL);
    if ui.put(start, Button::new(label).fill(theme::TEXT)).clicked() {
        if sending {
            s.playback.set_playing(false, s.project.length);
        } else {
            s.playback.start(true, s.project.length);
        }
    }
    // Below it: trying the messages out, or help while they're going out.
    let below = Rect::from_min_size(start.left_bottom() + Vec2::new(0.0, 8.0), Vec2::new(SIDE, 30.0));
    if sending {
        let help = ui.put(below, Button::new("Not showing up?"));
        theme::menu(Popup::from_toggle_button_response(&help)).width(330.0).show(|ui| {
            ui.set_width(330.0);
            troubleshooting(ui, &mut s.settings);
        });
    } else {
        let label = if previewing { "Stop preview" } else { "Preview" };
        if ui.put(below, Button::new(label)).on_hover_text("Plays your messages here. Nobody else sees them.").clicked() {
            if previewing {
                s.playback.set_playing(false, s.project.length);
            } else {
                s.playback.start(false, s.project.length);
            }
        }
    }
    let right = Rect::from_min_size(Pos2::new(inner.max.x - SIDE, inner.min.y), Vec2::new(SIDE, 40.0));
    let settings = ui
        .scope_builder(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), |ui| {
            ui.add(Button::new("Settings").min_size(Vec2::new(0.0, 40.0)))
        })
        .inner;
    let below = Rect::from_min_size(right.left_bottom() + Vec2::new(0.0, 8.0), Vec2::new(SIDE, 30.0));
    update_button(ui, below);

    let (caption, color) = if let Some(err) = error {
        (format!("Can't send: {err}"), theme::WARN)
    } else if sending {
        ("Sending to VRChat".to_owned(), theme::TEXT)
    } else if previewing {
        ("Preview only, nobody else sees this".to_owned(), theme::TEXT)
    } else {
        ("Not sending".to_owned(), theme::TEXT)
    };
    let middle = Rect::from_min_max(
        Pos2::new(inner.min.x + SIDE + 10.0, rect.min.y),
        Pos2::new(inner.max.x - SIDE - 10.0, rect.max.y),
    );
    bubble(ui, middle, &template::render_layers(&s.project.texts_at(pos)), &caption, color);
    Output { settings, start: start.union(below) }
}

/// What to try when the bubble doesn't show up in VRChat. The app can't tell by itself, since VRChat never answers.
pub fn troubleshooting(ui: &mut egui::Ui, set: &mut Settings) {
    let steps = [
        ("Turn on OSC in VRChat", "Open the Action Menu, then Options, OSC, Enabled."),
        ("Already on?", "Turn OSC off and on again in the same menu."),
        ("Using another chatbox app?", "Close it. Only one can write to your chatbox at a time."),
        ("VRChat runs on another device, like a Quest?", "Put that device's IP address under Settings, Advanced."),
    ];
    for (title, text) in steps {
        theme::paragraph(ui, RichText::new(title).font(theme::medium(14.0)));
        theme::paragraph(ui, RichText::new(text).color(theme::MUTED));
        ui.add_space(4.0);
    }
    let usual = Settings::default().target();
    if set.target() != usual {
        let text = format!("Messages go to {}, which isn't the usual address.", set.target());
        theme::paragraph(ui, RichText::new(text).color(theme::WARN));
        if ui.button("Use the usual address").clicked() {
            let Settings { host, port, .. } = Settings::default();
            (set.host, set.port) = (host, port);
        }
    }
}

/// Shown below the settings button while there is a newer version.
fn update_button(ui: &mut egui::Ui, rect: Rect) {
    use update::Install;
    let update::Status::Available(release) = update::status() else { return };
    let version = release.version;
    let state = update::install_status();
    let (label, fill, tip) = match &state {
        _ if release.asset.is_none() => {
            ("Update".into(), theme::SKY, format!("Version {version} is out. Opens the download page."))
        }
        Install::No => ("Update".into(), theme::SKY, format!("Installs version {version} and restarts the app.")),
        Install::Running(percent) => (format!("{percent}%"), theme::SKY, String::new()),
        Install::Failed(e) => ("Update failed".into(), theme::WARN, format!("{e}\nClick to try again.")),
        Install::Done => ("Restarting…".into(), theme::SKY, String::new()),
    };
    let button = Button::new(RichText::new(label).color(theme::WELL)).fill(fill);
    let ready = matches!(state, Install::No | Install::Failed(_));
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Min)), |ui| {
        if ui.add_enabled(ready, button).on_hover_text(tip).clicked() {
            if release.asset.is_some() {
                update::install();
            } else {
                ui.ctx().open_url(egui::OpenUrl::new_tab(update::RELEASES_PAGE));
            }
        }
    });
}

fn sky(ui: &egui::Ui, rect: Rect, light: f32) {
    let top = mix(Color32::from_rgb(0x15, 0x17, 0x1B), Color32::from_rgb(0x24, 0x4B, 0x78), light);
    let low = mix(Color32::from_rgb(0x2B, 0x30, 0x37), Color32::from_rgb(0x5B, 0x88, 0xB0), light);
    let haze = mix(Color32::from_rgb(0x2A, 0x2A, 0x2B), Color32::from_rgb(0x5A, 0x55, 0x4F), light);
    let y = |f: f32| rect.min.y + rect.height() * f;
    let mut mesh = Mesh::default();
    for (y, color) in [(rect.min.y, top), (y(HORIZON), low), (y(HORIZON + 0.03), haze), (rect.max.y, theme::GROUND)] {
        mesh.colored_vertex(Pos2::new(rect.min.x, y), color);
        mesh.colored_vertex(Pos2::new(rect.max.x, y), color);
    }
    for i in [0, 2, 4] {
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 2, i + 3);
    }
    ui.painter().add(Shape::mesh(mesh));
}

fn bubble(ui: &egui::Ui, area: Rect, text: &str, caption: &str, caption_color: Color32) {
    let empty = text.is_empty();
    let shown = if empty { "Nothing to show at this moment" } else { text };
    let color = if empty { theme::MUTED } else { Color32::WHITE };
    let width = (area.width() - 40.0).clamp(80.0, 420.0);
    let layout = |size: f32| {
        let mut job = LayoutJob::simple(shown.to_owned(), FontId::proportional(size), color, width);
        job.halign = Align::Center;
        ui.painter().layout_job(job)
    };
    // Shrink long messages until they fit above the caption.
    let room = Rect::from_min_max(area.min + Vec2::new(0.0, 8.0), area.max - Vec2::new(0.0, 32.0));
    let sizes = [18.0, 16.0, 14.0, 12.0, 10.0, 8.0];
    let fits = |size: &f32| layout(*size).size().y + 22.0 <= room.height();
    let galley = layout(sizes.into_iter().find(fits).unwrap_or(7.0));

    let center = room.center();
    let r = Rect::from_center_size(center, galley.size() + Vec2::new(40.0, 22.0));
    let painter = ui.painter().with_clip_rect(area);
    if empty {
        painter.rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0, theme::MUTED), egui::StrokeKind::Inside);
    } else {
        painter.rect_filled(r, CornerRadius::same(14), theme::BUBBLE);
    }
    painter.galley(Pos2::new(r.center().x, r.min.y + 11.0), galley, color);

    painter.text(
        Pos2::new(center.x, area.max.y - 10.0),
        Align2::CENTER_BOTTOM,
        caption,
        FontId::proportional(12.0),
        caption_color,
    );
}

/// Address and timing. Most people never need these.
pub fn connection_settings(ui: &mut egui::Ui, set: &mut Settings) {
    ui.horizontal(|ui| {
        ui.label("Address");
        ui.add(egui::TextEdit::singleline(&mut set.host).desired_width(f32::INFINITY))
            .on_hover_text("The device VRChat runs on. 127.0.0.1 is this computer.");
    });
    egui::Grid::new("connection").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label("Port");
        ui.add(DragValue::new(&mut set.port).range(1..=65535)).on_hover_text("VRChat listens on 9000.");
        ui.end_row();
        ui.label("Wait between updates");
        ui.add(DragValue::new(&mut set.min_interval).range(1.0..=30.0).speed(0.1).suffix(" s"))
            .on_hover_text("The least time between two updates. VRChat blocks faster ones.");
        ui.end_row();
        ui.label("Repeat every");
        ui.add(DragValue::new(&mut set.keepalive).range(2.0..=60.0).speed(0.5).suffix(" s"))
            .on_hover_text("Sends the same text again this often, so the bubble doesn't fade.");
        ui.end_row();
    });
    ui.add_space(4.0);
    if ui.button("Reset to defaults").clicked() {
        set.reset_connection();
    }
}

pub fn update_settings(ui: &mut egui::Ui, set: &mut Settings) {
    use update::Status;
    let status = update::status();
    let (text, color) = match &status {
        Status::Unknown => (String::new(), theme::MUTED),
        Status::Checking => ("Checking…".into(), theme::MUTED),
        Status::UpToDate => ("This is the newest version.".into(), theme::OK),
        Status::Available(release) => (format!("Version {} is out.", release.version), theme::SKY),
        Status::Failed(e) => (e.clone(), theme::WARN),
    };
    ui.label(format!("Version {}", update::Version::current()));
    if !text.is_empty() {
        theme::paragraph(ui, RichText::new(text).color(color));
    }
    if let update::Install::Failed(e) = update::install_status() {
        theme::paragraph(ui, RichText::new(format!("Update failed. {e}")).color(theme::WARN));
    }
    if ui.add_enabled(status != Status::Checking, Button::new("Check now")).clicked() {
        update::check_now();
    }
    if ui.checkbox(&mut set.check_updates, "Check for updates automatically").changed() {
        update::set_automatic(set.check_updates);
    }
    ui.hyperlink_to("Releases on GitHub", update::RELEASES_PAGE);
}
