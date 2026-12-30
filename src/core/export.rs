//! Salida: arma el PDF final a partir del modelo.
use super::content::{Mat, color_op, geom, num, op, page_id};
use super::fonts::{self, Face};
use super::images::{self, Tweaks};
use super::model::*;
use super::{Msg, Res, import, layers, render};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Options {
    /// `(lado máximo en px, calidad JPEG)`
    pub compress: Option<(u32, u8)>,
    pub password: Option<String>,
    /// Sin contraseña de apertura no se restringe nada.
    pub allow_print: bool,
    pub allow_copy: bool,
    /// Cada capa sale como capa del PDF y las ocultas van apagadas. Si no, sale sólo lo que se ve.
    pub layers: bool,
}

/// Renglones de un cuadro de texto: `(texto, x, línea de base, ancho)` relativos a su esquina.
pub fn text_lines(style: &TextStyle, text: &str, w: f32) -> Vec<(String, f32, f32, f32)> {
    let f = fonts::face(&style.font);
    let lh = style.size * style.line;
    let base = (lh - (f.ascent - f.descent) * style.size) / 2.0 + f.ascent * style.size;
    fonts::wrap(&f, style.size, text, w)
        .into_iter()
        .enumerate()
        .map(|(i, l)| {
            let lw = fonts::width(&f, style.size, &l);
            (l, start(style, w, lw), base + i as f32 * lh, lw)
        })
        .collect()
}
/// Dónde empieza un renglón de ancho `lw` en una caja de ancho `w`.
fn start(style: &TextStyle, w: f32, lw: f32) -> f32 {
    match style.align {
        Align::Left => 0.0,
        Align::Center => (w - lw) / 2.0,
        Align::Right => w - lw,
    }
}
/// Cajas que ocupan las letras `from..to` de un cuadro de texto, desde su esquina. Una por renglón.
pub fn text_boxes(style: &TextStyle, text: &str, w: f32, from: usize, to: usize) -> Vec<[f32; 4]> {
    let f = fonts::face(&style.font);
    let lh = style.size * style.line;
    fonts::rows(&f, style.size, text, w).into_iter().enumerate().filter_map(|(i, (at, l))| {
        let wide = |n: usize| fonts::width(&f, style.size, &l.chars().take(n).collect::<String>());
        let n = l.chars().count();
        let (a, b) = (from.max(at), to.min(at + n));
        (a < b).then(|| [start(style, w, wide(n)) + wide(a - at), i as f32 * lh, wide(b - at) - wide(a - at), lh])
    }).collect()
}
pub fn text_height(style: &TextStyle, text: &str, w: f32) -> f32 {
    fonts::wrap(&fonts::face(&style.font), style.size, text, w).len() as f32 * style.size * style.line
}

/// Rectángulo que ocupa una foto dentro de su hoja.
pub fn image_rect(a: &Asset, fit: Fit, m: f32, (w, h): (f32, f32)) -> [f32; 4] {
    let (iw, ih) = ((w - 2.0 * m).max(1.0), (h - 2.0 * m).max(1.0));
    let (kw, kh) = (iw / a.w as f32, ih / a.h as f32);
    let (rw, rh) = match fit {
        Fit::Stretch => (iw, ih),
        Fit::Contain => (a.w as f32 * kw.min(kh), a.h as f32 * kw.min(kh)),
        Fit::Cover => (a.w as f32 * kw.max(kh), a.h as f32 * kw.max(kh)),
    };
    [(w - rw) / 2.0, (h - rh) / 2.0, rw, rh]
}

struct FontUse {
    face: Arc<Face>,
    map: subsetter::GlyphRemapper,
    /// Glifo nuevo → (texto, ancho)
    used: BTreeMap<u16, (char, f32)>,
    id: ObjectId,
}

struct Builder<'a> {
    doc: &'a Doc,
    out: Document,
    copied: HashMap<(u32, ObjectId), ObjectId>,
    /// Imágenes ya puestas, con los retoques que llevan.
    assets: HashMap<(u32, String), ObjectId>,
    fonts: BTreeMap<String, FontUse>,
    fields: Vec<ObjectId>,
    layers: bool,
    /// Capas nuevas del PDF: `(nombre, prendida, objeto)`.
    made: Vec<(String, bool, ObjectId)>,
}

#[derive(Default)]
struct PageRes {
    font: Dictionary,
    xobject: Dictionary,
    gs: Dictionary,
    props: Dictionary,
}
impl PageRes {
    fn into_iter(self) -> impl Iterator<Item = (&'static str, Dictionary)> {
        [("Font", self.font), ("XObject", self.xobject), ("ExtGState", self.gs), ("Properties", self.props)].into_iter().filter(|x| !x.1.is_empty())
    }
}
/// Dibujo que se mezcla entero, no pieza por pieza.
fn form(bbox: [f64; 4], res: Dictionary, body: Vec<u8>) -> Stream {
    let group = dictionary! { "Type" => "Group", "S" => "Transparency" };
    let d = dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => bbox.map(num).to_vec(), "Resources" => res, "Group" => group };
    Stream::new(d, body)
}
fn encode(o: Vec<Operation>) -> Res<Vec<u8>> {
    Content { operations: o }.encode().msg("No pude escribir la página")
}
fn put(name: &str) -> Operation {
    Operation::new("Do", vec![Object::Name(name.into())])
}

pub fn build(doc: &Doc, pages: &[usize], opt: &Options) -> Res<Vec<u8>> {
    let mut d = assemble(doc, pages, opt)?;
    if let Some(pw) = opt.password.as_deref().filter(|p| !p.is_empty()) {
        encrypt(&mut d, pw, opt)?;
        let mut out = vec![];
        d.save_to(&mut out).msg("No pude escribir el PDF")?;
        return Ok(out);
    }
    let mut out = vec![];
    d.save_modern(&mut out).msg("No pude escribir el PDF")?;
    Ok(out)
}

