//! Modelo del documento.
//!
//! Espacio base de una página: puntos PDF, origen arriba a la izquierda, `y` hacia abajo,
//! con el `/Rotate` original ya aplicado. La rotación que elige la persona va aparte.
use super::Res;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub type Rgb = [u8; 3];

pub const A4: (f32, f32) = (595.28, 841.89);
pub const PAGE_SIZES: &[(&str, f32, f32)] = &[
    ("A4", 595.28, 841.89),
    ("A3", 841.89, 1190.55),
    ("A5", 419.53, 595.28),
    ("Carta", 612.0, 792.0),
    ("Oficio", 612.0, 1008.0),
    ("Cuadrada", 595.28, 595.28),
    ("16:9", 960.0, 540.0),
];

/// Un PDF original, inmutable. Las ediciones se guardan en las páginas.
#[derive(Serialize, Deserialize, Default)]
pub struct Source {
    pub name: String,
    #[serde(skip)]
    pub bytes: Arc<Vec<u8>>,
    #[serde(skip)]
    parsed: OnceLock<Result<Arc<lopdf::Document>, String>>,
    #[serde(skip)]
    view: OnceLock<Result<Arc<hayro::hayro_syntax::Pdf>, String>>,
}

impl Source {
    pub fn new(name: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self { name: name.into(), bytes: Arc::new(bytes), ..Default::default() }
    }
    pub fn doc(&self) -> Res<Arc<lopdf::Document>> {
        self.parsed
            .get_or_init(|| {
                lopdf::Document::load_mem(&self.bytes)
                    .map(Arc::new)
                    .map_err(|e| format!("No pude leer «{}»: {e}", self.name))
            })
            .clone()
    }
    pub fn view(&self) -> Res<Arc<hayro::hayro_syntax::Pdf>> {
        self.view
            .get_or_init(|| {
                hayro::hayro_syntax::Pdf::new(self.bytes.clone())
                    .map(Arc::new)
                    .map_err(|e| format!("No pude abrir «{}»: {e:?}", self.name))
            })
            .clone()
    }
}

/// Imagen embebida. Siempre JPEG o PNG, ya derecha según su EXIF.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Asset {
    pub name: String,
    pub w: u32,
    pub h: u32,
    #[serde(skip)]
    pub bytes: Arc<Vec<u8>>,
}

