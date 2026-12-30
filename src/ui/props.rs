//! La utilería de Cito: hojas, carpetas, candado, cámara, bollos de papel y globos de diálogo.
use super::cat::{BLUE, DIP, FUR, GREEN, LILAC, ORANGE, PINK, RED, YELLOW};
use super::fx::{lerp, rnd};
use super::ink::{At, Frame, INK, Pen, wire};
use super::theme;
use eframe::egui::{Color32, Mesh, Painter, Pos2, TextureId, Vec2, epaint::TextShape, epaint::Vertex, epaint::WHITE_UV, pos2};
use std::f32::consts::{PI, TAU};

const fn v(x: f32, y: f32) -> Vec2 { Vec2 { x, y } }
pub const PAPER: Color32 = Color32::from_rgb(255, 253, 246);
const STEEL: Color32 = Color32::from_rgb(223, 229, 238);

/// Texto apoyado en el dibujo. `size` en unidades del dibujo.
pub fn text(pen: &mut Pen, p: &Painter, f: &Frame, at: Vec2, t: &str, size: f32, col: Color32) {
    if t.is_empty() { return }
    pen.flush(p);
    let g = p.layout_no_wrap(t.into(), theme::display(size * f.unit()), col);
    let (half, a) = (g.size() / 2.0, f.angle());
    let (s, c) = a.sin_cos();
    let o = f.at(at) - v(half.x * c - half.y * s, half.x * s + half.y * c);
    p.add(TextShape::new(o, g, col).with_angle(a));
}

/// El PDF abierto que lee cuando nadie lo molesta. `flip` de 0 a 1 es una hoja que pasa. Va en el cuadro del gato.
pub fn book(pen: &mut Pen, p: &Painter, at: &dyn At, angle: f32, flip: f32, tag: &str) {
    pen.art("M 138 205 C 159 194, 186 195, 201 204 C 216 195, 243 194, 264 205 L 268 300 L 134 300 Z", at, Color32::WHITE, 3.5);
    pen.ink("M 201 204 L 201 218", at, 2.4, 0.5, INK);
    pen.ink("M 146 209 C 163 201, 185 202, 197 210", at, 1.9, 0.8, INK);
    pen.ink("M 205 210 C 217 202, 239 201, 256 209", at, 1.9, 0.8, INK);
    if flip > 0.0 && flip < 1.0 {
        // La hoja que pasa: se levanta del lado derecho, se dobla y cae del izquierdo.
        let a = flip * PI;
        let (x, h) = (a.cos(), a.sin());
        let tip = v(201.0 + 62.0 * x, 205.0 - 44.0 * h);
        let l = wire(&[v(201.0, 204.0), v(201.0 + 20.0 * x, 196.0 - 26.0 * h), v(201.0 + 44.0 * x, 194.0 - 34.0 * h), tip], 8);
        let r: Vec<Vec2> = l.iter().map(|q| v(q.x, 228.0)).collect();
        let to = |v: &[Vec2]| v.iter().map(|q| at.at(*q)).collect::<Vec<Pos2>>();
        pen.strip(&to(&l), &to(&r), Color32::WHITE);
        pen.stroke(&l, at, 2.6, 0.7, INK);
        pen.stroke(&[tip, v(tip.x, 228.0)], at, 2.6, 0.8, INK);
    }
    pen.art("M 128 214 C 153 208, 179 209, 201 216 C 223 209, 249 208, 274 214 L 278 308 C 251 303, 224 305, 201 312 C 178 305, 151 303, 124 308 Z", at, RED, 3.5);
    pen.ink("M 201 217 C 202.5 248, 202.5 280, 201 311", at, 2.8, 0.8, INK);
    let c = at.at(v(237.0, 251.0));
    text(pen, p, &Frame::new(c, pen.k).turn(angle - 0.02), Vec2::ZERO, tag, 26.0, Color32::WHITE);
}

