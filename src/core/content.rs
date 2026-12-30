//! Intérprete de contenido PDF: encuentra los textos, imágenes y trazos de una página,
//! y reescribe el flujo con los cambios pedidos (mover, escalar, recolorear, reemplazar, borrar).
use super::model::{Blend, ObjEdit, Rgb};
use super::{Msg, Res, fonts, layers};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Matriz afín con la convención de PDF: `[x y 1] · M`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat(pub [f64; 6]);
impl Mat {
    pub const ID: Mat = Mat([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    /// Aplica `self` primero y `o` después.
    pub fn then(self, o: Mat) -> Mat {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, o.0);
        Mat([a * g + b * i, a * h + b * j, c * g + d * i, c * h + d * j, e * g + f * i + k, e * h + f * j + l])
    }
    pub fn inv(self) -> Mat {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if det.abs() < 1e-12 {
            return Mat::ID;
        }
        Mat([d / det, -b / det, -c / det, a / det, (c * f - d * e) / det, (b * e - a * f) / det])
    }
    pub fn at(self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
    pub fn translate(x: f64, y: f64) -> Mat {
        Mat([1.0, 0.0, 0.0, 1.0, x, y])
    }
    pub fn scale(x: f64, y: f64) -> Mat {
        Mat([x, 0.0, 0.0, y, 0.0, 0.0])
    }
    /// Gira alrededor de un punto. Con `y` hacia abajo, los grados positivos van en sentido horario.
    pub fn rotate(deg: f64, x: f64, y: f64) -> Mat {
        let (s, c) = deg.to_radians().sin_cos();
        Mat::translate(-x, -y).then(Mat([c, s, -s, c, 0.0, 0.0])).then(Mat::translate(x, y))
    }
    pub fn op(self) -> Operation {
        op("cm", &self.0)
    }
}

pub fn num(v: f64) -> Object {
    let r = (v * 1e5).round() / 1e5;
    if r.fract() == 0.0 && r.abs() < 1e9 { Object::Integer(r as i64) } else { Object::Real(r as _) }
}
pub fn op(name: &str, args: &[f64]) -> Operation {
    Operation::new(name, args.iter().map(|v| num(*v)).collect())
}
pub fn color_op(name: &str, c: Rgb) -> Operation {
    op(name, &c.map(|v| v as f64 / 255.0))
}

/// Caja visible y rotación propia de una página del PDF.
#[derive(Clone, Copy, Debug)]
pub struct Geom {
    pub bbox: [f64; 4],
    pub rotate: i64,
    /// Espacio de usuario del PDF → espacio base.
    pub to_base: Mat,
}

fn inherited<'a>(doc: &'a Document, page: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut d = doc.get_dictionary(page).ok()?;
    for _ in 0..64 {
        if let Ok(o) = d.get_deref(key, doc) {
            return Some(o);
        }
        d = d.get_deref(b"Parent", doc).ok()?.as_dict().ok()?;
    }
    None
}

fn floats(doc: &Document, o: &Object) -> Vec<f64> {
    o.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|o| doc.dereference(o).ok().and_then(|(_, o)| o.as_float_f64().ok()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn geom(doc: &Document, page: ObjectId) -> Geom {
    let rect = |k: &[u8]| -> Option<[f64; 4]> {
        let v = floats(doc, inherited(doc, page, k)?);
        (v.len() == 4).then(|| [v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
    };
    let m = rect(b"MediaBox").filter(|m| m[2] > m[0] && m[3] > m[1]).unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let mut b = m;
    if let Some(c) = rect(b"CropBox") {
        let i = [m[0].max(c[0]), m[1].max(c[1]), m[2].min(c[2]), m[3].min(c[3])];
        if i[2] > i[0] && i[3] > i[1] {
            b = i;
        }
    }
    let rotate = inherited(doc, page, b"Rotate").and_then(|o| o.as_float_f64().ok()).unwrap_or(0.0) as i64;
    let rotate = (rotate / 90 * 90).rem_euclid(360);
    let [x0, y0, x1, y1] = b;
    let to_base = Mat(match rotate {
        90 => [0.0, 1.0, 1.0, 0.0, -y0, -x0],
        180 => [-1.0, 0.0, 0.0, 1.0, x1, -y0],
        270 => [0.0, -1.0, -1.0, 0.0, y1, x1],
        _ => [1.0, 0.0, 0.0, -1.0, -x0, y1],
    });
    Geom { bbox: b, rotate, to_base }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ObjKind {
    Text { text: String, font: String, size: f32, angle: f32 },
    Image,
    Path,
    /// Dibujo que el PDF trata como una sola cosa, por ejemplo con transparencia propia.
    Group,
    /// Degradado que llena su recorte.
    Shading,
}

/// Algo que se puede tocar en la página original.
#[derive(Clone, Debug)]
pub struct Obj {
    pub kind: ObjKind,
    /// La parte que se ve, ya recortada.
    pub rect: [f32; 4],
    pub color: Rgb,
    /// Distancia del borde superior a la línea de base (sólo textos).
    pub ascent: f32,
    /// Capa propia del PDF a la que pertenece.
    pub layer: Option<ObjectId>,
    /// Falso si queda fuera de la hoja o de su recorte.
    pub seen: bool,
    /// Dónde empieza cada letra a lo largo del renglón y, al final, dónde termina la última.
    xs: Vec<f32>,
    ops: Vec<usize>,
    /// Estado gráfico con el que se dibuja.
    at: u32,
    clip: Clip,
    /// El recorte le saca un pedazo.
    cut: bool,
    alpha: [f64; 2],
}
impl Obj {
    /// Lugar en la pila: a mayor número, más arriba.
    pub fn z(&self) -> usize {
        self.ops.first().copied().unwrap_or(0)
    }
    /// Si `o` sigue en el mismo renglón, cuánto aire los separa y el tamaño de la letra.
    pub fn leads(&self, o: &Obj) -> Option<(f32, f32)> {
        let (ObjKind::Text { size, angle: a, .. }, ObjKind::Text { angle: b, .. }) = (&self.kind, &o.kind) else { return None };
        let gap = o.rect[0] - self.rect[0] - self.rect[2];
        let level = (self.rect[1] + self.ascent - o.rect[1] - o.ascent).abs() < size * 0.12;
        (a.abs().max(b.abs()) < 0.5 && level && gap > -0.3 * size).then_some((gap, *size))
    }
    pub fn ruler(&self) -> Ruler {
        Ruler::new(&self.xs, if let ObjKind::Text { angle, .. } = self.kind { angle } else { 0.0 })
    }
}

/// Dónde cae cada letra de un renglón, esté derecho o torcido.
#[derive(Clone, Debug, Default)]
pub struct Ruler {
    /// De 0 a 65535 a lo largo del renglón; al final, dónde termina la última.
    ticks: Box<[u16]>,
    angle: f32,
    long: f32,
}
impl Ruler {
    fn new(xs: &[f32], angle: f32) -> Self {
        let (Some(a), Some(b)) = (xs.first(), xs.last()) else { return Self::default() };
        let long = b - a;
        Self { ticks: xs.iter().map(|x| ((x - a) / long.max(0.01) * 65535.0) as u16).collect(), angle, long }
    }
    /// Caja y giro de las letras `from..to`. `was` es la caja que tenía el renglón al medirlo y `r` la que tiene ahora.
    pub fn span(&self, was: [f32; 4], r: [f32; 4], from: usize, to: usize) -> ([f32; 4], f32) {
        if self.long <= 0.0 { return (r, 0.0) }
        let (s, c) = self.angle.to_radians().sin_cos();
        let long = self.long * if was[2] > was[3] { r[2] / was[2] } else { r[3] / was[3].max(0.01) };
        let high = if s.abs() > c.abs() { (r[2] - long * c.abs()) / s.abs() } else { (r[3] - long * s.abs()) / c.abs() };
        let at = |i: usize| self.ticks.get(i).map_or(1.0, |t| *t as f32 / 65535.0);
        let (a, b) = (at(from), at(to));
        let (w, mid) = ((b - a) * long, ((a + b) / 2.0 - 0.5) * long);
        ([r[0] + r[2] / 2.0 + mid * c - w / 2.0, r[1] + r[3] / 2.0 + mid * s - high / 2.0, w, high], self.angle)
    }
}

/// Recorte vigente. `boxy` si es un rectángulo derecho y alcanza con su caja.
#[derive(Clone, Copy, Debug)]
struct Clip {
    rect: [f32; 4],
    boxy: bool,
    any: bool,
}
const WIDE: f32 = 1e7;
impl Clip {
    const NONE: Clip = Clip { rect: [-WIDE, -WIDE, 2.0 * WIDE, 2.0 * WIDE], boxy: true, any: false };
    fn holds(&self, r: [f32; 4]) -> bool {
        const E: f32 = 0.05;
        let c = self.rect;
        r[0] >= c[0] - E && r[1] >= c[1] - E && r[0] + r[2] <= c[0] + c[2] + E && r[1] + r[3] <= c[1] + c[3] + E
    }
}

/// Un paso del estado gráfico. Encadenados hacia atrás dicen todo lo que rige en un punto del flujo.
enum Step {
    /// Abre un nivel (`q`).
    Save,
    Op(u32),
    /// Trazado de un recorte, del primer punto al operador que lo cierra.
    Clip(u32, u32),
    /// Efecto de un operador que hace más de una cosa.
    Made(Operation),
}

struct Show {
    tm: Mat,
    ctm: Mat,
    font: Vec<u8>,
    /// Tf, Tc, Tw, Tz, Tr, Ts
    st: [f64; 6],
    adv: f64,
    fill: Vec<Operation>,
    stroke: Vec<Operation>,
    at: u32,
}

pub struct PageContent {
    ops: Vec<Operation>,
    pub resources: Dictionary,
    pub objects: Vec<Obj>,
    /// Letra que no se ve, como la que deja el reconocimiento de texto sobre un escaneo.
    pub unseen: Vec<Obj>,
    pub geom: Geom,
    shows: HashMap<usize, Show>,
    ctms: HashMap<usize, Mat>,
    fonts: HashMap<Vec<u8>, Arc<Font>>,
    /// `(anterior, paso)`. El 0 es la hoja limpia.
    trail: Vec<(u32, Step)>,
    /// Estado al cerrar cada bloque de texto.
    ends: HashMap<usize, u32>,
}

struct Font {
    name: String,
    two: bool,
    uni: HashMap<u32, String>,
    widths: HashMap<u32, f64>,
    dw: f64,
    asc: f64,
    desc: f64,
    subset: bool,
}

impl Font {
    fn load(doc: &Document, d: &Dictionary) -> Font {
        let name_of = |d: &Dictionary, k: &[u8]| {
            d.get_deref(k, doc).and_then(|o| o.as_name()).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default()
        };
        let two = name_of(d, b"Subtype") == "Type0";
        let desc_font = d
            .get_deref(b"DescendantFonts", doc)
            .and_then(|o| o.as_array())
            .ok()
            .and_then(|a| a.first())
            .and_then(|o| doc.dereference(o).ok())
            .and_then(|(_, o)| o.as_dict().ok());
        let holder = desc_font.unwrap_or(d);
        let descriptor = holder.get_deref(b"FontDescriptor", doc).and_then(|o| o.as_dict()).ok();
        // Las Type3 no tienen `BaseFont`: si dicen cómo se llaman, es en el descriptor.
        let raw = Some(name_of(d, b"BaseFont")).filter(|n| !n.is_empty()).or_else(|| Some(name_of(descriptor?, b"FontName"))).unwrap_or_default();
        let subset = raw.as_bytes().get(6) == Some(&b'+');
        let name = if subset { raw[7..].to_string() } else { raw };
        let mut f = Font { name, two, uni: HashMap::new(), widths: HashMap::new(), dw: 0.0, asc: 0.8, desc: -0.2, subset };
        if let Some(fd) = descriptor {
            let g = |k: &[u8]| fd.get_deref(k, doc).ok().and_then(|o| o.as_float_f64().ok());
            if let Some(a) = g(b"Ascent").filter(|a| (300.0..1300.0).contains(a)) {
                f.asc = a / 1000.0;
            }
            if let Some(a) = g(b"Descent").map(|a| -a.abs()).filter(|a| (-600.0..0.0).contains(a)) {
                f.desc = a / 1000.0;
            }
            f.dw = g(b"MissingWidth").unwrap_or(0.0);
        }
        let enc = d.get_font_encoding(doc).ok();
        if two {
            f.dw = holder.get_deref(b"DW", doc).ok().and_then(|o| o.as_float_f64().ok()).unwrap_or(1000.0);
            if let Ok(w) = holder.get_deref(b"W", doc).and_then(|o| o.as_array()) {
                let w: Vec<&Object> = w.iter().filter_map(|o| doc.dereference(o).ok().map(|x| x.1)).collect();
                let mut i = 0;
                while i + 1 < w.len() {
                    let first = w[i].as_float_f64().unwrap_or(0.0) as u32;
                    if w[i + 1].as_array().is_ok() {
                        for (k, v) in floats(doc, w[i + 1]).into_iter().enumerate() {
                            f.widths.insert(first + k as u32, v);
                        }
                        i += 2;
                    } else {
                        let last = w[i + 1].as_float_f64().unwrap_or(0.0) as u32;
                        let v = w.get(i + 2).and_then(|o| o.as_float_f64().ok()).unwrap_or(f.dw);
                        for c in first..=last.min(first.saturating_add(65535)) {
                            f.widths.insert(c, v);
                        }
                        i += 3;
                    }
                }
            }
            if let Some(e) = &enc {
                // Sólo los códigos con ancho propio, más el rango común de fuentes chicas.
                let codes: HashSet<u32> = f.widths.keys().copied().chain(0..4096).filter(|c| *c <= 0xFFFF).collect();
                for c in codes {
                    if let Ok(s) = e.bytes_to_string(&(c as u16).to_be_bytes()) {
                        if !s.is_empty() && !s.contains(['\u{FFFD}', '\0']) {
                            f.uni.insert(c, s);
                        }
                    }
                }
            }
        } else {
            if let Some(e) = &enc {
                for c in 0..=255u32 {
                    if let Ok(s) = e.bytes_to_string(&[c as u8]) {
                        if !s.is_empty() && !s.contains('\u{FFFD}') {
                            f.uni.insert(c, s);
                        }
                    }
                }
            }
            let first = d.get_deref(b"FirstChar", doc).ok().and_then(|o| o.as_float_f64().ok()).unwrap_or(0.0) as u32;
            // Las Type3 miden en su propia escala.
            let k = d.get_deref(b"FontMatrix", doc).ok().and_then(|o| floats(doc, o).first().copied()).map_or(1.0, |m| m * 1000.0);
            match d.get_deref(b"Widths", doc) {
                Ok(o) => {
                    for (i, w) in floats(doc, o).into_iter().enumerate() {
                        f.widths.insert(first + i as u32, w * k);
                    }
                }
                Err(_) => {
                    // Las 14 fuentes estándar no traen anchos: Liberation mide igual.
                    let face = fonts::face(&fonts::similar(&f.name));
                    for (c, s) in &f.uni {
                        f.widths.insert(*c, fonts::width(&face, 1000.0, s) as f64);
                    }
                }
            }
        }
        f
    }
    fn codes<'a>(&'a self, s: &'a [u8]) -> impl Iterator<Item = u32> + 'a {
        s.chunks(if self.two { 2 } else { 1 }).map(|c| c.iter().fold(0u32, |a, b| a << 8 | *b as u32))
    }
    fn width(&self, c: u32) -> f64 {
        self.widths.get(&c).copied().unwrap_or(self.dw)
    }
    /// Avance de un renglón con el estado `st`, y lo que dice.
    fn read(&self, parts: &[Object], [fs, tc, tw, tz, ..]: [f64; 6]) -> (f64, String, Vec<f64>) {
        let (mut tx, mut text, mut xs) = (0.0, String::new(), vec![]);
        for p in parts {
            if let Ok(v) = p.as_float_f64() {
                if v < -180.0 && !text.is_empty() && !text.ends_with(' ') { text.push(' '); xs.push(tx) }
                tx -= v / 1000.0 * fs * tz;
            } else if let Ok(s) = p.as_str() {
                for c in self.codes(s) {
                    let space = if c == 32 && !self.two { tw } else { 0.0 };
                    let w = (self.width(c) / 1000.0 * fs + tc + space) * tz;
                    if let Some(u) = self.uni.get(&c) {
                        let n = u.chars().count();
                        xs.extend((0..n).map(|k| tx + w * k as f64 / n as f64));
                        text.push_str(u);
                    }
                    tx += w;
                }
            }
        }
        (tx, text, xs)
    }
}

#[derive(Clone)]
struct Gs {
    ctm: Mat,
    fill: Rgb,
    stroke: Rgb,
    fill_ops: Vec<Operation>,
    stroke_ops: Vec<Operation>,
    tint: [bool; 2],
    lw: f64,
    font: Vec<u8>,
    fs: f64,
    tc: f64,
    tw: f64,
    tz: f64,
    tl: f64,
    tr: f64,
    ts: f64,
    at: u32,
    clip: Clip,
    alpha: [f64; 2],
}

fn rgb_of(v: &[f64], tint: bool) -> Option<Rgb> {
    let q = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(match v {
        [g] => [q(if tint { 1.0 - g } else { *g }); 3],
        [r, g, b] => [q(*r), q(*g), q(*b)],
        [c, m, y, k] => [c, m, y].map(|x| q((1.0 - x) * (1.0 - k))),
        _ => return None,
    })
}

const CATEGORIES: [&[u8]; 7] =
    [b"Font", b"XObject", b"ExtGState", b"ColorSpace", b"Shading", b"Pattern", b"Properties"];

fn flat_resources(doc: &Document, o: Option<&Object>) -> Dictionary {
    let mut out = Dictionary::new();
    if let Some(d) = o.and_then(|o| o.as_dict().ok()) {
        for (k, v) in d.iter() {
            let v = doc.dereference(v).map(|x| x.1).unwrap_or(v);
            out.set(k.clone(), v.clone());
        }
    }
    out
}

fn lookup<'a>(doc: &'a Document, res: &'a Dictionary, cat: &[u8], name: &[u8]) -> Option<&'a Object> {
    res.get(cat).ok()?.as_dict().ok()?.get_deref(name, doc).ok()
}

/// Recursos que nombra un operador: categoría y a partir de qué operando.
fn named(op: &str) -> Option<(&'static [u8], usize)> {
    Some(match op {
        "Tf" => (b"Font", 0),
        "Do" => (b"XObject", 0),
        "gs" => (b"ExtGState", 0),
        "cs" | "CS" => (b"ColorSpace", 0),
        "sh" => (b"Shading", 0),
        "scn" | "SCN" => (b"Pattern", 0),
        "BDC" | "DP" => (b"Properties", 1),
        _ => return None,
    })
}

/// La marca de capa de un `BDC /OC /Nombre`, sin resolver.
fn mark<'a>(res: &'a Dictionary, o: &Operation) -> Option<&'a Object> {
    let [Object::Name(tag), Object::Name(n)] = o.operands.as_slice() else { return None };
    (tag == b"OC").then(|| res.get(b"Properties").ok()?.as_dict().ok()?.get(n).ok())?
}

/// Reemplaza los formularios (`Do` de un Form XObject) por su contenido, para poder editarlo.
fn inline_forms(doc: &Document, ops: Vec<Operation>, res: &mut Dictionary, count: &mut usize, depth: usize) -> Vec<Operation> {
    let sensitive = ops.iter().any(|o| {
        o.operator == "gs"
            && o.operands.first().and_then(|n| n.as_name().ok()).and_then(|n| lookup(doc, res, b"ExtGState", n)).and_then(|g| g.as_dict().ok()).is_some_and(|g| {
                let alpha = |k: &[u8]| g.get_deref(k, doc).ok().and_then(|o| o.as_float_f64().ok()).is_some_and(|a| a < 1.0);
                let mixes = g.get_deref(b"BM", doc).is_ok_and(|b| {
                    let first = b.as_array().ok().and_then(|a| a.first()).unwrap_or(b);
                    first.as_name().is_ok_and(|n| n != b"Normal" && n != b"Compatible")
                });
                mixes || alpha(b"ca") || alpha(b"CA") || g.get_deref(b"SMask", doc).is_ok_and(|m| m.as_dict().is_ok())
            })
    });
    let mut out = Vec::with_capacity(ops.len());
    for o in ops {
        let form = (o.operator == "Do" && depth < 6 && *count < 400)
            .then(|| o.operands.first()?.as_name().ok().and_then(|n| lookup(doc, res, b"XObject", n))?.as_stream().ok())
            .flatten()
            .filter(|s| {
                s.dict.get_deref(b"Subtype", doc).and_then(|n| n.as_name()).is_ok_and(|n| n == b"Form")
                    && !(sensitive && s.dict.has(b"Group"))
            })
            .and_then(|s| Content::decode(&s.get_plain_content().ok()?).ok().map(|c| (s.dict.clone(), c.operations)));
        let Some((dict, inner)) = form else {
            out.push(o);
            continue;
        };
        *count += 1;
        let prefix = format!("Fx{count}_");
        let own = dict.get_deref(b"Resources", doc).ok().cloned();
        let has_own = own.is_some();
        let mut fres = if has_own { flat_resources(doc, own.as_ref()) } else { res.clone() };
        let inner = inline_forms(doc, inner, &mut fres, count, depth + 1);
        let rename = |n: &mut Object, cat: &[u8]| {
            if let Object::Name(b) = n {
                if fres.get(cat).and_then(|d| d.as_dict()).is_ok_and(|d| d.has(b)) {
                    *b = [prefix.as_bytes(), b].concat();
                }
            }
        };
        // Un formulario que es una capa sigue siéndolo.
        let layer = dict.get(b"OC").ok().cloned();
        if layer.is_some() {
            out.push(Operation::new("BDC", vec!["OC".into(), Object::Name(format!("{prefix}OC").into_bytes())]));
        }
        out.push(Operation::new("q", vec![]));
        if let Ok(m) = dict.get_deref(b"Matrix", doc) {
            let m = floats(doc, m);
            if m.len() == 6 {
                out.push(op("cm", &m));
            }
        }
        if let Ok(b) = dict.get_deref(b"BBox", doc) {
            let b = floats(doc, b);
            if b.len() == 4 {
                out.extend([op("re", &[b[0], b[1], b[2] - b[0], b[3] - b[1]]), op("W", &[]), op("n", &[])]);
            }
        }
        let mut open = 0i32;
        for mut i in inner {
            match i.operator.as_str() {
                "q" => open += 1,
                "Q" if open == 0 => continue,
                "Q" => open -= 1,
                _ => {}
            }
            if let Some((cat, skip)) = named(&i.operator) {
                i.operands.iter_mut().skip(skip).for_each(|n| rename(n, cat));
            }
            out.push(i);
        }
        (0..=open).for_each(|_| out.push(Operation::new("Q", vec![])));
        if let Some(oc) = layer {
            out.push(Operation::new("EMC", vec![]));
            if !res.has(b"Properties") {
                res.set("Properties", Dictionary::new());
            }
            if let Ok(d) = res.get_mut(b"Properties").and_then(|d| d.as_dict_mut()) {
                d.set(format!("{prefix}OC"), oc);
            }
        }
        for cat in CATEGORIES {
            let Some(src) = fres.get(cat).and_then(|d| d.as_dict()).ok().cloned() else { continue };
            if !res.has(cat) {
                res.set(cat, Dictionary::new());
            }
            if let Ok(dst) = res.get_mut(cat).and_then(|d| d.as_dict_mut()) {
                for (k, v) in src.iter() {
                    dst.set([prefix.as_bytes(), k].concat(), v.clone());
                }
            }
        }
    }
    out
}

pub fn page_id(doc: &Document, index: usize) -> Res<ObjectId> {
    doc.page_iter().nth(index).ok_or_else(|| format!("La página {} no existe", index + 1))
}

/// Texto en construcción: varios `Tj` seguidos que visualmente son un renglón.
struct Run {
    obj: Obj,
    font: Vec<u8>,
    dir: (f64, f64),
    end: (f64, f64),
    size: f64,
}

impl PageContent {
    pub fn load(doc: &Document, index: usize) -> Res<PageContent> {
        let page = page_id(doc, index)?;
        let geom = geom(doc, page);
        let ops = Content::decode(&doc.get_page_content(page)).unread("No pude leer el contenido de la hoja")?.operations;
        let mut resources = flat_resources(doc, inherited(doc, page, b"Resources"));
        let ops = inline_forms(doc, ops, &mut resources, &mut 0, 0);
        let mut pc = PageContent {
            ops,
            resources,
            objects: vec![],
            unseen: vec![],
            geom,
            shows: HashMap::new(),
            ctms: HashMap::new(),
            fonts: HashMap::new(),
            trail: vec![(0, Step::Save)],
            ends: HashMap::new(),
        };
        pc.interpret(doc);
        Ok(pc)
    }

    fn interpret(&mut self, doc: &Document) {
        let base = self.geom.to_base;
        let mut gs = Gs {
            ctm: Mat::ID, fill: [0; 3], stroke: [0; 3], fill_ops: vec![], stroke_ops: vec![], tint: [false; 2],
            lw: 1.0, font: vec![], fs: 0.0, tc: 0.0, tw: 0.0, tz: 1.0, tl: 0.0, tr: 0.0, ts: 0.0,
            at: 0, clip: Clip::NONE, alpha: [1.0; 2],
        };
        let mut stack: Vec<Gs> = vec![];
        let page = {
            let b = self.geom.bbox;
            bounds(&[(b[0], b[1]), (b[2], b[3])].map(|p| base.at(p.0, p.1)), 0.0)
        };
        let mut trail = std::mem::take(&mut self.trail);
        let mut step = |gs: &mut Gs, s: Step| {
            trail.push((gs.at, s));
            gs.at = trail.len() as u32 - 1;
        };
        // Capas marcadas que siguen abiertas.
        let mut marks: Vec<Option<ObjectId>> = vec![];
        let mut fills: Vec<Obj> = vec![];
        let (mut tm, mut lm) = (Mat::ID, Mat::ID);
        let mut run: Option<Run> = None;
        let mut path: Option<(usize, Vec<(f64, f64)>)> = None;
        let (mut cur, mut clip) = ((0.0, 0.0), false);
        let ops = std::mem::take(&mut self.ops);

        for (i, o) in ops.iter().enumerate() {
            let a: Vec<f64> = o.operands.iter().filter_map(|x| x.as_float_f64().ok()).collect();
            let n = |k: usize| a.get(k).copied().unwrap_or(0.0);
            let name = || o.operands.last().and_then(|x| x.as_name().ok());
            let mut point = |x: f64, y: f64| {
                path.get_or_insert_with(|| (i, vec![])).1.push(gs.ctm.then(base).at(x, y));
            };
            let curve = |p: [(f64, f64); 4]| bend(p.map(|p| gs.ctm.then(base).at(p.0, p.1)));
            let layer = marks.iter().rev().flatten().next().copied();
            match o.operator.as_str() {
                "q" => {
                    stack.push(gs.clone());
                    step(&mut gs, Step::Save);
                }
                "Q" => gs = stack.pop().unwrap_or(gs),
                "BMC" => marks.push(None),
                "BDC" => marks.push(mark(&self.resources, o).and_then(|m| layers::owner(doc, m))),
                "EMC" => { marks.pop(); }
                "gs" => {
                    if let Some(g) = name().and_then(|n| lookup(doc, &self.resources, b"ExtGState", n)).and_then(|g| g.as_dict().ok()) {
                        for (k, key) in [b"ca", b"CA"].into_iter().enumerate() {
                            if let Some(a) = g.get_deref(key, doc).ok().and_then(|v| v.as_float_f64().ok()) { gs.alpha[k] = a }
                        }
                    }
                }
                "cm" if a.len() == 6 => gs.ctm = Mat([a[0], a[1], a[2], a[3], a[4], a[5]]).then(gs.ctm),
                "w" => gs.lw = n(0),
                "cs" | "CS" => {
                    let k = (o.operator == "CS") as usize;
                    gs.tint[k] = name().and_then(|n| lookup(doc, &self.resources, b"ColorSpace", n)).and_then(|c| c.as_array().ok()).is_some_and(|c| {
                        c.first().and_then(|n| n.as_name().ok()).is_some_and(|n| n == b"Separation")
                    });
                    let ops = vec![o.clone()];
                    if k == 0 { (gs.fill, gs.fill_ops) = ([0; 3], ops) } else { (gs.stroke, gs.stroke_ops) = ([0; 3], ops) }
                }
                "g" | "rg" | "k" => {
                    gs.fill = rgb_of(&a, false).unwrap_or(gs.fill);
                    gs.fill_ops = vec![o.clone()];
                }
                "G" | "RG" | "K" => {
                    gs.stroke = rgb_of(&a, false).unwrap_or(gs.stroke);
                    gs.stroke_ops = vec![o.clone()];
                }
                "sc" | "scn" => {
                    gs.fill = rgb_of(&a, gs.tint[0]).unwrap_or(gs.fill);
                    gs.fill_ops.truncate(1);
                    gs.fill_ops.push(o.clone());
                }
                "SC" | "SCN" => {
                    gs.stroke = rgb_of(&a, gs.tint[1]).unwrap_or(gs.stroke);
                    gs.stroke_ops.truncate(1);
                    gs.stroke_ops.push(o.clone());
                }
                "m" | "l" => { point(n(0), n(1)); cur = (n(0), n(1)) }
                "c" | "v" | "y" => {
                    let (a, b) = ((n(0), n(1)), (n(2), n(3)));
                    let (p, q, end) = match o.operator.as_str() {
                        "c" => (a, b, (n(4), n(5))),
                        "v" => (cur, a, b),
                        _ => (a, b, b),
                    };
                    path.get_or_insert_with(|| (i, vec![])).1.extend(curve([cur, p, q, end]));
                    cur = end;
                }
                "re" => {
                    let (x, y, w, h) = (n(0), n(1), n(2), n(3));
                    point(x, y); point(x + w, y); point(x + w, y + h); point(x, y + h);
                    cur = (x, y);
                }
                "h" => point(cur.0, cur.1),
                "W" | "W*" => clip = true,
                "n" | "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                    if let Some((start, pts)) = path.take() {
                        if clip {
                            let m = gs.ctm.then(base).0;
                            let shapes = ops[start..=i].iter().filter(|o| matches!(o.operator.as_str(), "re" | "m" | "l" | "c" | "v" | "y"));
                            let straight = (m[1].abs() + m[2].abs()).min(m[0].abs() + m[3].abs()) < 1e-6;
                            gs.clip.boxy &= straight && shapes.map(|o| o.operator.as_str()).eq(["re"]);
                            gs.clip.rect = common(gs.clip.rect, bounds(&pts, 0.0));
                            gs.clip.any = true;
                            step(&mut gs, Step::Clip(start as u32, i as u32));
                        } else if o.operator != "n" {
                            let strokes = !matches!(o.operator.as_str(), "f" | "F" | "f*");
                            let pad = if strokes { (gs.lw * gs.ctm.0[0].hypot(gs.ctm.0[1]) / 2.0).max(0.3) } else { 0.0 };
                            let color = if o.operator.eq_ignore_ascii_case("s") { gs.stroke } else { gs.fill };
                            self.ctms.insert(start, gs.ctm);
                            self.objects.push(made(ObjKind::Path, bounds(&pts, pad), color, (start..=i).collect(), &gs, layer, page));
                        }
                    }
                    clip = false;
                }
                // Llena todo lo que deja ver el recorte.
                "sh" => {
                    self.ctms.insert(i, gs.ctm);
                    fills.push(made(ObjKind::Shading, common(gs.clip.rect, page), [128; 3], vec![i], &gs, layer, page));
                }
                "Do" | "BI" => {
                    let image = o.operator == "BI" || name().and_then(|n| lookup(doc, &self.resources, b"XObject", n)).is_some();
                    if image {
                        let m = gs.ctm.then(base);
                        let form = name()
                            .and_then(|n| lookup(doc, &self.resources, b"XObject", n))
                            .and_then(|x| x.as_stream().ok())
                            .filter(|_| o.operator == "Do")
                            .filter(|s| s.dict.get_deref(b"Subtype", doc).and_then(|n| n.as_name()).is_ok_and(|n| n == b"Form"));
                        let (m, b) = match form {
                            Some(s) => {
                                let f = |k: &[u8]| s.dict.get_deref(k, doc).map(|o| floats(doc, o)).unwrap_or_default();
                                let (fm, bb) = (f(b"Matrix"), f(b"BBox"));
                                let m = if fm.len() == 6 { Mat([fm[0], fm[1], fm[2], fm[3], fm[4], fm[5]]).then(m) } else { m };
                                (m, if bb.len() == 4 { [bb[0], bb[1], bb[2], bb[3]] } else { [0.0; 4] })
                            }
                            None => (m, [0.0, 0.0, 1.0, 1.0]),
                        };
                        let pts = [(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])].map(|p| m.at(p.0, p.1));
                        let own = name().filter(|_| o.operator == "Do").and_then(|n| lookup(doc, &self.resources, b"XObject", n)).and_then(|x| x.as_stream().ok());
                        let layer = own.and_then(|s| layers::owner(doc, s.dict.get(b"OC").ok()?)).or(layer);
                        let kind = if form.is_some() { ObjKind::Group } else { ObjKind::Image };
                        self.ctms.insert(i, gs.ctm);
                        self.objects.push(made(kind, bounds(&pts, 0.0), [128; 3], vec![i], &gs, layer, page));
                    }
                }
                "BT" => (tm, lm) = (Mat::ID, Mat::ID),
                "ET" => { self.ends.insert(i, gs.at); }
                "Tc" => gs.tc = n(0),
                "Tw" => gs.tw = n(0),
                "Tz" => gs.tz = n(0) / 100.0,
                "TL" => gs.tl = n(0),
                "Tr" => gs.tr = n(0),
                "Ts" => gs.ts = n(0),
                "Tf" => {
                    gs.font = o.operands.first().and_then(|x| x.as_name().ok()).unwrap_or_default().to_vec();
                    gs.fs = n(0);
                    if !self.fonts.contains_key(&gs.font) {
                        let f = lookup(doc, &self.resources, b"Font", &gs.font)
                            .and_then(|d| d.as_dict().ok())
                            .map(|d| Font::load(doc, d))
                            .unwrap_or_else(|| Font::load(doc, &Dictionary::new()));
                        self.fonts.insert(gs.font.clone(), Arc::new(f));
                    }
                }
                "Td" | "TD" => {
                    if o.operator == "TD" {
                        gs.tl = -n(1);
                        step(&mut gs, Step::Made(op("TL", &[-n(1)])));
                    }
                    lm = Mat::translate(n(0), n(1)).then(lm);
                    tm = lm;
                }
                "Tm" if a.len() == 6 => { lm = Mat([a[0], a[1], a[2], a[3], a[4], a[5]]); tm = lm }
                "T*" => { lm = Mat::translate(0.0, -gs.tl).then(lm); tm = lm }
                "Tj" | "TJ" | "'" | "\"" => {
                    if o.operator == "\"" {
                        (gs.tw, gs.tc) = (n(0), n(1));
                        step(&mut gs, Step::Made(op("Tw", &[n(0)])));
                        step(&mut gs, Step::Made(op("Tc", &[n(1)])));
                    }
                    if matches!(o.operator.as_str(), "'" | "\"") {
                        lm = Mat::translate(0.0, -gs.tl).then(lm);
                        tm = lm;
                    }
                    let Some(font) = self.fonts.get(&gs.font).cloned() else { continue };
                    let single;
                    let parts: &[Object] = match o.operands.last() {
                        Some(Object::Array(v)) => v,
                        Some(s) => { single = [s.clone()]; &single }
                        None => continue,
                    };
                    let st = [gs.fs, gs.tc, gs.tw, gs.tz, gs.tr, gs.ts];
                    let (tx, text, xs) = font.read(parts, st);
                    self.shows.insert(i, Show {
                        tm, ctm: gs.ctm, font: gs.font.clone(), st, adv: tx,
                        fill: gs.fill_ops.clone(), stroke: gs.stroke_ops.clone(), at: gs.at,
                    });
                    let m = tm.then(gs.ctm).then(base);
                    let (o0, o1) = (m.at(0.0, gs.ts), m.at(tx, gs.ts));
                    let (lo, hi) = (gs.ts + font.desc * gs.fs, gs.ts + font.asc * gs.fs);
                    let pts = [m.at(0.0, lo), m.at(tx, lo), m.at(tx, hi), m.at(0.0, hi)];
                    let size = m.0[2].hypot(m.0[3]) * gs.fs.abs();
                    let len = m.0[0].hypot(m.0[1]).max(1e-9);
                    let dir = (m.0[0] / len, m.0[1] / len);
                    let angle = dir.1.atan2(dir.0).to_degrees() as f32;
                    let along = |p: (f64, f64)| (p.0 * dir.0 + p.1 * dir.1) as f32;
                    let mut xs: Vec<f32> = xs.into_iter().chain([tx]).map(|x| along(m.at(x, gs.ts))).collect();
                    tm = Mat::translate(tx, 0.0).then(tm);
                    // Texto invisible (capa OCR) o vacío: no se ofrece para editar.
                    if gs.tr == 3.0 || size < 0.5 || (text.trim().is_empty() && !font.uni.is_empty()) {
                        if gs.tr == 3.0 && size >= 0.5 && !text.trim().is_empty() {
                            let kind = ObjKind::Text { text, font: font.name.clone(), size: size as f32, angle };
                            let b = bounds(&pts, 0.0);
                            self.unseen.push(Obj { rect: b, ascent: (font.asc * size) as f32, xs, ..made(kind, b, [0; 3], vec![i], &gs, layer, page) });
                            continue;
                        }
                        if let Some(r) = run.as_mut().filter(|r| self.kin(&r.font, &gs.font) && !text.is_empty()) {
                            let d = (o0.0 - r.end.0, o0.1 - r.end.1);
                            if gs.tr != 3.0 && (d.0 * dir.1 - d.1 * dir.0).abs() < size * 0.2 && (d.0 * dir.0 + d.1 * dir.1).abs() < size && !r.obj_text().ends_with(' ') {
                                r.obj_text().push(' ');
                                r.obj.xs.push(along(o1));
                                r.obj.ops.push(i);
                                r.end = o1;
                            }
                        }
                        continue;
                    }
                    let color = if gs.tr == 1.0 { gs.stroke } else { gs.fill };
                    let b = bounds(&pts, 0.0);
                    if let Some(r) = &mut run {
                        let d = (o0.0 - r.end.0, o0.1 - r.end.1);
                        let along = d.0 * dir.0 + d.1 * dir.1;
                        let across = (d.0 * dir.1 - d.1 * dir.0).abs();
                        let same = self.kin(&r.font, &gs.font) && r.obj.color == color && r.obj.layer == layer && (r.size - size).abs() < 0.05
                            && (r.dir.0 - dir.0).abs() + (r.dir.1 - dir.1).abs() < 0.01;
                        if same && across < size * 0.1 && (-0.4 * size..0.9 * size).contains(&along) {
                            // El espacio que falta ocupa el hueco: empieza donde terminaba el anterior.
                            if along > size * 0.16 && !r.obj_text().ends_with(' ') && !text.starts_with(' ') { r.obj_text().push(' ') } else { r.obj.xs.pop(); }
                            r.obj_text().push_str(&text);
                            r.obj.xs.append(&mut xs);
                            r.obj.ops.push(i);
                            r.obj.rect = union(r.obj.rect, b);
                            r.end = o1;
                            continue;
                        }
                        self.objects.extend(run.take().map(|r| r.obj));
                    }
                    let kind = ObjKind::Text { text, font: font.name.clone(), size: size as f32, angle };
                    let obj = Obj { rect: b, ascent: (font.asc * size) as f32, xs, ..made(kind, b, color, vec![i], &gs, layer, page) };
                    run = Some(Run { obj, font: gs.font.clone(), dir, end: o1, size });
                }
                _ => {}
            }
            if STATE.contains(&o.operator.as_str()) { step(&mut gs, Step::Op(i as u32)) }
        }
        self.objects.extend(run.map(|r| r.obj));
        // Al final: así los números de los demás objetos no dependen de cuántos degradados haya.
        self.objects.extend(fills);
        self.trail = trail;
        self.ops = ops;
    }

    /// ¿Son la misma letra? Muchos programas parten una fuente en varias: «Cuaderno» usa dos.
    fn kin(&self, a: &[u8], b: &[u8]) -> bool {
        let name = |k| self.fonts.get(k).map(|f| f.name.as_str()).filter(|n| !n.is_empty());
        a == b || name(a).is_some() && name(a) == name(b)
    }

    /// Lo que se puede escribir con una fuente: cada letra y su código.
    fn letters(&self, res: &[u8]) -> BTreeMap<&str, u32> {
        let mut rev = BTreeMap::new();
        let Some(font) = self.fonts.get(res) else { return rev };
        if !font.subset && !font.two {
            rev.extend(font.uni.iter().filter(|(c, _)| font.widths.get(c).is_some_and(|w| *w > 0.0)).map(|(c, u)| (u.as_str(), *c)));
        }
        // En una fuente recortada sólo es seguro lo que ya aparece dibujado en la página.
        for (i, _) in self.shows.iter().filter(|(_, s)| s.font == res) {
            let mut add = |b: &[u8]| rev.extend(font.codes(b).filter_map(|c| Some((font.uni.get(&c)?.as_str(), c))));
            match self.ops[*i].operands.last() {
                Some(Object::Array(v)) => v.iter().filter_map(|o| o.as_str().ok()).for_each(&mut add),
                Some(o) => o.as_str().into_iter().for_each(&mut add),
                None => {}
            }
        }
        rev
    }

    /// Codifica `text` con la fuente original y sus hermanas, si todos los caracteres existen en ellas.
    fn encode(&self, res: &[u8], text: &str) -> Option<Vec<(Vec<u8>, Vec<Object>)>> {
        let mut kin: Vec<&Vec<u8>> = self.fonts.keys().filter(|k| self.kin(k, res)).collect();
        kin.sort_by_key(|k| (k.as_slice() != res, *k));
        let known: Vec<_> = kin.into_iter().map(|k| (k, self.letters(k), self.fonts[k].two)).collect();
        known.first()?;
        let mut out: Vec<(Vec<u8>, Vec<Object>)> = vec![];
        let (mut at, mut buf) = (0, vec![]);
        for ch in text.chars() {
            let mut b = [0; 4];
            let ch: &str = ch.encode_utf8(&mut b);
            // La que se viene usando va primero: así no se cambia de fuente de gusto.
            let found = std::iter::once(at).chain(0..known.len()).find_map(|k| Some((k, *known.get(k)?.1.get(ch)?)));
            let Some((k, c)) = found else {
                if ch != " " { return None }
                let gap = [Object::string_literal(std::mem::take(&mut buf)), num(-270.0)];
                match out.last_mut() { Some(l) => l.1.extend(gap), None => out.push((known[at].0.clone(), gap.into())) }
                continue;
            };
            if k != at || out.is_empty() {
                if let Some(l) = out.last_mut() { l.1.push(Object::string_literal(std::mem::take(&mut buf))) }
                at = k;
                out.push((known[k].0.clone(), vec![]));
            }
            if known[k].2 { buf.extend((c as u16).to_be_bytes()) } else { buf.push(c as u8) }
        }
        match out.last_mut() {
            Some(l) => l.1.push(Object::string_literal(buf)),
            None => out.push((res.to_vec(), vec![Object::string_literal(buf)])),
        }
        Some(out)
    }

    /// ¿Se puede escribir esto con la fuente original del objeto?
    pub fn can_encode(&self, obj: usize, text: &str) -> bool {
        let show = self.objects.get(obj).and_then(|o| self.shows.get(o.ops.first()?));
        show.is_some_and(|s| self.encode(&s.font, text).is_some())
    }

    /// Operaciones que rearman el estado gráfico de un punto del flujo, sin lo que quedó pisado.
    /// Con `levels` respeta los `q` abiertos; si no, lo deja en un solo nivel.
    fn replay(&self, at: u32, levels: bool) -> Vec<Operation> {
        let mut chain: Vec<Vec<Operation>> = vec![];
        let mut seen: HashSet<Vec<u8>> = HashSet::new();
        // Color de relleno y de trazo: 0 falta, 1 está pero le falta su espacio de color, 2 completo.
        let mut color = [0u8; 2];
        let mut k = at;
        while k != 0 {
            let (prev, step) = &self.trail[k as usize];
            k = *prev;
            let o = match step {
                Step::Save => {
                    if levels {
                        chain.push(vec![op("q", &[])]);
                        seen.clear();
                        color = [0; 2];
                    }
                    continue;
                }
                Step::Clip(a, b) => {
                    let mut v = self.ops[*a as usize..*b as usize].to_vec();
                    v.push(op("n", &[]));
                    chain.push(v);
                    continue;
                }
                Step::Op(i) => &self.ops[*i as usize],
                Step::Made(o) => o,
            };
            let name = o.operator.as_str();
            let keep = match name {
                "cm" => true,
                "g" | "rg" | "k" | "cs" | "sc" | "scn" | "G" | "RG" | "K" | "CS" | "SC" | "SCN" => {
                    let c = &mut color[name.starts_with(|c: char| c.is_uppercase()) as usize];
                    let old = *c;
                    *c = if name.to_ascii_lowercase().starts_with("sc") { old.max(1) } else { 2 };
                    *c > old
                }
                "gs" => seen.insert([b"gs ", o.operands.first().and_then(|n| n.as_name().ok()).unwrap_or_default()].concat()),
                _ => seen.insert(name.into()),
            };
            if keep { chain.push(vec![o.clone()]) }
        }
        chain.into_iter().rev().flatten().collect()
    }

    /// Caja de un objeto en su lugar de origen, contando el texto nuevo si lo tiene.
    pub fn natural(&self, e: &ObjEdit) -> [f32; 4] {
        let Some(o) = self.objects.get(e.obj) else { return [0.0; 4] };
        let (Some(t), Some(s)) = (&e.text, o.ops.first().and_then(|i| self.shows.get(i))) else { return o.rect };
        let (Some(font), Some(parts)) = (self.fonts.get(&s.font), self.encode(&s.font, t)) else { return o.rect };
        let tx: f64 = parts.iter().filter_map(|(k, v)| Some(self.fonts.get(k)?.read(v, s.st).0)).sum();
        let m = s.tm.then(s.ctm).then(self.geom.to_base);
        let (lo, hi) = (s.st[5] + font.desc * s.st[0], s.st[5] + font.asc * s.st[0]);
        bounds(&[m.at(0.0, lo), m.at(tx, lo), m.at(tx, hi), m.at(0.0, hi)], 0.0)
    }

    /// De qué lado se apoya un renglón: 0 la izquierda, 0,5 el centro y 1 la derecha. Lo dicen los que comparten su borde.
    pub fn side(&self, obj: usize) -> f32 {
        let Some(Obj { kind: ObjKind::Text { angle, size, .. }, rect, .. }) = self.objects.get(obj) else { return 0.0 };
        // Con algo pegado antes o después en la misma línea, crece hacia adelante.
        let me = &self.objects[obj];
        let joined = |o: &Obj| [(o, me), (me, o)].iter().any(|(a, b)| a.rect[0] < b.rect[0] && a.leads(b).is_some_and(|(gap, size)| gap < size * 0.5));
        if angle.abs() > 0.5 || self.objects.iter().enumerate().any(|(i, o)| i != obj && joined(o)) { return 0.0 }
        let at = |r: &[f32; 4], a: f32| r[0] + r[2] * a;
        let others = self.objects.iter().enumerate().filter(|(i, o)| *i != obj && matches!(o.kind, ObjKind::Text { .. })).map(|(_, o)| o.rect);
        let [x0, y0, x1, y1] = self.geom.bbox;
        let page = [0.0, 0.0, if self.geom.rotate % 180 == 0 { x1 - x0 } else { y1 - y0 } as f32, 0.0];
        let votes = |a: f32| others.clone().chain((a == 0.5).then_some(page)).filter(|r| (at(r, a) - at(rect, a)).abs() < (size * 0.06).clamp(0.3, 1.2)).count();
        // Ante la duda, la izquierda: un párrafo justificado coincide en todo.
        [0.5, 1.0].into_iter().fold((0.0, votes(0.0)), |best, a| { let n = votes(a); if n > best.1 { (a, n) } else { best } }).0
    }

    /// Lo que sigue pegado en la misma línea: si este renglón cambia de largo, hay que correrlo.
    pub fn tail(&self, obj: usize) -> Vec<usize> {
        let (mut out, mut at) = (vec![], obj);
        while let Some(from) = self.objects.get(at) {
            let next = self.objects.iter().enumerate().filter(|(i, o)| *i != at && o.rect[0] > from.rect[0])
                .filter_map(|(i, o)| from.leads(o).filter(|(gap, size)| *gap < size * 0.5).map(|g| (i, g.0))).min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((i, _)) = next else { break };
            out.push(i);
            at = i;
        }
        out
    }
    /// Dónde cae cada letra de un renglón, contando el texto nuevo si lo tiene.
    pub fn ruler(&self, e: &ObjEdit) -> Ruler {
        let Some(o) = self.objects.get(e.obj) else { return Ruler::default() };
        let new = || {
            let s = self.shows.get(o.ops.first()?)?;
            let m = s.tm.then(s.ctm).then(self.geom.to_base);
            let k = m.0[0].hypot(m.0[1]);
            let (mut x, mut out) = (0.0, vec![]);
            for (key, v) in self.encode(&s.font, e.text.as_ref()?)? {
                let (w, _, xs) = self.fonts.get(&key)?.read(&v, s.st);
                out.extend(xs.into_iter().map(|a| ((x + a) * k) as f32));
                x += w;
            }
            out.push((x * k) as f32);
            Some(Ruler::new(&out, o.ruler().angle))
        };
        new().unwrap_or_else(|| o.ruler())
    }

    /// El mismo renglón con otro texto. El lado donde se apoya queda en su lugar, aunque esté girado.
    pub fn reworded(&self, e: &ObjEdit, text: &str) -> ObjEdit {
        let new = ObjEdit { text: Some(text.into()), ..e.clone() };
        let less = (self.natural(e)[2] - self.natural(&new)[2]) * e.s.0;
        let (k, (s, c)) = ((self.side(e.obj) - 0.5) * less, e.angle.to_radians().sin_cos());
        ObjEdit { d: (e.d.0 + less / 2.0 + k * c, e.d.1 + k * s), ..new }
    }

    /// Cambio de lugar, tamaño y giro de un objeto, en el espacio de usuario de la página.
    fn shift(&self, e: &ObjEdit) -> Mat {
        let from = self.natural(e);
        let (x, y) = (from[0] as f64, from[1] as f64);
        let r = e.apply(from).map(|v| v as f64);
        let m = Mat::translate(-x, -y).then(Mat::scale(e.s.0 as f64, e.s.1 as f64)).then(Mat::translate(r[0], r[1]));
        let m = if e.angle == 0.0 { m } else { m.then(Mat::rotate(e.angle as f64, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)) };
        let b = self.geom.to_base;
        b.then(m).then(b.inv())
    }

    /// Opacidad, fusión y color pedidos. Los estados nuevos quedan anotados en `own`.
    fn paint(&self, o: &Obj, e: &ObjEdit, own: &mut Dictionary) -> Vec<Operation> {
        let mut out = vec![];
        if e.opacity < 0.999 || e.blend != Blend::Normal {
            let [f, s] = o.alpha.map(|a| a * e.opacity as f64);
            let name = format!("PcE{}_{}_{:?}", (f * 1000.0) as u32, (s * 1000.0) as u32, e.blend);
            let mut d = lopdf::dictionary! { "Type" => "ExtGState", "ca" => num(f), "CA" => num(s) };
            if e.blend != Blend::Normal { d.set("BM", Object::Name(format!("{:?}", e.blend).into_bytes())) }
            own.set(name.clone(), d);
            out.push(Operation::new("gs", vec![Object::Name(name.into_bytes())]));
        }
        if let Some(c) = e.color { out.extend([color_op("rg", c), color_op("RG", c)]) }
        out
    }

    /// Un renglón, con su texto original o el nuevo.
    fn write(&self, i: usize, e: &ObjEdit) -> Res<Vec<Operation>> {
        let s = &self.shows[&i];
        let shown = match &e.text {
            Some(t) => self.encode(&s.font, t).ok_or("Falta un carácter en la fuente original")?,
            None => vec![(s.font.clone(), match self.ops[i].operands.last() {
                Some(Object::Array(v)) => v.clone(),
                Some(s) => vec![s.clone()],
                None => vec![],
            })],
        };
        let mut out = vec![op("BT", &[]), op("Tc", &[s.st[1]]), op("Tw", &[s.st[2]]), op("Tz", &[s.st[3] * 100.0]), op("Tr", &[s.st[4]]), op("Ts", &[s.st[5]]), op("Tm", &s.tm.0)];
        for (font, parts) in shown {
            out.push(Operation::new("Tf", vec![Object::Name(font), num(s.st[0])]));
            out.push(Operation::new("TJ", vec![Object::Array(parts)]));
        }
        out.push(op("ET", &[]));
        Ok(out)
    }

    /// Dibuja un objeto partiendo de la hoja limpia: lleva consigo su recorte, sus colores y su estado.
    fn draw(&self, o: &Obj, e: &ObjEdit, own: &mut Dictionary) -> Res<Vec<Operation>> {
        let mut out = vec![op("q", &[])];
        if e.moved() { out.push(self.shift(e).op()) }
        let lines: Vec<usize> = o.ops.iter().copied().filter(|i| self.shows.contains_key(i)).collect();
        if lines.is_empty() {
            out.extend(self.replay(o.at, false));
            out.extend(self.paint(o, e, own));
            out.extend(o.ops.iter().map(|i| self.ops[*i].clone()));
        }
        // Un texto nuevo va entero en el primer renglón, y el recorte del viejo ya no lo corta.
        let free = |o: &Operation| e.text.is_some() && matches!(o.operator.as_str(), "W" | "W*");
        for i in lines.into_iter().take(if e.text.is_some() { 1 } else { usize::MAX }) {
            out.push(op("q", &[]));
            out.extend(self.replay(self.shows[&i].at, false).into_iter().filter(|o| !free(o)));
            out.extend(self.paint(o, e, own));
            out.extend(self.write(i, e)?);
            out.push(op("Q", &[]));
        }
        out.push(op("Q", &[]));
        Ok(out)
    }

    /// Un objeto suelto, en el espacio de usuario de la página, y sólo los recursos que usa.
    pub fn alone(&self, e: &ObjEdit) -> Res<(Vec<Operation>, Dictionary)> {
        let o = self.objects.get(e.obj).ok_or("Ese objeto ya no está en el PDF")?;
        let still = ObjEdit { d: (0.0, 0.0), s: (1.0, 1.0), angle: 0.0, opacity: 1.0, blend: Blend::Normal, ..e.clone() };
        let ops = self.draw(o, &still, &mut Dictionary::new())?;
        let mut res = Dictionary::new();
        for o in &ops {
            let Some((cat, skip)) = named(&o.operator) else { continue };
            for n in o.operands.iter().skip(skip).filter_map(|n| n.as_name().ok()) {
                let Some(v) = self.resources.get(cat).ok().and_then(|d| d.as_dict().ok()?.get(n).ok()) else { continue };
                if !res.has(cat) { res.set(cat, Dictionary::new()) }
                if let Ok(d) = res.get_mut(cat).and_then(|d| d.as_dict_mut()) { d.set(n, v.clone()) }
            }
        }
        Ok((ops, res))
    }

    /// ¿Hay que sacarlo de su recorte? Si no, al moverlo o alargarlo se perdería lo que sale de él.
    fn trapped(&self, o: &Obj, e: &ObjEdit) -> bool {
        if !o.clip.any || !(e.moved() || e.text.is_some()) { return false }
        let [x, y, w, h] = e.apply(self.natural(e));
        let (s, c) = e.angle.to_radians().sin_cos();
        let (tw, th) = (w.abs() * c.abs() + h.abs() * s.abs(), w.abs() * s.abs() + h.abs() * c.abs());
        o.cut || !o.clip.boxy || !o.clip.holds([x + (w - tw) / 2.0, y + (h - th) / 2.0, tw, th])
    }

    /// Flujo de contenido con las ediciones aplicadas, y los recursos que necesita.
    /// Con `state`, lo que está en una capa apagada se saca de verdad.
    pub fn rewrite(&self, edits: &[ObjEdit], state: Option<&layers::State>) -> Res<(Vec<u8>, Dictionary)> {
        let mut plan: HashMap<usize, (usize, &ObjEdit)> = HashMap::new();
        for e in edits.iter().filter(|e| !e.is_noop()) {
            if let Some(o) = self.objects.get(e.obj) {
                plan.extend(o.ops.iter().map(|i| (*i, (e.obj, e))));
            }
        }
        let wrap = plan.values().any(|(id, e)| !e.gone() && self.trapped(&self.objects[*id], e));
        let mut own = Dictionary::new();
        let mut out = Vec::with_capacity(self.ops.len() + 64);
        if wrap { out.push(op("q", &[])) }
        // Sale de todos los niveles abiertos, dibuja, y vuelve a entrar con el mismo estado.
        let detour = |at: u32, body: Vec<Operation>, out: &mut Vec<Operation>| {
            let back = self.replay(at, true);
            let open = back.iter().filter(|o| o.operator == "q").count() + 1;
            out.extend(std::iter::repeat_n(op("Q", &[]), open));
            out.extend(body);
            out.push(op("q", &[]));
            out.extend(back);
        };
        let hole = |s: &Show, o: &Operation, out: &mut Vec<Operation>| {
            // En lugar del texto queda sólo su avance, así lo que sigue no se mueve.
            if o.operator == "\"" && o.operands.len() == 3 {
                out.push(Operation::new("Tw", vec![o.operands[0].clone()]));
                out.push(Operation::new("Tc", vec![o.operands[1].clone()]));
            }
            if matches!(o.operator.as_str(), "'" | "\"") { out.push(op("T*", &[])) }
            let unit = s.st[0] * s.st[3];
            if unit.abs() > 1e-9 {
                out.push(Operation::new("TJ", vec![Object::Array(vec![num(-s.adv / unit * 1000.0)])]));
            }
        };
        // Lo que se dibuja recién al cerrar el bloque de texto: en el lugar, y saliendo del recorte.
        let (mut after, mut far): (Vec<Operation>, Vec<Operation>) = (vec![], vec![]);
        let mut marks: Vec<bool> = vec![];
        let mut depth = 0usize;
        let mut i = 0;
        while i < self.ops.len() {
            let o = &self.ops[i];
            let name = o.operator.as_str();
            match name {
                "BMC" => marks.push(true),
                "BDC" => marks.push(state.is_none_or(|s| mark(&self.resources, o).is_none_or(|m| s.shows(m)))),
                "EMC" => { marks.pop(); }
                "q" => depth += 1,
                // Un cierre de más se llevaría puesto el nivel propio.
                "Q" if depth == 0 && wrap => { i += 1; continue }
                "Q" => depth = depth.saturating_sub(1),
                _ => {}
            }
            if let Some(s) = state.filter(|_| marks.contains(&false) || name == "Do") {
                let off = marks.contains(&false) || o.operands.first().and_then(|n| {
                    let x = lookup(s.doc, &self.resources, b"XObject", n.as_name().ok()?)?.as_stream().ok()?;
                    x.dict.get(b"OC").ok()
                }).is_some_and(|oc| !s.shows(oc));
                if off {
                    let drop = match name {
                        "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => { out.push(op("n", &[])); true }
                        "Do" | "BI" | "sh" => true,
                        "Tj" | "TJ" | "'" | "\"" => { if let Some(s) = self.shows.get(&i) { hole(s, o, &mut out) } true }
                        _ => false,
                    };
                    if drop { i += 1; continue }
                }
            }
            let Some((id, e)) = plan.get(&i) else {
                out.push(o.clone());
                if name == "ET" {
                    out.append(&mut after);
                    if !far.is_empty() { detour(self.ends[&i], std::mem::take(&mut far), &mut out) }
                }
                i += 1;
                continue;
            };
            let obj = &self.objects[*id];
            let far_away = self.trapped(obj, e);
            if let Some(s) = self.shows.get(&i) {
                hole(s, o, &mut out);
                let first = obj.ops.first() == Some(&i);
                if !e.gone() && far_away {
                    if first { far.extend(self.draw(obj, e, &mut own)?) }
                } else if !e.gone() && (e.text.is_none() || first) {
                    after.push(op("q", &[]));
                    if e.moved() { after.push(s.ctm.then(self.shift(e)).then(s.ctm.inv()).op()) }
                    after.extend(s.fill.iter().chain(&s.stroke).cloned());
                    after.extend(self.paint(obj, e, &mut own));
                    after.extend(self.write(i, e)?);
                    after.push(op("Q", &[]));
                }
                i += 1;
            } else {
                let end = *obj.ops.last().unwrap();
                if !e.gone() && far_away {
                    let body = self.draw(obj, e, &mut own)?;
                    detour(obj.at, body, &mut out);
                } else if !e.gone() {
                    let m = self.ctms[&i];
                    out.push(op("q", &[]));
                    if e.moved() { out.push(m.then(self.shift(e)).then(m.inv()).op()) }
                    out.extend(self.paint(obj, e, &mut own));
                    out.extend(self.ops[i..=end].iter().cloned());
                    out.push(op("Q", &[]));
                }
                i = end + 1;
            }
        }
        out.append(&mut after);
        if wrap { out.extend(std::iter::repeat_n(op("Q", &[]), depth + 1)) }
        let mut res = self.resources.clone();
        if !own.is_empty() {
            let mut d = res.get(b"ExtGState").ok().and_then(|d| d.as_dict().ok()).cloned().unwrap_or_default();
            d.extend(&own);
            res.set("ExtGState", d);
        }
        Ok((Content { operations: out }.encode().msg("No pude escribir el contenido")?, res))
    }

    /// Texto de la página, en orden de lectura aproximado.
    pub fn text(&self) -> String {
        let mut v: Vec<(&[f32; 4], &str)> = self
            .objects
            .iter()
            .filter_map(|o| match &o.kind {
                ObjKind::Text { text, .. } => Some((&o.rect, text.as_str())),
                _ => None,
            })
            .collect();
        v.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
        let mut lines: Vec<Vec<(&[f32; 4], &str)>> = vec![];
        for t in v {
            match lines.last_mut() {
                Some(l) if (l[0].0[1] - t.0[1]).abs() < l[0].0[3] * 0.5 => l.push(t),
                _ => lines.push(vec![t]),
            }
        }
        let mut out = String::new();
        let mut bottom = f32::MAX;
        for mut l in lines {
            l.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
            if l[0].0[1] - bottom > l[0].0[3] * 0.8 { out.push('\n') }
            bottom = l[0].0[1] + l[0].0[3];
            let mut x = f32::NEG_INFINITY;
            for (r, t) in l {
                if x > f32::NEG_INFINITY && !out.ends_with(' ') && r[0] - x > r[3] * 0.1 { out.push(' ') }
                out.push_str(t);
                x = r[0] + r[2];
            }
            out.push('\n');
        }
        out
    }
}

impl Run {
    fn obj_text(&mut self) -> &mut String {
        match &mut self.obj.kind {
            ObjKind::Text { text, .. } => text,
            _ => unreachable!("un Run siempre es texto"),
        }
    }
}

/// Operadores que cambian el estado gráfico y nada más.
const STATE: [&str; 28] = [
    "cm", "w", "J", "j", "M", "d", "ri", "i", "gs", "cs", "CS", "sc", "scn", "SC", "SCN", "g", "rg", "k", "G", "RG", "K", "Tf", "Tc", "Tw", "Tz", "TL", "Tr", "Ts",
];

fn made(kind: ObjKind, full: [f32; 4], color: Rgb, ops: Vec<usize>, gs: &Gs, layer: Option<ObjectId>, page: [f32; 4]) -> Obj {
    let r = common(full, gs.clip.rect);
    let on = common(r, page);
    let seen = r[2] >= 0.0 && r[3] >= 0.0 && on[2] >= 0.0 && on[3] >= 0.0;
    // Lo que no se ve conserva su caja entera, para no dejar una medida imposible.
    let rect = if r[2] > 0.0 && r[3] > 0.0 { r } else { full };
    Obj { kind, rect, color, ascent: 0.0, layer, seen, xs: vec![], ops, at: gs.at, clip: gs.clip, cut: !gs.clip.holds(full), alpha: gs.alpha }
}

/// Intersección. Sin nada en común, el ancho o el alto quedan negativos.
fn common(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x, y) = (a[0].max(b[0]), a[1].max(b[1]));
    [x, y, (a[0] + a[2]).min(b[0] + b[2]) - x, (a[1] + a[3]).min(b[1] + b[3]) - y]
}
/// Los puntos que marcan hasta dónde llega una curva. Las manijas quedan afuera: la curva no las toca.
fn bend(p: [(f64, f64); 4]) -> impl Iterator<Item = (f64, f64)> {
    let turns = |v: [f64; 4]| {
        let (a, b, c) = (v[3] - 3.0 * v[2] + 3.0 * v[1] - v[0], 2.0 * (v[2] - 2.0 * v[1] + v[0]), v[1] - v[0]);
        if a.abs() < 1e-9 { return [-c / b, -1.0] }
        let d = (b * b - 4.0 * a * c).sqrt();
        [(d - b) / (2.0 * a), (-d - b) / (2.0 * a)]
    };
    let ts = [turns(p.map(|p| p.0)), turns(p.map(|p| p.1))].concat();
    ts.into_iter().filter(|t| *t > 0.0 && *t < 1.0).chain([0.0, 1.0]).map(move |t| {
        let u = 1.0 - t;
        let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        (0..4).fold((0.0, 0.0), |s, i| (s.0 + k[i] * p[i].0, s.1 + k[i] * p[i].1))
    })
}
fn bounds(pts: &[(f64, f64)], pad: f64) -> [f32; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in pts {
        (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
    }
    [(x0 - pad) as f32, (y0 - pad) as f32, (x1 - x0 + 2.0 * pad) as f32, (y1 - y0 + 2.0 * pad) as f32]
}
fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
    [x, y, (a[0] + a[2]).max(b[0] + b[2]) - x, (a[1] + a[3]).max(b[1] + b[3]) - y]
}
