//! Pasajes: el tema que se abre en círculo y la hoja que viaja entre el inicio y la mesa de trabajo.
use super::fx::{cloth, inside, lerp, part, shade, smooth};
use super::widgets::{self, step};
use eframe::egui::{self, Color32, Id, Mesh, Painter, Pos2, TextureHandle, TextureId, Vec2, epaint::Vertex, pos2, vec2};
use std::f32::consts::TAU;
use std::sync::Arc;

/// El tema nuevo se abre en círculo desde donde se tocó, sobre una foto del anterior.
pub struct Reveal {
    old: TextureHandle,
    from: Pos2,
    t: f32,
}
impl Reveal {
    pub fn new(ctx: &egui::Context, img: Arc<egui::ColorImage>, from: Pos2) -> Self {
        // Sin transparencias, tenga lo que tenga la ventana.
        let img = egui::ColorImage::new(img.resolution(), img.pixels().iter().map(|c| Color32::from_rgb(c.r(), c.g(), c.b())).collect());
        Self { old: ctx.load_texture("telon", img, egui::TextureOptions::LINEAR), from, t: 0.0 }
    }
    /// Un cuadro, arriba de todo. Devuelve si todavía falta.
    pub fn paint(&mut self, ctx: &egui::Context) -> bool {
        let t = self.t / 0.72;
        self.t += widgets::dt(ctx);
        if t >= 1.0 { return false }
        ctx.request_repaint();
        let view = ctx.content_rect();
        let far = [view.left_top(), view.right_top(), view.left_bottom(), view.right_bottom()].iter().map(|c| (*c - self.from).length()).fold(0.0, f32::max) + 50.0;
        let r = far * lerp(smooth(t), t * t, 0.45);
        // El borde ondula como una gota y se aquieta al crecer.
        let edge = |a: f32| (r + ((a * 3.0 + t * 7.0).sin() * 11.0 + (a * 5.0 - t * 9.0).sin() * 6.0) * (1.0 - t) * part(r, 0.0, 60.0)).max(0.0);
        let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("telon"));
        ctx.move_to_top(layer);
        let p = ctx.layer_painter(layer);
        let uv = |q: Pos2| pos2((q.x - view.left()) / view.width(), (q.y - view.top()) / view.height());
        p.add(ring(self.from, &[(&|a| (edge(a) - 1.2).max(0.0), Color32::TRANSPARENT), (&edge, Color32::WHITE), (&|_| far * 1.6 + 40.0, Color32::WHITE)], Some((self.old.id(), &uv))));
        let dark = Color32::BLACK.gamma_multiply(0.3 * (1.0 - t * t));
        p.add(ring(self.from, &[(&edge, dark), (&|a| edge(a) + 12.0, dark.gamma_multiply(0.38)), (&|a| edge(a) + 34.0, Color32::TRANSPARENT)], None));
        true
    }
}

type Radius<'a> = &'a dyn Fn(f32) -> f32;
type Map<'a> = Option<(TextureId, &'a dyn Fn(Pos2) -> Pos2)>;
/// Coronas concéntricas que se funden de una a otra.
fn ring(c: Pos2, list: &[(Radius, Color32)], tex: Map) -> Mesh {
    const N: u32 = 160;
    let mut m = tex.map_or_else(Mesh::default, |t| Mesh::with_texture(t.0));
    for (r, color) in list {
        for i in 0..=N {
            let a = TAU * i as f32 / N as f32;
            let pos = c + Vec2::angled(a) * r(a % TAU);
            m.vertices.push(Vertex { pos, uv: tex.map_or(egui::epaint::WHITE_UV, |t| t.1(pos)), color: *color });
        }
    }
    for k in 0..list.len() as u32 - 1 {
        for i in 0..N {
            let (a, b) = (k * (N + 1) + i, (k + 1) * (N + 1) + i);
            m.add_triangle(a, a + 1, b);
            m.add_triangle(a + 1, b + 1, b);
        }
    }
    m
}

/// Una hoja de `size` inclinada en el espacio, vista de frente. `turn` va de -1 a 1 en cada eje.
pub fn tilted(c: Pos2, size: Vec2, turn: Vec2) -> impl Fn(f32, f32) -> Pos2 {
    let ((sx, cx), (sy, cy)) = ((turn.x * 0.42).sin_cos(), (turn.y * 0.36).sin_cos());
    move |u, v| {
        let (x, y) = ((u - 0.5) * size.x, (v - 0.5) * size.y);
        let z = 1.0 / (1.0 + (x * sx + y * sy) / (size.x + size.y) * 0.9);
        c + vec2(x * cx, y * cy) * z
    }
}
/// Reflejo que corre por una hoja: más fuerte donde está el puntero.
pub fn glare(put: &impl Fn(f32, f32) -> Pos2, at: Vec2, a: f32) -> Mesh {
    cloth(None, (10, 12), |u, v| {
        let d = vec2(u - 0.5 - at.x * 0.45, v - 0.5 - at.y * 0.45).length();
        (put(u, v), Color32::WHITE.gamma_multiply(a * (1.0 - d * 1.5).clamp(0.0, 1.0).powi(2)))
    })
}