/// Arma el documento en memoria, sin cifrar.
pub fn assemble(doc: &Doc, pages: &[usize], opt: &Options) -> Res<Document> {
    let mut b = Builder {
        doc,
        out: Document::with_version("1.7"),
        copied: HashMap::new(),
        assets: HashMap::new(),
        fonts: BTreeMap::new(),
        fields: vec![],
        layers: opt.layers,
        made: vec![],
    };
    let tree = b.out.new_object_id();
    let mut kids = vec![];
    for (n, i) in pages.iter().enumerate() {
        let p = doc.pages.get(*i).ok_or("Página inexistente")?;
        kids.push(Object::Reference(b.page(p, tree, n + 1, pages.len())?));
    }
    b.finish_fonts()?;
    let count = kids.len() as i64;
    b.out.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into());
    let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => tree };
    if !b.fields.is_empty() {
        let fields: Vec<Object> = std::mem::take(&mut b.fields).into_iter().map(Object::Reference).collect();
        catalog.set("AcroForm", dictionary! { "Fields" => fields, "NeedAppearances" => false });
    }
    // Sin esto, un lector muestra todo lo que quedó: en ese caso ya salió sólo lo que se ve.
    if let Some(p) = opt.layers.then(|| b.optional()).flatten() {
        catalog.set("OCProperties", p);
    }
    let root = b.out.add_object(catalog);
    b.out.trailer.set("Root", root);
    let mut info = Dictionary::new();
    for (k, v) in [("Title", &doc.meta.title), ("Author", &doc.meta.author), ("Subject", &doc.meta.subject), ("Keywords", &doc.meta.keywords)] {
        if !v.is_empty() {
            info.set(k, lopdf::text_string(v));
        }
    }
    info.set("Producer", Object::string_literal("Pdfcito"));
    let info = b.out.add_object(info);
    b.out.trailer.set("Info", info);
    let mut out = b.out;
    if let Some((px, q)) = opt.compress {
        shrink_images(&mut out, px, q);
    }
    out.compress();
    Ok(out)
}