/// Hoja con la punta doblada y su etiqueta. Centrada en el origen, de 84×106.
pub struct Sheet<'a> {
    pub tag: &'a str,
    pub color: Color32,
    /// La página de verdad, si ya está dibujada.
    pub tex: Option<TextureId>,
    pub lines: u32,
}
impl Default for Sheet<'_> {
    fn default() -> Self { Self { tag: "PDF", color: RED, tex: None, lines: 3 } }
}
pub fn sheet(pen: &mut Pen, p: &Painter, f: &Frame, s: &Sheet) {
    pen.zoomed(f.unit(), |pen| {
        pen.art("M -42 -53 C -14 -54, 8 -53.6, 21 -53 L 42 -32 C 42.6 -6, 42.4 26, 42 53 C 14 54, -16 54, -42 53 C -42.6 20, -42.6 -16, -42 -53 Z", f, Color32::WHITE, 3.5);
        if let Some(t) = s.tex {
            pen.flush(p);
            // La página entera, un poco adentro para que se vea el borde de papel.
            let mut m = Mesh::with_texture(t);
            let q = [(-38.0, -49.0), (20.0, -49.0), (38.0, -31.0), (38.0, 49.0), (-38.0, 49.0)];
            for (x, y) in q { m.vertices.push(Vertex { pos: f.at(v(x, y)), uv: pos2((x + 38.0) / 76.0, (y + 49.0) / 98.0), color: Color32::WHITE }) }
            for i in 1..4 { m.add_triangle(0, i, i + 1) }
            p.add(m);
        }
        pen.art("M 21 -53 C 22 -44, 22 -38, 21.5 -33 C 29 -33, 35 -32.5, 42 -32 Z", f, s.color, 3.0);
        if s.tex.is_none() {
            for i in 0..s.lines {
                let y = 4.0 + 15.0 * i as f32;
                pen.stroke(&[v(-29.0, y), v(0.0, y + 0.6), v(if i % 2 == 0 { 27.0 } else { 10.0 }, y)], f, 2.5, 0.75, INK);
            }
        }
        if !s.tag.is_empty() {
            let w = 14.0 + s.tag.chars().count() as f32 * 12.0;
            let c = if s.tex.is_some() { v(-42.0 + w / 2.0 - 6.0, 34.0) } else { v(-31.0 + w / 2.0, -19.0) };
            pill(pen, f, c, v(w, 26.0), 6.0, s.color, if s.tex.is_some() { 2.8 } else { 0.0 });
            text(pen, p, f, c, s.tag, 19.0, Color32::WHITE);
        }
    });
}
/// Hoja del tamaño que haga falta, con la punta doblada. Centrada en el origen.
pub struct Leaf<'a> {
    pub size: Vec2,
    pub tex: Option<TextureId>,
    /// Con renglones, si no hay nada mejor para mostrar.
    pub ruled: bool,
    pub tag: &'a str,
    pub color: Color32,
}
pub fn leaf(pen: &mut Pen, p: &Painter, f: &Frame, l: &Leaf) {
    pen.zoomed(f.unit(), |pen| {
        let (x, y) = (l.size.x / 2.0, l.size.y / 2.0);
        let c = l.size.min_elem() * 0.2;
        pen.tile(&[v(-x, -y), v(x - c, -y), v(x, c - y), v(x, y), v(-x, y)], f, Color32::WHITE, 3.5);
        if let Some(t) = l.tex {
            pen.flush(p);
            let (x, y) = (x - 1.6, y - 1.6);
            let mut m = Mesh::with_texture(t);
            for q in [v(-x, -y), v(x - c, -y), v(x, c - y), v(x, y), v(-x, y)] { m.vertices.push(Vertex { pos: f.at(q), uv: pos2(q.x / x / 2.0 + 0.5, q.y / y / 2.0 + 0.5), color: Color32::WHITE }) }
            for i in 1..4 { m.add_triangle(0, i, i + 1) }
            p.add(m);
        } else if l.ruled {
            for i in 0..5 {
                let z = -y * 0.3 + y * 0.27 * i as f32;
                pen.stroke(&[v(-x * 0.68, z), v(0.0, z + 0.6), v(x * [0.66, 0.5, 0.68, 0.6, 0.2][i], z)], f, 2.5, 0.75, INK);
            }
        }
        pen.tile(&[v(x - c, -y), v(x - c + 1.0, c - y - 1.0), v(x, c - y)], f, l.color, 3.0);
        if !l.tag.is_empty() {
            let w = 16.0 + l.tag.chars().count() as f32 * 13.5;
            let c = v(x - w / 2.0 + 10.0, y - 25.0);
            pill(pen, f, c, v(w, 30.0), 7.0, l.color, 3.0);
            text(pen, p, f, c, l.tag, 21.0, Color32::WHITE);
        }
    });
}
/// Balanza de cocina con su pantallita. Apoya en el origen y el plato queda a 46 del piso.
pub fn scale(pen: &mut Pen, p: &Painter, f: &Frame, w: f32, t: &str, press: f32) {
    pen.zoomed(f.unit(), |pen| {
        let x = w / 2.0;
        pen.tile(&[v(-x * 0.78, -34.0 + press), v(x * 0.78, -34.0 + press), v(x * 0.9, 0.0), v(-x * 0.9, 0.0)], f, LILAC, 3.5);
        pill(pen, f, v(0.0, -40.0 + press), v(w, 14.0), 6.0, STEEL, 3.5);
        pill(pen, f, v(0.0, -16.5 + press * 0.5), v(136.0, 27.0), 6.0, INK, 0.0);
        text(pen, p, f, v(0.0, -16.5 + press * 0.5), t, 22.0, Color32::from_rgb(196, 240, 150));
    });
}
/// Lacre con una huella.
pub fn wax(pen: &mut Pen, f: &Frame) {
    pen.zoomed(f.unit(), |pen| {
        let ring: Vec<Pos2> = (0..36).map(|i| { let a = i as f32 / 36.0 * TAU; f.at(Vec2::angled(a) * (25.0 + 2.6 * (a * 9.0).sin())) }).collect();
        pen.fan(&ring, f.o, RED);
        pen.line(&ring, true, 3.3, 1.0, INK);
        pen.paint("M 0 -3 C 6 -3, 11 3, 11 8 C 11 14, 5 14, 0 12 C -5 14, -11 14, -11 8 C -11 3, -6 -3, 0 -3 Z", f, FUR);
        for (x, y) in [(-12.0, -4.0), (-4.8, -10.5), (4.8, -10.5), (12.0, -4.0)] { pen.oval(v(x, y), v(3.5, 4.4), 0.0, f, FUR, 0.0) }
    });
}
/// Rectángulo de puntas redondas.
pub fn pill(pen: &mut Pen, at: &dyn At, c: Vec2, size: Vec2, r: f32, col: Color32, w: f32) {
    let h = size / 2.0 - Vec2::splat(r);
    let pts: Vec<Pos2> = (0..28).map(|i| {
        let q = i / 7;
        let a = (q as f32 + (i % 7) as f32 / 6.0) * PI / 2.0;
        at.at(c + v([1.0, -1.0, -1.0, 1.0][q] * h.x, [1.0, 1.0, -1.0, -1.0][q] * h.y) + Vec2::angled(a) * r)
    }).collect();
    pen.fan(&pts, at.at(c), col);
    if w > 0.0 { pen.line(&pts, true, w, 1.0, INK) }
}
/// Carpeta con lengüeta, para lo que ya está listo.
pub fn folder(pen: &mut Pen, p: &Painter, f: &Frame, t: &str, col: Color32) {
    pen.zoomed(f.unit(), |pen| {
        pen.art("M -53 -36 L 20 -36 L 28 -24 L 53 -24 L 53 30 L -53 30 Z", f, theme::mix(col, Color32::WHITE, 0.45), 3.5);
        pen.art("M -51 -10 L 51 -10 L 54 40 L -54 40 Z", f, col, 3.5);
        text(pen, p, f, v(0.0, 15.0), t, 27.0, INK);
    });
}
/// Candado. `open` levanta el arco.
pub fn padlock(pen: &mut Pen, f: &Frame, open: f32) {
    pen.zoomed(f.unit(), |pen| {
        let up = f.shift(v(0.0, -20.0 * open));
        pen.art("M -37 -20 L -37 -52 C -37 -102, 37 -102, 37 -52 L 37 -20 L 21 -20 L 21 -52 C 21 -82, -21 -82, -21 -52 L -21 -20 Z", &up, STEEL, 3.5);
        pen.art("M -55 -30 C -55 -36, -51 -40, -45 -40 L 45 -40 C 51 -40, 55 -36, 55 -30 L 55 38 C 55 46, 51 50, 45 50 L -45 50 C -51 50, -55 46, -55 38 Z", f, YELLOW, 3.5);
        pen.paint("M 0 -12 C 9 -12, 14 0, 6 7 L 10 28 L -10 28 L -6 7 C -14 0, -9 -12, 0 -12 Z", f, INK);
    });
}
pub fn key(pen: &mut Pen, f: &Frame) {
    pen.zoomed(f.unit(), |pen| {
        pen.art("M -4.5 12 L 4.5 12 L 4.5 40 L 17 40 L 17 49 L 11 49 L 11 56 L 4.5 56 L 4.5 63 L -4.5 63 Z", f, YELLOW, 2.8);
        pen.oval(Vec2::ZERO, Vec2::splat(14.5), 0.0, f, YELLOW, 3.0);
        pen.oval(Vec2::ZERO, Vec2::splat(5.4), 0.0, f, FUR, 2.4);
    });
}
pub fn camera(pen: &mut Pen, f: &Frame) {
    pen.zoomed(f.unit(), |pen| {
        pen.art("M -26 -46 L -18 -60 L 18 -60 L 26 -46 Z", f, Color32::from_rgb(221, 213, 238), 3.5);
        pill(pen, f, Vec2::ZERO, v(136.0, 93.0), 8.0, LILAC, 3.5);
        pen.tile(&[v(-68.0, -24.0), v(68.0, -24.0), v(68.0, 14.0), v(-68.0, 14.0)], f, Color32::from_rgb(169, 145, 224), 2.8);
        pen.oval(Vec2::ZERO, Vec2::splat(33.0), 0.0, f, Color32::WHITE, 3.5);
        pen.oval(Vec2::ZERO, Vec2::splat(22.0), 0.0, f, Color32::from_rgb(84, 114, 158), 3.0);
        pen.oval(v(-7.0, -8.0), v(6.5, 6.0), 0.0, f, Color32::WHITE, 0.0);
        pen.tile(&[v(40.0, -40.0), v(60.0, -40.0), v(60.0, -29.0), v(40.0, -29.0)], f, Color32::WHITE, 2.6);
    });
}
/// Foto con marco blanco, como de instantánea. `dev` de 0 a 1: se va revelando.
pub fn photo(pen: &mut Pen, p: &Painter, f: &Frame, tag: &str, i: u32, tex: Option<(TextureId, f32)>, dev: f32) {
    pen.zoomed(f.unit(), |pen| {
        pen.tile(&[v(-33.0, -39.0), v(33.0, -39.0), v(33.0, 39.0), v(-33.0, 39.0)], f, Color32::WHITE, 3.5);
        let hue = [(Color32::from_rgb(207, 230, 247), GREEN, YELLOW), (Color32::from_rgb(251, 217, 196), LILAC, RED), (Color32::from_rgb(230, 240, 214), BLUE, PINK), (Color32::from_rgb(253, 238, 194), ORANGE, BLUE)][i as usize % 4];
        let frame = [v(-26.0, -32.0), v(26.0, -32.0), v(26.0, 16.0), v(-26.0, 16.0)];
        pen.tile(&frame, f, hue.0, 0.0);
        if let Some((t, aspect)) = tex {
            pen.flush(p);
            // Recorte al centro para que llene el cuadro sin estirarse.
            let (w, h) = if aspect > 52.0 / 48.0 { (52.0 / 48.0 / aspect, 1.0) } else { (1.0, aspect * 48.0 / 52.0) };
            let mut m = Mesh::with_texture(t);
            for (q, (x, y)) in frame.into_iter().zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]) {
                m.vertices.push(Vertex { pos: f.at(q), uv: pos2(0.5 + (x - 0.5) * w, 0.5 + (y - 0.5) * h), color: Color32::WHITE });
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(m);
        } else {
            pen.oval(v(11.0, -18.0), v(7.0, 7.0), 0.0, f, hue.2, 0.0);
            pen.tile(&[v(-26.0, 16.0), v(-26.0, 11.0), v(-9.0, -10.0), v(6.0, 8.0), v(8.0, 16.0)], f, hue.1, 0.0);
            pen.tile(&[v(0.0, 16.0), v(6.0, 8.0), v(14.0, 0.0), v(26.0, 11.0), v(26.0, 16.0)], f, hue.1, 0.0);
        }
        if dev < 1.0 { pen.tile(&frame, f, Color32::from_rgb(74, 66, 84).gamma_multiply(1.0 - dev), 0.0) }
        for q in 0..4 { pen.stroke(&[frame[q], frame[(q + 1) % 4]], f, 2.2, 0.94, INK) }
        text(pen, p, f, v(0.0, 28.0), tag, 15.0, INK);
    });
}
/// Bollo de papel.
pub fn ball(pen: &mut Pen, f: &Frame) {
    pen.zoomed(f.unit(), |pen| {
        pen.art("M -27 -6 L -15 -26 L 3.6 -29.4 L 20 -20 L 29.4 -1.5 L 22 18 L 6 29 L -12.6 25 L -29 10 Z", f, Color32::WHITE, 3.3);
        for d in ["M -26 -5 L -6 -3.6 L 2.4 -27.6", "M -6 -3.6 L 6.6 7.8 L 27.6 0", "M 6.6 7.8 L -2.4 13 L -12 23.4", "M -27 9 L -12.6 6.6", "M 9 -12 L 18 -6"] { pen.ink(d, f, 2.4, 0.5, INK) }
    });
}
/// Destello de cuatro puntas.
pub fn spark(pen: &mut Pen, at: Pos2, r: f32, a: f32, col: Color32) {
    if r < 0.8 { return }
    let f = Frame::new(at, r / 20.0).turn(a);
    pen.zoomed(r / 20.0, |pen| pen.art("M 0 -20 C 3 -6, 6 -3, 20 0 C 6 3, 3 6, 0 20 C -3 6, -6 3, -20 0 C -6 -3, -3 -6, 0 -20 Z", &f, col, 3.0));
}
/// Miguitas de papel que saltan desde un punto. `t` de 0 a 1.
pub fn crumbs(pen: &mut Pen, at: Pos2, k: f32, t: f32, seed: u32, n: u32, accent: Color32) {
    if t <= 0.0 || t >= 1.0 { return }
    for i in 0..n {
        let (a, w, s) = (rnd(seed ^ i, 71), rnd(seed ^ i, 72), rnd(seed ^ i, 73));
        let dir = Vec2::angled(-PI * (0.05 + 0.9 * a));
        let o = at + (dir * (30.0 + 75.0 * w) * (0.12 + t) + v(0.0, 190.0 * t * t)) * k;
        let r = (4.0 + 4.0 * s) * k * (1.0 - t * t * 0.6) * (t * 9.0).min(1.0);
        let f = Frame::new(o, r).turn(a * TAU + t * 7.0 * (w - 0.5));
        pen.tile(&[v(-1.0, -0.4), v(0.3, -1.0), v(1.0, 0.5), v(-0.4, 1.0)], &f, if i % 3 == 0 { accent } else { Color32::WHITE }, 0.0);
        for q in [[v(-1.0, -0.4), v(0.3, -1.0)], [v(0.3, -1.0), v(1.0, 0.5)], [v(1.0, 0.5), v(-0.4, 1.0)], [v(-0.4, 1.0), v(-1.0, -0.4)]] { pen.stroke(&q, &f, 2.2, 0.94, INK) }
    }
}
/// Una z de siesta.
pub fn zed(pen: &mut Pen, at: Pos2, r: f32, a: f32, col: Color32) {
    let f = Frame::new(at, r).turn(a);
    for q in [[v(-1.0, -1.0), v(1.0, -1.0)], [v(1.0, -1.0), v(-1.0, 1.0)], [v(-1.0, 1.0), v(1.0, 1.0)]] { pen.stroke(&q, &f, 3.6, 0.9, col) }
}
/// Rayitas que salen de un golpe o un susto. `t` de 0 a 1.
pub fn rays(pen: &mut Pen, at: Pos2, r: (f32, f32), a: (f32, f32), n: u32, t: f32, col: Color32) {
    if t <= 0.0 || t >= 1.0 { return }
    for i in 0..n {
        let d = Vec2::angled(lerp(a.0, a.1, i as f32 / (n - 1).max(1) as f32));
        let (from, to) = (lerp(r.0, r.1, (t * 1.6 - 0.6).max(0.0)), lerp(r.0, r.1, (t * 2.2).min(1.0)));
        pen.line(&[at + d * from, at + d * to], false, 3.0, 0.7, col.gamma_multiply((1.0 - t) * 2.0));
    }
}

