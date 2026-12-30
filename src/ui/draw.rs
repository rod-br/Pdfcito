//! Cómo se ve cada capa: figura, sombra y fusión. Lo usan el lienzo, el panel de capas y las vistas previas.
use super::blend;
use super::jobs::{Want, What};
use super::theme::{self, Fonts, mix, pal};
use super::widgets::rgb;
use crate::core::Res;
use crate::core::export::{self, Outline};
use crate::core::fonts;
use crate::core::images::Tweaks;
use crate::core::model::*;
use eframe::egui::{
    self, Align2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, TextureOptions, Vec2, emath::TSTransform, epaint::TextShape,
    pos2, text::LayoutJob, vec2,
};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Cuánto se distingue un color sobre otro, de 1 (nada) a 21.
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let lum = |c: Rgb| { let [r, g, b] = c.map(|v| (v as f32 / 255.0).powf(2.2)); 0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05 };
    let (a, b) = (lum(a), lum(b));
    a.max(b) / a.min(b)
}

/// De espacio base de la página a pantalla.
#[derive(Clone, Copy)]
pub struct Tf {
    pub c: Pos2,
    pub size: (f32, f32),
    pub k: f32,
    pub ang: f32,
}
impl Tf {
    pub fn to(&self, x: f32, y: f32) -> Pos2 {
        self.c + turn(vec2(x - self.size.0 / 2.0, y - self.size.1 / 2.0) * self.k, self.ang)
    }
    pub fn back(&self, p: Pos2) -> Vec2 {
        turn(p - self.c, -self.ang) / self.k + vec2(self.size.0, self.size.1) / 2.0
    }
    pub fn quad(&self, r: [f32; 4], angle: f32) -> [Pos2; 4] {
        corners(r, angle).map(|p| self.to(p.x, p.y))
    }
    pub fn page(&self) -> [f32; 4] {
        [0.0, 0.0, self.size.0, self.size.1]
    }
    /// La misma vista, agrandada `s` veces alrededor de un punto de la hoja.
    pub fn about(self, q: Vec2, s: f32) -> Tf {
        let d = turn((q - vec2(self.size.0, self.size.1) / 2.0) * self.k, self.ang);
        Tf { c: self.c + d * (1.0 - s), k: self.k * s, ..self }
    }
}
pub fn turn(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}
pub fn middle(r: [f32; 4]) -> Vec2 {
    vec2(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}
/// Esquinas de un rectángulo girado, en el sentido del reloj desde arriba a la izquierda.
pub fn corners(r: [f32; 4], angle: f32) -> [Vec2; 4] {
    let c = middle(r);
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| c + turn(vec2(r[2] / 2.0 * a, r[3] / 2.0 * b), angle.to_radians()))
}
/// Caja derecha que contiene a un rectángulo girado.
pub fn hull(r: [f32; 4], angle: f32) -> [f32; 4] {
    if angle == 0.0 { return r }
    let q = corners(r, angle);
    let f = |g: fn(f32, f32) -> f32, z: f32, k: fn(&Vec2) -> f32| q.iter().map(k).fold(z, g);
    let (x0, y0) = (f(f32::min, f32::MAX, |p| p.x), f(f32::min, f32::MAX, |p| p.y));
    [x0, y0, f(f32::max, f32::MIN, |p| p.x) - x0, f(f32::max, f32::MIN, |p| p.y) - y0]
}
pub fn unite(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
    [x, y, (a[0] + a[2]).max(b[0] + b[2]) - x, (a[1] + a[3]).max(b[1] + b[3]) - y]
}
pub fn grow(r: [f32; 4], a: f32) -> [f32; 4] {
    [r[0] - a, r[1] - a, r[2] + 2.0 * a, r[3] + 2.0 * a]
}

/// Escala de dibujo, en saltos: acercarse un poco no obliga a dibujar todo de nuevo.
pub fn crisp(k: f32, size: (f32, f32), side: f32) -> u32 {
    let max = (side.min(8192.0) / size.0.max(size.1).max(1.0)).min((24e6 / (size.0 * size.1).max(1.0)).sqrt());
    let s = [0.2f32, 0.4, 0.75, 1.0, 1.5, 2.0, 3.0, 4.5, 7.0].into_iter().find(|s| *s >= k * 0.98).unwrap_or(9.0).min(max);
    (s * 100.0).max(4.0) as u32
}

