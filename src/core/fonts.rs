//! Fuentes: las que vienen adentro del binario y las instaladas en el sistema.
use resvg::usvg::fontdb;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

pub struct Face {
    pub data: Arc<Vec<u8>>,
    pub index: u32,
    pub upem: f32,
    pub ascent: f32,
    pub descent: f32,
}

impl Face {
    fn new(data: Arc<Vec<u8>>, index: u32) -> Option<Self> {
        let f = ttf_parser::Face::parse(&data, index).ok()?;
        let upem = f.units_per_em() as f32;
        let (ascent, descent) = (f.ascender() as f32 / upem, f.descender() as f32 / upem);
        Some(Self { index, upem, ascent, descent, data })
    }
    pub fn parse(&self) -> ttf_parser::Face<'_> {
        ttf_parser::Face::parse(&self.data, self.index).expect("fuente validada al cargar")
    }
}

macro_rules! fonts {
    ($($key:literal => $file:literal),* $(,)?) => {
        &[$(($key, include_bytes!(concat!("../../assets/fonts/", $file, ".ttf")) as &[u8])),*]
    };
}

/// Clave = familia, más " Bold", " Italic" o " Bold Italic".
static EMBEDDED: &[(&str, &[u8])] = fonts![
    "Liberation Sans" => "LiberationSans-Regular",
    "Liberation Sans Bold" => "LiberationSans-Bold",
    "Liberation Sans Italic" => "LiberationSans-Italic",
    "Liberation Sans Bold Italic" => "LiberationSans-BoldItalic",
    "Liberation Serif" => "LiberationSerif-Regular",
    "Liberation Serif Bold" => "LiberationSerif-Bold",
    "Liberation Serif Italic" => "LiberationSerif-Italic",
    "Liberation Serif Bold Italic" => "LiberationSerif-BoldItalic",
    "Liberation Mono" => "LiberationMono-Regular",
    "Liberation Mono Bold" => "LiberationMono-Bold",
    "Liberation Mono Italic" => "LiberationMono-Italic",
    "Liberation Mono Bold Italic" => "LiberationMono-BoldItalic",
    "Poppins" => "Poppins-Regular",
    "Poppins Bold" => "Poppins-Bold",
    "Poppins Italic" => "Poppins-Italic",
    "Poppins Bold Italic" => "Poppins-BoldItalic",
    "Lato" => "Lato-Regular",
    "Lato Bold" => "Lato-Bold",
    "Lato Italic" => "Lato-Italic",
    "Lato Bold Italic" => "Lato-BoldItalic",
    "PT Serif" => "PTSerif-Regular",
    "PT Serif Bold" => "PTSerif-Bold",
    "PT Serif Italic" => "PTSerif-Italic",
    "PT Serif Bold Italic" => "PTSerif-BoldItalic",
    "Great Vibes" => "GreatVibes",
    "Sacramento" => "Sacramento",
    "Allura" => "Allura",
    "Mr Dafoe" => "MrDafoe",
    "Homemade Apple" => "HomemadeApple",
];

pub const FAMILIES: &[&str] = &[
    "Liberation Sans", "Liberation Serif", "Liberation Mono", "Poppins", "Lato", "PT Serif",
    "Great Vibes", "Sacramento", "Allura", "Mr Dafoe", "Homemade Apple",
];
pub const SCRIPTS: &[&str] = &["Great Vibes", "Allura", "Sacramento", "Mr Dafoe", "Homemade Apple"];

pub static SYSTEM: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    for (_, d) in EMBEDDED {
        db.load_font_data(d.to_vec());
    }
    db.set_sans_serif_family("Liberation Sans");
    db.set_serif_family("Liberation Serif");
    db.set_monospace_family("Liberation Mono");
    Arc::new(db)
});

/// Familias instaladas en la computadora, ordenadas.
pub static SYSTEM_FAMILIES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let mut v: Vec<String> = SYSTEM
        .faces()
        .filter_map(|f| f.families.first().map(|x| x.0.clone()))
        .filter(|f| !FAMILIES.contains(&f.as_str()) && !f.starts_with('.'))
        .collect();
    v.sort();
    v.dedup();
    v
});

/// Separa una clave en familia, negrita e itálica.
pub fn split(key: &str) -> (&str, bool, bool) {
    let (k, italic) = key.strip_suffix(" Italic").map_or((key, false), |k| (k, true));
    let (k, bold) = k.strip_suffix(" Bold").map_or((k, false), |k| (k, true));
    (k, bold, italic)
}
pub fn join(family: &str, bold: bool, italic: bool) -> String {
    format!("{family}{}{}", if bold { " Bold" } else { "" }, if italic { " Italic" } else { "" })
}