/// Qué se ve en la cara larga de una carpeta apoyada.
#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    Pages,
    Bands,
    /// Bibliorato: etiqueta y agujero para sacarlo del estante.
    Label,
}
/// Carpeta apoyada, vista un poco de arriba. Medidas en unidades del dibujo; `a` es cuánto está girada.
#[derive(Clone, Copy)]
pub struct Tome {
    pub at: Vec2,
    pub size: (f32, f32, f32),
    pub a: f32,
    pub color: Color32,
    pub edge: Edge,
}
pub fn tome(pen: &mut Pen, at: &dyn At, t: &Tome) {
    let (s, c) = t.a.sin_cos();
    let (w, d, h) = t.size;
    let q = |x: f32, y: f32, z: f32| t.at + v(x * c - y * s, (x * s + y * c) * 0.44 - z);
    let base = [(-w / 2.0, -d / 2.0), (w / 2.0, -d / 2.0), (w / 2.0, d / 2.0), (-w / 2.0, d / 2.0)];
    let top = base.map(|(x, y)| q(x, y, h));
    let low = base.map(|(x, y)| q(x, y, 0.0));
    let deep = |i: usize| low[i].y + low[(i + 1) % 4].y;
    let mut faces = [0, 1, 2, 3];
    faces.sort_by(|a, b| deep(*b).total_cmp(&deep(*a)));
    for i in [faces[1], faces[0]] {
        let j = (i + 1) % 4;
        let on = |u: f32, z: f32| lerp(lerp(top[i], top[j], u), lerp(low[i], low[j], u), z);
        let spine = (i % 2 == 0) == (t.edge != Edge::Pages);
        pen.tile(&[top[i], top[j], low[j], low[i]], at, if spine { t.color } else { PAPER }, 0.0);
        if spine && t.edge == Edge::Bands { for x in [0.1, 0.15, 0.85, 0.9] { pen.stroke(&[on(x, 0.02), on(x, 0.98)], at, 2.4, 0.9, INK) } }
        if spine && t.edge == Edge::Label {
            // El lomo puede ir de derecha a izquierda: la etiqueta siempre del mismo lado.
            let m = |u: f32| if top[i].x < top[j].x { u } else { 1.0 - u };
            pen.tile(&[on(m(0.58), 0.2), on(m(0.88), 0.2), on(m(0.88), 0.8), on(m(0.58), 0.8)], at, PAPER, 2.6);
            pen.stroke(&[on(m(0.64), 0.42), on(m(0.82), 0.42)], at, 2.0, 0.6, INK);
            pen.stroke(&[on(m(0.7), 0.62), on(m(0.82), 0.62)], at, 2.0, 0.6, INK);
            pen.oval(on(m(0.18), 0.5), v(8.5, 9.0), 0.0, at, PAPER, 2.6);
            pen.oval(on(m(0.18), 0.5), v(4.2, 4.6), 0.0, at, INK, 0.0);
        }
        if !spine {
            let n = (h / 8.0).round().max(2.0) as i32;
            for k in 1..n { let z = k as f32 / n as f32; pen.stroke(&[on(0.012, z), on(0.5, z), on(if k % 3 == 0 { 0.9 } else { 0.988 }, z)], at, 1.9, 0.8, INK) }
        }
        for (a, b) in [(top[j], low[j]), (low[j], low[i]), (low[i], top[i])] { pen.stroke(&[a, b], at, 3.5, 0.94, INK) }
    }
    pen.tile(&top, at, t.color, 3.5);
}
/// La pila donde se sienta en el inicio. El último es el de arriba.
pub fn pile(n: usize) -> Vec<Tome> {
    let all = [
        Tome { at: v(198.0, 258.0), size: (262.0, 170.0, 44.0), a: 0.262, color: LILAC, edge: Edge::Pages },
        Tome { at: v(208.0, 208.0), size: (246.0, 160.0, 42.0), a: -0.192, color: BLUE, edge: Edge::Label },
        Tome { at: v(196.0, 160.0), size: (268.0, 160.0, 26.0), a: 0.14, color: YELLOW, edge: Edge::Pages },
        Tome { at: v(210.0, 128.0), size: (236.0, 160.0, 34.0), a: -0.297, color: PINK, edge: Edge::Pages },
        Tome { at: v(200.0, 88.0), size: (268.0, 172.0, 38.0), a: 0.175, color: ORANGE, edge: Edge::Bands },
    ];
    all[all.len() - n.min(all.len())..].to_vec()
}