impl Builder<'_> {
    /// Copia un objeto de un PDF original junto con todo lo que referencia.
    fn copy(&mut self, src: u32, from: &Document, o: &Object) -> Object {
        let mut queue = VecDeque::new();
        let r = self.remap(src, from, o, &mut queue);
        while let Some(id) = queue.pop_front() {
            let Ok(o) = from.get_object(id) else { continue };
            let new = self.copied[&(src, id)];
            let o = self.remap(src, from, o, &mut queue);
            self.out.objects.insert(new, o);
        }
        r
    }
    fn remap(&mut self, src: u32, from: &Document, o: &Object, queue: &mut VecDeque<ObjectId>) -> Object {
        match o {
            Object::Reference(id) => {
                if let Some(n) = self.copied.get(&(src, *id)) {
                    return Object::Reference(*n);
                }
                let Ok(t) = from.get_object(*id) else { return Object::Null };
                // Un enlace a otra página arrastraría el documento entero.
                if t.as_dict().is_ok_and(|d| d.has_type(b"Page") || d.has_type(b"Pages") || d.has_type(b"Catalog")) {
                    return Object::Null;
                }
                let n = self.out.new_object_id();
                self.copied.insert((src, *id), n);
                queue.push_back(*id);
                Object::Reference(n)
            }
            Object::Array(a) => Object::Array(a.iter().map(|o| self.remap(src, from, o, queue)).collect()),
            Object::Dictionary(d) => Object::Dictionary(self.remap_dict(src, from, d, queue)),
            Object::Stream(s) => {
                let mut n = s.clone();
                n.dict = self.remap_dict(src, from, &s.dict, queue);
                Object::Stream(n)
            }
            o => o.clone(),
        }
    }
    fn remap_dict(&mut self, src: u32, from: &Document, d: &Dictionary, queue: &mut VecDeque<ObjectId>) -> Dictionary {
        let mut n = Dictionary::new();
        for (k, v) in d.iter() {
            n.set(k.clone(), self.remap(src, from, v, queue));
        }
        n
    }

    fn page(&mut self, p: &Page, tree: ObjectId, n: usize, total: usize) -> Res<ObjectId> {
        let flat;
        let p = if p.has_redaction() {
            flat = self.rasterized(p, n, total)?;
            &flat
        } else {
            p
        };
        let (w, h) = (p.size.0 as f64, p.size.1 as f64);
        let flip = Mat([1.0, 0.0, 0.0, -1.0, 0.0, h]);
        let mut res = Dictionary::new();
        let mut page = dictionary! { "Type" => "Page", "Parent" => tree };
        let mut media = [0.0, 0.0, w, h];
        let mut rotate = p.turns.rem_euclid(4) as i64 * 90;
        let mut to_user = Mat::ID;
        let mut own = PageRes::default();
        // El original, listo para poner entre lo de abajo y lo de arriba.
        let mut open: Vec<Operation> = vec![];
        let mut body: Vec<u8> = vec![];
        let mut close: Vec<Operation> = vec![];
        let seen = !p.base.hidden || self.layers;
        let faded = p.base.opacity < 0.999 || p.base.blend != Blend::Normal;

        match &p.kind {
            PageKind::Blank => {}
            PageKind::Image { asset, fit, margin } if seen => {
                let a = self.doc.assets.get(asset).ok_or("Falta una imagen del proyecto")?.clone();
                let r = image_rect(&a, *fit, *margin, p.size).map(|v| v as f64);
                let m = *margin as f64;
                own.xobject.set("Pagina", self.asset(*asset, None)?);
                open.push(op("q", &[]));
                self.gs(&mut own, &mut open, p.base.opacity, p.base.blend);
                open.extend([
                    op("re", &[m, m, w - 2.0 * m, h - 2.0 * m]),
                    op("W", &[]),
                    op("n", &[]),
                    op("cm", &[r[2], 0.0, 0.0, r[3], r[0], h - r[1] - r[3]]),
                    put("Pagina"),
                    op("Q", &[]),
                ]);
            }
            PageKind::Image { .. } => {}
            PageKind::Pdf { src, index } => {
                let source = self.doc.sources.get(src).ok_or("Falta un PDF del proyecto")?.clone();
                let from = source.doc()?;
                let pid = page_id(&from, *index)?;
                let g = geom(&from, pid);
                let plain = p.xf == Xf::default() && {
                    let (bw, bh) = (g.bbox[2] - g.bbox[0], g.bbox[3] - g.bbox[1]);
                    let (bw, bh) = if g.rotate % 180 == 90 { (bh, bw) } else { (bw, bh) };
                    (bw - w).abs() < 0.6 && (bh - h).abs() < 0.6
                };
                let content = if plain {
                    // La página conserva su caja y su rotación originales.
                    media = g.bbox;
                    rotate = (rotate + g.rotate) % 360;
                    to_user = flip.then(g.to_base.inv());
                    Mat::ID
                } else {
                    let k = p.xf.s as f64;
                    g.to_base.then(Mat::scale(k, k)).then(Mat::translate(p.xf.dx as f64, p.xf.dy as f64)).then(flip)
                };
                let state = layers::State::new(&from, *src, &self.doc.native);
                let strip = (!self.layers && !state.all_on()).then_some(&state);
                if seen {
                    let (stream, r) = if strip.is_some() || p.edits.iter().any(|e| !e.is_noop()) {
                        source.content(*index)?.rewrite(&p.edits, strip)?
                    } else {
                        (from.get_page_content(pid), own_resources(&from, pid))
                    };
                    let copied = self.copy(*src, &from, &Object::Dictionary(r));
                    let r = if let Object::Dictionary(d) = copied { d } else { Dictionary::new() };
                    open.push(op("q", &[]));
                    let b = g.bbox;
                    if content != Mat::ID {
                        open.push(content.op());
                        open.extend([op("re", &[b[0], b[1], b[2] - b[0], b[3] - b[1]]), op("W", &[]), op("n", &[])]);
                    }
                    if faded {
                        let f = self.out.add_object(form(b, r, stream));
                        own.xobject.set("PcBase", f);
                        self.gs(&mut own, &mut open, p.base.opacity, p.base.blend);
                        open.push(put("PcBase"));
                        close.push(op("Q", &[]));
                    } else {
                        res = r;
                        // Cierra los `q` que el original haya dejado abiertos.
                        let (mut left, mut extra) = (0i32, 0i32);
                        if let Ok(c) = Content::decode(&stream) {
                            for o in &c.operations {
                                match o.operator.as_str() {
                                    "q" => left += 1,
                                    "Q" if left > 0 => left -= 1,
                                    "Q" => extra += 1,
                                    _ => {}
                                }
                            }
                        }
                        (0..extra).for_each(|_| open.push(op("q", &[])));
                        body = stream;
                        (0..=left).for_each(|_| close.push(op("Q", &[])));
                    }
                }
                if !p.base.hidden {
                    self.annotations(*src, &from, pid, &mut page, (!plain).then_some(content), strip);
                }
            }
        }

        let (mut before, mut after): (Vec<Operation>, Vec<Operation>) = (vec![], vec![]);
        if let Some(c) = p.bg.or(p.needs_paper().then_some([255; 3])) {
            before.extend([op("q", &[]), to_user.op(), color_op("rg", c), op("re", &[0.0, 0.0, w, h]), op("f", &[]), op("Q", &[])]);
        }
        let below = p.below();
        for (list, out) in [(&p.elements[..below], &mut before), (&p.elements[below..], &mut after)] {
            if list.iter().any(|e| self.layers || p.shown(e)) {
                out.extend([op("q", &[]), to_user.op()]);
                for e in list {
                    self.element(e, p, n, total, &mut own, out)?;
                }
                out.push(op("Q", &[]));
            }
        }
        if self.layers && !p.elements.is_empty() && !(open.is_empty() && body.is_empty()) {
            open.insert(0, self.layer("Contenido original", !p.base.hidden, &mut own));
            close.push(op("EMC", &[]));
        }
        before.extend(open);
        close.extend(after);
        let mut streams: Vec<Object> = vec![];
        for part in [encode(before)?, body, encode(close)?] {
            if !part.is_empty() {
                streams.push(self.out.add_object(Stream::new(Dictionary::new(), part)).into());
            }
        }
        for (cat, add) in own.into_iter() {
            let mut d = match res.get(cat.as_bytes()) {
                Ok(Object::Reference(id)) => self.out.get_dictionary(*id).cloned().unwrap_or_default(),
                Ok(Object::Dictionary(d)) => d.clone(),
                _ => Dictionary::new(),
            };
            d.extend(&add);
            res.set(cat, d);
        }
        page.set("MediaBox", media.iter().map(|v| num(*v)).collect::<Vec<_>>());
        if rotate != 0 {
            page.set("Rotate", rotate);
        }
        page.set("Resources", res);
        page.set("Contents", streams);
        Ok(self.out.add_object(page))
    }

    /// Abre una capa del PDF. Las que se llaman igual son la misma en todo el documento.
    fn layer(&mut self, name: &str, on: bool, own: &mut PageRes) -> Operation {
        let id = match self.made.iter().find(|m| m.0 == name && m.1 == on) {
            Some(m) => m.2,
            None => {
                let id = self.out.add_object(dictionary! { "Type" => "OCG", "Name" => lopdf::text_string(name) });
                self.made.push((name.into(), on, id));
                id
            }
        };
        let key = format!("PcL{}", id.0);
        own.props.set(key.clone(), id);
        Operation::new("BDC", vec!["OC".into(), Object::Name(key.into_bytes())])
    }

    /// Las capas que traían los originales, como las dejó la persona, más las nuevas.
    fn optional(&mut self) -> Option<Dictionary> {
        let mut all: Vec<Object> = vec![];
        let (mut on, mut off): (Vec<Object>, Vec<Object>) = (vec![], vec![]);
        let mut tree: Vec<(u8, Object)> = vec![];
        for m in self.made.iter().rev() {
            all.push(m.2.into());
            if m.1 { on.push(m.2.into()) } else { off.push(m.2.into()) }
            tree.push((0, m.2.into()));
        }
        let list = &self.doc.native;
        for (i, x) in list.iter().enumerate() {
            if x.id.0 == 0 {
                let inner = list[i + 1..].iter().take_while(|y| y.src == x.src && y.depth > x.depth);
                if inner.into_iter().any(|y| self.copied.contains_key(&(y.src, y.id))) {
                    tree.push((x.depth, lopdf::text_string(&x.name)));
                }
                continue;
            }
            // Sólo las que usan las hojas que salen.
            let Some(id) = self.copied.get(&(x.src, x.id)) else { continue };
            all.push((*id).into());
            if x.on { on.push((*id).into()) } else { off.push((*id).into()) }
            tree.push((x.depth, (*id).into()));
        }
        if all.is_empty() {
            return None;
        }
        let d = dictionary! { "Name" => "Pdfcito", "BaseState" => "ON", "ON" => on, "OFF" => off, "Order" => layers::order(&tree) };
        Some(dictionary! { "OCGs" => all, "D" => d })
    }

    /// Copia enlaces, comentarios y campos de formulario de la página original.
    fn annotations(&mut self, src: u32, from: &Document, pid: ObjectId, page: &mut Dictionary, moved: Option<Mat>, strip: Option<&layers::State>) {
        let Some(list) = from.get_dictionary(pid).ok().and_then(|d| d.get_deref(b"Annots", from).ok()).and_then(|a| a.as_array().ok()) else { return };
        let mut out: Vec<Object> = vec![];
        for a in list {
            let mark = from.dereference(a).ok().and_then(|(_, a)| a.as_dict().ok()?.get(b"OC").ok());
            if strip.zip(mark).is_some_and(|(s, m)| !s.shows(m)) {
                continue;
            }
            let Object::Reference(n) = self.copy(src, from, a) else {
                if let Object::Dictionary(d) = self.copy(src, from, a) {
                    out.push(Object::Dictionary(d));
                }
                continue;
            };
            if let Some(m) = moved {
                if let Ok(d) = self.out.get_dictionary_mut(n) {
                    let r: Vec<f64> = d.get(b"Rect").and_then(|r| r.as_array()).map(|a| a.iter().filter_map(|v| v.as_float_f64().ok()).collect()).unwrap_or_default();
                    if r.len() == 4 {
                        let (a, b) = (m.at(r[0], r[1]), m.at(r[2], r[3]));
                        d.set("Rect", [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)].map(num).to_vec());
                    }
                }
            }
            // Los campos cuelgan del formulario por su ancestro más alto.
            let mut top = n;
            let mut widget = false;
            for _ in 0..32 {
                let Ok(d) = self.out.get_dictionary(top) else { break };
                widget |= d.get(b"Subtype").and_then(|s| s.as_name()).is_ok_and(|s| s == b"Widget");
                match d.get(b"Parent") {
                    Ok(Object::Reference(p)) if widget => top = *p,
                    _ => break,
                }
            }
            if widget && !self.fields.contains(&top) {
                self.fields.push(top);
            }
            out.push(Object::Reference(n));
        }
        if !out.is_empty() {
            page.set("Annots", out);
        }
    }

    fn asset(&mut self, id: u32, adjust: Option<&Tweaks>) -> Res<ObjectId> {
        let adjust = adjust.filter(|t| **t != Tweaks::default());
        let key = (id, adjust.map(|t| format!("{t:?}")).unwrap_or_default());
        if let Some(o) = self.assets.get(&key) {
            return Ok(*o);
        }
        let mut a = self.doc.assets.get(&id).ok_or("Falta una imagen del proyecto")?.clone();
        if let Some(t) = adjust {
            a = Arc::new(import::from_image(a.name.clone(), &t.apply(&images::decode(&a.bytes, "png")?, None), 92)?);
        }
        let mut d = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => a.w as i64, "Height" => a.h as i64,
            "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB"
        };
        let s = if a.is_jpeg() {
            let gray = image::ImageReader::new(std::io::Cursor::new(&a.bytes[..]))
                .with_guessed_format()
                .ok()
                .and_then(|r| r.into_decoder().ok())
                .is_some_and(|d| image::ImageDecoder::color_type(&d) == image::ColorType::L8);
            if gray {
                d.set("ColorSpace", "DeviceGray");
            }
            d.set("Filter", "DCTDecode");
            Stream::new(d, a.bytes.to_vec()).with_compression(false)
        } else {
            let img = images::decode(&a.bytes, "png")?;
            if img.color().has_alpha() {
                let alpha: Vec<u8> = img.to_rgba8().pixels().map(|p| p.0[3]).collect();
                d.set("SMask", self.mask(a.w, a.h, alpha));
            }
            Stream::new(d, img.to_rgb8().into_raw())
        };
        let o = self.out.add_object(s);
        self.assets.insert(key, o);
        Ok(o)
    }
    fn mask(&mut self, w: u32, h: u32, alpha: Vec<u8>) -> ObjectId {
        let d = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray"
        };
        self.out.add_object(Stream::new(d, alpha))
    }

    fn gs(&mut self, res: &mut PageRes, out: &mut Vec<Operation>, alpha: f32, blend: Blend) {
        if alpha >= 0.999 && blend == Blend::Normal {
            return;
        }
        let name = format!("PcA{}{}", (alpha * 1000.0).round() as u32, if blend == Blend::Normal { String::new() } else { format!("{blend:?}") });
        let mut d = dictionary! { "Type" => "ExtGState", "ca" => num(alpha as f64), "CA" => num(alpha as f64) };
        if blend != Blend::Normal {
            d.set("BM", Object::Name(format!("{blend:?}").into_bytes()));
        }
        res.gs.set(name.clone(), d);
        out.push(Operation::new("gs", vec![Object::Name(name.into_bytes())]));
    }

    /// Una capa: sombra, mezcla y dibujo.
    fn element(&mut self, e: &Element, p: &Page, n: usize, total: usize, res: &mut PageRes, out: &mut Vec<Operation>) -> Res<()> {
        let shown = p.shown(e);
        if !shown && !self.layers {
            return Ok(());
        }
        if self.layers {
            let name = p.group(e.group).map_or_else(|| e.title(), |g| g.name.clone());
            out.push(self.layer(&name, shown, res));
        }
        let [x, y, w, h] = e.rect.map(|v| v as f64);
        // Coordenadas locales: origen en la esquina superior izquierda del elemento, `y` hacia arriba.
        let top = p.size.1 as f64 - y;
        let turn = Mat::rotate(-e.angle as f64, x + w / 2.0, top - h / 2.0);
        if let Some(s) = e.shadow.filter(|s| s.alpha > 0.0) {
            let (img, pad) = render::shadow(self.doc, e, &s, n, total)?;
            let mask = self.mask(img.width(), img.height(), img.into_raw());
            let one = dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1, "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB", "SMask" => mask
            };
            let id = self.out.add_object(Stream::new(one, s.color.to_vec()).with_compression(false));
            let name = format!("Som{}", id.0);
            res.xobject.set(name.clone(), id);
            let pad = pad as f64;
            out.push(op("q", &[]));
            self.gs(res, out, s.alpha * e.opacity, Blend::Normal);
            out.push(turn.then(Mat::translate(s.dx as f64, -s.dy as f64)).op());
            out.extend([op("cm", &[w + 2.0 * pad, 0.0, 0.0, h + 2.0 * pad, x - pad, top - h - pad]), put(&name), op("Q", &[])]);
        }
        out.push(op("q", &[]));
        if let Kind::Adjust { color } = &e.kind {
            self.gs(res, out, e.opacity, e.mode());
            out.extend([color_op("rg", *color), op("re", &[0.0, 0.0, p.size.0 as f64, p.size.1 as f64]), op("f", &[])]);
        } else {
            if e.angle != 0.0 {
                out.push(turn.op());
            }
            out.push(op("cm", &[1.0, 0.0, 0.0, 1.0, x, top]));
            // Varias piezas encimadas se mezclan como una sola; si no, se notarían los cruces.
            let single = e.border.is_none() && matches!(e.kind, Kind::Image { .. } | Kind::Highlight { .. } | Kind::Redact);
            let mixed = e.opacity < 0.999 || e.mode() != Blend::Normal;
            if mixed && !single {
                let (mut inner, mut ops) = (PageRes::default(), vec![]);
                self.figure(e, n, total, &mut inner, &mut ops)?;
                let b = e.bleed() as f64;
                let mut r = Dictionary::new();
                inner.into_iter().for_each(|(k, v)| r.set(k, v));
                let id = self.out.add_object(form([-b, -h - b, w + b, b], r, encode(ops)?));
                let name = format!("Capa{}", id.0);
                res.xobject.set(name.clone(), id);
                self.gs(res, out, e.opacity, e.mode());
                out.push(put(&name));
            } else {
                self.gs(res, out, e.opacity, e.mode());
                self.figure(e, n, total, res, out)?;
            }
        }
        out.push(op("Q", &[]));
        if self.layers {
            out.push(op("EMC", &[]));
        }
        Ok(())
    }

    /// El dibujo solo, desde la esquina superior izquierda y con `y` hacia arriba.
    fn figure(&mut self, e: &Element, n: usize, total: usize, res: &mut PageRes, out: &mut Vec<Operation>) -> Res<()> {
        let (w, h) = (e.rect[2] as f64, e.rect[3] as f64);
        let round = (e.round as f64).min(w.min(h) / 2.0).max(0.0);
        match &e.kind {
            Kind::Adjust { .. } => {}
            Kind::Image { asset } => {
                let id = self.asset(*asset, e.adjust.as_ref())?;
                let name = format!("Img{}", id.0);
                res.xobject.set(name.clone(), id);
                out.push(op("q", &[]));
                if round > 0.0 {
                    out.extend(rounded(w, h, round));
                    out.extend([op("W", &[]), op("n", &[])]);
                }
                out.extend([op("cm", &[w, 0.0, 0.0, h, 0.0, -h]), put(&name), op("Q", &[])]);
                if let Some((c, lw)) = e.border.filter(|b| b.1 > 0.0) {
                    out.extend([color_op("RG", c), op("w", &[lw as f64])]);
                    out.extend(rounded(w, h, round));
                    out.push(op("S", &[]));
                }
            }
            Kind::Object { src, index, edit } => {
                let source = self.doc.sources.get(src).ok_or("Falta un PDF del proyecto")?.clone();
                let from = source.doc()?;
                let pc = source.content(*index)?;
                let (ops, own) = pc.alone(edit)?;
                let r = pc.natural(edit).map(|v| v as f64);
                let Object::Dictionary(own) = self.copy(*src, &from, &own.into()) else { return Ok(()) };
                let b = e.bleed() as f64 / (h / r[3].max(0.01)).min(w / r[2].max(0.01)).max(0.01);
                let inv = pc.geom.to_base.inv();
                let (p, q) = (inv.at(r[0] - b, r[1] - b), inv.at(r[0] + r[2] + b, r[1] + r[3] + b));
                let id = self.out.add_object(form([p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)], own, encode(ops)?));
                let name = format!("Obj{}", id.0);
                res.xobject.set(name.clone(), id);
                let k = Mat::scale(w / r[2].max(0.01), -h / r[3].max(0.01));
                out.extend([op("q", &[]), pc.geom.to_base.then(Mat::translate(-r[0], -r[1])).then(k).op(), put(&name), op("Q", &[])]);
            }
            Kind::Highlight { color } => out.extend([color_op("rg", *color), op("re", &[0.0, -h, w, h]), op("f", &[])]),
            Kind::Redact => out.extend([color_op("rg", [0; 3]), op("re", &[0.0, -h, w, h]), op("f", &[])]),
            Kind::Ink { strokes, color, width } => {
                out.extend([color_op("RG", *color), op("J", &[1.0]), op("j", &[1.0])]);
                for s in strokes.iter() {
                    let at = |p: &[f32; 3]| [p[0] as f64 * w, -(p[1] as f64) * h];
                    let pairs: Vec<_> = if s.len() == 1 { vec![(&s[0], &s[0])] } else { s.windows(2).map(|p| (&p[0], &p[1])).collect() };
                    for (a, b) in pairs {
                        out.extend([op("w", &[(*width * (a[2] + b[2]) / 2.0) as f64]), op("m", &at(a)), op("l", &at(b)), op("S", &[])]);
                    }
                }
            }
            Kind::Shape { shape, stroke, width, fill, flip } => {
                let lw = *width as f64;
                out.extend([op("w", &[lw]), op("J", &[1.0]), op("j", &[1.0])]);
                if let Some(c) = stroke { out.push(color_op("RG", *c)) }
                if let Some(c) = fill { out.push(color_op("rg", *c)) }
                let closed = matches!(shape, ShapeKind::Rect | ShapeKind::Ellipse);
                for line in shape_lines(*shape, w, h, lw, *flip) {
                    match line {
                        Outline::Rect => out.extend(rounded(w, h, round)),
                        Outline::Ellipse => {
                            let (rx, ry, k) = (w / 2.0, h / 2.0, 0.5522847);
                            let p = |a: f64, b: f64| [rx + a * rx, -ry + b * ry];
                            out.push(op("m", &p(1.0, 0.0)));
                            for c in [[1.0, k, k, 1.0, 0.0, 1.0], [-k, 1.0, -1.0, k, -1.0, 0.0], [-1.0, -k, -k, -1.0, 0.0, -1.0], [k, -1.0, 1.0, -k, 1.0, 0.0]] {
                                let v: Vec<f64> = c.chunks(2).flat_map(|q| p(q[0], q[1])).collect();
                                out.push(op("c", &v));
                            }
                            out.push(op("h", &[]));
                        }
                        Outline::Poly(pts) => {
                            for (i, (a, b)) in pts.iter().enumerate() {
                                out.push(op(if i == 0 { "m" } else { "l" }, &[*a, -b]));
                            }
                        }
                    }
                }
                out.push(op(match (closed && fill.is_some(), stroke.is_some() && lw > 0.0) {
                    (true, true) => "B",
                    (true, false) => "f",
                    (false, true) => "S",
                    _ => "n",
                }, &[]));
            }
            Kind::Text { text, style } => {
                let text = expand(text, n, total);
                let lh = (style.size * style.line) as f64;
                let lines = text_lines(style, &text, e.rect[2]);
                if let Some(c) = style.bg {
                    out.extend([color_op("rg", c), op("re", &[0.0, -h, w, h]), op("f", &[])]);
                }
                out.push(color_op("rg", style.color));
                let out_doc = &mut self.out;
                let f = self.fonts.entry(style.font.clone()).or_insert_with(|| FontUse {
                    face: fonts::face(&style.font),
                    map: subsetter::GlyphRemapper::new(),
                    used: BTreeMap::new(),
                    id: out_doc.new_object_id(),
                });
                let name = format!("PcF{}", f.id.0);
                res.font.set(name.clone(), f.id);
                let face = f.face.clone();
                let ttf = face.parse();
                for (l, lx, by, lw) in lines {
                    let mut bytes = vec![];
                    for c in l.chars() {
                        let g = ttf.glyph_index(c).unwrap_or_default();
                        let adv = ttf.glyph_hor_advance(g).unwrap_or(0) as f32 / face.upem * 1000.0;
                        let gid = f.map.remap(g.0);
                        f.used.entry(gid).or_insert((c, adv));
                        bytes.extend(gid.to_be_bytes());
                    }
                    out.push(op("BT", &[]));
                    out.push(Operation::new("Tf", vec![Object::Name(name.clone().into_bytes()), num(style.size as f64)]));
                    out.push(op("Td", &[lx as f64, -by as f64]));
                    out.push(Operation::new("Tj", vec![Object::String(bytes, lopdf::StringFormat::Hexadecimal)]));
                    out.push(op("ET", &[]));
                    if style.underline {
                        let t = lh * 0.05;
                        out.extend([op("re", &[lx as f64, -by as f64 - t * 2.4, lw as f64, t]), op("f", &[])]);
                    }
                }
            }
        }
        Ok(())
    }

    /// Escribe las fuentes usadas, sólo con las letras que hacen falta.
    fn finish_fonts(&mut self) -> Res<()> {
        for (key, f) in std::mem::take(&mut self.fonts) {
            let data = subsetter::subset(&f.face.data, f.face.index, &f.map).map_err(|e| format!("Fuente «{key}»: {e:?}"))?;
            let ttf = f.face.parse();
            let otf = data.starts_with(b"OTTO");
            let name = format!("PDFCTO+{}", key.replace(' ', "-"));
            let k = |v: i16| num(v as f64 / f.face.upem as f64 * 1000.0);
            let bb = ttf.global_bounding_box();
            let mut file = dictionary! { "Length1" => data.len() as i64 };
            if otf {
                file.set("Subtype", "OpenType");
            }
            let file = self.out.add_object(Stream::new(file, data));
            let mut desc = dictionary! {
                "Type" => "FontDescriptor", "FontName" => Object::Name(name.clone().into_bytes()), "Flags" => 4,
                "FontBBox" => vec![k(bb.x_min), k(bb.y_min), k(bb.x_max), k(bb.y_max)],
                "ItalicAngle" => num(ttf.italic_angle() as f64), "Ascent" => k(ttf.ascender()), "Descent" => k(ttf.descender()),
                "CapHeight" => k(ttf.capital_height().unwrap_or(ttf.ascender())), "StemV" => if ttf.is_bold() { 140 } else { 80 }
            };
            desc.set(if otf { "FontFile3" } else { "FontFile2" }, file);
            let desc = self.out.add_object(desc);
            let widths: Vec<Object> = f.used.iter().flat_map(|(g, (_, w))| [Object::Integer(*g as i64), Object::Array(vec![num(*w as f64)])]).collect();
            let mut cid = dictionary! {
                "Type" => "Font", "Subtype" => if otf { "CIDFontType0" } else { "CIDFontType2" },
                "BaseFont" => Object::Name(name.clone().into_bytes()), "FontDescriptor" => desc, "DW" => 0, "W" => widths,
                "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 }
            };
            if !otf {
                cid.set("CIDToGIDMap", "Identity");
            }
            let cid = self.out.add_object(cid);
            let mut cmap = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
            for chunk in f.used.iter().collect::<Vec<_>>().chunks(100) {
                cmap += &format!("{} beginbfchar\n", chunk.len());
                for (g, (c, _)) in chunk {
                    let u: String = c.encode_utf16(&mut [0; 2]).iter().map(|u| format!("{u:04X}")).collect();
                    cmap += &format!("<{g:04X}> <{u}>\n");
                }
                cmap += "endbfchar\n";
            }
            cmap += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend";
            let cmap = self.out.add_object(Stream::new(Dictionary::new(), cmap.into_bytes()));
            let font = dictionary! {
                "Type" => "Font", "Subtype" => "Type0", "BaseFont" => Object::Name(name.into_bytes()),
                "Encoding" => "Identity-H", "DescendantFonts" => vec![Object::Reference(cid)], "ToUnicode" => cmap
            };
            self.out.objects.insert(f.id, font.into());
        }
        Ok(())
    }

    /// Convierte una página con censura en una imagen: lo tapado deja de existir.
    fn rasterized(&mut self, p: &Page, n: usize, total: usize) -> Res<Page> {
        let mut one = Doc { pages: vec![p.clone()], ..self.doc.clone() };
        one.pages[0].turns = 0;
        for e in &mut one.pages[0].elements {
            if let Kind::Text { text, .. } = &mut e.kind {
                *text = expand(text, n, total);
            }
            // Ya se dibuja como un rectángulo común, para no volver a entrar acá.
            if e.kind == Kind::Redact {
                let fill = Kind::Shape { shape: ShapeKind::Rect, stroke: None, width: 0.0, fill: Some([0; 3]), flip: false };
                *e = Element { angle: e.angle, ..Element::new(e.id, e.rect, fill) };
            }
        }
        let bytes = build(&one, &[0], &Options::default())?;
        let img = render::pdf_page(&Source::new("", bytes), 0, 200.0 / 72.0)?;
        let jpg = images::jpeg(&image::DynamicImage::from(img), 90)?;
        let (w, h) = ((p.size.0 * 200.0 / 72.0) as u32, (p.size.1 * 200.0 / 72.0) as u32);
        let d = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64,
            "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB", "Filter" => "DCTDecode"
        };
        // Un identificador imposible para una imagen del proyecto.
        let key = u32::MAX - n as u32;
        let id = self.out.add_object(Stream::new(d, jpg).with_compression(false));
        self.assets.insert((key, String::new()), id);
        Ok(Page {
            kind: PageKind::Blank,
            bg: None,
            edits: vec![],
            groups: vec![],
            base: Base::default(),
            xf: Xf::default(),
            elements: vec![Element::new(0, [0.0, 0.0, p.size.0, p.size.1], Kind::Image { asset: key })],
            ..p.clone()
        })
    }
}

