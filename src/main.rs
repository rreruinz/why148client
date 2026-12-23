#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod discord;
mod gfx;
mod site;
mod store;
mod ui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Why148 Client")
            .with_decorations(false) // we draw our own top bar
            .with_inner_size([1100.0, 660.0])
            .with_min_inner_size([900.0, 600.0])
            .with_icon(gfx::icon()),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Why148 Client",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(cc)))),
    )
}