/// Montón de hojas que cede con el peso. `flat` de 0 a 1 es cuánto se aplastó y `sag` cuánto se hunde en el medio.
pub fn heap(pen: &mut Pen, at: &dyn At, w: f32, h: f32, flat: f32, sag: f32) {
    let x = w / 2.0;
    let bulge = 16.0 * flat;
    let side = |z: f32| bulge * (z * PI).sin() + 2.0;
    let row = |z: f32| -> Vec<Vec2> {
        let y = -h * (1.0 - z);
        let d = sag * (1.0 - z).powf(1.4);
        (0..=12).map(|i| { let u = i as f32 / 6.0 - 1.0; v(u * (x + side(z)), y + d * (1.0 - u * u)) }).collect()
    };
    let edge = |s: f32| (0..=8).map(|i| { let z = i as f32 / 8.0; v(s * (x + side(z)), -h * (1.0 - z)) }).collect::<Vec<_>>();
    let mut line = row(0.0);
    line.extend(edge(1.0).into_iter().skip(1));
    line.extend(row(1.0).into_iter().rev().skip(1));
    line.extend(edge(-1.0).into_iter().rev().skip(1));
    let pts: Vec<Pos2> = line.iter().map(|q| at.at(*q)).collect();
    pen.fan(&pts, at.at(v(0.0, -h * 0.35 + sag * 0.3)), Color32::WHITE);
    let n = (h / 11.0).round().clamp(3.0, 14.0) as i32;
    for i in 1..n { pen.stroke(&row(i as f32 / n as f32), at, 2.0, 0.8, INK) }
    for q in [row(0.0), edge(1.0), row(1.0), edge(-1.0)] { pen.stroke(&q, at, 3.5, 0.94, INK) }
}

