//! Los diálogos del sistema: elegir archivos, elegir dónde guardar y avisar si no se pudo ni abrir la ventana.
use rfd::FileDialog;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Muestra uno, parado en `dir`. Un Linux muy pelado puede no tener con qué: ahí avisa.
pub fn file<T>(dir: Option<PathBuf>, show: impl FnOnce(FileDialog) -> Option<T>) -> Result<Option<T>, String> {
    let mut d = FileDialog::new();
    if let Some(p) = dir.filter(|d| d.is_dir()) { d = d.set_directory(p) }
    let since = Instant::now();
    let got = show(d);
    // Nadie llega a cancelar tan rápido: es que no se abrió.
    if got.is_none() && cfg!(target_os = "linux") && since.elapsed().as_millis() < 250 {
        return Err("Este sistema no tiene con qué elegir archivos. Soltalos sobre la ventana, o instalá zenity".into());
    }
    Ok(got)
}
/// Adónde va lo que se guarda si no hay cómo elegir.
pub fn fallback() -> Option<PathBuf> {
    dirs::document_dir().filter(|d| d.is_dir()).or_else(dirs::home_dir)
}

/// Un aviso cuando ya no hay ventana donde mostrarlo.
pub fn alert(text: &str) {
    eprintln!("{text}");
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Pdfcito").set_description(text).show();
}

/// Cómo nombrar una carpeta en un aviso.
pub fn called(p: &Path) -> String { p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned() }
