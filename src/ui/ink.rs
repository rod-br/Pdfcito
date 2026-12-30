//! La pluma de los dibujos: rellenos planos y línea a mano, con el grosor apenas vivo.
use super::fx::{lerp, rnd, smooth};
use eframe::egui::{Color32, Mesh, Painter, Pos2, Vec2, epaint::Vertex, epaint::WHITE_UV, vec2};
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;

pub const INK: Color32 = Color32::from_rgb(35, 29, 27);

/// Dónde cae en la pantalla cada punto de un dibujo.
pub trait At {
    fn at(&self, v: Vec2) -> Pos2;
}
impl<F: Fn(Vec2) -> Pos2> At for F {
    fn at(&self, v: Vec2) -> Pos2 { self(v) }
}
/// Un dibujo apoyado en un punto, girado y agrandado.
#[derive(Clone, Copy)]
pub struct Frame {
    pub o: Pos2,
    x: Vec2,
    y: Vec2,
}
impl Frame {
    pub fn new(o: Pos2, k: f32) -> Self { Self { o, x: vec2(k, 0.0), y: vec2(0.0, k) } }
    pub fn turn(self, a: f32) -> Self {
        let (s, c) = a.sin_cos();
        let r = |v: Vec2| vec2(v.x * c - v.y * s, v.x * s + v.y * c);
        Self { x: r(self.x), y: r(self.y), ..self }
    }
    pub fn scale(self, x: f32, y: f32) -> Self { Self { x: self.x * x, y: self.y * y, ..self } }
    pub fn shift(self, v: Vec2) -> Self { Self { o: self.at(v), ..self } }
    pub fn unit(&self) -> f32 { (self.x.length() * self.y.length()).sqrt() }
    pub fn angle(&self) -> f32 { self.x.angle() }
}
impl At for Frame {
    fn at(&self, v: Vec2) -> Pos2 { self.o + self.x * v.x + self.y * v.y }
}

/// Un camino ya aplanado. Se corta en cada esquina: ahí la línea termina y vuelve a arrancar, como a mano.
#[derive(Default)]
pub struct Flat {
    pub runs: Vec<Vec<Vec2>>,
    pub closed: bool,
    /// Cerrado y sin esquinas: la línea empalma consigo misma.
    ring: bool,
    tris: Vec<[u32; 3]>,
}

pub fn cubic(p: [Vec2; 4], t: f32) -> Vec2 {
    let u = 1.0 - t;
    p[0] * (u * u * u) + p[1] * (3.0 * u * u * t) + p[2] * (3.0 * u * t * t) + p[3] * (t * t * t)
}
/// Curva hecha de tramos cúbicos pegados, en puntos.
pub fn wire(p: &[Vec2], n: usize) -> Vec<Vec2> {
    let mut out = vec![p[0]];
    for i in 0..(p.len() - 1) / 3 {
        let c = [p[i * 3], p[i * 3 + 1], p[i * 3 + 2], p[i * 3 + 3]];
        out.extend((1..=n).map(|j| cubic(c, j as f32 / n as f32)));
    }
    out
}

