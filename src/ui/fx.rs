//! Efectos sueltos: papelitos, polvo, chispas y hojas que se deforman.
use super::theme::{self, pal};
use super::widgets::ease;
use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureId, Vec2, epaint::Vertex, pos2, vec2};
use std::f32::consts::{PI, TAU};

/// Azar fijo entre 0 y 1: el mismo par da siempre lo mismo, así nada tiembla entre cuadros.
pub fn rnd(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    for m in [0x7FEB_352Du32, 0x846C_A68B] {
        x = (x ^ (x >> 15)).wrapping_mul(m);
    }
    ((x ^ (x >> 16)) % 10_000) as f32 / 10_000.0
}
/// Llega pasándose un poco y vuelve.
pub fn back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.7 * t * t * t + 1.7 * t * t
}
/// Tramo `a..b` de un avance, llevado a 0..1.
pub fn part(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}
/// Suave al salir y al llegar.
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Papelitos cuando algo sale bien. `t` va de 0 a 1.
pub fn confetti(p: &Painter, origin: Pos2, t: f32, spread: f32, n: u32) {
    if !(0.0..1.0).contains(&t) || theme::calm() { return }
    let c = pal();
    let mut mesh = Mesh::default();
    for i in 0..n {
        let (a, v, s) = (rnd(i, 1), rnd(i, 2), rnd(i, 3));
        let ang = -PI * (0.12 + 0.76 * a);
        let d = ease(t) * spread * (0.35 + 0.65 * v);
        let at = origin + vec2(ang.cos() * d, ang.sin() * d + t * t * spread * 1.1);
        let spin = t * 9.0 * (s - 0.5) + a * 6.0;
        let color = [c.red, c.blue, c.yellow, c.green, c.surface][i as usize % 5].gamma_multiply((1.0 - t).min(0.35) / 0.35);
        let (u, w) = (Vec2::angled(spin) * (5.0 + s * 4.0), Vec2::angled(spin + 1.57) * (3.0 + v * 2.0) * (t * 14.0 + s * 6.0).cos());
        quad(&mut mesh, [at - u - w, at + u - w, at + u + w, at - u + w], color);
    }
    p.add(mesh);
    p.ctx().request_repaint();
}
pub fn quad(m: &mut Mesh, q: [Pos2; 4], c: Color32) {
    let k = m.vertices.len() as u32;
    q.into_iter().for_each(|p| m.colored_vertex(p, c));
    m.add_triangle(k, k + 1, k + 2);
    m.add_triangle(k, k + 2, k + 3);
}

/// Nubecita de polvo donde algo desapareció.
pub fn puff(p: &Painter, r: Rect, t: f32, seed: u32) {
    if !(0.0..1.0).contains(&t) || theme::calm() { return }
    let c = pal();
    let (size, out) = (r.size().length().clamp(30.0, 420.0), ease(t));
    let n = (size / 16.0).clamp(8.0, 26.0) as u32;
    for i in 0..n {
        let (a, v, s) = (rnd(seed ^ i, 5) * TAU, rnd(seed ^ i, 6), rnd(seed ^ i, 7));
        let from = r.center() + vec2(a.cos() * r.width() * 0.42, a.sin() * r.height() * 0.42);
        let at = from + Vec2::angled(a) * out * size * (0.05 + 0.13 * v) - vec2(0.0, t * 10.0 * s);
        p.circle_filled(at, size.sqrt() * (0.16 + 0.3 * s) * (1.0 - t * t), theme::mix(c.muted, c.surface, 0.35 + 0.4 * v).gamma_multiply(0.55 * (1.0 - t)));
    }
    p.ctx().request_repaint();
}