/// Globo de diálogo. `tail` es la punta: abajo, arriba o al costado, según de qué lado quede.
pub fn bubble(pen: &mut Pen, r: eframe::egui::Rect, tail: Pos2, fill: Color32, line: Color32) {
    let q = 18.0f32.min(r.height() * 0.45);
    let flank = tail.y > r.top() && tail.y < r.bottom();
    let x = tail.x.clamp(r.left() + q + 13.0, (r.right() - q - 13.0).max(r.left() + q + 13.0));
    let y = tail.y.clamp(r.top() + q + 6.0, (r.bottom() - q - 6.0).max(r.top() + q + 6.0));
    // El pico se pinta aparte: es lo único que no se ve entero desde el centro.
    let (mut body, mut edge) = (vec![], vec![]);
    let beak = [
        (!flank && tail.y <= r.top(), pos2(x - 11.0, r.top()), pos2(x + 11.0, r.top())),
        (flank && tail.x > r.center().x, pos2(r.right(), y - 8.0), pos2(r.right(), y + 8.0)),
        (!flank && tail.y > r.top(), pos2(x + 11.0, r.bottom()), pos2(x - 11.0, r.bottom())),
        (flank && tail.x <= r.center().x, pos2(r.left(), y + 8.0), pos2(r.left(), y - 8.0)),
    ];
    let corners = [pos2(r.left() + q, r.top() + q), pos2(r.right() - q, r.top() + q), pos2(r.right() - q, r.bottom() - q), pos2(r.left() + q, r.bottom() - q)];
    for (i, (c, (on, a, b))) in corners.into_iter().zip(beak).enumerate() {
        let round = (0..=6).map(|j| c + Vec2::angled(PI + PI / 2.0 * (i as f32 + j as f32 / 6.0)) * q);
        body.extend(round.clone());
        edge.extend(round);
        if on {
            edge.extend([a, tail, b]);
            let deep = (b - a).rot90().normalized() * -3.0;
            pen.fan(&[a + deep, tail, b + deep], a + (b - a) / 2.0, fill);
        }
    }
    pen.fan(&body, r.center(), fill);
    pen.line(&edge, true, 3.2, 1.0, line);
}
/// Firma hecha con la cola: puntos de la rúbrica, de 0 a 1 en cada eje.
pub fn scribble() -> Vec<Vec2> {
    wire(&[
        v(0.0, 0.78), v(0.05, 0.1), v(0.26, -0.02), v(0.24, 0.38), v(0.21, 0.85), v(0.05, 0.8), v(0.17, 0.44), v(0.32, 0.02), v(0.42, 0.32), v(0.47, 0.56),
        v(0.52, 0.2), v(0.62, 0.14), v(0.65, 0.44), v(0.72, 0.2), v(0.81, 0.2), v(0.9, 0.35), v(0.94, 0.42), v(0.98, 0.42), v(1.0, 0.3),
    ], 12)
}
/// Trazo de tinta azul hasta `t`. Devuelve dónde quedó la punta.
pub fn write(pen: &mut Pen, at: &dyn At, pts: &[Vec2], t: f32, w: f32) -> Vec2 {
    let n = ((pts.len() - 1) as f32 * t.clamp(0.0, 1.0)).max(0.0);
    let i = n as usize;
    let end = if i + 1 < pts.len() { lerp(pts[i], pts[i + 1], n.fract()) } else { pts[pts.len() - 1] };
    let mut line = pts[..=i.min(pts.len() - 1)].to_vec();
    line.push(end);
    if t > 0.0 { pen.stroke(&line, at, w, 0.7, DIP) }
    end
}

