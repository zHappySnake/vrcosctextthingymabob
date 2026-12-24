//! Emoji picker for the clip editor. Lists every Unicode emoji; VRChat's chatbox font
//! doesn't have all of them, so some may show as boxes in game.

use eframe::egui::{self, RichText};
use emojis::{Emoji, Group, SkinTone};

const RECENT_MAX: usize = 24;

pub struct EmojiPicker {
    pub open: bool,
    search: String,
    tab: Tab,
    recent: Vec<&'static Emoji>,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Recent,
    Group(Group),
}

impl Default for EmojiPicker {
    fn default() -> Self {
        Self { open: false, search: String::new(), tab: Tab::Group(Group::SmileysAndEmotion), recent: Vec::new() }
    }
}

fn group_label(g: Group) -> (&'static str, &'static str) {
    match g {
        Group::SmileysAndEmotion => ("😀", "Smileys & emotion"),
        Group::PeopleAndBody => ("👋", "People & body"),
        Group::AnimalsAndNature => ("🐱", "Animals & nature"),
        Group::FoodAndDrink => ("🍕", "Food & drink"),
        Group::TravelAndPlaces => ("✈", "Travel & places"),
        Group::Activities => ("⚽", "Activities"),
        Group::Objects => ("💡", "Objects"),
        Group::Symbols => ("❤", "Symbols"),
        Group::Flags => ("🏁", "Flags"),
    }
}

/// Skip skin-tone variants; the base emoji stands in for them.
fn is_base(e: &Emoji) -> bool {
    matches!(e.skin_tone(), None | Some(SkinTone::Default))
}

fn matches(e: &Emoji, query: &str) -> bool {
    e.name().to_lowercase().contains(query) || e.shortcodes().any(|s| s.contains(query))
}

impl EmojiPicker {
    /// Draws the picker. Returns the emoji the user clicked, if any.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        let mut picked = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search emoji").desired_width(180.0));
                if !self.search.is_empty() && ui.small_button("✖").on_hover_text("Clear search").clicked() {
                    self.search.clear();
                }
                ui.label(RichText::new("Some emoji may show as boxes in VRChat.").small().weak());
            });

            let query = self.search.trim().to_lowercase();
            if query.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if !self.recent.is_empty() {
                        ui.selectable_value(&mut self.tab, Tab::Recent, RichText::new("🕑").size(18.0))
                            .on_hover_text("Recently used");
                    }
                    for g in Group::iter() {
                        let (icon, name) = group_label(g);
                        ui.selectable_value(&mut self.tab, Tab::Group(g), RichText::new(icon).size(18.0))
                            .on_hover_text(name);
                    }
                });
            }

            let list: Vec<&'static Emoji> = if !query.is_empty() {
                emojis::iter().filter(|e| is_base(e) && matches(e, &query)).collect()
            } else {
                match self.tab {
                    Tab::Recent => self.recent.clone(),
                    Tab::Group(g) => g.emojis().filter(|e| is_base(e)).collect(),
                }
            };

            ui.separator();
            egui::ScrollArea::vertical().max_height(190.0).auto_shrink([false, true]).show(ui, |ui| {
                if list.is_empty() {
                    ui.label(RichText::new("No emoji found.").weak());
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                    for e in list {
                        let btn = egui::Button::new(RichText::new(e.as_str()).size(22.0)).frame(false).min_size(egui::vec2(32.0, 32.0));
                        if ui.add(btn).on_hover_text(e.name()).clicked() {
                            picked = Some(e);
                        }
                    }
                });
            });
        });

        let e = picked?;
        self.recent.retain(|r| r.as_str() != e.as_str());
        self.recent.insert(0, e);
        self.recent.truncate(RECENT_MAX);
        Some(e.as_str())
    }
}

/// Insert `s` at the text edit's last cursor position (or append if it never had one),
/// then move the cursor after the inserted text.
pub fn insert_at_cursor(ctx: &egui::Context, id: egui::Id, text: &mut String, s: &str) {
    let mut state = egui::TextEdit::load_state(ctx, id);
    let char_idx = state
        .as_ref()
        .and_then(|st| st.cursor.char_range())
        .map(|r| r.primary.index.0)
        .unwrap_or_else(|| text.chars().count());
    let byte_idx = text.char_indices().nth(char_idx).map_or(text.len(), |(b, _)| b);
    text.insert_str(byte_idx, s);
    if let Some(st) = state.as_mut() {
        let after = egui::text::CCursor::new(char_idx + s.chars().count());
        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(after)));
        st.clone().store(ctx, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_at_cursor_or_appends() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("t");
        let mut text = String::from("héllo");
        insert_at_cursor(&ctx, id, &mut text, "😀");
        assert_eq!(text, "héllo😀");

        let mut st = egui::text_edit::TextEditState::default();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(2))));
        st.store(&ctx, id);
        insert_at_cursor(&ctx, id, &mut text, "🐱");
        insert_at_cursor(&ctx, id, &mut text, "!");
        assert_eq!(text, "hé🐱!llo😀");
    }

    #[test]
    fn search_finds_by_name_and_shortcode() {
        assert!(emojis::iter().any(|e| is_base(e) && matches(e, "cat face")));
        assert!(emojis::iter().any(|e| is_base(e) && matches(e, "thumbsup")));
        assert!(!emojis::iter().any(|e| e.skin_tone() == Some(SkinTone::Dark) && is_base(e)));
    }
}
