//! Lo que se encuentra al buscar, pasado con resaltador sobre las hojas.
use super::*;
use crate::core::find::{self, Hit, Part, Query, Words};
use crate::core::lines;
use crate::ui::blend::around;
use crate::ui::fx::part;
use crate::ui::widgets::spring;
use std::f32::consts::PI;

/// Lo que ocupa un resultado en la hoja: cajas con su giro.
pub type Boxes = Vec<([f32; 4], f32)>;

struct Mark {
    boxes: Boxes,
    /// Desde qué parte de su largo se termina de pintar, y cuándo empieza.
    from: f32,
    born: f64,
}
impl Mark {
    fn shown(&self, now: f64) -> f32 {
        lerp(self.from, 1.0, ease(((now - self.born) as f32 / 0.24).clamp(0.0, 1.0)))
    }
}
/// El resultado en el que se está parado.
struct Here {
    page: u64,
    k: usize,
    /// Cuándo saltó. Espera a que la vista llegue hasta él.
    born: Option<f64>,
}

#[derive(Default)]
pub struct Found {
    /// Se está buscando: hay que leer todas las hojas.
    pub on: bool,
    /// Los renglones de cada página ya leída.
    words: HashMap<(u32, usize), Words>,
    pages: HashMap<u64, Vec<Mark>>,
    here: Option<Here>,
    /// Lo que dejó de estar: se despinta.
    gone: Vec<(u64, Boxes, f64)>,
    /// Lo recién reemplazado.
    fresh: Vec<(u64, Boxes, f64)>,
    /// Cuánto se ven las marcas.
    a: f32,
}
const MARK: Color32 = Color32::from_rgb(255, 226, 96);
const HERE: Color32 = Color32::from_rgb(255, 172, 72);
pub(super) const EDGE: Color32 = Color32::from_rgb(226, 104, 22);
const DONE: Color32 = Color32::from_rgb(150, 232, 146);
const LEAP: f32 = 0.36;

fn long(b: &Boxes) -> f32 {
    b.iter().map(|b| b.0[2]).sum::<f32>().max(0.1)
}
/// Las páginas de archivos que hay que leer para saber todo lo que dice una hoja.
fn keys(p: &Page) -> impl Iterator<Item = (u32, usize)> {
    let own = if let PageKind::Pdf { src, index } = p.kind { Some((src, index)) } else { None };
    own.into_iter().chain(p.elements.iter().filter_map(|e| if let Kind::Object { src, index, .. } = e.kind { Some((src, index)) } else { None }))
}
/// ¿Se ve esta caja, o quedó afuera del recorte o abajo de una censura?
fn seen(p: &Page, r: [f32; 4], own: bool) -> bool {
    let c = middle(r);
    let inside = |r: [f32; 4], a: f32| { let v = turn(c - middle(r), -a.to_radians()).abs(); v.x <= r[2] / 2.0 && v.y <= r[3] / 2.0 };
    inside([0.0, 0.0, p.size.0, p.size.1], 0.0) && !(own && p.elements.iter().any(|e| matches!(e.kind, Kind::Redact) && p.shown(e) && inside(e.rect, e.angle)))
}