struct Skin {
    tex: TextureHandle,
    scale: u32,
    pad: f32,
    seen: u64,
}
const IMAGE: u8 = 0;
const PIECE: u8 = 1;
const SHADOW: u8 = 2;

/// Texturas de lo que no se dibuja con trazos: fotos, objetos originales y sombras.
#[derive(Default)]
pub struct Art {
    ready: HashMap<u64, Option<Skin>>,
    /// Última textura lista de cada capa: se ve hasta que llega la nueva.
    last: HashMap<(u8, u64), u64>,
}

fn mark(what: u8, f: impl FnOnce(&mut std::hash::DefaultHasher)) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    what.hash(&mut h);
    f(&mut h);
    h.finish()
}
fn photo_mark(asset: u32, t: Option<&Tweaks>) -> u64 {
    mark(IMAGE, |h| { asset.hash(h); if let Some(t) = t { format!("{t:?}").hash(h) } })
}
fn tuned(e: &Element) -> Option<&Tweaks> {
    e.adjust.as_ref().filter(|t| **t != Tweaks::default())
}
/// Huella de una capa por dentro: no mira dónde está, cuánto gira ni cómo se mezcla.
fn look(what: u8, e: &Element, n: usize, total: usize) -> u64 {
    mark(what, |h| {
        match &e.kind {
            // Los trazos son miles de puntos y nunca cambian adentro de su Arc.
            Kind::Ink { strokes, color, width } => (Arc::as_ptr(strokes) as usize, color, width.to_bits()).hash(h),
            Kind::Text { text, style } => format!("{}{style:?}", expand(text, n, total)).hash(h),
            k => format!("{k:?}").hash(h),
        }
        (e.rect[2].to_bits(), e.rect[3].to_bits(), e.round.to_bits()).hash(h);
        format!("{:?}{:?}", e.border, e.adjust).hash(h);
        if let (SHADOW, Some(s)) = (what, &e.shadow) { s.blur.to_bits().hash(h) }
    })
}

impl Art {
    pub fn receive(&mut self, ctx: &egui::Context, hash: u64, scale: u32, img: Res<(egui::ColorImage, f32)>) {
        let skin = img.ok().map(|(i, pad)| Skin { tex: ctx.load_texture("capa", i, TextureOptions::LINEAR), scale, pad, seen: ctx.cumulative_pass_nr() });
        if skin.is_some() || !self.ready.contains_key(&hash) { self.ready.insert(hash, skin); }
    }
    fn find(&self, what: u8, owner: u64, hash: u64) -> Option<&Skin> {
        self.ready.get(&hash).or_else(|| self.ready.get(self.last.get(&(what, owner))?))?.as_ref()
    }
    /// Anota que se usa. Falso si hay que pedirla.
    fn have(&mut self, what: u8, owner: u64, hash: u64, scale: u32, pass: u64) -> bool {
        match self.ready.get_mut(&hash) {
            Some(Some(s)) => {
                s.seen = pass;
                self.last.insert((what, owner), hash);
                s.scale >= scale && s.scale <= scale * 4
            }
            // Ya falló: insistir en cada cuadro no lo arregla.
            Some(None) => true,
            None => false,
        }
    }
    /// Pide lo que le falta a una capa para verse nítida con `k` píxeles por punto.
    #[allow(clippy::too_many_arguments)]
    pub fn want(&mut self, e: &Element, doc: &Arc<Doc>, k: f32, n: usize, total: usize, pass: u64, side: f32, want: &mut Vec<Want>) {
        let mut ask = |hash, scale, what| want.push(Want::Tile { hash, scale, doc: doc.clone(), what });
        match &e.kind {
            Kind::Image { asset } => {
                let t = tuned(e);
                let h = photo_mark(*asset, t);
                if !self.have(IMAGE, e.id, h, 100, pass) {
                    if let Some(a) = doc.assets.get(asset) { ask(h, 100, What::Image(a.clone(), t.cloned())) }
                }
            }
            Kind::Object { .. } => {
                let (h, s) = (look(PIECE, e, n, total), crisp(k, (e.rect[2] + 8.0, e.rect[3] + 8.0), side.min(4096.0)));
                if !self.have(PIECE, e.id, h, s, pass) { ask(h, s, What::Piece(Box::new(e.clone()))) }
            }
            _ => {}
        }
        if let Some(s) = e.shadow.filter(|s| s.alpha > 0.0) {
            let h = look(SHADOW, e, n, total);
            if !self.have(SHADOW, e.id, h, 100, pass) { ask(h, 100, What::Shadow(Box::new(e.clone()), s, n, total)) }
        }
    }
    /// Olvida lo que hace rato no se ve.
    pub fn sweep(&mut self, pass: u64) {
        if self.ready.len() > 120 {
            self.ready.retain(|_, s| s.as_ref().is_some_and(|s| s.seen + 400 > pass));
            self.last.retain(|_, h| self.ready.contains_key(h));
        }
    }
    pub fn photo(&self, asset: u32) -> Option<&TextureHandle> {
        Some(&self.ready.get(&photo_mark(asset, None))?.as_ref()?.tex)
    }
    /// ¿Ya se puede dibujar esta capa suelta?
    pub fn piece_ready(&self, e: &Element) -> bool {
        self.find(PIECE, e.id, look(PIECE, e, 0, 0)).is_some()
    }
}

