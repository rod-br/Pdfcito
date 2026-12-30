//! Reescribir renglones que ya venían en el PDF: con su misma letra o, si no alcanza, como cuadro de texto.
use super::content::{Obj, ObjKind, PageContent};
use super::find::{self, Hit, Part, Spot, Words};
use super::model::*;
use super::{Res, export, fonts};
use std::sync::Arc;

/// Contenido de una página de un archivo.
pub type Read<'a> = &'a dyn Fn(u32, usize) -> Option<Arc<PageContent>>;

/// Un renglón del PDF, en su lugar o ya suelto como capa.
pub struct Line {
    pub pc: Arc<PageContent>,
    pub edit: ObjEdit,
    pub rect: [f32; 4],
    /// Giro que se le dio, aparte del que ya traía.
    pub angle: f32,
    /// Cuánto se agrandó respecto del archivo.
    pub k: (f32, f32),
}
/// Caja de un objeto original en la hoja, con sus cambios.
pub fn obj_rect(p: &Page, pc: &PageContent, i: usize) -> [f32; 4] {
    let r = match p.edit(i) {
        Some(e) => e.apply(pc.natural(e)),
        None => pc.objects.get(i).map_or([0.0; 4], |o| o.rect),
    };
    [r[0] * p.xf.s + p.xf.dx, r[1] * p.xf.s + p.xf.dy, r[2] * p.xf.s, r[3] * p.xf.s]
}
/// Un corrimiento a lo ancho, visto desde algo girado.
fn along(x: f32, angle: f32) -> (f32, f32) {
    let (s, c) = angle.to_radians().sin_cos();
    (x * c, x * s)
}

impl Line {
    pub fn of(p: &Page, s: Spot, read: Read) -> Option<Line> {
        let line = match s {
            Spot::Obj(o) => {
                let PageKind::Pdf { src, index } = p.kind else { return None };
                let pc = read(src, index)?;
                let edit = p.edit(o).cloned().unwrap_or(ObjEdit::new(o));
                Line { rect: obj_rect(p, &pc, o), angle: edit.angle, k: (p.xf.s * edit.s.0, p.xf.s * edit.s.1), pc, edit }
            }
            Spot::El(id) => {
                let e = p.elements.iter().find(|e| e.id == id)?;
                let Kind::Object { src, index, edit } = &e.kind else { return None };
                let pc = read(*src, *index)?;
                let n = pc.natural(edit);
                Line { rect: e.rect, angle: e.angle, k: (e.rect[2] / n[2].max(0.01), e.rect[3] / n[3].max(0.01)), pc, edit: (**edit).clone() }
            }
            Spot::Ghost(_) => return None,
        };
        matches!(line.pc.objects.get(line.edit.obj)?.kind, ObjKind::Text { .. }).then_some(line)
    }
    pub fn obj(&self) -> &Obj {
        &self.pc.objects[self.edit.obj]
    }
    pub fn text(&self) -> String {
        let ObjKind::Text { text, .. } = &self.obj().kind else { return String::new() };
        self.edit.text.clone().unwrap_or_else(|| text.trim_end().into())
    }
    /// De qué lado se apoya: 0 la izquierda, 0,5 el centro y 1 la derecha.
    pub fn side(&self) -> f32 {
        self.pc.side(self.edit.obj)
    }
    /// El mismo renglón como cuadro de texto, con la letra más parecida: caja, giro y contenido.
    fn boxed(&self, text: String) -> ([f32; 4], f32, Kind) {
        let o = self.obj();
        let ObjKind::Text { font, size, angle, .. } = &o.kind else { unreachable!("sólo hay renglones de texto") };
        let (r, side) = (self.rect, self.side());
        let align = if side == 0.0 { Align::Left } else if side == 1.0 { Align::Right } else { Align::Center };
        let style = TextStyle { font: fonts::similar(font), size: size * self.k.1, color: self.edit.color.unwrap_or(o.color), align, ..Default::default() };
        let face = fonts::face(&style.font);
        let (w, h) = (fonts::width(&face, style.size, &text) + 2.0, style.size * style.line);
        // Se apoya en el mismo renglón base; si venía torcido, comparte el centro.
        let (mut x, mut y) = (0.0, 0.0);
        if angle.abs() < 0.5 {
            let base = (h - (face.ascent - face.descent) * style.size) / 2.0 + face.ascent * style.size;
            (x, y) = ((side - 0.5) * (r[2] - w), o.ascent * self.k.1 - base + (h - r[3]) / 2.0);
        }
        let (a, b) = (along(x, self.angle), along(y, self.angle + 90.0));
        let c = (r[0] + r[2] / 2.0 + a.0 + b.0, r[1] + r[3] / 2.0 + a.1 + b.1);
        ([c.0 - w / 2.0, c.1 - h / 2.0, w, h], angle + self.angle, Kind::Text { text, style })
    }
}