impl Canvas {
    /// Lee las hojas que falten, de la que se ve para afuera.
    pub(super) fn unread(&self, doc: &Doc, want: &mut Vec<Want>) {
        if !self.found.on { return }
        let mut left: Vec<(usize, (u32, usize))> = doc.pages.iter().enumerate().flat_map(|(i, p)| keys(p).map(move |k| (i.abs_diff(self.current), k))).filter(|(_, k)| !self.found.words.contains_key(k)).collect();
        left.sort_unstable();
        left.dedup_by_key(|x| x.1);
        want.extend(left.into_iter().take(24).filter_map(|(_, (src, index))| Some(Want::Words(src, index, doc.sources.get(&src)?.clone()))));
    }
    pub(super) fn learn(&mut self, src: u32, index: usize, w: Words) {
        self.found.words.insert((src, index), w);
    }
    /// Ya se sabe todo lo que dice esta hoja.
    pub fn is_read(&self, p: &Page) -> bool {
        keys(p).all(|k| self.found.words.contains_key(&k))
    }
    /// ¿Hay algo escrito en esta hoja?
    pub fn has_text(&self, p: &Page) -> bool {
        keys(p).any(|k| self.found.words.get(&k).is_some_and(|w| !w.0.is_empty())) || p.elements.iter().any(|e| matches!(e.kind, Kind::Text { .. }))
    }
    fn boxes(&self, doc: &Doc, p: &Page, parts: &[Part]) -> Boxes {
        let read = |src: u32, index: usize| match self.contents.get(&(src, index)) { Some(c) => c.as_ref().ok().cloned(), None => doc.sources.get(&src)?.content(index).ok() };
        let mut out: Boxes = vec![];
        for (r, a) in parts.iter().flat_map(|x| lines::boxes(p, x, &|s, i| self.found.words.get(&(s, i)), &read)) {
            match out.last_mut() {
                // Una palabra partida en pedazos se marca de un solo trazo.
                Some((l, b)) if a == 0.0 && *b == 0.0 && (l[1] - r[1]).abs() < r[3] * 0.4 && (r[0] - l[0] - l[2]).abs() < r[3] * 0.6 => *l = unite(*l, r),
                _ => out.push((r, a)),
            }
        }
        out
    }
    /// Busca en una hoja y marca lo que encuentra. Los que siguen donde estaban se estiran; los nuevos entran de a uno.
    pub fn search(&mut self, doc: &Doc, p: &Page, q: &Query) -> Vec<Hit> {
        let words = |s: u32, i: usize| self.found.words.get(&(s, i));
        let mut hits = find::find(&find::pieces(p, &find::off(doc), &words), q);
        let mut new: Vec<Boxes> = vec![];
        hits.retain(|h| {
            let own = !matches!(h.parts[0].spot, find::Spot::El(_));
            let b = self.boxes(doc, p, &h.parts);
            let ok = b.iter().any(|b| seen(p, b.0, own));
            if ok { new.push(b) }
            ok
        });
        self.mark(p, new);
        hits
    }
    fn mark(&mut self, p: &Page, new: Vec<Boxes>) {
        let now = self.clock;
        let near = !theme::calm() && self.place(p).is_some_and(|tf| around(&tf.quad(tf.page(), 0.0)).intersects(self.rect));
        let f = &mut self.found;
        let at = |b: &Boxes| b[0].0[..2].iter().fold(0i64, |k, v| k << 24 ^ (v * 2.0).round() as i64);
        let mut was: HashMap<i64, Mark> = f.pages.remove(&p.id).unwrap_or_default().into_iter().map(|m| (at(&m.boxes), m)).collect();
        let marks: Vec<Mark> = new.into_iter().map(|boxes| {
            let (from, born) = match was.remove(&at(&boxes)) {
                Some(m) if m.boxes == boxes => (m.from, m.born),
                Some(m) => (m.shown(now) * long(&m.boxes) / long(&boxes), now),
                None => (0.0, now + (boxes[0].0[1] / p.size.1).clamp(0.0, 1.0) as f64 * 0.24),
            };
            Mark { boxes, from: if near { from } else { 1.0 }, born }
        }).collect();
        if near { f.gone.extend(was.into_values().map(|m| (p.id, m.boxes, now))) }
        if !marks.is_empty() { f.pages.insert(p.id, marks); }
    }
    /// Se deja de buscar algo: las marcas se despintan.
    pub fn unmark(&mut self) {
        let now = self.clock;
        let f = &mut self.found;
        f.here = None;
        for (page, marks) in f.pages.drain() {
            if self.views.contains_key(&page) && f.gone.len() < 400 { f.gone.extend(marks.into_iter().map(|m| (page, m.boxes, now))) }
        }
    }
    /// Lo recién reemplazado brilla un momento.
    pub fn flash(&mut self, doc: &Doc, i: usize, parts: &[Part]) {
        let p = &doc.pages[i];
        for x in parts.iter().take(200) {
            let b = self.boxes(doc, p, std::slice::from_ref(x));
            if !b.is_empty() { self.found.fresh.push((p.id, b, self.clock)) }
        }
    }
    /// Dónde cae un resultado en la pantalla cuando la vista termine de moverse.
    fn landing(&self, doc: &Doc, i: usize, k: usize) -> Option<Rect> {
        let (p, (c, s)) = (&doc.pages[i], *self.targets(doc, None).get(i)?);
        let tf = Tf { c: self.view.center() + (c - self.to) * self.zoom_to, size: p.size, k: s * self.zoom_to, ang: p.turns as f32 * std::f32::consts::FRAC_PI_2 };
        let m = self.found.pages.get(&p.id)?.get(k)?;
        Some(m.boxes.iter().map(|(r, a)| around(&tf.quad(*r, *a))).fold(Rect::NOTHING, Rect::union))
    }
    /// Qué parte de la mesa está libre para mirar un resultado: arriba está la barra de búsqueda y abajo la de hojas.
    fn open(&self, top: f32) -> Rect {
        let v = self.view;
        Rect::from_min_max(v.min + vec2(14.0, top.min(v.height() * 0.4)), v.max - vec2(24.0, 70.0f32.min(v.height() * 0.2)))
    }
    /// La primera hoja de la que se ve algo.
    pub fn top_page(&self, doc: &Doc, top: f32) -> usize {
        let y = self.to.y + (self.open(top).top() - self.view.center().y) / self.zoom_to;
        self.targets(doc, None).iter().zip(&doc.pages).position(|((c, k), p)| c.y + p.shown_size().1 * k / 2.0 > y).unwrap_or(0)
    }
    /// ¿El resultado `k` de la hoja `i` está a la vista o más abajo?
    pub fn ahead(&self, doc: &Doc, i: usize, k: usize, top: f32) -> bool {
        self.landing(doc, i, k).is_some_and(|r| r.bottom() > self.open(top).top())
    }
    pub fn in_sight(&self, doc: &Doc, i: usize, k: usize, top: f32) -> bool {
        self.landing(doc, i, k).is_some_and(|r| self.open(top).contains(r.center()))
    }
    /// Se para en un resultado. Si no se ve cómodo, la vista va hasta él.
    pub fn go(&mut self, doc: &Doc, i: usize, k: usize, top: f32) {
        self.found.here = Some(Here { page: doc.pages[i].id, k, born: None });
        let (Some(r), v) = (self.landing(doc, i, k), self.open(top)) else { return };
        // Un poco más arriba del medio, que es donde se mira.
        if r.top() < v.top() || r.bottom() > v.bottom() { self.to.y += (r.center().y - v.top() - v.height() * 0.4) / self.zoom_to }
        let x = (r.right() - v.right()).max(0.0).min((r.left() - v.left()).max(0.0)) + (r.left() - v.left()).min(0.0);
        self.to.x += x / self.zoom_to;
        if self.mode == Mode::Organize { self.current = i }
    }
    /// No hay ninguno elegido.
    pub fn nowhere(&mut self) { self.found.here = None }

