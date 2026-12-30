//! Modelo del documento.
//!
//! Espacio base de una página: puntos PDF, origen arriba a la izquierda, `y` hacia abajo,
//! con el `/Rotate` original ya aplicado. La rotación que elige la persona va aparte.
use super::content::PageContent;
use super::find::Words;
use super::images::Tweaks;
use super::{Res, layers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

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
    /// Últimas páginas interpretadas: las comparten la pantalla y la exportación.
    #[serde(skip)]
    read: Mutex<Vec<(usize, Arc<PageContent>)>>,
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
    /// Textos, imágenes y trazos de una página.
    pub fn content(&self, index: usize) -> Res<Arc<PageContent>> {
        let held = || self.read.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut v = held();
            if let Some(k) = v.iter().position(|p| p.0 == index) {
                let p = v.remove(k);
                v.push(p.clone());
                return Ok(p.1);
            }
        }
        let c = Arc::new(PageContent::load(&*self.doc()?, index)?);
        let mut v = held();
        v.retain(|p| p.0 != index);
        if v.len() >= 32 {
            v.remove(0);
        }
        v.push((index, c.clone()));
        Ok(c)
    }
    /// Los renglones de una página, para buscar en ellos. No desaloja a las que se están mirando.
    pub fn words(&self, index: usize) -> Res<Words> {
        let ready = self.read.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|p| p.0 == index).map(|p| p.1.clone());
        Ok(match ready { Some(c) => Words::of(&c), None => Words::of(&PageContent::load(&*self.doc()?, index)?) })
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

/// Cómo se mezcla una capa con lo que tiene debajo: los modos que define el PDF, con su mismo nombre.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}
impl Blend {
    pub const ALL: [(Blend, &'static str); 16] = [
        (Blend::Normal, "Normal"),
        (Blend::Multiply, "Multiplicar"),
        (Blend::Darken, "Oscurecer"),
        (Blend::ColorBurn, "Subexponer color"),
        (Blend::Screen, "Trama"),
        (Blend::Lighten, "Aclarar"),
        (Blend::ColorDodge, "Sobreexponer color"),
        (Blend::Overlay, "Superponer"),
        (Blend::SoftLight, "Luz suave"),
        (Blend::HardLight, "Luz fuerte"),
        (Blend::Difference, "Diferencia"),
        (Blend::Exclusion, "Exclusión"),
        (Blend::Hue, "Tono"),
        (Blend::Saturation, "Saturación"),
        (Blend::Color, "Color"),
        (Blend::Luminosity, "Luminosidad"),
    ];
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|b| b.0 == self).map_or("Normal", |b| b.1)
    }
}

/// Capas de ajuste listas: nombre, modo, color y fuerza inicial.
pub const ADJUSTS: [(&str, Blend, Rgb, f32); 8] = [
    ("Blanco y negro", Blend::Saturation, [128; 3], 1.0),
    ("Invertir", Blend::Difference, [255; 3], 1.0),
    ("Teñir", Blend::Color, [42, 85, 229], 0.8),
    ("Sepia", Blend::Color, [150, 104, 58], 0.75),
    ("Reforzar tinta", Blend::ColorBurn, [150; 3], 0.6),
    ("Blanquear papel", Blend::ColorDodge, [64; 3], 1.0),
    ("Oscurecer", Blend::Multiply, [120; 3], 0.6),
    ("Aclarar", Blend::Screen, [120; 3], 0.6),
];

/// El contenido original de la hoja, visto como una capa más.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Base {
    pub hidden: bool,
    pub locked: bool,
    pub opacity: f32,
    pub blend: Blend,
}
impl Default for Base {
    fn default() -> Self {
        Self { hidden: false, locked: false, opacity: 1.0, blend: Blend::Normal }
    }
}

/// Carpeta de capas. Sus miembros van siempre juntos en la pila.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Group {
    pub id: u64,
    pub name: String,
    pub open: bool,
    pub hidden: bool,
    pub locked: bool,
}