impl Flat {
    fn join(segs: Vec<Vec<Vec2>>, closed: bool) -> Self {
        let turn = |a: &[Vec2], b: &[Vec2]| {
            let (u, v) = (a[a.len() - 1] - a[a.len() - 2], b[1] - b[0]);
            (u.x * v.y - u.y * v.x).atan2(u.dot(v)).abs()
        };
        let mut runs: Vec<Vec<Vec2>> = vec![];
        for s in segs {
            match runs.last_mut() {
                Some(l) if turn(l, &s) < 0.42 => l.extend_from_slice(&s[1..]),
                _ => runs.push(s),
            }
        }
        if closed && runs.len() > 1 && turn(&runs[runs.len() - 1], &runs[0]) < 0.42 {
            let mut l = runs.pop().unwrap();
            l.extend_from_slice(&runs[0][1..]);
            runs[0] = l;
        }
        let ring = closed && runs.len() == 1 && turn(&runs[0], &runs[0]) < 0.42;
        Self { runs, closed, ring, tris: vec![] }
    }
    /// Tramos cúbicos: el primer punto y después de a tres.
    pub fn cubics(p: &[Vec2], n: usize, closed: bool) -> Self {
        Self::join((0..(p.len() - 1) / 3).map(|i| wire(&p[i * 3..i * 3 + 4], n)).collect(), closed)
    }
    /// Camino de SVG con M, L, C, S, Q y Z en mayúscula.
    fn parse(d: &str) -> Self {
        let mut tok = vec![];
        let mut cur = String::new();
        for ch in d.chars() {
            if ch.is_ascii_digit() || ch == '.' || ch == '-' { cur.push(ch); continue }
            if !cur.is_empty() { tok.push(std::mem::take(&mut cur)) }
            if ch.is_ascii_alphabetic() { tok.push(ch.into()) }
        }
        if !cur.is_empty() { tok.push(cur) }
        let (mut i, mut cmd, mut at, mut start, mut last, mut closed) = (0, 'M', Vec2::ZERO, Vec2::ZERO, None::<Vec2>, false);
        let mut segs = vec![];
        while i < tok.len() {
            if let Some(c) = tok[i].chars().next().filter(|c| c.is_ascii_alphabetic()) { cmd = c; i += 1 }
            let mut num = || { let v = vec2(tok[i].parse().unwrap(), tok[i + 1].parse().unwrap()); i += 2; v };
            match cmd {
                'M' => { at = num(); start = at; cmd = 'L'; last = None }
                'L' => { let p = num(); segs.push(vec![at, p]); at = p; last = None }
                'C' | 'S' => {
                    let a = if cmd == 'C' { num() } else { last.map_or(at, |l| at * 2.0 - l) };
                    let (b, p) = (num(), num());
                    segs.push(wire(&[at, a, b, p], 14));
                    at = p; last = Some(b);
                }
                'Q' => { let (a, p) = (num(), num()); segs.push(wire(&[at, at + (a - at) * (2.0 / 3.0), p + (a - p) * (2.0 / 3.0), p], 12)); at = p; last = None }
                _ => { closed = true; if (at - start).length() > 0.5 { segs.push(vec![at, start]) } at = start; last = None }
            }
        }
        let mut f = Self::join(segs, closed);
        f.tris = triangles(&f.outline());
        f
    }
    /// Todo el contorno, sin repetir los puntos de las esquinas.
    pub fn outline(&self) -> Vec<Vec2> {
        let mut v: Vec<Vec2> = vec![];
        for r in &self.runs { for p in r { if v.last().is_none_or(|l| (*l - *p).length() > 1e-3) { v.push(*p) } } }
        if v.len() > 2 && (v[0] - v[v.len() - 1]).length() < 1e-3 { v.pop(); }
        v
    }
}
thread_local! {
    static ART: RefCell<HashMap<(usize, usize), Rc<Flat>>> = Default::default();
}
/// Los dibujos fijos se aplanan una sola vez.
pub fn flat(d: &'static str) -> Rc<Flat> {
    ART.with_borrow_mut(|m| m.entry((d.as_ptr() as usize, d.len())).or_insert_with(|| Flat::parse(d).into()).clone())
}

/// Recorte de orejas: alcanza y sobra para dibujos de pocas puntas.
fn triangles(p: &[Vec2]) -> Vec<[u32; 3]> {
    let n = p.len();
    if n < 3 { return vec![] }
    let cross = |a: Vec2, b: Vec2, c: Vec2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let area: f32 = (0..n).map(|i| { let (a, b) = (p[i], p[(i + 1) % n]); a.x * b.y - a.y * b.x }).sum();
    let sign = area.signum();
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = vec![];
    while idx.len() > 3 {
        let m = idx.len();
        let ear = (0..m).find(|&i| {
            let (a, b, c) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (pa, pb, pc) = (p[a], p[b], p[c]);
            cross(pa, pb, pc) * sign > 1e-6 && !idx.iter().any(|&j| j != a && j != b && j != c && {
                let q = p[j];
                cross(pa, pb, q) * sign >= 0.0 && cross(pb, pc, q) * sign >= 0.0 && cross(pc, pa, q) * sign >= 0.0
            })
        });
        // Un punto alineado o repetido no aporta nada: se saltea.
        let i = ear.unwrap_or_else(|| (0..m).min_by(|&i, &j| { let f = |i: usize| cross(p[idx[(i + m - 1) % m]], p[idx[i]], p[idx[(i + 1) % m]]).abs(); f(i).total_cmp(&f(j)) }).unwrap_or(0));
        if ear.is_some() { out.push([idx[(i + m - 1) % m] as u32, idx[i] as u32, idx[(i + 1) % m] as u32]) }
        idx.remove(i);
    }
    out.push([idx[0] as u32, idx[1] as u32, idx[2] as u32]);
    out
}

