//! Todo lo que no es interfaz: modelo, lectura, escritura y conversión.
pub mod content;
pub mod export;
pub mod flow;
pub mod fonts;
pub mod images;
pub mod import;
pub mod layers;
pub mod model;
pub mod render;
pub mod sign;
pub mod store;

pub type Res<T> = Result<T, String>;

/// Convierte cualquier error en texto para mostrárselo a la persona.
pub trait Msg<T> {
    fn msg(self, what: &str) -> Res<T>;
}
impl<T, E: std::fmt::Display> Msg<T> for Result<T, E> {
    fn msg(self, what: &str) -> Res<T> {
        self.map_err(|e| format!("{what}: {e}"))
    }
}