fn own_resources(doc: &Document, page: ObjectId) -> Dictionary {
    let mut id = Some(page);
    for _ in 0..64 {
        let Some(d) = id.and_then(|i| doc.get_dictionary(i).ok()) else { break };
        if let Ok(r) = d.get_deref(b"Resources", doc).and_then(|r| r.as_dict()) {
            return r.clone();
        }
        id = d.get(b"Parent").and_then(|p| p.as_reference()).ok();
    }
    Dictionary::new()
}

/// Rectángulo con esquinas redondeadas, desde la esquina superior izquierda y con `y` hacia arriba.
fn rounded(w: f64, h: f64, r: f64) -> Vec<Operation> {
    if r <= 0.0 {
        return vec![op("re", &[0.0, -h, w, h])];
    }
    let k = r * 0.4477153;
    vec![
        op("m", &[r, 0.0]),
        op("l", &[w - r, 0.0]),
        op("c", &[w - k, 0.0, w, -k, w, -r]),
        op("l", &[w, r - h]),
        op("c", &[w, k - h, w - k, -h, w - r, -h]),
        op("l", &[r, -h]),
        op("c", &[k, -h, 0.0, k - h, 0.0, r - h]),
        op("l", &[0.0, -r]),
        op("c", &[0.0, -k, k, 0.0, r, 0.0]),
        op("h", &[]),
    ]
}

