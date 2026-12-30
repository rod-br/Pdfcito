#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use eframe::egui;
use pdfcito::app::App;
use std::path::PathBuf;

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
    open(options, std::env::args_os().skip(1).map(Into::into).collect())
}

#[cfg(not(target_os = "linux"))]
fn open(o: eframe::NativeOptions, files: Vec<PathBuf>) -> eframe::Result {
    eframe::run_native("Pdfcito", o, Box::new(|cc| Ok(Box::new(App::new(cc, files)))))
}
/// En Wayland hay que anotarse para recibir archivos y lo copiado antes de que exista la ventana.
#[cfg(target_os = "linux")]
fn open(o: eframe::NativeOptions, files: Vec<PathBuf>) -> eframe::Result {
    let events = winit::event_loop::EventLoop::with_user_event().build()?;
    let way = pdfcito::ui::wayland::Wayland::listen(&events);
    let mut app = eframe::create_native("Pdfcito", o, Box::new(|cc| {
        let mut app = App::new(cc, files);
        app.way = way;
        Ok(Box::new(app))
    }), &events);
    events.run_app(&mut app)?;
    Ok(())
}