/// Una hoja que viaja: de «recientes» a la mesa de trabajo, o de vuelta a su tarjeta.
pub struct Flight {
    /// El reciente al que pertenece.
    pub id: String,
    /// Vuelve al inicio.
    pub back: bool,
    /// Dónde la espera su tarjeta. Se renueva en cada cuadro.
    pub to: Option<[Pos2; 4]>,
    tex: Option<TextureHandle>,
    q: [Pos2; 4],
    v: [Vec2; 4],
    t: f32,
    /// Cuánto hace que llegó.
    there: f32,
    lost: f32,
}
impl Flight {
    pub fn new(id: String, tex: Option<TextureHandle>, q: [Pos2; 4], back: bool) -> Self {
        Self { id, back, to: None, tex, q, v: [Vec2::ZERO; 4], t: 0.0, there: 0.0, lost: 0.0 }
    }
    /// La tarjeta todavía no la tiene.
    pub fn away(&self, id: &str) -> bool { self.id == id && !(self.back && self.there > 0.0) }

    /// Va hacia `to`: las puntas de adelante tiran y las de atrás se demoran.
    fn chase(&mut self, to: [Pos2; 4], d: f32) {
        let c = inside(&self.q, 0.5, 0.5);
        let dir = (inside(&to, 0.5, 0.5) - c) / 160.0;
        let dir = dir / dir.length().max(1.0);
        for i in 0..4 {
            let speed = 14.5 + 4.5 * (self.q[i] - c).normalized().dot(dir);
            step(&mut self.q[i].x, &mut self.v[i].x, to[i].x, d, speed, 0.16);
            step(&mut self.q[i].y, &mut self.v[i].y, to[i].y, d, speed, 0.16);
        }
    }
    fn near(&self, to: &[Pos2; 4], by: f32) -> bool { self.q.iter().zip(to).all(|(a, b)| (*a - *b).length() < by) }
    fn shadow(&self, p: &Painter, a: f32) {
        let up = (self.v.iter().map(|v| v.length()).sum::<f32>() / 5200.0).min(1.0);
        shade(p, &self.q, 14.0 + 22.0 * up, 6.0 + 16.0 * up, super::theme::shadow(0, 0, (0.17 + 0.13 * up) * a).color);
    }
    fn sheet(&self, p: &Painter, a: f32) {
        self.shadow(p, a);
        let Some(t) = &self.tex else { return };
        p.add(cloth(Some(t.id()), (10, 12), |u, v| (inside(&self.q, u, v), Color32::WHITE.gamma_multiply(a))));
    }

    /// Se despega de la tarjeta mientras el documento se abre.
    pub fn lift(&mut self, p: &Painter) {
        let d = widgets::dt(p.ctx());
        self.t += d;
        let c = inside(&self.q, 0.5, 0.5);
        let to = *self.to.get_or_insert_with(|| self.q.map(|q| c + (q - c) * 1.16 - vec2(0.0, 26.0)));
        self.chase(to, d);
        self.sheet(p, 1.0);
        p.ctx().request_repaint();
    }
    /// Baja a su lugar en la mesa. Devuelve cuánto se ve de la hoja verdadera, o nada si ya terminó.
    pub fn land(&mut self, p: &Painter, to: [Pos2; 4], ready: bool) -> Option<f32> {
        let d = widgets::dt(p.ctx());
        self.t += d;
        self.chase(to, d);
        let a = 1.0 - part(self.there, 0.0, 0.2);
        // La verdadera aparece abajo un cuadro antes de que ésta empiece a irse.
        if self.there > 0.0 || (self.near(&to, 5.0) && ready) || self.t > 1.6 { self.there += d.max(1e-3) }
        self.sheet(p, a);
        p.ctx().request_repaint();
        (a > 0.0).then_some((self.there > 0.0) as u8 as f32)
    }
    /// Vuelve a su tarjeta. `draw` la dibuja con todo el detalle. Devuelve si sigue en el aire.
    pub fn home(&mut self, p: &Painter, draw: impl FnOnce(&Painter, Pos2, f32, f32, f32)) -> bool {
        let d = widgets::dt(p.ctx());
        self.t += d;
        match self.to.take() {
            Some(to) => {
                self.chase(to, d);
                if self.there > 0.0 || self.near(&to, 2.5) || self.t > 1.2 { self.there += d }
            }
            // Sin tarjeta a la vista no tiene adónde ir.
            None if self.t > 0.12 => self.lost += d,
            None => {}
        }
        let a = 1.0 - part(self.there, 0.0, 0.12).max(part(self.lost, 0.0, 0.16));
        let top = self.q[1] - self.q[0];
        self.shadow(p, a);
        draw(p, inside(&self.q, 0.5, 0.5), top.length(), top.angle(), a);
        p.ctx().request_repaint();
        a > 0.0
    }
}