/// Con qué se pinta una hoja.
pub struct Brush<'a> {
    pub art: &'a Art,
    pub fonts: &'a mut Fonts,
    pub n: usize,
    pub total: usize,
    /// La cámara se está moviendo: las letras usan tamaños redondos y no se rehacen en cada cuadro.
    pub moving: bool,
}

impl Brush<'_> {
    /// Una capa completa: sombra, mezcla y figura.
    pub fn layer(&mut self, p: &Painter, tf: Tf, e: &Element, mode: Blend, alpha: f32) {
        if alpha <= 0.002 { return }
        if let Some(s) = e.shadow.filter(|s| s.alpha > 0.0) {
            if let Some(k) = self.art.find(SHADOW, e.id, look(SHADOW, e, self.n, self.total)) {
                let d = turn(vec2(s.dx, s.dy) * tf.k, tf.ang);
                let q = tf.quad(grow(e.rect, k.pad), e.angle).map(|q| q + d);
                p.add(mesh(&q, &k.tex, rgb(s.color).gamma_multiply(s.alpha * alpha)));
            }
        }
        // Una sola pieza sin nada encimado no necesita mezclarse aparte.
        let plain = match &e.kind {
            Kind::Image { .. } => e.border.is_none(),
            Kind::Highlight { .. } | Kind::Adjust { .. } | Kind::Redact | Kind::Object { .. } => true,
            _ => false,
        };
        if plain && mode == Blend::Normal { return self.figure(p, tf, e, alpha) }
        let r = if let Kind::Adjust { .. } = e.kind { tf.page() } else { grow(e.rect, e.bleed()) };
        blend::group(p, blend::around(&tf.quad(r, if r == tf.page() { 0.0 } else { e.angle })).expand(2.0), alpha, mode, |p| self.figure(p, tf, e, 1.0));
    }

    /// Sólo el dibujo, sin mezcla ni sombra.
    pub fn figure(&mut self, p: &Painter, tf: Tf, e: &Element, op: f32) {
        let [_, _, w, h] = e.rect;
        let c = middle(e.rect);
        let at = |lx: f32, ly: f32| {
            let q = c + turn(vec2(lx - w / 2.0, ly - h / 2.0), e.angle.to_radians());
            tf.to(q.x, q.y)
        };
        let fill = |col: Color32| Shape::convex_polygon(tf.quad(e.rect, e.angle).to_vec(), col, Stroke::NONE);
        let waiting = |p: &Painter| {
            // Late hasta que llega la textura.
            let t = if theme::calm() { 0.0 } else { p.ctx().input(|i| i.time) as f32 };
            p.add(fill(Color32::from_gray(216).gamma_multiply(op * (0.45 + 0.2 * (t * 5.0).sin()))));
            p.ctx().request_repaint();
        };
        match &e.kind {
            Kind::Image { asset } => match self.art.find(IMAGE, e.id, photo_mark(*asset, tuned(e))) {
                Some(k) => {
                    let tint = Color32::WHITE.gamma_multiply(op);
                    if e.round > 0.0 {
                        let mut m = Mesh::with_texture(k.tex.id());
                        let mut v = |x: f32, y: f32| m.vertices.push(egui::epaint::Vertex { pos: at(x, y), uv: pos2(x / w, y / h), color: tint });
                        v(w / 2.0, h / 2.0);
                        let o = rounded(w, h, e.round);
                        o.iter().for_each(|q| v(q.0, q.1));
                        let n = o.len() as u32;
                        (0..n).for_each(|i| m.add_triangle(0, 1 + i, 1 + (i + 1) % n));
                        p.add(m);
                    } else {
                        p.add(mesh(&tf.quad(e.rect, e.angle), &k.tex, tint));
                    }
                    if let Some((c, lw)) = e.border.filter(|b| b.1 > 0.0) {
                        p.add(Shape::closed_line(rounded(w, h, e.round).iter().map(|q| at(q.0, q.1)).collect(), Stroke::new(lw * tf.k, rgb(c).gamma_multiply(op))));
                    }
                }
                None => waiting(p),
            },
            Kind::Object { .. } => match self.art.find(PIECE, e.id, look(PIECE, e, self.n, self.total)) {
                Some(k) => { p.add(mesh(&tf.quad(grow(e.rect, k.pad), e.angle), &k.tex, Color32::WHITE.gamma_multiply(op))); }
                None => waiting(p),
            },
            Kind::Adjust { color } => { p.add(Shape::convex_polygon(tf.quad(tf.page(), 0.0).to_vec(), rgb(*color).gamma_multiply(op), Stroke::NONE)); }
            Kind::Highlight { color } => { p.add(fill(rgb(*color).gamma_multiply(op))); }
            Kind::Redact => { p.add(fill(Color32::BLACK)); }
            Kind::Ink { strokes, color, width } => {
                for s in strokes.iter() { ink(p, s.iter().map(|q| (at(q[0] * w, q[1] * h), width * q[2] * tf.k)), rgb(*color).gamma_multiply(op)) }
            }
            Kind::Shape { shape, stroke, width, fill: inner, flip } => {
                let st = Stroke::new(width * tf.k, stroke.map_or(Color32::TRANSPARENT, |c| rgb(c).gamma_multiply(op)));
                for o in export::shape_lines(*shape, w as f64, h as f64, *width as f64, *flip) {
                    let closed: Vec<Pos2> = match o {
                        Outline::Poly(pts) => {
                            let pts: Vec<_> = pts.iter().map(|q| (at(q.0 as f32, q.1 as f32), st.width)).collect();
                            ink(p, pts.into_iter(), st.color);
                            continue;
                        }
                        Outline::Rect => rounded(w, h, e.round).iter().map(|q| at(q.0, q.1)).collect(),
                        Outline::Ellipse => (0..72).map(|i| { let a = i as f32 / 72.0 * std::f32::consts::TAU; at(w / 2.0 * (1.0 + a.cos()), h / 2.0 * (1.0 + a.sin())) }).collect(),
                    };
                    if let Some(f) = inner { p.add(Shape::convex_polygon(closed.clone(), rgb(*f).gamma_multiply(op), Stroke::NONE)); }
                    if stroke.is_some() && *width > 0.0 { p.add(Shape::closed_line(closed, st)); }
                }
            }
            Kind::Text { text, style } => {
                if let Some(b) = style.bg { p.add(fill(rgb(b).gamma_multiply(op))); }
                let fam = self.fonts.family(p.ctx(), &style.font);
                let face = fonts::face(&style.font);
                let col = rgb(style.color).gamma_multiply(op);
                let ang = tf.ang + e.angle.to_radians();
                let real = style.size * tf.k;
                let q = if self.moving { 2f32.powf((real.log2() * 2.0).round() / 2.0) } else { real }.clamp(1.0, 400.0);
                for (line, lx, base, lw) in export::text_lines(style, &expand(text, self.n, self.total), w) {
                    if line.trim().is_empty() { continue }
                    let g = galley(p, &line, fam.clone(), q, col, lw * q / style.size);
                    let asc = g.rows.first().and_then(|r| r.glyphs.first()).map_or(face.ascent * q, |g| g.pos.y);
                    let start = at(lx, base) - turn(vec2(0.0, asc * real / q), ang);
                    let mut t = TextShape::new(Pos2::ZERO, g, col).with_angle(ang);
                    t.transform(TSTransform::new(start.to_vec2(), real / q));
                    p.add(t);
                    if style.underline {
                        let th = style.size * style.line * 0.05;
                        p.line_segment([at(lx, base + th * 1.9), at(lx + lw, base + th * 1.9)], Stroke::new(th * tf.k, col));
                    }
                }
            }
        }
    }

    /// La capa entera acomodada en un recuadro chico, para las listas.
    pub fn mini(&mut self, p: &Painter, r: Rect, e: &Element) {
        let c = pal();
        match &e.kind {
            Kind::Text { style, .. } => {
                let fam = self.fonts.family(p.ctx(), &style.font);
                let col = rgb(style.color);
                // Un color que no se distingue del fondo se muestra con la tinta de la interfaz.
                let far = |a: Color32, b: Color32| (0..3).map(|i| a[i].abs_diff(b[i]) as u32).sum::<u32>();
                let col = if far(col, c.sunken) < 90 { c.ink } else { col };
                p.text(r.center(), Align2::CENTER_CENTER, "Aa", egui::FontId::new(r.height() * 0.62, fam), col);
            }
            Kind::Adjust { color } => {
                let (o, k) = (r.center(), r.height() * 0.36);
                p.circle(o, k, rgb(*color), Stroke::new(1.5, c.ink));
                let half: Vec<Pos2> = (0..=16).map(|i| o + Vec2::angled(std::f32::consts::PI * (0.5 + i as f32 / 16.0)) * k).collect();
                p.add(Shape::convex_polygon(half, c.ink, Stroke::NONE));
            }
            _ => {
                let b = hull(e.rect, e.angle);
                let k = ((r.width() - 5.0) / b[2].max(1.0)).min((r.height() - 5.0) / b[3].max(1.0));
                let m = middle(e.rect);
                // Los trazos finitos desaparecerían a esta escala.
                let mut thick;
                let e = match &e.kind {
                    Kind::Shape { width, .. } | Kind::Ink { width, .. } if width * k < 1.4 => {
                        thick = e.clone();
                        if let Kind::Shape { width, .. } | Kind::Ink { width, .. } = &mut thick.kind { *width = 1.4 / k }
                        &thick
                    }
                    _ => e,
                };
                self.figure(p, Tf { c: r.center(), size: (m.x * 2.0, m.y * 2.0), k, ang: 0.0 }, e, 1.0);
            }
        }
    }
}

