#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod ui;

use eframe::egui;
use ui::CleanLoopApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        persist_window: false,
        viewport: egui::ViewportBuilder::default()
            .with_title("CleanLoop")
            .with_inner_size([348.0, 156.0])
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(),
        ..Default::default()
    };

    eframe::run_native(
        "CleanLoop",
        options,
        Box::new(|cc| Ok(Box::new(CleanLoopApp::new(cc)))),
    )
}