/// Hoja con mordiscos en el borde de arriba, que además puede estar doblándose: `f` lleva (0..1, 0..1) a la pantalla.
pub fn bitten(pen: &mut Pen, p: &Painter, f: &dyn Fn(f32, f32) -> Pos2, tex: Option<TextureId>, bites: &dyn Fn(f32) -> f32) {
    const N: usize = 30;
    const M: usize = 8;
    let mut m = tex.map_or_else(Mesh::default, Mesh::with_texture);
    let tops: Vec<f32> = (0..=N).map(|i| bites(i as f32 / N as f32).clamp(0.0, 1.0)).collect();
    for j in 0..=M {
        for (i, top) in tops.iter().enumerate() {
            let (x, y) = (i as f32 / N as f32, lerp(*top, 1.0, j as f32 / M as f32));
            m.vertices.push(Vertex { pos: f(x, y), uv: if tex.is_some() { pos2(x, y) } else { WHITE_UV }, color: Color32::WHITE });
        }
    }
    let w = N as u32 + 1;
    for j in 0..M as u32 { for i in 0..N as u32 { let k = j * w + i; m.add_triangle(k, k + 1, k + w); m.add_triangle(k + 1, k + w + 1, k + w); } }
    pen.flush(p);
    p.add(m);
    let up: Vec<Pos2> = tops.iter().enumerate().map(|(i, t)| f(i as f32 / N as f32, *t)).collect();
    let side = |x: f32, t: f32| (0..=6).map(|j| f(x, lerp(t, 1.0, j as f32 / 6.0))).collect::<Vec<_>>();
    pen.line(&up, false, 3.5, 0.94, INK);
    pen.line(&side(0.0, tops[0]), false, 3.5, 0.94, INK);
    pen.line(&side(1.0, tops[N]), false, 3.5, 0.94, INK);
    pen.line(&(0..=8).map(|i| f(i as f32 / 8.0, 1.0)).collect::<Vec<_>>(), false, 3.5, 0.94, INK);
}
/// Perfil de `n` mordiscos ya dados: medialunas que bajan el borde.
pub fn bite_line(x: f32, bites: f32) -> f32 {
    let mut y: f32 = 0.0;
    for (i, (c, w, d)) in [(0.5, 0.24, 0.3), (0.2, 0.22, 0.27), (0.8, 0.22, 0.28), (0.36, 0.2, 0.44), (0.66, 0.2, 0.46)].into_iter().enumerate() {
        let k = (bites - i as f32).clamp(0.0, 1.0);
        let u = (x - c) / w;
        // Cada mordisco deja tres marquitas de dientes.
        if u.abs() < 1.0 { y = y.max(k * d * (1.0 - u * u).sqrt() * (0.86 + 0.14 * (u * PI * 3.0).cos().abs())) }
    }
    y
}

