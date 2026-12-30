#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use eframe::egui;
use pdfcito::app::App;
use pdfcito::core::store::Settings;
use pdfcito::ui::ask;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;

/// glibc le guarda a cada hilo la memoria que ya soltó: tras veinte PDFs, medio giga de más.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn thrifty() {
    // SAFETY: sólo cambia ajustes del reparto de memoria, y todavía no hay otros hilos.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 4);
        libc::mallopt(libc::M_MMAP_THRESHOLD, 128 << 10);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 1 << 20);
    }
}

fn main() -> ExitCode {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    thrifty();
    let up = Rc::new(Cell::new(false));
    let fine = catch_unwind(AssertUnwindSafe(|| open(std::env::args_os().skip(1).map(Into::into).collect(), up.clone())));
    match fine {
        Ok(Ok(())) => return ExitCode::SUCCESS,
        Ok(Err(e)) => eprintln!("{e}"),
        Err(_) => {}
    }
    // Sin consola a la vista, un error mudo parece que el programa no hace nada.
    ask::alert(&if up.get() {
        "Pdfcito se cerró por un error.\n\nLo último que hiciste está guardado: abrilo de nuevo y buscalo en «Seguir con…».".into()
    } else {
        format!(
            "No pude abrir la ventana.\n\nPdfcito dibuja con la placa de video y necesita OpenGL 2.1 o más nuevo. Suele arreglarse actualizando el controlador de video{}.",
            if cfg!(windows) { ", o instalando «OpenCL™, OpenGL® and Vulkan® Compatibility Pack» desde Microsoft Store" } else { "" }
        )
    });
    ExitCode::FAILURE
}

fn options(set: &Settings, wayland: bool) -> eframe::NativeOptions {
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).expect("ícono embebido").to_rgba8();
    let icon = egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() };
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Pdfcito")
            .with_app_id("pdfcito")
            .with_inner_size(set.window.unwrap_or([1280.0, 820.0]))
            .with_min_inner_size([380.0, 480.0])
            // En Windows se vería la ventana vacía: ahí se agranda con el primer cuadro ya pintado.
            .with_maximized(set.maximized && !cfg!(windows))
            // Con escalas como 125 %, en Wayland la pantalla parece más chica de lo que es.
            .with_clamp_size_to_monitor_size(!wayland || set.window.is_none())
            .with_drag_and_drop(true)
            .with_icon(icon),
        centered: cfg!(windows),
        ..Default::default()
    }
}

#[cfg(not(target_os = "linux"))]
fn open(files: Vec<PathBuf>, up: Rc<Cell<bool>>) -> Result<(), String> {
    let set = Settings::load();
    eframe::run_native("Pdfcito", options(&set, false), Box::new(move |cc| {
        up.set(true);
        Ok(Box::new(App::new(cc, set, files)))
    })).map_err(|e| e.to_string())
}
/// En Wayland hay que anotarse para recibir archivos y lo copiado antes de que exista la ventana.
#[cfg(target_os = "linux")]
fn open(files: Vec<PathBuf>, up: Rc<Cell<bool>>) -> Result<(), String> {
    let set = Settings::load();
    let events = winit::event_loop::EventLoop::with_user_event().build().map_err(|e| e.to_string())?;
    let way = pdfcito::ui::wayland::Wayland::listen(&events);
    let ok = up.clone();
    let mut app = eframe::create_native("Pdfcito", options(&set, way.is_some()), Box::new(move |cc| {
        ok.set(true);
        let mut app = App::new(cc, set, files);
        app.way = way;
        Ok(Box::new(app))
    }), &events);
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    // Si no hay OpenGL, eframe lo anota en el registro y se va como si nada.
    if up.get() { Ok(()) } else { Err("Este sistema no ofrece OpenGL.".into()) }
}
