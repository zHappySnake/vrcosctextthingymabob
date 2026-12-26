//! Colours, fonts and widget style. The ground colours come from Unity's default skybox, the sky
//! over every empty VRChat world; each data source has one colour everywhere it appears.

use crate::template::Source;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, TextStyle, Vec2,
};
use std::sync::Arc;

pub const GROUND: Color32 = Color32::from_rgb(0x24, 0x22, 0x20);
/// Recessed areas: the timeline track and text boxes.
pub const WELL: Color32 = Color32::from_rgb(0x19, 0x18, 0x17);
pub const RAISED: Color32 = Color32::from_rgb(0x38, 0x35, 0x31);
pub const RAISED_HOVER: Color32 = Color32::from_rgb(0x47, 0x43, 0x3E);
pub const LINE: Color32 = Color32::from_rgb(0x3E, 0x3A, 0x36);
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xE7, 0xE0);
pub const MUTED: Color32 = Color32::from_rgb(0xAD, 0xA5, 0x9B);
pub const SKY: Color32 = Color32::from_rgb(0x8F, 0xBC, 0xE6);
pub const WARN: Color32 = Color32::from_rgb(0xF0, 0xA8, 0x58);
pub const OK: Color32 = Color32::from_rgb(0x8F, 0xCB, 0x8B);
/// VRChat's own bubble.
pub const BUBBLE: Color32 = Color32::from_rgb(0x1B, 0x1C, 0x1F);

pub const RADIUS: u8 = 5;

pub fn source(s: Source) -> Color32 {
    match s {
        Source::Time => Color32::from_rgb(0xE6, 0xC7, 0x7C),
        Source::Weather => SKY,
        Source::Music => OK,
        Source::Heart => Color32::from_rgb(0xF2, 0x8F, 0x86),
        Source::Trackers => Color32::from_rgb(0xD0, 0xA8, 0xDC),
        Source::Headset => Color32::from_rgb(0xA9, 0xB0, 0xF0),
        Source::Computer => Color32::from_rgb(0x7F, 0xCB, 0xC4),
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let regular = FontData::from_static(include_bytes!("../fonts/NotoSans-Regular.ttf"));
    let medium = FontData::from_static(include_bytes!("../fonts/NotoSans-Medium.ttf"));
    fonts.font_data.insert("noto".into(), Arc::new(regular));
    fonts.font_data.insert("noto-medium".into(), Arc::new(medium));
    // egui's own fonts stay behind these for symbols and emoji.
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let with = |name: &str| std::iter::once(name.to_owned()).chain(fallback.iter().cloned()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Name("medium".into()), with("noto-medium"));
    fonts.families.insert(FontFamily::Proportional, with("noto"));
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, self::medium(16.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
        style.spacing.interact_size = Vec2::new(40.0, 26.0);
        style.spacing.menu_margin = Margin::same(14);

        let v = &mut style.visuals;
        v.panel_fill = GROUND;
        v.window_fill = GROUND;
        v.window_stroke = Stroke::new(1.0, RAISED_HOVER);
        v.extreme_bg_color = WELL;
        v.faint_bg_color = RAISED;
        v.weak_text_color = Some(MUTED);
        v.warn_fg_color = WARN;
        v.hyperlink_color = SKY;
        v.selection.bg_fill = Color32::from_rgb(0x3B, 0x5F, 0x80);
        v.selection.stroke = Stroke::new(1.0, SKY);
        v.text_cursor.stroke = Stroke::new(2.0, SKY);

        let w = &mut v.widgets;
        for (state, fill, stroke, text) in [
            (&mut w.noninteractive, GROUND, LINE, TEXT),
            (&mut w.inactive, RAISED, Color32::TRANSPARENT, TEXT),
            (&mut w.hovered, RAISED_HOVER, Color32::TRANSPARENT, Color32::WHITE),
            (&mut w.active, LINE, SKY, Color32::WHITE),
            (&mut w.open, RAISED_HOVER, Color32::TRANSPARENT, Color32::WHITE),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, stroke);
            state.fg_stroke = Stroke::new(1.0, text);
            state.corner_radius = CornerRadius::same(RADIUS);
            state.expansion = 0.0;
        }
    });
}

/// A flat, full-width menu line. Closes the menu when clicked.
pub fn menu_item(ui: &mut egui::Ui, enabled: bool, label: &str, shortcut: &str) -> bool {
    let button = egui::Button::new(label).shortcut_text(shortcut).frame_when_inactive(false);
    let clicked = ui.add_enabled(enabled, button).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Wrapped text for menus, whose own layout would stretch every line to the full width.
pub fn paragraph(ui: &mut egui::Ui, text: egui::RichText) {
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| ui.add(egui::Label::new(text).wrap()));
}

/// A field for a number of seconds, without needless zeros.
pub fn seconds(value: &mut f64) -> egui::DragValue<'_> {
    let short = |n: f64, _| ((n * 100.0).round() / 100.0).to_string();
    egui::DragValue::new(value).max_decimals(2).custom_formatter(short).suffix(" seconds")
}

/// Popup settings shared by all menus: they hold fields, so only clicks outside close them.
pub fn menu(popup: egui::Popup<'_>) -> egui::Popup<'_> {
    popup
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .style(egui::style::StyleModifier::default())
        .width(270.0)
}
