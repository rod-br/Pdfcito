//! Todo lo que no es interfaz: modelo, lectura, escritura y conversión.
pub mod content;
pub mod export;
pub mod find;
pub mod flow;
pub mod fonts;
pub mod images;
pub mod import;
pub mod layers;
pub mod lines;
pub mod model;
pub mod render;
pub mod sign;
pub mod store;
pub mod trim;
pub mod webp;

pub type Res<T> = Result<T, String>;

/// Convierte cualquier error en texto para mostrárselo a la persona.
pub trait Msg<T> {
    fn msg(self, what: &str) -> Res<T>;
    /// Para lo que no se pudo leer. El detalle técnico, en inglés, queda en la consola.
    fn unread(self, what: &str) -> Res<T>;
}
impl<T, E: std::fmt::Display> Msg<T> for Result<T, E> {
    fn msg(self, what: &str) -> Res<T> {
        self.map_err(|e| format!("{what}: {}", plain(e.to_string())))
    }
    fn unread(self, what: &str) -> Res<T> {
        self.map_err(|e| {
            let e = e.to_string();
            eprintln!("{what}: {e}");
            format!("{what}: {}", if e.to_lowercase().contains("limit") { "es demasiado grande" } else { "está dañado o incompleto" })
        })
    }
}
/// Los errores del sistema vienen en inglés y con número: los de todos los días se dicen en castellano.
fn plain(t: String) -> String {
    let Some(n) = t.rsplit_once("(os error ").and_then(|t| t.1.trim_end_matches(')').parse().ok()) else { return t };
    let why = match (cfg!(windows), n) {
        (_, 2) | (true, 3) | (false, 20) => "esa ruta no existe",
        (true, 5 | 19) | (false, 1 | 13 | 30) => "no tengo permiso para usarla",
        (true, 32 | 33) | (false, 26) => "otro programa lo tiene abierto",
        (true, 39 | 112) | (false, 28 | 122) => "no queda lugar en el disco",
        _ => return t,
    };
    why.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn says_it_plainly() {
        let gone = std::fs::read("/no/existe/para/nada").msg("No pude leer").unwrap_err();
        assert_eq!(gone, "No pude leer: esa ruta no existe");
        assert_eq!(Err::<(), _>("página 3 dañada").msg("Falló").unwrap_err(), "Falló: página 3 dañada");
    }
}
