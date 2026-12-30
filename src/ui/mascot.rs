//! Pdfcito: una hojita que mira el puntero, parpadea y se come los archivos.
use super::theme::{self, mix, pal};
use super::widgets::{ease, spring};
use eframe::egui::{Color32, Id, Mesh, Pos2, Shape, Stroke, Ui, Vec2, epaint::CubicBezierShape, pos2, vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Mood {
    Calm,
    /// Hay archivos en el aire: abre la boca.
    Hungry,
    /// Trabajando.
    Chewing,
    Happy,
}

pub fn draw(ui: &Ui, center: Pos2, size: f32, mood: Mood) {
    let p = pal();
    let ctx = ui.ctx();
    let id = Id::unique("pdfcito").with(size as i32);
    let time = if theme::calm() { 0.0 } else { ctx.input(|i| i.time) };
    let t = time as f32;
    let hungry = spring(ctx, id.with("boca"), (mood == Mood::Hungry) as u8 as f32, 18.0, 0.55);
    let happy = spring(ctx, id.with("feliz"), (mood == Mood::Happy) as u8 as f32, 16.0, 0.4);
    let chew = if mood == Mood::Chewing { (t * 11.0).sin() * 0.5 + 0.5 } else { 0.0 };

    // Respira, y salta si está contento.
    let breathe = (t * 2.1).sin() * 0.012;
    let jump = (t * 7.0).sin().abs() * happy;
    let (sx, sy) = (1.0 - breathe + chew * 0.05 - jump * 0.04, 1.0 + breathe - chew * 0.05 + jump * 0.05 + hungry * 0.05);
    let (w, h) = (size * 0.74 * sx, size * 0.94 * sy);
    let foot = center.y + size * 0.5;
    let lift = jump * size * 0.16;
    let c = pos2(center.x, foot - h / 2.0 - lift - size * 0.05);
    let tilt = ((t * 1.3).sin() * 0.018 + (t * 9.0).sin() * 0.04 * hungry) * (1.0 - chew);
    let rot = |v: Vec2| c + vec2(v.x * tilt.cos() - v.y * tilt.sin(), v.x * tilt.sin() + v.y * tilt.cos());
    let paint = ui.painter();

    let sw = size * (0.36 - jump * 0.09);
    for (k, a) in [(1.0, 0.05), (0.82, 0.07), (0.62, 0.08)] {
        paint.add(Shape::ellipse_filled(pos2(center.x, foot + size * 0.02), vec2(sw * k, size * 0.04 * k), Color32::BLACK.gamma_multiply(a)));
    }

    let ink = Color32::from_rgb(24, 33, 58);
    // Patitas.
    for s in [-1.0f32, 1.0] {
        let hip = rot(vec2(s * w * 0.2, h * 0.46));
        let toe = pos2(hip.x + s * size * 0.02, foot - lift * 0.55);
        paint.line_segment([hip, toe], Stroke::new(size * 0.035, ink));
        paint.line_segment([toe, toe + vec2(s * size * 0.05, 0.0)], Stroke::new(size * 0.035, ink));
        paint.circle_filled(toe, size * 0.0175, ink);
        paint.circle_filled(toe + vec2(s * size * 0.05, 0.0), size * 0.0175, ink);
    }

    // Cuerpo: hoja con la punta doblada.
    let (hw, hh, r, fold) = (w / 2.0, h / 2.0, size * 0.075, size * 0.21);
    let mut body = vec![rot(vec2(hw - fold, -hh)), rot(vec2(hw, -hh + fold))];
    for (cx, cy, a0) in [(hw - r, hh - r, 0.0f32), (-hw + r, hh - r, 90.0), (-hw + r, -hh + r, 180.0)] {
        for i in 0..=7 {
            let a = (a0 + 90.0 * i as f32 / 7.0).to_radians();
            body.push(rot(vec2(cx + a.cos() * r, cy + a.sin() * r)));
        }
    }
    let red = mix(p.red, Color32::from_rgb(232, 64, 47), 0.7);
    paint.add(Shape::convex_polygon(body, red, Stroke::NONE));
    let tri = [vec2(hw - fold, -hh), vec2(hw - fold, -hh + fold), vec2(hw, -hh + fold)].map(rot);
    paint.add(Shape::convex_polygon(tri.to_vec(), mix(red, Color32::WHITE, 0.55), Stroke::NONE));

    // Ojos: siguen el puntero.
    let look = ctx.input(|i| i.pointer.hover_pos()).map_or(Vec2::ZERO, |m| {
        let d = m - c;
        d / d.length().max(size) * size * 0.028
    });
    let (lx, ly) = (spring(ctx, id.with("mx"), look.x, 14.0, 0.2), spring(ctx, id.with("my"), look.y, 14.0, 0.2));
    // Parpadeo desparejo, a veces doble.
    let b = |t: f64, period: f64| { let x = t.rem_euclid(period) as f32; if x < 0.16 { (x / 0.16 * std::f32::consts::PI).sin() } else { 0.0 } };
    let blink = if theme::calm() { 0.0 } else { b(time, 3.7).max(b(time, 9.1)) };
    let er = size * 0.088;
    for s in [-1.0f32, 1.0] {
        let e = rot(vec2(s * w * 0.21, -h * 0.1 - hungry * h * 0.04));
        if happy > 0.5 {
            let k = er * 0.95;
            let arc: Vec<Pos2> = (0..=10).map(|i| { let a = std::f32::consts::PI * (1.0 + i as f32 / 10.0); e + vec2(a.cos() * k, a.sin() * k * 0.9 + k * 0.35) }).collect();
            paint.add(Shape::line(arc, Stroke::new(size * 0.036, Color32::WHITE)));
            continue;
        }
        let open = (1.0 - blink) * (1.0 + hungry * 0.15);
        ellipse(ui, e, vec2(er * (1.0 + hungry * 0.12), (er * open).max(size * 0.012)), Color32::WHITE);
        if open > 0.35 {
            let q = e + vec2(lx, ly * open);
            ellipse(ui, q, vec2(er * 0.55, er * 0.55 * open.min(1.0)), ink);
            paint.circle_filled(q + vec2(-er * 0.18, -er * 0.2), er * 0.16, Color32::WHITE);
        }
    }

    // Boca: sonrisa que se abre.
    let m = rot(vec2(0.0, h * 0.17));
    let open = hungry.max(chew * 0.45).max(happy * 0.6);
    let mw = size * (0.1 + 0.05 * open);
    if open > 0.06 {
        ellipse(ui, m + vec2(0.0, size * 0.03 * open), vec2(mw, size * 0.115 * open), ink);
        if open > 0.4 {
            ellipse(ui, m + vec2(0.0, size * 0.095 * open), vec2(mw * 0.55, size * 0.036 * open), Color32::from_rgb(255, 150, 140));
        }
    } else {
        let k = size * 0.07;
        paint.add(CubicBezierShape::from_points_stroke(
            [m + vec2(-mw, -k * 0.2), m + vec2(-mw * 0.5, k), m + vec2(mw * 0.5, k), m + vec2(mw, -k * 0.2)],
            false, Color32::TRANSPARENT, Stroke::new(size * 0.032, ink)));
    }
    if !theme::calm() {
        ctx.request_repaint_after_secs(if mood == Mood::Calm { 1.0 / 30.0 } else { 0.0 });
    }
}

fn ellipse(ui: &Ui, c: Pos2, r: Vec2, color: Color32) {
    ui.painter().add(Shape::ellipse_filled(c, r, color));
}

/// Papelitos cuando algo sale bien. `t` va de 0 a 1.
pub fn confetti(ui: &Ui, origin: Pos2, t: f32, spread: f32) {
    if !(0.0..1.0).contains(&t) || theme::calm() {
        return;
    }
    let p = pal();
    let mut mesh = Mesh::default();
    for i in 0..110u32 {
        // Dispersión fija por papelito, sin generador de azar.
        let h = |k: u32| {
            let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
            for m in [0x7FEB_352Du32, 0x846C_A68B] {
                x = (x ^ (x >> 15)).wrapping_mul(m);
            }
            (x ^ (x >> 16)) % 1000
        };
        let (a, v, s) = (h(1) as f32 / 1000.0, h(2) as f32 / 1000.0, h(3) as f32 / 1000.0);
        let ang = -std::f32::consts::PI * (0.12 + 0.76 * a);
        let d = ease(t) * spread * (0.35 + 0.65 * v);
        let c = origin + vec2(ang.cos() * d, ang.sin() * d + t * t * spread * 1.1);
        let spin = t * 9.0 * (s - 0.5) + a * 6.0;
        let color = [p.red, p.blue, p.yellow, p.green, p.surface][i as usize % 5].gamma_multiply((1.0 - t).min(0.35) / 0.35);
        let (u, w) = (Vec2::angled(spin) * (5.0 + s * 4.0), Vec2::angled(spin + 1.57) * (3.0 + v * 2.0) * (t * 14.0 + s * 6.0).cos());
        let k = mesh.vertices.len() as u32;
        for q in [c - u - w, c + u - w, c + u + w, c - u + w] {
            mesh.colored_vertex(q, color);
        }
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k, k + 2, k + 3);
    }
    ui.painter().add(mesh);
    ui.ctx().request_repaint();
}
