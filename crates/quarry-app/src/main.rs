// Release builds on Windows are GUI apps: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! Quarry — a lightweight database manager written in Rust.
//!
//! This crate is the egui desktop front-end; all database logic lives in
//! the `quarry-core` crate.

mod app;
mod assets;
mod dev;
mod platform;
mod state;
mod ui;

use eframe::egui;

fn main() -> eframe::Result {
    // `QUARRY_SIZE=WxH` overrides the initial window size (used for layout checks).
    let size = std::env::var("QUARRY_SIZE")
        .ok()
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?])))
        .unwrap_or([1280.0, 800.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Quarry")
        .with_app_id("quarry")
        .with_inner_size(size)
        .with_min_inner_size([800.0, 500.0]);
    if let Some(icon) = assets::window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Quarry", options, Box::new(|cc| Ok(Box::new(app::DbApp::new(cc)))))
}
