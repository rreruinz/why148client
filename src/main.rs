#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod auth;
mod ui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Why148 Client")
            .with_inner_size([1100.0, 660.0])
            .with_min_inner_size([820.0, 560.0]),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Why148 Client",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(cc)))),
    )
}