pub enum Outline {
    Rect,
    Ellipse,
    /// Puntos con `y` hacia abajo desde la esquina.
    Poly(Vec<(f64, f64)>),
}

/// Geometría de una forma, compartida por la pantalla y el PDF.
pub fn shape_lines(s: ShapeKind, w: f64, h: f64, lw: f64, flip: bool) -> Vec<Outline> {
    let (a, b) = if flip { ((0.0, h), (w, 0.0)) } else { ((0.0, 0.0), (w, h)) };
    match s {
        ShapeKind::Rect => vec![Outline::Rect],
        ShapeKind::Ellipse => vec![Outline::Ellipse],
        ShapeKind::Line => vec![Outline::Poly(vec![a, b])],
        ShapeKind::Arrow => {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy).max(0.01);
            let (ux, uy) = (dx / len, dy / len);
            let k = (lw * 4.0 + 5.0).min(len);
            let p = |s: f64| (b.0 - ux * k + uy * k * 0.55 * s, b.1 - uy * k - ux * k * 0.55 * s);
            vec![Outline::Poly(vec![a, b]), Outline::Poly(vec![p(1.0), b, p(-1.0)])]
        }
        ShapeKind::Check => vec![Outline::Poly(vec![(w * 0.08, h * 0.55), (w * 0.38, h * 0.88), (w * 0.94, h * 0.12)])],
        ShapeKind::Cross => vec![
            Outline::Poly(vec![(w * 0.1, h * 0.1), (w * 0.9, h * 0.9)]),
            Outline::Poly(vec![(w * 0.9, h * 0.1), (w * 0.1, h * 0.9)]),
        ],
    }
}