/// Brillo de cuatro puntas.
pub fn star(p: &Painter, at: Pos2, r: f32, turn: f32, c: Color32) {
    if r < 0.4 { return }
    let mut m = Mesh::default();
    m.colored_vertex(at, c);
    for i in 0..8 {
        let k = if i % 2 == 0 { r } else { r * 0.3 };
        m.colored_vertex(at + Vec2::angled(turn + i as f32 * PI / 4.0) * k, c);
    }
    (0..8).for_each(|i| m.add_triangle(0, 1 + i, 1 + (i + 1) % 8));
    p.add(m);
}
/// Brillos que titilan alrededor de un rectángulo.
pub fn twinkle(p: &Painter, r: Rect, time: f32, n: u32, c: Color32) {
    if theme::calm() { return }
    for i in 0..n {
        let t = (time * (0.5 + 0.4 * rnd(i, 8)) + rnd(i, 9)).fract();
        let turn = (time * 0.4 + i as f32) as u32;
        let at = pos2(lerp(r.left(), r.right(), rnd(i, 10 + turn % 5)), lerp(r.top(), r.bottom(), rnd(i, 20 + turn % 7)));
        star(p, at, (t * PI).sin() * (4.0 + 7.0 * rnd(i, 11)), time * 0.6, c.gamma_multiply((t * PI).sin()));
    }
}
/// Rayitas que salen de un golpe.
pub fn burst(p: &Painter, at: Pos2, r: f32, t: f32, n: u32, c: Color32) {
    if !(0.0..1.0).contains(&t) || theme::calm() { return }
    for i in 0..n {
        let d = Vec2::angled(i as f32 / n as f32 * TAU + 0.3);
        let (a, b) = (r * (0.45 + 0.55 * ease(t)), r * (0.45 + 0.75 * ease((t * 1.5).min(1.0))));
        p.line_segment([at + d * a, at + d * b], Stroke::new(r * 0.07 * (1.0 - t), c.gamma_multiply(1.0 - t)));
    }
}

/// Un cuadrilátero de cuatro puntas cualquiera visto como superficie: `u` y `v` de 0 a 1.
pub fn inside(q: &[Pos2; 4], u: f32, v: f32) -> Pos2 {
    let (a, b) = (q[0].lerp(q[1], u), q[3].lerp(q[2], u));
    a.lerp(b, v)
}
/// Superficie que se dibuja a partir de una función: sirve para doblar, enrollar o tragar una hoja.
pub fn cloth(tex: Option<TextureId>, n: (u32, u32), f: impl Fn(f32, f32) -> (Pos2, Color32)) -> Mesh {
    let mut m = tex.map_or_else(Mesh::default, Mesh::with_texture);
    for j in 0..=n.1 {
        for i in 0..=n.0 {
            let (u, v) = (i as f32 / n.0 as f32, j as f32 / n.1 as f32);
            let (pos, color) = f(u, v);
            m.vertices.push(Vertex { pos, uv: if tex.is_some() { pos2(u, v) } else { eframe::egui::epaint::WHITE_UV }, color });
        }
    }
    let w = n.0 + 1;
    for j in 0..n.1 {
        for i in 0..n.0 {
            let k = j * w + i;
            m.add_triangle(k, k + 1, k + w);
            m.add_triangle(k + 1, k + w + 1, k + w);
        }
    }
    m
}
/// La hoja `q` se afina y entra por `mouth`. `t` de 0 (entera) a 1 (adentro).
pub fn swallow(q: [Pos2; 4], mouth: Pos2, lips: f32, t: f32) -> impl Fn(f32, f32) -> Pos2 {
    let c = inside(&q, 0.5, 0.5);
    let dir = (mouth - c).normalized();
    // Qué tan adelante está cada punto: lo más cercano a la boca entra primero.
    let along = move |p: Pos2| (p - c).dot(dir);
    let far = q.iter().map(|p| along(*p)).fold(f32::MIN, f32::max).max(1.0);
    move |u, v| {
        let p = inside(&q, u, v);
        let lead = 0.5 + along(p) / far * 0.5;
        let k = smooth(part(t, (1.0 - lead) * 0.55, 0.45 + (1.0 - lead) * 0.55));
        // Primero se angosta hacia la línea de la boca y después la recorre.
        let axis = c + dir * along(p);
        let side = p - axis;
        let thin = side * lerp(1.0, (lips / side.length().max(lips)).min(1.0), smooth(k * 1.6));
        (axis + thin).lerp(mouth + side.normalized() * lips * 0.4 * (1.0 - k), k * k)
    }
}
/// Sombra chata en el piso.
pub fn ground(p: &Painter, at: Pos2, r: Vec2, a: f32) {
    for (k, o) in [(1.0, 0.05), (0.82, 0.07), (0.62, 0.08)] {
        p.add(Shape::ellipse_filled(at, r * k, Color32::BLACK.gamma_multiply(o * a)));
    }
}