impl Asset {
    pub fn is_jpeg(&self) -> bool {
        self.bytes.starts_with(&[0xFF, 0xD8])
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    Contain,
    Cover,
    Stretch,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum PageKind {
    Pdf { src: u32, index: usize },
    Blank,
    Image { asset: u32, fit: Fit, margin: f32 },
}

/// Escala y desplazamiento del contenido original dentro de la hoja.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Xf {
    pub s: f32,
    pub dx: f32,
    pub dy: f32,
}
impl Default for Xf {
    fn default() -> Self {
        Self { s: 1.0, dx: 0.0, dy: 0.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Page {
    pub id: u64,
    pub kind: PageKind,
    pub size: (f32, f32),
    /// Rotación elegida, en cuartos de vuelta horarios (puede acumular, para animar bien).
    pub turns: i32,
    pub xf: Xf,
    pub bg: Option<Rgb>,
    pub elements: Vec<Element>,
    pub edits: Vec<ObjEdit>,
}

impl Page {
    pub fn shown_size(&self) -> (f32, f32) {
        if self.turns.rem_euclid(2) == 1 { (self.size.1, self.size.0) } else { self.size }
    }
    pub fn edit_mut(&mut self, obj: usize) -> &mut ObjEdit {
        if let Some(i) = self.edits.iter().position(|e| e.obj == obj) {
            return &mut self.edits[i];
        }
        self.edits.push(ObjEdit::new(obj));
        self.edits.last_mut().unwrap()
    }
    pub fn edit(&self, obj: usize) -> Option<&ObjEdit> {
        self.edits.iter().find(|e| e.obj == obj)
    }
    /// Cambia el tamaño de la hoja y acomoda todo el contenido, centrado.
    pub fn resize(&mut self, w: f32, h: f32) {
        let s = (w / self.size.0).min(h / self.size.1);
        let (dx, dy) = ((w - self.size.0 * s) / 2.0, (h - self.size.1 * s) / 2.0);
        if let PageKind::Image { margin, .. } = &mut self.kind {
            *margin *= s;
            self.xf = Xf::default();
        } else {
            self.xf = Xf { s: self.xf.s * s, dx: self.xf.dx * s + dx, dy: self.xf.dy * s + dy };
        }
        for e in &mut self.elements {
            e.rect = [e.rect[0] * s + dx, e.rect[1] * s + dy, e.rect[2] * s, e.rect[3] * s];
            e.scale_style(s);
        }
        self.size = (w, h);
    }
    /// Recorta (o agranda) la hoja sin perder el contenido que queda afuera.
    pub fn crop(&mut self, r: [f32; 4]) {
        self.xf.dx -= r[0];
        self.xf.dy -= r[1];
        for e in &mut self.elements {
            e.rect[0] -= r[0];
            e.rect[1] -= r[1];
        }
        self.size = (r[2].max(8.0), r[3].max(8.0));
    }
    pub fn has_redaction(&self) -> bool {
        self.elements.iter().any(|e| matches!(e.kind, Kind::Redact))
    }
}

/// Cambio sobre un objeto que ya estaba en el PDF (texto, imagen o trazo).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct ObjEdit {
    pub obj: usize,
    pub delete: bool,
    pub d: (f32, f32),
    pub s: (f32, f32),
    pub color: Option<Rgb>,
    pub text: Option<String>,
}
impl ObjEdit {
    pub fn new(obj: usize) -> Self {
        Self { obj, delete: false, d: (0.0, 0.0), s: (1.0, 1.0), color: None, text: None }
    }
    pub fn is_noop(&self) -> bool {
        *self == Self::new(self.obj)
    }
    /// Rectángulo final de un objeto cuyo rectángulo original es `r`.
    pub fn apply(&self, r: [f32; 4]) -> [f32; 4] {
        [r[0] + self.d.0, r[1] + self.d.1, r[2] * self.s.0, r[3] * self.s.1]
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Element {
    pub id: u64,
    pub rect: [f32; 4],
    /// Grados horarios alrededor del centro.
    pub angle: f32,
    pub opacity: f32,
    pub kind: Kind,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum ShapeKind {
    Rect,
    Ellipse,
    Line,
    Arrow,
    Check,
    Cross,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct TextStyle {
    pub font: String,
    pub size: f32,
    pub color: Rgb,
    pub align: Align,
    pub line: f32,
    pub bg: Option<Rgb>,
    pub underline: bool,
}
impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font: "Liberation Sans".into(),
            size: 14.0,
            color: [24, 26, 32],
            align: Align::Left,
            line: 1.25,
            bg: None,
            underline: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Kind {
    Text { text: String, style: TextStyle },
    Image { asset: u32 },
    Shape { shape: ShapeKind, stroke: Option<Rgb>, width: f32, fill: Option<Rgb>, flip: bool },
    /// Trazos a mano alzada con puntos normalizados `[x, y, grosor]` dentro del rectángulo.
    Ink { strokes: Arc<Vec<Vec<[f32; 3]>>>, color: Rgb, width: f32 },
    Highlight { color: Rgb },
    /// Tapa y elimina de verdad lo que hay debajo al exportar.
    Redact,
}

impl Element {
    pub fn center(&self) -> (f32, f32) {
        (self.rect[0] + self.rect[2] / 2.0, self.rect[1] + self.rect[3] / 2.0)
    }
    pub fn scale_style(&mut self, k: f32) {
        match &mut self.kind {
            Kind::Text { style, .. } => style.size *= k,
            Kind::Shape { width, .. } | Kind::Ink { width, .. } => *width *= k,
            _ => {}
        }
    }
    pub fn label(&self) -> &'static str {
        match &self.kind {
            Kind::Text { .. } => "Texto",
            Kind::Image { .. } => "Imagen",
            Kind::Shape { .. } => "Forma",
            Kind::Ink { .. } => "Trazo",
            Kind::Highlight { .. } => "Resaltado",
            Kind::Redact => "Censura",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub struct Meta {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Doc {
    pub name: String,
    pub meta: Meta,
    pub sources: BTreeMap<u32, Arc<Source>>,
    pub assets: BTreeMap<u32, Arc<Asset>>,
    pub pages: Vec<Page>,
    pub next: u64,
}

impl Doc {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), next: 1, ..Default::default() }
    }
    pub fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
    pub fn add_source(&mut self, s: Source) -> u32 {
        let id = self.id() as u32;
        self.sources.insert(id, Arc::new(s));
        id
    }
    pub fn add_asset(&mut self, a: Asset) -> u32 {
        let id = self.id() as u32;
        self.assets.insert(id, Arc::new(a));
        id
    }
    pub fn blank(&mut self, w: f32, h: f32) -> Page {
        self.make_page(PageKind::Blank, (w, h))
    }
    pub fn make_page(&mut self, kind: PageKind, size: (f32, f32)) -> Page {
        Page {
            id: self.id(),
            kind,
            size,
            turns: 0,
            xf: Xf::default(),
            bg: None,
            elements: vec![],
            edits: vec![],
        }
    }
    /// Página nueva para una imagen, con la hoja del tamaño de la foto (máximo A4 aprox.).
    pub fn image_page(&mut self, asset: u32) -> Page {
        let (w, h) = self.assets.get(&asset).map_or((1.0, 1.0), |a| (a.w as f32, a.h as f32));
        let k = (A4.1 / w.max(h)).min(1.0).max(200.0 / w.max(h));
        self.make_page(PageKind::Image { asset, fit: Fit::Contain, margin: 0.0 }, (w * k, h * k))
    }
    /// Agrega todas las páginas de un PDF y devuelve cuántas son.
    pub fn add_pdf(&mut self, src: Source, at: usize) -> Res<usize> {
        let view = src.view()?;
        let sizes: Vec<_> = view.pages().iter().map(|p| p.render_dimensions()).collect();
        src.doc()?;
        if sizes.is_empty() {
            return Err(format!("«{}» no tiene páginas", src.name));
        }
        let id = self.add_source(src);
        let pages: Vec<_> = sizes
            .iter()
            .enumerate()
            .map(|(index, s)| self.make_page(PageKind::Pdf { src: id, index }, *s))
            .collect();
        let at = at.min(self.pages.len());
        let n = pages.len();
        self.pages.splice(at..at, pages);
        Ok(n)
    }
    pub fn duplicate_page(&mut self, i: usize) {
        let mut p = self.pages[i].clone();
        p.id = self.id();
        for e in &mut p.elements {
            self.next += 1;
            e.id = self.next;
        }
        self.pages.insert(i + 1, p);
    }
    /// Descarta fuentes e imágenes que ya nadie usa. Sólo para lo que se guarda en disco.
    pub fn pruned(&self) -> Doc {
        let mut d = self.clone();
        let (mut src, mut ast) = (vec![], vec![]);
        for p in &d.pages {
            match p.kind {
                PageKind::Pdf { src: s, .. } => src.push(s),
                PageKind::Image { asset, .. } => ast.push(asset),
                PageKind::Blank => {}
            }
            for e in &p.elements {
                if let Kind::Image { asset } = e.kind {
                    ast.push(asset);
                }
            }
        }
        d.sources.retain(|k, _| src.contains(k));
        d.assets.retain(|k, _| ast.contains(k));
        d
    }
}

/// Reemplaza `{n}` y `{total}` por el número de página y el total.
pub fn expand(text: &str, n: usize, total: usize) -> String {
    text.replace("{n}", &n.to_string()).replace("{total}", &total.to_string())
}

pub fn file_stem(p: &std::path::Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Sin título".into())
}

/// `ruta/nombre.ext`, o `nombre (2).ext` si ya existe: nunca pisa un archivo.
pub fn free_path(dir: &std::path::Path, stem: &str, ext: &str) -> PathBuf {
    let clean: String =
        stem.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let mut p = dir.join(format!("{clean}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{clean} ({n}).{ext}"));
        n += 1;
    }
    p
}