/// Lo que venía pegado atrás en la misma línea se corre: ni queda pisado ni deja un hueco.
fn push(p: &mut Page, l: &Line, dx: f32) {
    // Si ya se lo sacó de la línea, nadie lo sigue.
    if dx.abs() < 0.01 || l.angle != 0.0 || l.edit.d.1 != 0.0 { return }
    for o in l.pc.tail(l.edit.obj) {
        if p.edit(o).is_some_and(|e| e.angle != 0.0 || e.d.1 != 0.0 || e.locked) { break }
        p.edit_mut(o).d.0 += dx / p.xf.s;
    }
}

/// Pasa un renglón a un cuadro de texto común. Devuelve su capa.
pub fn convert(p: &mut Page, s: Spot, text: Option<&str>, read: Read, id: &mut dyn FnMut() -> u64) -> Option<u64> {
    let l = Line::of(p, s, read)?;
    let same = text.is_none();
    let (rect, angle, kind) = l.boxed(text.map_or_else(|| l.text(), str::to_string));
    match s {
        Spot::Obj(o) => {
            let id = id();
            let blend = (l.edit.blend != Blend::Normal).then_some(l.edit.blend);
            p.edit_mut(o).delete = true;
            p.elements.insert(p.below(), Element { angle, blend, opacity: l.edit.opacity, name: l.edit.name.clone(), ..Element::new(id, rect, kind) });
            if !same { push(p, &l, rect[2] - 2.0 - l.rect[2]) }
            Some(id)
        }
        Spot::El(id) => {
            let e = p.elements.iter_mut().find(|e| e.id == id)?;
            (e.rect, e.angle, e.kind) = (rect, angle, kind);
            Some(id)
        }
        Spot::Ghost(_) => None,
    }
}

/// Cambia el texto de un renglón, con su misma letra si alcanza. Devuelve la capa si pasó a ser un cuadro de texto.
pub fn rewrite(p: &mut Page, s: Spot, text: &str, read: Read, id: &mut dyn FnMut() -> u64) -> Option<u64> {
    let l = Line::of(p, s, read)?;
    if !l.pc.can_encode(l.edit.obj, text) { return convert(p, s, Some(text), read, id) }
    let new = l.pc.reworded(&l.edit, text);
    let w = l.pc.natural(&new)[2] * l.k.0;
    match s {
        Spot::Obj(o) => {
            *p.edit_mut(o) = new;
            if l.side() == 0.0 { push(p, &l, w - l.rect[2]) }
        }
        Spot::El(id) => {
            let e = p.elements.iter_mut().find(|e| e.id == id)?;
            // El lado donde se apoya queda donde estaba, aunque esté girado.
            let more = w - l.rect[2];
            let d = along(more * (0.5 - l.side()), l.angle);
            e.rect = [l.rect[0] + d.0 - more / 2.0, l.rect[1] + d.1, w, l.rect[3]];
            if let Kind::Object { edit, .. } = &mut e.kind { **edit = new }
        }
        Spot::Ghost(_) => {}
    }
    None
}

/// Cambia el alto de un cuadro según lo que dice. Crece hacia abajo, también si está girado.
pub fn settle(e: &mut Element) {
    let Kind::Text { text, style } = &e.kind else { return };
    let h = export::text_height(style, text, e.rect[2]);
    let more = h - e.rect[3];
    let d = along(more / 2.0, e.angle + 90.0);
    e.rect = [e.rect[0] + d.0, e.rect[1] + d.1 - more / 2.0, e.rect[2], h];
}