    pub(super) fn glow(&mut self, ui: &Ui, doc: &Doc, tfs: &[Tf], visible: &[usize], fonts: &mut Fonts, now: f64) {
        let ctx = ui.ctx();
        self.found.a = spring(ctx, Id::unique("buscado"), self.found.on as u8 as f32, 18.0, 0.0);
        self.found.gone.retain(|g| now - g.2 < 0.16);
        self.found.fresh.retain(|g| now - g.2 < 1.5);
        let arrived = (self.pos - self.to).length() * self.zoom < 12.0;
        if let Some(h) = self.found.here.as_mut().filter(|h| h.born.is_none() && arrived) { h.born = Some(if theme::calm() { -9.0 } else { now }) }
        let f = &self.found;
        if f.a < 0.01 && !f.on { if !f.pages.is_empty() { self.unmark() } return }
        let paint = ui.painter().with_clip_rect(self.rect);
        // Sobre papel claro se multiplica, como un resaltador de verdad: la letra queda negra.
        let (mut light, mut dark): (Vec<(Rect, [Pos2; 4], Color32)>, Vec<_>) = Default::default();
        let mut edge = vec![];
        let mut moving = !f.gone.is_empty() || !f.fresh.is_empty();
        for &i in visible {
            let Some(p) = doc.pages.get(i) else { continue };
            // Lo que se está arrastrando va arriba de todo: sus marcas se verían a través de las demás.
            if matches!(self.drag, Some(Drag::Pages { .. })) && self.picked.contains(&p.id) { continue }
            let tf = tfs[i];
            // El papel se mira arriba y abajo del renglón: en el medio están las letras.
            let dim = |r: [f32; 4], a: f32| {
                let (u, v) = (Vec2::angled(a.to_radians()) * r[2] / 2.0, Vec2::angled(a.to_radians()).rot90() * r[3] * 0.8);
                let at = |i: i32| self.under(p, middle(r) + u * (i % 3 - 1) as f32 + v * (i / 3 * 2 - 1) as f32);
                (0..6).map(at).map(|[r, g, b]| 0.3 * r as f32 + 0.59 * g as f32 + 0.11 * b as f32).sum::<f32>() < 140.0 * 6.0
            };
            let clip = around(&tf.quad(tf.page(), 0.0)).intersect(self.rect);
            // En una miniatura el renglón es un hilo: se engorda para que se note.
            let thick = |r: [f32; 4]| { let (a, b) = ((5.0 / tf.k - r[2]).max(1.6 / tf.k) / 2.0, (4.0 / tf.k - r[3]).max(1.0 / tf.k) / 2.0); [r[0] - a, r[1] - b, r[2] + 2.0 * a, r[3] + 2.0 * b] };
            let mut put = |r: [f32; 4], a: f32, tf: Tf, c: Color32, me: bool| if dim(r, a) { dark.push((clip, tf.quad(thick(r), a), c.gamma_multiply(if me { 0.6 } else { 0.42 }))) } else { light.push((clip, tf.quad(thick(r), a), c)) };
            for (_, b, t) in f.gone.iter().filter(|g| g.0 == p.id) {
                for (r, a) in b { put(*r, *a, tf, MARK.gamma_multiply(1.0 - (now - t) as f32 / 0.16), false) }
            }
            for (_, b, t) in f.fresh.iter().filter(|g| g.0 == p.id) {
                let t = (now - t) as f32;
                for (r, a) in b { put(cut(*r, *a, r[2] * ease((t / 0.22).min(1.0))), *a, tf, DONE.gamma_multiply(1.0 - part(t, 0.6, 1.5)), true) }
            }
            let here = f.here.as_ref().filter(|h| h.page == p.id);
            for (k, m) in f.pages.get(&p.id).into_iter().flatten().enumerate() {
                let (shown, me) = (m.shown(now), here.filter(|h| h.k == k));
                moving |= shown < 1.0;
                if shown <= 0.0 { continue }
                // El actual salta de la hoja, con letra y todo.
                let t = me.map_or(9.0, |h| h.born.map_or(0.0, |b| (now - b) as f32));
                let leap = if t < LEAP { (t / LEAP * PI).sin() } else { 0.0 };
                let tone = if me.is_some() { mix(MARK, HERE, (t / 0.12).min(1.0)) } else { MARK };
                moving |= me.is_some() && t < 1.0;
                let mut left = shown * long(&m.boxes);
                for (r, a) in &m.boxes {
                    if left <= 0.0 { break }
                    let big = tf.about(middle(*r), 1.0 + 0.3 * leap * (60.0 / (r[2] * tf.k)).clamp(0.35, 1.0));
                    let r = if left < r[2] { cut(*r, *a, left) } else { *r };
                    left -= r[2];
                    if me.is_some() {
                        let q = big.quad(thick(r), *a);
                        if leap > 0.0 && level(&q) {
                            let b = around(&q);
                            paint.add(theme::shadow((16.0 * leap) as u8, (5.0 * leap) as i8, 0.3 * leap).as_shape(b, 4));
                            self.sheet(&paint.with_clip_rect(b.intersect(self.rect)), p, big, i + 1, doc.pages.len(), 1.0, fonts, true, now);
                        }
                        edge.push((clip, q));
                        put(r, *a, big, tone, true);
                    } else {
                        put(r, *a, tf, tone, false);
                    }
                }
            }
        }
        if !light.is_empty() {
            let all = light.iter().map(|x| x.0).fold(Rect::NOTHING, Rect::union);
            blend::group(&paint, all, f.a.min(1.0), Blend::Multiply, |q| light.iter().for_each(|(clip, quad, c)| swipe(&q.with_clip_rect(clip.intersect(q.clip_rect())), quad, *c)));
        }
        for (clip, quad, c) in &dark { swipe(&paint.with_clip_rect(*clip), quad, c.gamma_multiply(f.a.min(1.0))) }
        for (clip, q) in &edge {
            let s = Stroke::new(1.6, EDGE.gamma_multiply(f.a.min(1.0)));
            if level(q) { paint.with_clip_rect(clip.expand(3.0)).rect_stroke(around(q), soft(q), s, StrokeKind::Middle); } else { paint.with_clip_rect(clip.expand(3.0)).add(Shape::closed_line(q.to_vec(), s)); }
        }
        for (page, b, t) in &f.fresh {
            let Some(tf) = visible.iter().find(|i| doc.pages.get(**i).is_some_and(|p| p.id == *page)).map(|i| tfs[*i]) else { continue };
            let (t, r) = ((now - t) as f32, around(&tf.quad(b[0].0, b[0].1)));
            for (n, at) in [r.right_top(), r.left_bottom(), r.center_top()].into_iter().enumerate() {
                let u = part(t, 0.12 + n as f32 * 0.09, 0.62 + n as f32 * 0.09);
                if u > 0.0 && u < 1.0 && !theme::calm() { fx::star(&paint, at + vec2(0.0, -6.0 * u), (u * PI).sin() * r.height().clamp(5.0, 11.0) * 0.7, u * 1.6, pal().green) }
            }
        }
        if self.mode == Mode::Organize { self.tally(&paint, doc, tfs, visible) }
        if moving || self.found.a < 1.0 { ctx.request_repaint() }
    }
    /// En cada miniatura, cuántos hay.
    fn tally(&self, paint: &Painter, doc: &Doc, tfs: &[Tf], visible: &[usize]) {
        for &i in visible {
            let Some(p) = doc.pages.get(i) else { continue };
            let n = self.found.pages.get(&p.id).map_or(0, Vec::len);
            let a = spring(paint.ctx(), Id::unique(("cuantos", p.id)), (n > 0 && self.found.on) as u8 as f32, 18.0, 0.45);
            if a < 0.02 { continue }
            let up = around(&tfs[i].quad(tfs[i].page(), 0.0));
            let g = paint.layout_no_wrap(n.max(1).to_string(), theme::strong(12.0 * a), Color32::from_rgb(74, 38, 6));
            let r = Rect::from_center_size(up.right_top() + vec2(-3.0, 3.0), vec2((g.size().x + 12.0 * a).max(21.0 * a), 21.0 * a));
            paint.add(theme::shadow(8, 2, 0.2 * a.min(1.0)).as_shape(r, r.height() / 2.0));
            paint.rect_filled(r, r.height() / 2.0, HERE);
            paint.galley(r.center() - g.size() / 2.0, g, Color32::BLACK);
        }
    }
    /// A qué altura del documento cae cada resultado, y si es el actual.
    pub(super) fn ticks(&self, doc: &Doc) -> Vec<(f32, bool)> {
        let to = self.targets(doc, None);
        doc.pages.iter().zip(to).filter_map(|(p, t)| Some((p, t, self.found.pages.get(&p.id)?))).flat_map(|(p, (c, k), m)| {
            let tf = Tf { c: c.to_pos2(), size: p.size, k, ang: p.turns as f32 * std::f32::consts::FRAC_PI_2 };
            m.iter().enumerate().map(move |(k, m)| { let c = middle(m.boxes[0].0); (tf.to(c.x, c.y).y, self.found.here.as_ref().is_some_and(|h| h.page == p.id && h.k == k)) })
        }).collect()
    }
    /// Cuánto se ven las marcas.
    pub(super) fn lit(&self) -> f32 { self.found.a }
}
/// Derecho en la pantalla, para el lado que sea.
fn level(q: &[Pos2; 4]) -> bool {
    let d = q[1] - q[0];
    d.x.abs().min(d.y.abs()) < 0.4
}
fn soft(q: &[Pos2; 4]) -> f32 { (around(q).size().min_elem() * 0.2).min(4.0) }
/// Una pasada de resaltador.
fn swipe(p: &Painter, q: &[Pos2; 4], c: Color32) {
    if level(q) { p.rect_filled(around(q), soft(q), c); } else { p.add(Shape::convex_polygon(q.to_vec(), c, Stroke::NONE)); }
}
/// La misma caja con otro largo: el comienzo no se mueve.
fn cut(r: [f32; 4], angle: f32, w: f32) -> [f32; 4] {
    let d = Vec2::angled(angle.to_radians()) * (w - r[2]) / 2.0;
    [r[0] + (r[2] - w) / 2.0 + d.x, r[1] + d.y, w, r[3]]
}