/// Capa que ya venía en el PDF (contenido opcional). `id` en cero es sólo un título.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Native {
    pub src: u32,
    pub id: (u32, u16),
    pub name: String,
    pub on: bool,
    /// Cómo la muestra el archivo original.
    pub initial: bool,
    pub depth: u8,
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
    /// De abajo hacia arriba. Primero las que van debajo del contenido original.
    pub elements: Vec<Element>,
    pub edits: Vec<ObjEdit>,
    #[serde(default)]
    pub base: Base,
    #[serde(default)]
    pub groups: Vec<Group>,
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
    pub fn group(&self, id: u64) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }
    /// La censura se ve siempre: ocultarla dejaría a la vista lo que tapa.
    pub fn shown(&self, e: &Element) -> bool {
        e.kind == Kind::Redact || !(e.hidden || self.group(e.group).is_some_and(|g| g.hidden))
    }
    pub fn fixed(&self, e: &Element) -> bool {
        e.locked || self.group(e.group).is_some_and(|g| g.locked)
    }
    /// Cuántas capas van debajo del contenido original.
    pub fn below(&self) -> usize {
        self.elements.iter().take_while(|e| e.under).count()
    }
    /// Ordena la pila: abajo las de abajo, cada grupo junto, y sin grupos vacíos.
    pub fn tidy(&mut self) {
        for e in &mut self.elements {
            // Debajo del contenido no taparía nada.
            e.under &= e.kind != Kind::Redact;
        }
        let mut out: Vec<Element> = Vec::with_capacity(self.elements.len());
        for under in [true, false] {
            for e in self.elements.iter().filter(|e| e.under == under) {
                let at = (e.group != 0).then(|| out.iter().rposition(|o| o.group == e.group)).flatten();
                match at {
                    Some(k) => {
                        let under = out[k].under;
                        out.insert(k + 1, Element { under, ..e.clone() });
                    }
                    None => out.push(e.clone()),
                }
            }
        }
        self.elements = out;
        let used: Vec<u64> = self.elements.iter().map(|e| e.group).collect();
        self.groups.retain(|g| used.contains(&g.id));
        let ids: Vec<u64> = self.groups.iter().map(|g| g.id).collect();
        for e in self.elements.iter_mut().filter(|e| !ids.contains(&e.group)) {
            e.group = 0;
        }
    }
    /// La pila sin estas capas, como `(capa, carpeta)`, y cuántas quedan debajo de la más baja y de la más alta de ellas.
    /// El contenido original ocupa un lugar, como `(0, 0)`.
    fn around(&self, ids: &[u64]) -> (Vec<(u64, u64)>, usize, usize) {
        let mut all: Vec<_> = self.elements.iter().map(|e| (e.id, e.group)).collect();
        all.insert(self.below(), (0, 0));
        let mine = |e: &(u64, u64)| ids.contains(&e.0);
        let lo = all.iter().position(mine).unwrap_or(0);
        let hi = all.iter().rposition(mine).map_or(0, |h| all[..h].iter().filter(|e| !mine(e)).count());
        all.retain(|e| !mine(e));
        (all, lo, hi)
    }
    /// Carpeta en la que están todas, si es que no son la carpeta entera.
    fn home(&self, ids: &[u64]) -> u64 {
        let g = self.elements.iter().find(|e| ids.contains(&e.id)).map_or(0, |e| e.group);
        let same = self.elements.iter().filter(|e| ids.contains(&e.id)).all(|e| e.group == g);
        let whole = self.elements.iter().filter(|e| e.group == g).all(|e| ids.contains(&e.id));
        if same && !whole { g } else { 0 }
    }
    /// Saca estas capas y las pone juntas en el lugar `at` de la pila, contada sin ellas y con el contenido original como un lugar más.
    /// `group` es la carpeta a la que van; `None` deja a cada una en la suya.
    pub fn restack(&mut self, ids: &[u64], at: usize, group: Option<u64>) {
        let below = self.below();
        let mut rest: Vec<Option<Element>> = std::mem::take(&mut self.elements).into_iter().map(Some).collect();
        rest.insert(below, None);
        let (mut moved, mut rest): (Vec<_>, Vec<_>) = rest.into_iter().partition(|e| e.as_ref().is_some_and(|e| ids.contains(&e.id)));
        if let Some(g) = group { moved.iter_mut().flatten().for_each(|e| e.group = g) }
        let at = at.min(rest.len());
        rest.splice(at..at, moved);
        let base = rest.iter().position(Option::is_none).unwrap_or(0);
        self.elements = rest.into_iter().enumerate().filter_map(|(i, e)| e.map(|e| Element { under: i < base, ..e })).collect();
        self.tidy();
    }
    /// Un lugar más arriba o más abajo. Las carpetas ajenas se saltan enteras y de la propia se sale por la punta.
    pub fn step(&mut self, ids: &[u64], up: bool) {
        let (rest, lo, hi) = self.around(ids);
        let home = self.home(ids);
        let at = if up { hi } else { lo };
        let Some(&(_, next)) = (if up { rest.get(at) } else { at.checked_sub(1).and_then(|k| rest.get(k)) }) else {
            // En la punta de todo sólo queda salir de la carpeta.
            if home != 0 { self.restack(ids, at, Some(0)) }
            return;
        };
        let (n, group) = match (home, next) {
            (0, 0) => (1, None),
            (0, g) => (rest.iter().filter(|e| e.1 == g).count(), None),
            (h, g) if h == g => (1, Some(h)),
            _ => (0, Some(0)),
        };
        self.restack(ids, if up { at + n } else { at - n }, group);
    }
    /// Arriba de todo, o abajo: primero justo sobre el contenido original y, si ya estaba ahí, por debajo.
    pub fn send(&mut self, ids: &[u64], front: bool) {
        let (rest, lo, _) = self.around(ids);
        let home = self.home(ids);
        if home != 0 {
            let of = |e: &(u64, u64)| e.1 == home;
            let at = if front { rest.iter().rposition(of).map_or(0, |k| k + 1) } else { rest.iter().position(of).unwrap_or(0) };
            return self.restack(ids, at, Some(home));
        }
        let base = rest.iter().position(|e| e.0 == 0).unwrap_or(0) + 1;
        self.restack(ids, if front { rest.len() } else if lo > base { base } else { 0 }, None);
    }
    /// Junta estas capas en una carpeta nueva, a la altura de la más alta.
    pub fn gather(&mut self, ids: &[u64], id: u64, name: String) {
        let (.., hi) = self.around(ids);
        self.groups.push(Group { id, name, open: true, hidden: false, locked: false });
        self.restack(ids, hi, Some(id));
    }
    /// ¿Hace falta pintar el papel para que los modos de fusión den igual en cualquier lector?
    pub fn needs_paper(&self) -> bool {
        self.base.blend != Blend::Normal
            || self.elements.iter().any(|e| self.shown(e) && e.mode() != Blend::Normal)
            || self.edits.iter().any(|e| e.blend != Blend::Normal && !e.gone())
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
    /// Grados horarios alrededor de su centro.
    #[serde(default)]
    pub angle: f32,
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(default)]
    pub blend: Blend,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub name: String,
}
fn one() -> f32 {
    1.0
}
impl ObjEdit {
    pub fn new(obj: usize) -> Self {
        Self {
            obj, delete: false, d: (0.0, 0.0), s: (1.0, 1.0), color: None, text: None, angle: 0.0, opacity: 1.0,
            blend: Blend::Normal, hidden: false, locked: false, name: String::new(),
        }
    }
    /// No cambia el dibujo. El nombre y el candado son cosa de la interfaz.
    pub fn is_noop(&self) -> bool {
        !self.gone() && !self.moved() && self.color.is_none() && self.text.is_none() && self.opacity >= 0.999 && self.blend == Blend::Normal
    }
    pub fn moved(&self) -> bool {
        self.d != (0.0, 0.0) || self.s != (1.0, 1.0) || self.angle != 0.0
    }
    pub fn gone(&self) -> bool {
        self.delete || self.hidden
    }
    /// Rectángulo final de un objeto cuyo rectángulo original es `r`.
    pub fn apply(&self, r: [f32; 4]) -> [f32; 4] {
        [r[0] + self.d.0, r[1] + self.d.1, r[2] * self.s.0, r[3] * self.s.1]
    }
}

