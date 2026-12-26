// Don't open a console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod app;
mod editor;
mod emoji;
mod engine;
mod headset;
mod heart;
mod install;
mod messages;
mod model;
mod music;
mod osc;
mod palette;
mod slimevr;
mod stage;
mod sysstats;
mod template;
mod theme;
mod timeline;
mod tour;
mod update;
mod weather;
mod ytmdesktop;

use eframe::egui;
use std::sync::{Arc, Mutex};

fn main() -> eframe::Result {
    let saved = app::load();
    weather::configure(&saved.settings.weather_location, saved.settings.weather_units);
    heart::set_enabled(saved.settings.uses(template::Source::Heart));
    update::set_automatic(saved.settings.check_updates);
    let shared = Arc::new(Mutex::new(model::Shared {
        project: saved.project,
        settings: saved.settings,
        ..Default::default()
    }));
    sysstats::start();
    api::spawn();
    heart::spawn();
    slimevr::spawn();
    headset::spawn();
    ytmdesktop::spawn();
    update::spawn();
    engine::spawn(shared.clone());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("vrcosc")
            .with_app_id("vrcosc")
            .with_inner_size([900.0, 600.0])
            .with_min_inner_size([640.0, 500.0]),
        ..Default::default()
    };
    let result = eframe::run_native("vrcosc", options, Box::new(|cc| {
        theme::install(&cc.egui_ctx);
        Ok(Box::new(app::App::new(shared)))
    }));
    update::restart_if_installed();
    result
}