/// Achica las fotos más grandes que `px` y las recomprime, si así pesan menos.
fn shrink_images(doc: &mut Document, px: u32, quality: u8) {
    use rayon::prelude::*;
    let jobs: Vec<(ObjectId, Stream)> = doc
        .objects
        .iter()
        .filter_map(|(id, o)| {
            let s = o.as_stream().ok()?;
            let is = |k: &[u8], v: &[u8]| s.dict.get(k).and_then(|n| n.as_name()).is_ok_and(|n| n == v);
            (is(b"Subtype", b"Image") && !s.dict.has(b"ImageMask") && !s.dict.has(b"Mask") && !s.dict.has(b"Decode")).then(|| (*id, s.clone()))
        })
        .collect();
    let small: Vec<(ObjectId, Stream)> = jobs
        .into_par_iter()
        .filter_map(|(id, mut s)| {
            let int = |k: &[u8]| s.dict.get(k).and_then(|v| v.as_i64()).unwrap_or(0) as u32;
            let filters = s.filters().map(|f| f.iter().map(|f| f.to_vec()).collect::<Vec<_>>()).unwrap_or_default();
            let img = if filters == [b"DCTDecode".to_vec()] {
                image::load_from_memory_with_format(&s.content, image::ImageFormat::Jpeg).ok()?
            } else if int(b"BitsPerComponent") == 8 && s.dict.get(b"ColorSpace").and_then(|c| c.as_name()).is_ok_and(|c| c == b"DeviceRGB") {
                image::RgbImage::from_raw(int(b"Width"), int(b"Height"), s.get_plain_content().ok()?)?.into()
            } else {
                return None;
            };
            let img = if img.width().max(img.height()) > px { img.resize(px, px, image::imageops::FilterType::Triangle) } else { img };
            let gray = matches!(img, image::DynamicImage::ImageLuma8(_));
            let out = images::jpeg(&img, quality).ok()?;
            if out.len() >= s.content.len() * 95 / 100 {
                return None;
            }
            s.dict.set("Width", img.width() as i64);
            s.dict.set("Height", img.height() as i64);
            s.dict.set("ColorSpace", if gray { "DeviceGray" } else { "DeviceRGB" });
            s.dict.set("BitsPerComponent", 8);
            s.dict.set("Filter", "DCTDecode");
            s.dict.remove(b"DecodeParms");
            s.set_content(out);
            Some((id, s.with_compression(false)))
        })
        .collect();
    for (id, s) in small {
        doc.objects.insert(id, s.into());
    }
}