pub struct Pen {
    mesh: Mesh,
    /// Píxeles por unidad del dibujo.
    pub k: f32,
    aa: f32,
    count: u32,
}
impl Pen {
    pub fn new(p: &Painter, k: f32) -> Self {
        Self { mesh: Mesh::default(), k, aa: 0.5 / p.ctx().pixels_per_point().max(1.0), count: 0 }
    }
    /// Pasa lo dibujado al lienzo y sigue de cero, para poder meter algo en el medio.
    pub fn flush(&mut self, p: &Painter) {
        if !self.mesh.is_empty() { p.add(std::mem::take(&mut self.mesh)); }
    }
    /// Cada parte arranca con su propio azar: que aparezca otra no hace temblar a las demás.
    pub fn part(&mut self, id: u32) { self.count = id * 40; }
    /// Lo que sigue se dibuja con otra escala.
    pub fn zoomed<R>(&mut self, k: f32, add: impl FnOnce(&mut Pen) -> R) -> R {
        let old = std::mem::replace(&mut self.k, k);
        let r = add(self);
        self.k = old;
        r
    }
    fn dot(&mut self, pos: Pos2, color: Color32) -> u32 {
        self.mesh.vertices.push(Vertex { pos, uv: WHITE_UV, color });
        self.mesh.vertices.len() as u32 - 1
    }
    fn noise(&self, k: u32, x: f32) -> f32 {
        let i = x.floor();
        let v = |i: f32| rnd(i as i32 as u32 ^ (k << 8), 50 + k) * 2.0 - 1.0;
        lerp(v(i), v(i + 1.0), smooth(x - i))
    }

    /// Borde suave alrededor de un contorno. Devuelve el primer vértice; van de a dos, adentro y afuera.
    fn rim(&mut self, pts: &[Pos2], col: Color32) -> u32 {
        let n = pts.len();
        let turn: f32 = (0..n).map(|i| { let (a, b) = (pts[i] - pts[0], pts[(i + 1) % n] - pts[0]); a.x * b.y - a.y * b.x }).sum::<f32>().signum();
        let base = self.mesh.vertices.len() as u32;
        for i in 0..n {
            let d = (pts[(i + 1) % n] - pts[(i + n - 1) % n]).normalized();
            let out = vec2(d.y, -d.x) * turn * self.aa;
            self.dot(pts[i] - out, col);
            self.dot(pts[i] + out, Color32::TRANSPARENT);
        }
        for i in 0..n as u32 {
            let (a, b) = (base + i * 2, base + (i + 1) % n as u32 * 2);
            self.mesh.add_triangle(a, a + 1, b);
            self.mesh.add_triangle(b, a + 1, b + 1);
        }
        base
    }
    /// Relleno que se ve entero desde `c`.
    pub fn fan(&mut self, pts: &[Pos2], c: Pos2, col: Color32) {
        if pts.len() < 3 || col == Color32::TRANSPARENT { return }
        let base = self.rim(pts, col);
        let mid = self.dot(c, col);
        let n = pts.len() as u32;
        for i in 0..n { self.mesh.add_triangle(mid, base + i * 2, base + (i + 1) % n * 2); }
    }
    /// Relleno de un dibujo fijo, tenga la forma que tenga.
    pub fn fill(&mut self, f: &Flat, at: &dyn At, col: Color32) {
        let pts: Vec<Pos2> = f.outline().into_iter().map(|v| at.at(v)).collect();
        if pts.len() < 3 { return }
        let base = self.rim(&pts, col);
        for t in &f.tris { self.mesh.add_triangle(base + t[0] * 2, base + t[1] * 2, base + t[2] * 2); }
    }
    /// Tira entre dos bordes: sirve para patas, colas y hojas que se doblan.
    pub fn strip(&mut self, l: &[Pos2], r: &[Pos2], col: Color32) {
        let base = self.mesh.vertices.len() as u32;
        for (a, b) in l.iter().zip(r) { self.dot(*a, col); self.dot(*b, col); }
        for i in 0..l.len() as u32 - 1 {
            let a = base + i * 2;
            self.mesh.add_triangle(a, a + 1, a + 2);
            self.mesh.add_triangle(a + 1, a + 3, a + 2);
        }
    }