/// Sombra proyectada, en puntos.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Shadow {
    pub dx: f32,
    pub dy: f32,
    pub blur: f32,
    pub color: Rgb,
    pub alpha: f32,
}
impl Default for Shadow {
    fn default() -> Self {
        Self { dx: 0.0, dy: 6.0, blur: 9.0, color: [14, 20, 40], alpha: 0.35 }
    }
}

/// Una capa agregada sobre (o debajo de) la hoja original.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Element {
    pub id: u64,
    pub rect: [f32; 4],
    /// Grados horarios alrededor del centro.
    pub angle: f32,
    pub opacity: f32,
    pub kind: Kind,
    /// Vacío: se nombra sola según lo que es.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub locked: bool,
    /// `None` es el modo propio de su tipo: el resaltador multiplica.
    #[serde(default)]
    pub blend: Option<Blend>,
    /// Va debajo del contenido original.
    #[serde(default)]
    pub under: bool,
    /// Carpeta a la que pertenece; 0 si está suelta.
    #[serde(default)]
    pub group: u64,
    #[serde(default)]
    pub shadow: Option<Shadow>,
    /// Radio de las esquinas, en rectángulos e imágenes.
    #[serde(default)]
    pub round: f32,
    /// Marco de una imagen.
    #[serde(default)]
    pub border: Option<(Rgb, f32)>,
    /// Retoques de una imagen. El archivo original no se toca.
    #[serde(default)]
    pub adjust: Option<Tweaks>,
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
    /// Un objeto del PDF original convertido en capa: se puede mover en la pila, girar o repetir.
    Object { src: u32, index: usize, edit: Box<ObjEdit> },
    /// Cubre la hoja entera y, según su modo de fusión, cambia cómo se ve lo de abajo.
    Adjust { color: Rgb },
}

