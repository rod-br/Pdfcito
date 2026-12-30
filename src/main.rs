#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use eframe::egui;

fn main() -> eframe::Result {
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).expect("ícono embebido").to_rgba8();
    let icon = egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Pdfcito")
            .with_app_id("pdfcito")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([380.0, 480.0])
            .with_drag_and_drop(true)
            .with_icon(icon),
        ..Default::default()
    };
    let files: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    eframe::run_native("Pdfcito", options, Box::new(|cc| Ok(Box::new(pdfcito::app::App::new(cc, files)))))
}