    /// Grosor en píxeles: de lejos la línea no se afina hasta desaparecer.
    fn px(&self, w: f32) -> f32 { (w * self.k).max((w * 0.42).min(1.5)) }
    /// Línea a mano. `w` en unidades del dibujo; las puntas se afinan según `taper` (1 es pareja).
    pub fn line(&mut self, pts: &[Pos2], ring: bool, w: f32, taper: f32, col: Color32) {
        self.count += 1;
        let k = self.count;
        let mut line = pts.to_vec();
        if ring && line.len() > 2 && (line[0] - line[line.len() - 1]).length() > 0.01 { line.push(pts[0]) }
        let len: f32 = line.windows(2).map(|a| (a[1] - a[0]).length()).sum();
        if len < 0.3 { return }
        let w = self.px(w);
        let n = (len / (w * 0.7).clamp(1.5, 3.5)).ceil().clamp(2.0, 320.0) as usize;
        let mut even = Vec::with_capacity(n + 1);
        let (mut i, mut done) = (0, 0.0);
        for j in 0..=n {
            let want = len * j as f32 / n as f32;
            loop {
                let d = (line[i + 1] - line[i]).length();
                if done + d >= want || i + 2 >= line.len() {
                    even.push(line[i].lerp(line[i + 1], ((want - done) / d.max(1e-4)).clamp(0.0, 1.0)));
                    break;
                }
                done += d;
                i += 1;
            }
        }
        if ring { even.pop(); }
        let m = even.len();
        let get = |i: isize| even[if ring { i.rem_euclid(m as isize) } else { i.clamp(0, m as isize - 1) } as usize];
        let base = self.mesh.vertices.len() as u32;
        // Las variaciones se miden en unidades del dibujo: agrandarlo no lo pone más nervioso.
        let (units, scale) = (len / self.k, self.k.max(0.25));
        let mut ends = [(Pos2::ZERO, Vec2::X, 0.0); 2];
        for i in 0..m {
            let d = (get(i as isize + 1) - get(i as isize - 1)).normalized();
            let nrm = vec2(d.y, -d.x);
            let t = i as f32 / if ring { m } else { m - 1 } as f32;
            let x = units * t;
            let wave = |k: u32, f: f32| {
                let a = self.noise(k, x * f);
                if ring { lerp(a, self.noise(k, (x - units) * f), smooth((t - 0.8) / 0.2)) } else { a }
            };
            let edge = (x.min(units - x) / 23.0).min(1.0);
            let e = if ring { 1.0 } else { lerp(taper, 1.0, (edge * PI / 2.0).sin()) };
            let hw = (w * 0.5 * e * (1.0 + 0.17 * wave(k, 0.026))).max(0.3);
            let c = even[i] + nrm * wave(k + 7, 0.02) * 0.4 * scale * if ring { 1.0 } else { edge };
            if i == 0 { ends[0] = (c, -d, hw) } else if i == m - 1 { ends[1] = (c, d, hw) }
            let inner = (hw - self.aa).max(0.0);
            for (o, a) in [(-hw - self.aa, false), (-inner, true), (inner, true), (hw + self.aa, false)] { self.dot(c + nrm * o, if a { col } else { Color32::TRANSPARENT }); }
        }
        let m = m as u32;
        for i in 0..if ring { m } else { m - 1 } {
            let (a, b) = (base + i * 4, base + (i + 1) % m * 4);
            for q in 0..3 {
                self.mesh.add_triangle(a + q, a + q + 1, b + q);
                self.mesh.add_triangle(a + q + 1, b + q + 1, b + q);
            }
        }
        if !ring {
            // Puntas redondas.
            for (c, d, r) in ends {
                let n = (3.0 + r * 1.5).min(10.0) as usize;
                let side = vec2(-d.y, d.x);
                let mid = self.dot(c, col);
                let first = mid + 1;
                for j in 0..=n {
                    let a = PI * (j as f32 / n as f32 - 0.5);
                    let v = d * a.cos() + side * a.sin();
                    self.dot(c + v * (r - self.aa).max(0.0), col);
                    self.dot(c + v * (r + self.aa), Color32::TRANSPARENT);
                }
                for j in 0..n as u32 {
                    let a = first + j * 2;
                    self.mesh.add_triangle(mid, a, a + 2);
                    self.mesh.add_triangle(a, a + 1, a + 2);
                    self.mesh.add_triangle(a + 1, a + 3, a + 2);
                }
            }
        }
    }
    /// Contorno de un camino. Si quedó abierto, sus dos puntas se afinan y no se cierra.
    pub fn trace(&mut self, f: &Flat, at: &dyn At, w: f32, col: Color32) {
        let n = f.runs.len();
        for (i, r) in f.runs.iter().enumerate() {
            let pts: Vec<Pos2> = r.iter().map(|v| at.at(*v)).collect();
            self.line(&pts, f.ring, w, if f.closed || (i > 0 && i < n - 1) { 0.94 } else { 0.72 }, col);
        }
    }
    /// Figura con color plano y contorno.
    pub fn art(&mut self, d: &'static str, at: &dyn At, col: Color32, w: f32) {
        let f = flat(d);
        self.fill(&f, at, col);
        self.trace(&f, at, w, INK);
    }
    pub fn paint(&mut self, d: &'static str, at: &dyn At, col: Color32) { self.fill(&flat(d), at, col); }
    pub fn ink(&mut self, d: &'static str, at: &dyn At, w: f32, taper: f32, col: Color32) {
        for r in &flat(d).runs {
            let pts: Vec<Pos2> = r.iter().map(|v| at.at(*v)).collect();
            self.line(&pts, false, w, taper, col);
        }
    }
    /// Trazo por puntos sueltos.
    pub fn stroke(&mut self, v: &[Vec2], at: &dyn At, w: f32, taper: f32, col: Color32) {
        let pts: Vec<Pos2> = v.iter().map(|v| at.at(*v)).collect();
        self.line(&pts, false, w, taper, col);
    }
    /// Polígono convexo por puntos sueltos, con contorno si `w` no es cero.
    pub fn tile(&mut self, v: &[Vec2], at: &dyn At, col: Color32, w: f32) {
        let pts: Vec<Pos2> = v.iter().map(|v| at.at(*v)).collect();
        let c = pts.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / pts.len() as f32;
        self.fan(&pts, c.to_pos2(), col);
        if w > 0.0 { for i in 0..pts.len() { self.line(&[pts[i], pts[(i + 1) % pts.len()]], false, w, 0.94, INK); } }
    }
    /// Óvalo. `w` cero es sin contorno.
    pub fn oval(&mut self, c: Vec2, r: Vec2, a: f32, at: &dyn At, col: Color32, w: f32) {
        let pts = oval(c, r, a, self.k, at);
        self.fan(&pts, at.at(c), col);
        if w > 0.0 { self.line(&pts, true, w, 1.0, INK); }
    }
}
/// Puntos de un óvalo, más cuanto más grande se ve.
pub fn oval(c: Vec2, r: Vec2, a: f32, k: f32, at: &dyn At) -> Vec<Pos2> {
    let n = (10.0 + r.max_elem() * k * 0.9).min(48.0) as usize;
    let (s, q) = a.sin_cos();
    (0..n).map(|i| { let v = Vec2::angled(i as f32 / n as f32 * TAU) * r; at.at(c + vec2(v.x * q - v.y * s, v.x * s + v.y * q)) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concave_shapes_keep_their_area() {
        // Una L: 3×3 menos el cuadrado de 2×2 de la esquina.
        let f = flat("M 0 0 L 3 0 L 3 1 L 1 1 L 1 3 L 0 3 Z");
        let o = f.outline();
        let area: f32 = f.tris.iter().map(|t| { let [a, b, c] = t.map(|i| o[i as usize]); ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0 }).sum();
        assert!((area - 5.0).abs() < 1e-3, "{area}");
        assert_eq!(f.runs.len(), 6);
    }
    #[test]
    fn smooth_loops_close_on_themselves() {
        let f = flat("M 1 0 C 1 0.55, 0.55 1, 0 1 C -0.55 1, -1 0.55, -1 0 C -1 -0.55, -0.55 -1, 0 -1 C 0.55 -1, 1 -0.55, 1 0 Z");
        assert!(f.ring && f.runs.len() == 1);
    }
}