fn encrypt(d: &mut Document, pw: &str, opt: &Options) -> Res<()> {
    use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
    use lopdf::{EncryptionState, EncryptionVersion, Permissions};
    use rsa::rand_core::{OsRng, RngCore};
    let mut key = [0u8; 32];
    OsRng.fill_bytes(&mut key);
    let mut id = vec![0u8; 16];
    OsRng.fill_bytes(&mut id);
    let id = Object::String(id, lopdf::StringFormat::Hexadecimal);
    d.trailer.set("ID", vec![id.clone(), id]);
    let mut perms = Permissions::all();
    if !opt.allow_print {
        perms.remove(Permissions::PRINTABLE | Permissions::PRINTABLE_IN_HIGH_QUALITY);
    }
    if !opt.allow_copy {
        perms.remove(Permissions::COPYABLE);
    }
    // La clave de dueño es al azar: con la misma clave las restricciones no servirían.
    let mut owner = [0u8; 16];
    OsRng.fill_bytes(&mut owner);
    let owner: String = owner.iter().map(|b| format!("{b:02x}")).collect();
    let f: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), f)]),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: &owner,
        user_password: pw,
        permissions: perms,
    })
    .msg("No pude cifrar")?;
    d.encrypt(&state).msg("No pude cifrar")
}