impl Element {
    pub fn new(id: u64, rect: [f32; 4], kind: Kind) -> Self {
        Self {
            id, rect, kind, angle: 0.0, opacity: 1.0, name: String::new(), hidden: false, locked: false, blend: None, under: false,
            group: 0, shadow: None, round: 0.0, border: None, adjust: None,
        }
    }
    pub fn mode(&self) -> Blend {
        self.blend.unwrap_or(if matches!(self.kind, Kind::Highlight { .. }) { Blend::Multiply } else { Blend::Normal })
    }
    /// Cuánto puede salirse el dibujo de su rectángulo.
    pub fn bleed(&self) -> f32 {
        match &self.kind {
            Kind::Text { style, .. } => style.size * 0.8,
            Kind::Shape { width, .. } | Kind::Ink { width, .. } => width * 2.5 + 6.0,
            Kind::Object { .. } => self.rect[3].min(self.rect[2]).min(40.0) * 0.5 + 2.0,
            _ => self.border.map_or(0.0, |b| b.1) + 1.0,
        }
    }
    /// Nombre para mostrar en la lista de capas.
    pub fn title(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        match &self.kind {
            Kind::Text { text, .. } => short(text).unwrap_or_else(|| "Texto".into()),
            Kind::Object { edit, .. } if edit.text.is_some() => edit.text.as_deref().and_then(short).unwrap_or_else(|| "Objeto".into()),
            _ => self.label().into(),
        }
    }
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
            Kind::Object { .. } => "Objeto del PDF",
            Kind::Adjust { .. } => "Ajuste",
        }
    }
}

/// Primer renglón con algo escrito, recortado para una lista.
pub fn short(text: &str) -> Option<String> {
    let l = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let cut: String = l.chars().take(42).collect();
    Some(if cut.len() < l.len() { format!("{}…", cut.trim_end()) } else { cut })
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
    /// Capas propias de los PDF abiertos.
    #[serde(default)]
    pub native: Vec<Native>,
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
            base: Base::default(),
            groups: vec![],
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
        let parsed = src.doc()?;
        if sizes.is_empty() {
            return Err(format!("«{}» no tiene páginas", src.name));
        }
        let id = self.add_source(src);
        self.native.extend(layers::read(&parsed, id));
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
            e.id = self.id();
        }
        for g in &mut p.groups {
            let id = self.id();
            p.elements.iter_mut().filter(|e| e.group == g.id).for_each(|e| e.group = id);
            g.id = id;
        }
        self.pages.insert(i + 1, p);
    }
    /// Lo que pesan los archivos que tiene adentro, tal como entraron.
    pub fn weight(&self) -> u64 {
        self.sources.values().map(|s| s.bytes.len()).chain(self.assets.values().map(|a| a.bytes.len())).sum::<usize>() as u64
    }
    /// ¿Alguna capa propia de este PDF está distinta de como venía?
    pub fn native_changed(&self, src: u32) -> bool {
        self.native.iter().any(|n| n.src == src && n.on != n.initial)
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
                match e.kind {
                    Kind::Image { asset } => ast.push(asset),
                    Kind::Object { src: s, .. } => src.push(s),
                    _ => {}
                }
            }
        }
        d.sources.retain(|k, _| src.contains(k));
        d.assets.retain(|k, _| ast.contains(k));
        d.native.retain(|n| src.contains(&n.src));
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