/// Mariposa de papel. `flap` de 0 (cerrada) a 1 (abierta).
pub fn butterfly(pen: &mut Pen, f: &Frame, flap: f32, col: Color32) {
    pen.zoomed(f.unit(), |pen| {
        for s in [-1.0f32, 1.0] {
            let w = f.scale(s * lerp(0.18, 1.0, flap), 1.0);
            pen.art("M 1 2 C 14 2, 31 8, 26 21 C 21 32, 6 20, 1 8 Z", &w, theme::mix(col, Color32::WHITE, 0.45), 3.0);
            pen.art("M 1 2 C 4 -20, 26 -37, 36 -25 C 43 -14, 24 3, 1 5 Z", &w, col, 3.0);
        }
        pen.stroke(&[v(0.0, -7.0), v(0.0, 13.0)], f, 5.5, 0.6, INK);
        for s in [-1.0f32, 1.0] { pen.stroke(&wire(&[v(0.0, -7.0), v(s * 2.0, -14.0), v(s * 7.0, -18.0), v(s * 11.0, -17.0)], 6), f, 2.0, 0.7, INK) }
    });
}
/// Avioncito. La punta mira a la derecha.
pub fn plane(pen: &mut Pen, f: &Frame) {
    pen.zoomed(f.unit(), |pen| {
        pen.art("M 44 0 L -30 26 L -19 5 Z", f, Color32::from_rgb(222, 226, 236), 3.2);
        pen.art("M 44 0 L -40 -19 L -19 5 Z", f, Color32::WHITE, 3.2);
        pen.stroke(&[v(-27.0, -13.0), v(0.0, -6.6)], f, 3.4, 0.8, RED);
    });
}
/// Mate con su bombilla.
pub fn gourd(pen: &mut Pen, f: &Frame) {
    pen.zoomed(f.unit(), |pen| {
        pen.art("M -25 -20 C -40 4, -30 37, 0 37 C 30 37, 40 4, 25 -20 Z", f, Color32::from_rgb(176, 112, 70), 3.5);
        pen.ink("M -20 14 C -10 20, 10 20, 20 14", f, 2.2, 0.6, INK);
        pen.stroke(&[v(-23.0, -6.0), v(-24.0, 6.0)], f, 4.0, 0.7, Color32::from_rgb(214, 156, 112));
        for (w, c) in [(9.5, INK), (4.0, STEEL)] { pen.stroke(&[v(6.0, -18.0), v(17.0, -60.0), v(26.0, -66.0)], f, w, 1.0, c) }
        pen.oval(v(0.0, -21.0), v(26.0, 7.5), 0.0, f, STEEL, 3.2);
        pen.oval(v(0.0, -21.5), v(19.0, 4.4), 0.0, f, GREEN, 0.0);
    });
}
/// Vapor que sube ondulando.
pub fn steam(pen: &mut Pen, at: Pos2, k: f32, time: f32, col: Color32) {
    for i in 0..2 {
        let u = (time * 0.45 + i as f32 * 0.5).fract();
        let l: Vec<Pos2> = (0..=8).map(|j| { let z = j as f32 / 8.0; at + v((z * 5.0 + time * 2.0 + i as f32 * 2.0).sin() * 6.0 + (i as f32 - 0.5) * 18.0, -(u * 34.0 + z * 26.0)) * k }).collect();
        pen.line(&l, false, 2.6, 0.5, col.gamma_multiply((u * PI).sin() * 0.7));
    }
}
/// Compu portátil vista de atrás.
pub fn laptop(pen: &mut Pen, f: &Frame) {
    pen.zoomed(f.unit(), |pen| {
        pen.art("M -78 34 L 78 34 L 70 45 L -70 45 Z", f, STEEL, 3.2);
        pen.art("M -64 -38 C -64 -44, -61 -47, -55 -47 L 55 -47 C 61 -47, 64 -44, 64 -38 L 68 34 L -68 34 Z", f, LILAC, 3.5);
        pen.paint("M 0 -8 C 6 -8, 12 -2, 12 4 C 12 10, 6 10, 0 9 C -6 10, -12 10, -12 4 C -12 -2, -6 -8, 0 -8 Z", f, Color32::WHITE);
        for (x, y) in [(-13.0, -9.0), (-5.0, -16.0), (5.0, -16.0), (13.0, -9.0)] { pen.oval(v(x, y), v(3.8, 4.8), 0.0, f, Color32::WHITE, 0.0) }
    });
}
/// Auriculares, en el cuadro de la cara.
pub fn phones(pen: &mut Pen, at: &dyn At, col: Color32) {
    let band = wire(&[v(-93.0, 8.0), v(-99.0, -62.0), v(-52.0, -80.0), v(0.0, -80.0), v(52.0, -80.0), v(99.0, -62.0), v(93.0, 8.0)], 14);
    for (w, c) in [(14.0, INK), (7.5, col)] { pen.stroke(&band, at, w, 1.0, c) }
    for x in [-1.0f32, 1.0] {
        pen.oval(v(x * 93.0, 14.0), v(15.0, 23.0), 0.0, at, col, 3.5);
        pen.oval(v(x * 87.0, 14.0), v(6.0, 14.0), 0.0, at, theme::mix(col, Color32::WHITE, 0.5), 0.0);
    }
}
pub fn note(pen: &mut Pen, at: Pos2, r: f32, a: f32, two: bool, col: Color32) {
    let f = Frame::new(at, r / 10.0).turn(a);
    pen.zoomed(r / 10.0, |pen| {
        for x in if two { vec![-8.0, 9.0] } else { vec![-3.0] } {
            pen.oval(v(x, 9.0), v(6.0, 4.6), -0.35, &f, col, 0.0);
            pen.stroke(&[v(x + 5.0, 8.0), v(x + 5.0, -14.0)], &f, 2.6, 0.9, col);
        }
        if two { pen.stroke(&[v(-3.0, -13.0), v(14.0, -15.0)], &f, 5.4, 1.0, col) } else { pen.ink("M 2 -14 C 5 -7, 13 -8, 9 2", &f, 3.0, 0.5, col) }
    });
}
pub fn mug(pen: &mut Pen, f: &Frame) {
    pen.zoomed(f.unit(), |pen| {
        for (w, c) in [(13.0, INK), (6.0, YELLOW)] { pen.ink("M 22 -14 C 44 -18, 44 16, 20 12", f, w, 1.0, c) }
        pen.art("M -25 -28 L 25 -28 L 22 24 C 21 31, -21 31, -22 24 Z", f, YELLOW, 3.5);
        pen.oval(v(0.0, -28.0), v(25.0, 6.5), 0.0, f, Color32::from_rgb(120, 78, 52), 3.2);
        heart(pen, &f.shift(v(0.0, 2.0)).scale(0.75, 0.75), RED, 0.0);
    });
}
pub fn heart(pen: &mut Pen, f: &Frame, col: Color32, w: f32) {
    pen.zoomed(f.unit(), |pen| {
        const D: &str = "M 0 16 C -25 -2, -20 -21, -9 -19 C -3 -18, 0 -13, 0 -9 C 0 -13, 3 -18, 9 -19 C 20 -21, 25 -2, 0 16 Z";
        if w > 0.0 { pen.art(D, f, col, w) } else { pen.paint(D, f, col) }
    });
}
const KRAFT: Color32 = Color32::from_rgb(222, 170, 112);
/// Caja de cartón: el fondo va detrás del gato y el frente adelante. El origen es el medio de la base.
pub fn carton(pen: &mut Pen, f: &Frame, front: bool, open: f32) {
    pen.zoomed(f.unit(), |pen| {
        if !front {
            pen.tile(&[v(-100.0, -128.0), v(100.0, -128.0), v(112.0, -96.0), v(-112.0, -96.0)], f, theme::mix(KRAFT, INK, 0.35), 3.5);
            return;
        }
        pen.tile(&[v(-112.0, -100.0), v(112.0, -100.0), v(108.0, 0.0), v(-108.0, 0.0)], f, KRAFT, 3.5);
        pen.tile(&[v(-17.0, -99.0), v(17.0, -99.0), v(16.0, -52.0), v(-16.0, -52.0)], f, theme::mix(KRAFT, Color32::WHITE, 0.45), 0.0);
        for s in [-1.0f32, 1.0] {
            // Tapas: abiertas cuelgan para afuera, cerradas se juntan en el medio.
            let (a, b) = (v(s * 112.0, -100.0), v(s * 2.0, -100.0));
            let tip = lerp(v(s * 2.0, -104.0), v(s * 168.0, -76.0), open);
            let deep = lerp(v(s * 2.0, -126.0), v(s * 152.0, -112.0), open);
            let back = v(s * 100.0, -128.0);
            pen.tile(&if open > 0.5 { [a, tip, deep, back] } else { [a, b, deep, back] }, f, theme::mix(KRAFT, Color32::WHITE, 0.2), 3.2);
        }
        pen.oval(v(-62.0, -34.0), v(9.0, 7.5), 0.0, f, theme::mix(KRAFT, INK, 0.3), 0.0);
        for (x, y) in [(-73.0, -45.0), (-66.0, -51.0), (-57.0, -51.0), (-50.0, -45.0)] { pen.oval(v(x, y), v(3.0, 3.8), 0.0, f, theme::mix(KRAFT, INK, 0.3), 0.0) }
    });
}
/// Gorro de papel de diario. Apoya en el origen.
pub fn paper_hat(pen: &mut Pen, f: &Frame) {
    pen.zoomed(f.unit(), |pen| {
        pen.art("M -46 0 L 0 -52 L 46 0 Z", f, Color32::WHITE, 3.5);
        pen.stroke(&[v(0.0, -50.0), v(0.0, -4.0)], f, 2.2, 0.8, INK);
        pen.art("M -58 6 L -42 -15 L 42 -15 L 58 6 C 30 13, -30 13, -58 6 Z", f, Color32::WHITE, 3.5);
        for (a, b) in [(-30.0, -6.0), (8.0, 32.0)] { pen.stroke(&[v(a, -4.0), v(b, -4.0)], f, 2.2, 0.7, INK) }
        pen.stroke(&[v(-26.0, 3.0), v(24.0, 3.0)], f, 2.2, 0.7, INK);
    });
}
/// Gorro de dormir con pompón.
pub fn nightcap(pen: &mut Pen, f: &Frame, sway: f32) {
    pen.zoomed(f.unit(), |pen| {
        let tip = v(66.0 + sway * 6.0, 2.0 + sway * 3.0);
        let l = wire(&[v(-34.0, 0.0), v(-24.0, -44.0), v(38.0, -58.0), tip], 12);
        let r = wire(&[v(34.0, 0.0), v(34.0, -20.0), v(44.0, -26.0), tip - v(8.0, 0.0)], 12);
        let to = |q: &[Vec2]| q.iter().map(|q| f.at(*q)).collect::<Vec<Pos2>>();
        pen.strip(&to(&l), &to(&r), BLUE);
        pen.stroke(&l, f, 3.5, 0.9, INK);
        pen.stroke(&r, f, 3.5, 0.9, INK);
        pill(pen, f, v(0.0, 2.0), v(80.0, 17.0), 8.0, Color32::WHITE, 3.3);
        pen.oval(tip, v(11.0, 11.0), 0.0, f, Color32::WHITE, 3.2);
    });
}
/// Lupa. El centro del vidrio es el origen.
pub fn lens(pen: &mut Pen, f: &Frame, r: f32) {
    pen.zoomed(f.unit(), |pen| {
        let d = Vec2::angled(0.9);
        for (w, c) in [(19.0, INK), (12.0, RED)] { pen.stroke(&[d * (r + 5.0), d * (r + 46.0)], f, w, 1.0, c) }
        for (w, c) in [(12.0, INK), (5.5, STEEL)] {
            let ring = super::ink::oval(Vec2::ZERO, Vec2::splat(r), 0.0, pen.k, f);
            pen.line(&ring, true, w, 1.0, c);
        }
        pen.ink("M -20 -10 C -17 -18, -11 -22, -4 -23", f, 3.5, 0.5, Color32::WHITE);
    });
}
/// Pompa de jabón.
pub fn soap(pen: &mut Pen, at: Pos2, r: f32, a: f32) {
    let f = Frame::new(at, 1.0);
    let ring = super::ink::oval(Vec2::ZERO, Vec2::splat(r), 0.0, 1.0, &f);
    pen.fan(&ring, at, Color32::from_rgb(196, 222, 255).gamma_multiply(0.28 * a));
    let k = std::mem::replace(&mut pen.k, 1.0);
    pen.line(&ring, true, 1.7, 1.0, Color32::from_rgb(96, 142, 226).gamma_multiply(a));
    pen.line(&[at + v(-0.6, -0.25) * r, at + v(-0.45, -0.5) * r, at + v(-0.2, -0.64) * r], false, 2.0, 0.6, Color32::WHITE.gamma_multiply(a));
    pen.k = k;
}
/// Sello de goma.
pub fn stamp(pen: &mut Pen, f: &Frame) {
    pen.zoomed(f.unit(), |pen| {
        pen.art("M -9 0 C -9 -18, -20 -24, -18 -38 C -16 -52, 16 -52, 18 -38 C 20 -24, 9 -18, 9 0 Z", f, ORANGE, 3.5);
        pill(pen, f, v(0.0, 8.0), v(72.0, 20.0), 6.0, ORANGE, 3.5);
        pen.tile(&[v(-32.0, 18.0), v(32.0, 18.0), v(32.0, 26.0), v(-32.0, 26.0)], f, RED, 3.0);
    });
}
/// Gota de tinta. La punta mira para arriba.
pub fn drop(pen: &mut Pen, f: &Frame, col: Color32) {
    pen.zoomed(f.unit(), |pen| pen.art("M 0 -22 C 7 -8, 15 0, 15 9 C 15 18, 8 23, 0 23 C -8 23, -15 18, -15 9 C -15 0, -7 -8, 0 -22 Z", f, col, 3.0));
}
/// Garabatos que hace en el aire con la cola.
pub const DOODLES: [&str; 6] = [
    "M 0 46 C -76 -6, -62 -62, -28 -57 C -9 -54, 0 -38, 0 -27 C 0 -38, 9 -54, 28 -57 C 62 -62, 76 -6, 0 46 Z",
    "M 0 -56 L 15 -18 L 56 -16 L 24 9 L 35 48 L 0 26 L -35 48 L -24 9 L -56 -16 L -15 -18 Z",
    "M 58 0 C 30 -40, -20 -38, -44 0 L -72 -28 C -64 -8, -64 8, -72 28 L -44 0 C -20 38, 30 40, 58 0 Z",
    "M -46 34 C -56 -6, -40 -30, -36 -52 L -14 -32 C -4 -35, 4 -35, 14 -32 L 36 -52 C 40 -30, 56 -6, 46 34 C 24 48, -24 48, -46 34 Z",
    "M -10 50 L -10 -50 L 44 -60 L 44 30 C 44 46, 16 46, 18 28 C 20 16, 36 16, 44 22 L 44 -36 L -10 -26 L -10 42 C -10 60, -40 60, -38 42 C -36 30, -18 28, -10 34 Z",
    "M -34 -54 L 14 -54 L 38 -30 L 38 54 L -34 54 Z",
];