/// Pone `cols × rows` páginas en cada hoja.
pub fn nup(bytes: &[u8], cols: usize, rows: usize, sheet: (f32, f32)) -> Res<Vec<u8>> {
    let mut d = Document::load_mem(bytes).msg("No pude releer el PDF")?;
    let ids: Vec<ObjectId> = d.page_iter().collect();
    let tree = d.catalog().and_then(|c| c.get(b"Pages")).and_then(|p| p.as_reference()).msg("PDF sin páginas")?;
    let (sw, sh) = (sheet.0 as f64, sheet.1 as f64);
    let (cw, ch, pad) = (sw / cols as f64, sh / rows as f64, 8.0);
    let mut kids: Vec<Object> = vec![];
    for group in ids.chunks(cols * rows) {
        let mut ops = vec![];
        let mut xo = Dictionary::new();
        for (i, pid) in group.iter().enumerate() {
            let g = geom(&d, *pid);
            let (bw, bh) = (g.bbox[2] - g.bbox[0], g.bbox[3] - g.bbox[1]);
            let (bw, bh) = if g.rotate % 180 == 90 { (bh, bw) } else { (bw, bh) };
            let form = dictionary! {
                "Type" => "XObject", "Subtype" => "Form", "BBox" => g.bbox.map(num).to_vec(),
                "Resources" => own_resources(&d, *pid)
            };
            let body = d.get_page_content(*pid);
            let form = d.add_object(Stream::new(form, body));
            let name = format!("P{i}");
            xo.set(name.clone(), form);
            let k = ((cw - 2.0 * pad) / bw).min((ch - 2.0 * pad) / bh);
            let (col, row) = ((i % cols) as f64, (i / cols) as f64);
            let (x, y) = (col * cw + (cw - bw * k) / 2.0, row * ch + (ch - bh * k) / 2.0);
            let m = g.to_base.then(Mat::scale(k, k)).then(Mat::translate(x, y)).then(Mat([1.0, 0.0, 0.0, -1.0, 0.0, sh]));
            ops.extend([op("q", &[]), m.op(), Operation::new("Do", vec![Object::Name(name.into_bytes())]), op("Q", &[])]);
        }
        let c = d.add_object(Stream::new(Dictionary::new(), Content { operations: ops }.encode().msg("n-up")?));
        kids.push(d.add_object(dictionary! {
            "Type" => "Page", "Parent" => tree, "MediaBox" => vec![num(0.0), num(0.0), num(sw), num(sh)],
            "Resources" => dictionary! { "XObject" => xo }, "Contents" => c
        }).into());
    }
    let count = kids.len() as i64;
    d.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into());
    d.prune_objects();
    d.compress();
    let mut out = vec![];
    d.save_modern(&mut out).msg("No pude escribir el PDF")?;
    Ok(out)
}
