//! Los diálogos del sistema: elegir archivos, elegir dónde guardar y avisar si no se pudo ni abrir la ventana.
use rfd::FileDialog;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Uno por vez y pegado a la ventana: no se pierde atrás ni se abre dos veces.
pub struct Ask {
    blank: FileDialog,
    turn: Arc<()>,
}
impl Ask {
    pub fn new(cc: &eframe::CreationContext) -> Self { Self { blank: FileDialog::new().set_parent(cc), turn: Default::default() } }

    /// Lo que hay que correr en otro hilo para mostrarlo, parado en `dir`. Nada si ya hay uno abierto.
    pub fn file<T, F: FnOnce(FileDialog) -> Option<T>>(&self, title: &str, dir: Option<PathBuf>, show: F) -> Option<impl FnOnce() -> Result<Option<T>, String> + use<T, F>> {
        if Arc::strong_count(&self.turn) > 1 { return None }
        let (turn, mut d) = (self.turn.clone(), self.blank.clone().set_title(title));
        Some(move || {
            let _turn = turn;
            if let Some(p) = dir.filter(|d| d.is_dir()) { d = d.set_directory(p) }
            let since = Instant::now();
            let got = show(d);
            // Nadie llega a cancelar tan rápido: es que este Linux no tiene con qué mostrarlo.
            if got.is_none() && cfg!(target_os = "linux") && since.elapsed().as_millis() < 250 {
                return Err("Este sistema no tiene con qué elegir archivos. Soltalos sobre la ventana, o instalá zenity".into());
            }
            Ok(got)
        })
    }
}
/// Cómo nombra el diálogo lo que se va a guardar.
pub fn kind(ext: &str) -> &str {
    match ext { "pdf" => "PDF", "pdfcito" => "Proyecto de Pdfcito", "png" => "Imagen PNG", "txt" => "Texto", _ => ext }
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