/// La caja `r`, con giro `angle`, cuando todo el rectángulo `whole` gira `by` grados sobre su centro.
fn carried(r: [f32; 4], angle: f32, whole: [f32; 4], by: f32) -> ([f32; 4], f32) {
    if by == 0.0 { return (r, angle) }
    let c = (whole[0] + whole[2] / 2.0, whole[1] + whole[3] / 2.0);
    let d = (r[0] + r[2] / 2.0 - c.0, r[1] + r[3] / 2.0 - c.1);
    let (a, b) = (along(d.0, by), along(d.1, by + 90.0));
    ([c.0 + a.0 + b.0 - r[2] / 2.0, c.1 + a.1 + b.1 - r[3] / 2.0, r[2], r[3]], angle + by)
}
/// Qué lugar de la hoja ocupan estas letras: una caja con su giro por renglón. `words` da los renglones de una página de un archivo.
pub fn boxes<'a>(p: &Page, x: &Part, words: &impl Fn(u32, usize) -> Option<&'a Words>, read: Read) -> Vec<([f32; 4], f32)> {
    let own = || if let PageKind::Pdf { src, index } = p.kind { words(src, index) } else { None };
    // Sin cambios alcanza con lo que ya se leyó: no hace falta volver a interpretar la página.
    let plain = |l: &find::Line| {
        let (r, a) = l.ruler.span(l.rect, l.rect, x.from, x.to);
        ([r[0] * p.xf.s + p.xf.dx, r[1] * p.xf.s + p.xf.dy, r[2] * p.xf.s, r[3] * p.xf.s], a)
    };
    match x.spot {
        Spot::Ghost(k) => return own().and_then(|w| w.0.get(k)).map(plain).into_iter().collect(),
        Spot::Obj(o) if p.edit(o).is_none_or(|e| e.is_noop()) => return own().and_then(|w| w.0.iter().find(|l| l.obj == Some(o))).map(plain).into_iter().collect(),
        Spot::El(id) => if let Some(e) = p.elements.iter().find(|e| e.id == id) && let Kind::Text { text, style } = &e.kind {
            return export::text_boxes(style, text, e.rect[2], x.from, x.to).into_iter().map(|b| carried([e.rect[0] + b[0], e.rect[1] + b[1], b[2], b[3]], 0.0, e.rect, e.angle)).collect();
        },
        _ => {}
    }
    let Some(l) = Line::of(p, x.spot, read) else { return vec![] };
    let (r, a) = l.pc.ruler(&l.edit).span(l.pc.natural(&l.edit), l.rect, x.from, x.to);
    vec![carried(r, a, l.rect, l.angle)]
}

/// Las capas que se crean lejos del documento llevan un número provisorio, de acá para arriba.
const LOOSE: u64 = 1 << 62;

/// Una hoja con lo encontrado ya cambiado, y dónde quedó lo nuevo.
pub struct Swap {
    page: Page,
    fresh: Vec<Part>,
}
impl Swap {
    /// La pone en su lugar en el documento. Devuelve dónde quedó lo nuevo.
    pub fn put(mut self, doc: &mut Doc, i: usize) -> Vec<Part> {
        for e in self.page.elements.iter_mut().filter(|e| e.id >= LOOSE) {
            let id = doc.id();
            self.fresh.iter_mut().filter(|x| x.spot == Spot::El(e.id)).for_each(|x| x.spot = Spot::El(id));
            e.id = id;
        }
        doc.pages[i] = self.page;
        self.fresh
    }
}
/// Cambia por `with` estos resultados de la hoja `i`.
pub fn swap(doc: &Doc, i: usize, hits: &[&Hit], with: &str, exact: bool) -> Res<Swap> {
    let mut p = doc.pages[i].clone();
    let own = if let PageKind::Pdf { src, index } = p.kind { Some((src, index)) } else { None };
    let loose = p.elements.iter().filter_map(|e| if let Kind::Object { src, index, .. } = e.kind { Some((src, index)) } else { None });
    let mut held: Vec<((u32, usize), Arc<PageContent>, Words)> = vec![];
    for k in own.into_iter().chain(loose) {
        if held.iter().any(|h| h.0 == k) { continue }
        let pc = doc.sources.get(&k.0).ok_or("Falta el archivo de esa hoja")?.content(k.1)?;
        let words = Words::of(&pc);
        held.push((k, pc, words));
    }
    let read = |src: u32, index: usize| held.iter().find(|h| h.0 == (src, index)).map(|h| h.1.clone());
    let words = |src: u32, index: usize| held.iter().find(|h| h.0 == (src, index)).map(|h| &h.2);
    let (mut next, mut fresh) = (LOOSE, vec![]);
    let mut id = || { next += 1; next };
    for c in find::swap(&find::pieces(&doc.pages[i], &find::off(doc), &words), hits, with, exact) {
        let (mut s, empty) = (c.spot, c.text.trim().is_empty());
        match s {
            Spot::Obj(o) if empty => {
                if let Some(l) = Line::of(&p, s, &read).filter(|l| l.side() == 0.0) { push(&mut p, &l, -l.rect[2]) }
                p.edit_mut(o).delete = true;
            }
            Spot::El(id) if empty => p.elements.retain(|e| e.id != id),
            Spot::El(id) if p.elements.iter().any(|e| e.id == id && matches!(e.kind, Kind::Text { .. })) => {
                let Some(e) = p.elements.iter_mut().find(|e| e.id == id) else { continue };
                if let Kind::Text { text, .. } = &mut e.kind { *text = c.text }
                settle(e);
            }
            _ => if let Some(id) = rewrite(&mut p, s, &c.text, &read, &mut id) { s = Spot::El(id) },
        }
        if !empty { fresh.extend(c.fresh.into_iter().map(|(from, to)| Part { spot: s, from, to })) }
    }
    p.tidy();
    Ok(Swap { page: p, fresh })
}