/// Busca una fuente por clave. Si no está, devuelve la más parecida: nunca falla.
pub fn face(key: &str) -> Arc<Face> {
    static CACHE: LazyLock<Mutex<HashMap<String, Arc<Face>>>> = LazyLock::new(Default::default);
    if let Some(f) = CACHE.lock().unwrap().get(key) {
        return f.clone();
    }
    let embedded = |k: &str| {
        EMBEDDED.iter().find(|(n, _)| *n == k).and_then(|(_, d)| Face::new(Arc::new(d.to_vec()), 0))
    };
    let system = || {
        let (family, bold, italic) = split(key);
        let id = SYSTEM.query(&fontdb::Query {
            families: &[fontdb::Family::Name(family)],
            weight: if bold { fontdb::Weight::BOLD } else { fontdb::Weight::NORMAL },
            style: if italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
            ..Default::default()
        })?;
        SYSTEM.with_face_data(id, |d, i| Face::new(Arc::new(d.to_vec()), i))?
    };
    let (family, bold, italic) = split(key);
    let f = embedded(key)
        .or_else(system)
        .or_else(|| embedded(family))
        .or_else(|| embedded(&join("Liberation Sans", bold, italic)))
        .expect("fuente embebida");
    let f = Arc::new(f);
    CACHE.lock().unwrap().insert(key.into(), f.clone());
    f
}

/// La fuente embebida más parecida a una de un PDF, según su nombre.
pub fn similar(pdf_name: &str) -> String {
    let n = pdf_name.to_lowercase();
    let bold = ["bold", "black", "heavy", "semibold", "demi"].iter().any(|k| n.contains(k));
    let italic = n.contains("italic") || n.contains("oblique");
    let family = if ["mono", "courier", "consol", "cmtt", "code"].iter().any(|k| n.contains(k)) {
        "Liberation Mono"
    } else if n.contains("poppins") {
        "Poppins"
    } else if n.contains("lato") {
        "Lato"
    } else if !n.contains("sans")
        && ["times", "serif", "roman", "georgia", "garamond", "cambria", "minion", "cmr", "book", "palat"]
            .iter()
            .any(|k| n.contains(k))
    {
        "Liberation Serif"
    } else {
        "Liberation Sans"
    };
    join(family, bold, italic)
}

pub fn width(face: &Face, size: f32, text: &str) -> f32 {
    let f = face.parse();
    text.chars().map(|c| advance(&f, c)).sum::<f32>() / face.upem * size
}

fn advance(f: &ttf_parser::Face, c: char) -> f32 {
    let g = f.glyph_index(c).unwrap_or_default();
    f.glyph_hor_advance(g).unwrap_or(0) as f32
}

/// Corta el texto en líneas que entran en `max` puntos, respetando los saltos manuales.
pub fn wrap(face: &Face, size: f32, text: &str, max: f32) -> Vec<String> {
    rows(face, size, text, max).into_iter().map(|r| r.1).collect()
}
/// Las mismas líneas, y en qué letra del texto empieza cada una.
pub fn rows(face: &Face, size: f32, text: &str, max: f32) -> Vec<(usize, String)> {
    let f = face.parse();
    let k = size / face.upem;
    let mut out = vec![];
    let mut at = 0;
    for para in text.split('\n') {
        let (mut line, mut w, mut start) = (String::new(), 0.0f32, at);
        for word in para.split_inclusive(' ') {
            let trimmed: f32 = word.trim_end().chars().map(|c| advance(&f, c) * k).sum();
            let full: f32 = word.chars().map(|c| advance(&f, c) * k).sum();
            if w + trimmed > max + 0.01 && !line.is_empty() {
                out.push((start, std::mem::take(&mut line).trim_end().to_string()));
                (w, start) = (0.0, at);
            }
            if trimmed > max {
                // Palabra más ancha que la caja: se corta por letra.
                for (i, c) in word.chars().enumerate() {
                    let cw = advance(&f, c) * k;
                    if w + cw > max && !line.is_empty() {
                        out.push((start, std::mem::take(&mut line)));
                        (w, start) = (0.0, at + i);
                    }
                    line.push(c);
                    w += cw;
                }
            } else {
                line.push_str(word);
                w += full;
            }
            at += word.chars().count();
        }
        out.push((start, line));
        at += 1;
    }
    out
}