/// Contorno de un rectángulo con esquinas redondeadas, en sus propias coordenadas.
pub fn rounded(w: f32, h: f32, r: f32) -> Vec<(f32, f32)> {
    let r = r.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 { return vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)] }
    let mut v = Vec::with_capacity(52);
    for (cx, cy, a0) in [(w - r, r, -90.0f32), (w - r, h - r, 0.0), (r, h - r, 90.0), (r, r, 180.0)] {
        for i in 0..=12 {
            let a = (a0 + 90.0 * i as f32 / 12.0).to_radians();
            v.push((cx + a.cos() * r, cy + a.sin() * r));
        }
    }
    v
}

pub fn mesh(q: &[Pos2; 4], t: &TextureHandle, tint: Color32) -> Mesh {
    mesh_uv(q, t.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint)
}
pub fn mesh_uv(q: &[Pos2; 4], t: egui::TextureId, uv: Rect, tint: Color32) -> Mesh {
    let mut m = Mesh::with_texture(t);
    for (p, uv) in q.iter().zip([uv.left_top(), uv.right_top(), uv.right_bottom(), uv.left_bottom()]) {
        m.vertices.push(egui::epaint::Vertex { pos: *p, uv, color: tint });
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    m
}

/// Trazo con grosor variable y puntas redondas.
pub fn ink(painter: &Painter, pts: impl Iterator<Item = (Pos2, f32)>, col: Color32) {
    let mut last: Option<(Pos2, f32)> = None;
    let mut run: Vec<Pos2> = vec![];
    let mut w0 = 0.0;
    let flush = |run: &mut Vec<Pos2>, w: f32| {
        if run.len() > 1 { painter.add(Shape::line(std::mem::take(run), Stroke::new(w, col))); }
        run.clear();
    };
    for (p, w) in pts {
        if last.is_none() {
            painter.circle_filled(p, w / 2.0, col);
            w0 = w;
        }
        run.push(p);
        if (w - w0).abs() > w0 * 0.08 {
            flush(&mut run, (w + w0) / 2.0);
            run.push(p);
            w0 = w;
        }
        last = Some((p, w));
    }
    flush(&mut run, w0);
    if let Some((p, w)) = last { painter.circle_filled(p, w / 2.0, col); }
}
/// Texto en un renglón, con el espaciado ajustado para medir igual que en el PDF.
fn galley(painter: &Painter, text: &str, fam: egui::FontFamily, size: f32, col: Color32, want: f32) -> Arc<egui::Galley> {
    let make = |extra: f32| {
        let f = egui::TextFormat { font_id: egui::FontId::new(size, fam.clone()), color: col, extra_letter_spacing: extra, ..Default::default() };
        let mut j = LayoutJob::single_section(text.to_string(), f);
        j.wrap.max_width = f32::INFINITY;
        painter.layout_job(j)
    };
    let g = make(0.0);
    let n = text.chars().count().max(1) as f32;
    let extra = (want - g.size().x) / n;
    if extra.abs() > 0.01 && extra.abs() < size * 0.2 { make(extra) } else { g }
}
/// Suaviza trazos y los lleva a coordenadas 0..1 dentro de su caja.
pub fn normalize(strokes: &[Vec<[f32; 2]>]) -> Option<(Vec<Vec<[f32; 3]>>, [f32; 4])> {
    let all: Vec<_> = strokes.iter().flatten().collect();
    let first = all.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first[0], first[1], first[0], first[1]);
    for p in &all {
        (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
    }
    let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    let out = strokes.iter().filter(|s| !s.is_empty()).map(|s| {
        smooth(s).into_iter().map(|p| [(p[0] - x0) / w, (p[1] - y0) / h, 1.0]).collect()
    }).collect();
    Some((out, [x0, y0, w, h]))
}
/// Catmull-Rom sobre los puntos del mouse.
pub fn smooth(s: &[[f32; 2]]) -> Vec<[f32; 2]> {
    if s.len() < 3 { return s.to_vec() }
    let mut out = vec![s[0]];
    for i in 0..s.len() - 1 {
        let g = |k: isize| s[(i as isize + k).clamp(0, s.len() as isize - 1) as usize];
        let (a, b, c, d) = (g(-1), g(0), g(1), g(2));
        for j in 1..=3 {
            let t = j as f32 / 3.0;
            out.push([0, 1].map(|k| 0.5 * (2.0 * b[k] + (c[k] - a[k]) * t + (2.0 * a[k] - 5.0 * b[k] + 4.0 * c[k] - d[k]) * t * t + (3.0 * b[k] - a[k] - 3.0 * c[k] + d[k]) * t * t * t)));
        }
    }
    out
}

/// Cuadriculado de transparencia.
pub fn checker(p: &Painter, r: Rect, s: f32) {
    let c = pal();
    let (a, b) = (Color32::WHITE, Color32::from_gray(228));
    let (a, b) = (mix(a, c.surface, c.t * 0.35), mix(b, c.line, c.t * 0.35));
    p.rect_filled(r, 0, a);
    let q = r.intersect(p.clip_rect());
    if !q.is_positive() { return }
    let pt = p.with_clip_rect(q);
    let mut m = Mesh::default();
    let from = |v: f32, o: f32| ((v - o) / s).floor() as i32;
    for y in from(q.top(), r.top())..=from(q.bottom(), r.top()) {
        for x in from(q.left(), r.left())..=from(q.right(), r.left()) {
            if (x + y) % 2 != 0 { m.add_colored_rect(Rect::from_min_size(r.min + vec2(x as f32, y as f32) * s, Vec2::splat(s)).intersect(r), b) }
        }
    }
    pt.add(m);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hull_and_transform() {
        let h = hull([0.0, 0.0, 40.0, 20.0], 90.0);
        assert!((h[0] - 10.0).abs() < 1e-3 && (h[1] + 10.0).abs() < 1e-3 && (h[2] - 20.0).abs() < 1e-3 && (h[3] - 40.0).abs() < 1e-3, "{h:?}");
        assert_eq!(unite([0.0, 0.0, 10.0, 10.0], [20.0, -5.0, 5.0, 5.0]), [0.0, -5.0, 25.0, 15.0]);
        let tf = Tf { c: pos2(300.0, 200.0), size: (100.0, 200.0), k: 1.5, ang: 0.7 };
        let b = tf.back(tf.to(12.0, 34.0));
        assert!((b - vec2(12.0, 34.0)).length() < 1e-3);
        let z = tf.about(vec2(12.0, 34.0), 2.0);
        assert!((z.to(12.0, 34.0) - tf.to(12.0, 34.0)).length() < 1e-2 && (z.to(22.0, 34.0) - z.to(12.0, 34.0)).length() - 30.0 < 1e-2);
        assert!(crisp(1.2, (595.0, 842.0), 8192.0) == 150 && crisp(50.0, (595.0, 842.0), 8192.0) <= 900);
    }
}
