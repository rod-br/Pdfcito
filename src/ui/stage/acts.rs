//! El guion de cada escena. El piso está en cero, para arriba es negativo, y todo pasa entre -380 y 380.
use super::super::cat::{self, BLUE, Blob, CURL, FACE, GREEN, LILAC, Lips, ORANGE, RED, Skin, YELLOW, full, hold, reach, sit, tip_at};
use super::super::cito::acts::{bump, blend, shutter, stay, tails};
use super::super::fx::swallow;
use super::super::ink::{At, flat};
use super::super::props::{self, DOODLES, Leaf, PAPER, crumbs, padlock, rays, scribble, spark, wax};
use super::*;
use std::f32::consts::{PI, TAU};

/// Una hoja en algún lugar: centro, tamaño y giro.
#[derive(Clone, Copy)]
struct Spot {
    c: Vec2,
    k: f32,
    a: f32,
}
/// De un lugar a otro por el aire, con una altura extra de `up` a mitad de camino.
fn glide(a: Spot, b: Spot, t: f32, up: f32) -> Spot {
    Spot { c: lerp(a.c, b.c, t) - vec2(0.0, up * 4.0 * t * (1.0 - t)), k: lerp(a.k, b.k, t), a: lerp(a.a, b.a, t) }
}
fn swell(a: Blob, b: Blob, t: f32) -> Blob { std::array::from_fn(|i| lerp(a[i], b[i], t)) }
/// Dónde están los pies y dónde lo que tiene en la mano.
type Mark = (Vec2, Pos2);
/// Inclinación de lo que muestra en alto.
pub const SWAY: f32 = 0.13;

/// Mordiscos a la primera, en segundos.
const BITES: [f32; 3] = [0.84, 1.0, 1.16];
/// Compás de los rebotes, de las fotos y de los dibujos.
const HIT: f32 = 0.78;
const BEAT: f32 = 0.56;
const CLICK: f32 = 0.5;
const DRAW: f32 = 1.55;
const ROWS: usize = 6;

impl Show {
    /// Cuántas se ven pasar y cada cuánto.
    fn flow(&self) -> (usize, f32) {
        let m = self.total.min(9);
        (m, (0.95 / m as f32).min(0.14))
    }
    /// Lo que dura el principio, antes de que pueda terminar.
    pub(super) fn intro(&self) -> f32 {
        let (m, step) = self.flow();
        match self.kind {
            Kind::Eat => 1.42 + if m > 1 { (m as f32 - 2.0) * step + 0.36 } else { 0.0 } + 0.42,
            Kind::Press => HIT + BEAT * 2.0,
            Kind::Shoot => 0.5 + CLICK * self.total.min(5) as f32,
            Kind::Trace => 0.5 + DRAW,
            Kind::Slurp => 2.0,
            Kind::Deal(..) => 0.7 + self.total.min(14) as f32 * 0.12 + 0.35,
            Kind::Open => 0.0,
        }
    }
    /// Para no cortar un rebote o una foto por la mitad.
    pub(super) fn on_beat(&self, dt: f32) -> bool {
        let every = |from: f32, len: f32| ((self.clock - from) / len).floor() != ((self.clock - dt - from) / len).floor();
        match self.kind { Kind::Press => every(HIT, BEAT), Kind::Shoot => every(0.5, CLICK), Kind::Trace => every(0.5, DRAW), _ => true }
    }
    /// Desde que terminó hasta que se agacha para saltar.
    pub(super) fn lead(&self) -> f32 { match self.kind { Kind::Eat | Kind::Slurp => 0.5, Kind::Press => 0.85, Kind::Deal(..) => 0.1, _ => 0.05 } }
    pub(super) fn finale(&self) -> f32 {
        match self.end {
            Some(End::Bad(_)) => 3.0,
            Some(End::Quiet) if self.kind == Kind::Open => 0.0,
            Some(End::Quiet) => self.lead() + 1.05,
            _ => self.lead() + 1.75 + self.locked() + self.sealed(),
        }
    }
    fn locked(&self) -> f32 { self.lock as u8 as f32 * 0.5 }
    fn sealed(&self) -> f32 { self.seal as u8 as f32 * 0.95 }
    fn photo(&self) -> bool { self.was.is_some() }

    /// Medida de la hoja `i` en la escena.
    pub(super) fn dims(&self, i: usize) -> Vec2 {
        let s = self.tex(i).map_or(vec2(0.707, 1.0), |t| t.1);
        let room = if self.photo() { vec2(128.0, 104.0) } else { vec2(118.0, 148.0) };
        s * (room.x / s.x).min(room.y / s.y)
    }
    fn corners(&self, s: &Set, i: usize, at: Spot) -> [Pos2; 4] {
        let (f, h) = (s.frame(at.c).turn(at.a), self.dims(i) * at.k / 2.0);
        [vec2(-h.x, -h.y), vec2(h.x, -h.y), h, vec2(-h.x, h.y)].map(|q| f.at(q))
    }
    /// La hoja entera, o la foto con su marco.
    fn card(&self, s: &Set, pen: &mut Pen, i: usize, at: Spot, tall: f32) {
        let f = s.frame(at.c).turn(at.a).scale(at.k, at.k * tall);
        self.print(s.p, pen, &f, i);
    }
    fn print(&self, p: &Painter, pen: &mut Pen, f: &Frame, i: usize) {
        let (size, tex) = (self.dims(i), self.tex(i).map(|t| t.0));
        match &self.was {
            None => props::leaf(pen, p, f, &Leaf { size, tex, ruled: true, tag: "", color: RED }),
            Some(w) => snapshot(p, pen, f, size, tex, i, w.get(i).map_or("", |w| w), 1.0),
        }
    }
    /// Una que se dobla, con lo que ya le comieron.
    fn bent(&self, p: &Painter, pen: &mut Pen, i: usize, f: &dyn Fn(f32, f32) -> Pos2, bites: f32) {
        props::bitten(pen, p, f, self.tex(i).map(|t| t.0), &|x| props::bite_line(x, bites));
    }
    pub(super) fn color(&self) -> Color32 {
        match self.tag.as_str() { "PDF" => RED, "SVG" => Color32::from_rgb(226, 126, 44), "TXT" => Color32::from_rgb(60, 105, 214), _ => Color32::from_rgb(137, 106, 208) }
    }
    /// Lugar de cada una en la pila: siempre el mismo, para que no salte cuando sale la de arriba.
    fn heap(&self, i: usize) -> Spot {
        let j = i as f32;
        Spot { c: vec2(-232.0 + 16.0 * (rnd(i as u32, 91) - 0.5) - 1.5 * j, -80.0 - 3.6 * j), k: 1.0, a: [-0.06, 0.07, -0.1, 0.11, -0.03, 0.08, -0.08, 0.05, -0.05][i % 9] }
    }
    /// Las que todavía están en la pila, con su entrada desde arriba.
    fn stack(&self, s: &Set, pen: &mut Pen, m: usize, taken: impl Fn(usize) -> bool) {
        if (0..m).any(|i| !taken(i)) { fx::ground(s.p, s.at(vec2(-232.0, 0.0)), vec2(74.0, 7.0) * s.k * smooth(part(s.t, 0.2, 0.45)), 0.8) }
        for i in (0..m).rev() {
            if taken(i) { continue }
            let from = 0.1 + (m - 1 - i) as f32 * 0.024;
            let u = 1.0 - (1.0 - part(s.t, from, from + 0.3)).powi(3);
            if u <= 0.0 { continue }
            let at = self.heap(i);
            self.card(s, pen, i, Spot { c: at.c - vec2(40.0 * (1.0 - u), 520.0 * (1.0 - u)), a: at.a - 0.9 * (1.0 - u), ..at }, 1.0);
        }
        pen.flush(s.p);
    }
    fn count(&self, s: &Set, at: Vec2, left: usize, a: f32) {
        if self.total < 2 || left == 0 || a <= 0.0 { return }
        let what = if self.photo() { ["foto", "fotos"] } else { ["hoja", "hojas"] }[(left != 1) as usize];
        s.p.text(s.at(at), egui::Align2::CENTER_CENTER, format!("{left} {what}"), theme::strong((15.0 * s.k).max(12.0)), mix(s.bg, s.mark, 0.75).gamma_multiply(a));
    }
    /// Cae desde arriba al empezar.
    fn fall(&self, s: &Set, q: &mut Pose, at: Vec2) {
        let u = part(s.t, 0.1, 0.42);
        if u < 1.0 {
            *q = Pose { time: s.time, joy: 0.0, wide: 1.0, look: vec2(0.0, 1.0), mouth: vec2(11.0, 14.0), ..Pose::jump() };
            q.lift = 780.0 * (1.0 - u * u);
        }
        q.squash += 0.24 * bump(s.t, 0.42, 0.66) - 0.06 * bump(s.t, 0.66, 0.86);
        fx::ground(s.p, s.at(at), vec2(96.0, 8.0) * s.k * u, 0.8 * u);
        s.dust(at, 90.0, part(s.t, 0.42, 0.9));
    }

    // ——— Se las come ———

    pub(super) fn eat(&mut self, s: &mut Set) -> Mark {
        let (t, z) = (s.t, s.z);
        let me = vec2(52.0, 0.0);
        if z > self.lead() { return self.leap(s, me, z - self.lead()) }
        let (m, step) = self.flow();
        let born = |i: usize| 1.38 + (i as f32 - 1.0) * step;
        let end = if m > 1 { born(m - 1) + 0.36 } else { 1.42 };
        let open = BITES.iter().map(|b| stay(t, b - 0.12, b - 0.04, b - 0.01, b + 0.04)).fold(0.0, f32::max);
        let bites: f32 = BITES.iter().map(|b| part(t, b - 0.02, b + 0.01)).sum();
        let suck = part(t, 1.22, 1.42);
        let gulped = |i: usize| part(t, born(i) + 0.28, born(i) + 0.36);
        let fed = (smooth(suck) + (1..m).map(gulped).sum::<f32>()) / m as f32;
        let chewing = t > end + 0.04;

        let mut q = Pose { time: s.time, ..Pose::default() };
        let near = stay(t, 0.44, 0.54, end - 0.1, end + 0.1);
        q.look = lerp(vec2(0.0, 0.2), vec2(-0.95, -0.1), near);
        q.lean = -0.045 * stay(t, 1.3, 1.45, end - 0.1, end + 0.1);
        q.wide = stay(t, 0.4, 0.5, 0.7, 0.8).max(stay(t, 1.24, 1.34, end, end + 0.1));
        let grab = stay(t, 0.52, 0.72, 1.26, 1.44);
        q.arms = [0, 1].map(|i| blend(cat::rest()[i], hold()[i], grab));
        if t > 0.6 && t < 1.2 { q.look = vec2(0.0, 1.3); q.blep = 1.0 - open }
        if open > 0.04 { q.mouth = vec2(58.0, 84.0) * open; q.joy = (open > 0.4) as u8 as f32; q.blep = 0.0 }
        // Con la primera adentro, las demás entran solas.
        let gape = stay(t, 1.18, 1.25, end - 0.03, end + 0.05);
        let pulse = (1..m).map(|i| bump(t, born(i) + 0.24, born(i) + 0.42)).fold(0.0, f32::max);
        if gape > 0.04 { q.mouth = vec2(50.0, 74.0 - 12.0 * pulse) * gape; q.blep = 0.0 }
        q.squash = BITES.iter().map(|b| 0.07 * bump(t, *b, b + 0.12)).sum::<f32>() + 0.045 * pulse + 0.1 * bump(t, end, end + 0.2);
        let puffed = if z < 0.0 { smooth(fed * 1.15) * (0.7 + 0.3 * smooth(part(t, end, end + 0.15))) } else { 1.0 - smooth(part(z, 0.02, 0.2)) };
        q.body = swell(sit(4.0 * open, 0.0, 0.0), full(), puffed);
        if chewing && z < 0.12 {
            q.lips = Lips::Chew;
            q.look = vec2(0.0, 0.2);
            // Mastica con los ojos cerrados y cada tanto espía.
            let peek = (s.time * 0.45).fract();
            q.lids = 1.0 - stay(t, end, end + 0.15, 90.0, 91.0) * (1.0 - stay(peek, 0.62, 0.66, 0.84, 0.88));
            q.squash += 0.014 * (s.time * 26.0).sin();
            q.blush = 1.3;
        }
        if z >= 0.0 {
            // Traga, le hace ruido la panza y se pone contento.
            q.squeeze = (z < 0.3) as u8 as f32;
            q.squash += -0.1 * bump(z, 0.0, 0.16) + 0.14 * bump(z, 0.12, 0.34);
            q.body = swell(q.body, sit(0.0, 18.0, 0.0), bump(z, 0.1, 0.6));
            q.lean = 0.016 * (z * 78.0).sin() * stay(z, 0.26, 0.32, 0.46, 0.5);
            if z > 0.3 { q.look = vec2(0.0, -0.8); q.wide = 1.0; q.lips = Lips::Flat }
        }
        self.fall(s, &mut q, me);
        let q = self.blend(1 + (z >= 0.0) as u8, t, q);

        let mut pen = s.pen();
        self.stack(s, &mut pen, m, |i| if i == 0 { t > 0.5 } else { t > born(i) });
        let gone = if m > 1 { part(t, born(1), end) } else { 0.0 };
        self.count(s, vec2(-232.0, 20.0), if t < 0.5 { self.total } else { ((self.total - 1) as f32 * (1.0 - gone)).round() as usize }, smooth(part(t, 0.3, 0.45)) * (1.0 - part(t, end, end + 0.25)));

        // La que tiene en las manos, en el cuadro de Cito.
        let bite = if open > 0.0 { open } else { 0.0 };
        let (size, skin) = (self.dims(0) / U * 0.8, Skin::new(s.at(me), CAT * s.k, &q));
        let mine = |u: f32, v: f32| skin.at(vec2(200.0 + (u - 0.5) * size.x, 272.0 - 48.0 * bite + (v - 0.5) * size.y) + vec2((v - 0.5) * 6.0, 0.0));
        let got = smooth(part(t, 0.5, 0.72));
        let me2 = &*self;
        s.cat(me, &q, |l, p, pen, sp| {
            let lips = sp.lips * 0.8;
            match l {
                Layer::Hold if got >= 1.0 && suck <= 0.0 && open < 0.3 => me2.bent(p, pen, 0, &mine, bites),
                Layer::Maw if got >= 1.0 && suck <= 0.0 => {
                    pen.flush(p);
                    let q = p.with_clip_rect(p.clip_rect().intersect(Rect::everything_below(sp.upper)));
                    me2.bent(&q, pen, 0, &mine, bites);
                    pen.flush(&q);
                }
                Layer::Maw => {
                    if suck > 0.0 && suck < 1.0 {
                        let c = [mine(0.0, 0.0), mine(1.0, 0.0), mine(1.0, 1.0), mine(0.0, 1.0)];
                        me2.bent(p, pen, 0, &swallow(c, sp.mouth, lips, suck), bites);
                    }
                    for i in (1..m).rev() {
                        let u = part(t, born(i), born(i) + 0.36);
                        if u <= 0.0 || u >= 1.0 { continue }
                        // Vuela de la pila a la boca, girando, y al llegar se afina.
                        let to = Spot { c: (sp.mouth - s.o) / s.k + vec2(-26.0, -8.0), k: 0.62, a: me2.heap(i).a + 0.8 * [1.0, -1.0][i % 2] };
                        let at = glide(me2.heap(i), to, smooth(u * 1.12), 62.0);
                        me2.bent(p, pen, i, &swallow(me2.corners(s, i, at), sp.mouth, lips, part(u, 0.42, 1.0)), 0.0);
                    }
                }
                Layer::Front if chewing && z < 0.0 => {
                    // Un pedazo que quedó afuera.
                    let f = Frame::new(sp.mouth + vec2(17.0, 9.0) * sp.skin.k, sp.skin.k).turn(-0.3 + 0.12 * (s.time * 26.0).sin());
                    let w = 1.0 - part(t, end + 0.9, end + 1.1);
                    pen.tile(&[vec2(-14.0, -10.0), vec2(22.0 * w, -13.0), vec2(26.0 * w, 9.0), vec2(8.0 * w, 5.0), vec2(4.0, 15.0), vec2(-12.0, 8.0)], &f, Color32::WHITE, 3.0);
                }
                _ => {}
            }
        });
        // La primera va por el aire hasta sus manos.
        if got > 0.0 && got < 1.0 {
            let c = (mine(0.5, 0.5) - s.o) / s.k;
            self.card(s, &mut pen, 0, glide(self.heap(0), Spot { c, k: 0.8, a: 0.0 }, got, 90.0), 1.0);
        }
        let chin = s.at(me + (vec2(200.0, 214.0) - FLOOR) * U);
        for (i, b) in BITES.iter().enumerate() {
            crumbs(&mut pen, chin, s.k * 0.95, (t - b) / 0.6, self.seed ^ i as u32, 8, RED);
            pen.flush(s.p);
            let at = [vec2(186.0, -252.0), vec2(-72.0, -272.0), vec2(74.0, -304.0)][i];
            s.shout(at, "¡ÑAM!", [38.0, 46.0, 58.0][i], [0.17, -0.16, 0.05][i], (t - b) / [0.36, 0.4, 0.56][i], [YELLOW, Color32::WHITE, YELLOW][i]);
        }
        for i in 1..m { crumbs(&mut pen, chin, s.k * 0.8, (t - born(i) - 0.3) / 0.55, self.seed ^ (i as u32 * 31), 4, [BLUE, YELLOW, GREEN][i % 3]) }
        if chewing && z < 0.0 {
            let (n, u) = ((t / 0.5) as u32, (t / 0.5).fract());
            crumbs(&mut pen, chin, s.k * 0.72, u, n * 13, 4, RED);
            for d in [-1.0f32, 1.0] {
                // Los cachetes van y vienen.
                for (x, h) in [(168.0, 26.0), (184.0, 15.0)] {
                    let x = x + 3.0 * (s.time * 26.0).sin();
                    let c = |y: f32, b: f32| s.at(me + vec2(d * (x + b) * U, (180.0 + y - FLOOR.y) * U));
                    pen.line(&[c(-h, -4.0), c(-h * 0.4, 1.0), c(h * 0.4, 1.0), c(h, -4.0)], false, 3.2, 0.5, s.mark);
                }
            }
        }
        pen.flush(s.p);
        s.shout(me + vec2(116.0, -236.0), "¡GLUP!", 48.0, 0.14, (z - 0.02) / 0.6, Color32::WHITE);
        (me, s.at(vec2(150.0, -230.0)))
    }

    // ——— Se sienta encima ———

    pub(super) fn press(&mut self, s: &mut Set) -> Mark {
        let (t, z) = (s.t, s.z);
        let n = self.total.min(6);
        let tall = (42.0 + 13.0 * self.total as f32).min(124.0);
        let b = ((t - HIT) / BEAT).max(0.0);
        let (hits, f) = if z >= 0.0 { ((self.out.unwrap_or(t) - HIT) / BEAT, 0.0) } else { (b.floor(), b.fract()) };
        // Cada caída lo deja más chato, y con la última queda como tiene que quedar.
        let level = |k: f32| 1.0 - 0.42 * (1.0 - (-0.55 * k).exp());
        let thin = if self.before > 0 && self.after > 0 { (self.after as f32 / self.before as f32).clamp(0.12, 0.8) } else { 0.3 };
        let last = part(z, 0.5, 0.58);
        let squash = if t < HIT { 1.0 } else if z >= 0.0 { lerp(level(hits), thin.min(level(hits)), last) } else { lerp(level(hits), level(hits + 1.0), smooth(part(f, 0.0, 0.18))) };
        let grown = (0..n).map(|i| part(t, 0.3 + i as f32 * 0.05, 0.36 + i as f32 * 0.05)).sum::<f32>() / n as f32;
        let h = (tall * squash * grown).max(3.0);
        let air = if t < HIT { 720.0 * (1.0 - part(t, 0.44, HIT).powi(2)) } else if z >= 0.0 { 124.0 * 4.0 * part(z, 0.0, 0.5) * (1.0 - part(z, 0.0, 0.5)) } else { 62.0 * 4.0 * f * (1.0 - f) };
        let hit = if z >= 0.0 { z - 0.5 } else if t > HIT { f * BEAT } else { -1.0 };
        let soft = if hit > 0.0 { (-hit * 9.0).exp() } else { 0.0 };
        let on = if air < 1.0 { 1.0 } else { (1.0 - air / 26.0).max(0.0) };
        let plate = -46.0 + 5.0 * soft;
        let sag = (12.0 * on + 13.0 * soft) * squash.max(0.3);
        let feet = vec2(0.0, plate - h - air + sag * 0.72);
        let big = (0.0..0.5).contains(&z);

        if z > self.lead() {
            let mut pen = s.pen();
            fx::ground(s.p, s.at(Vec2::ZERO), vec2(168.0, 9.0) * s.k, 0.8);
            props::scale(&mut pen, s.p, &s.frame(Vec2::ZERO), 316.0, &super::super::dialogs::weight(self.after.max(1)), 0.0);
            props::heap(&mut pen, &s.frame(vec2(0.0, plate)), 236.0, h, 0.0, 6.0);
            pen.flush(s.p);
            let r = self.leap(s, vec2(0.0, plate - h + 4.0), z - self.lead());
            self.saved(s, z - self.lead());
            return r;
        }
        let mut q = Pose { time: s.time, squash: 0.03 + 0.2 * soft * bump(hit, 0.0, 0.3).max(0.2), ..Pose::press() };
        if t < HIT || big {
            let fly = Pose { time: s.time, joy: big as u8 as f32, wide: 1.0 - big as u8 as f32, look: vec2(0.0, 1.0), mouth: vec2(13.0, 17.0), ..Pose::jump() };
            q = if big { Pose::mix(&q, &fly, stay(z, 0.04, 0.14, 0.4, 0.5)) } else { fly };
        } else {
            // En el aire se estira apenas y mira de reojo cómo va el número.
            q.squash -= 0.05 * (air / 62.0).min(1.0);
            let peek = (s.time * 0.4).fract();
            q.lids = stay(peek, 0.55, 0.6, 0.85, 0.9) * 0.8;
            q.look = vec2(0.5, 0.9);
        }
        if z >= 0.5 { q.lids = 0.0; q.joy = 1.0 }
        let q = self.blend(1 + (z >= 0.0) as u8, t, q);

        let mut pen = s.pen();
        fx::ground(s.p, s.at(Vec2::ZERO), vec2(168.0, 9.0) * s.k * smooth(part(t, 0.1, 0.3)), 0.8);
        // Marca lo que pesaba de verdad, y con el último golpe baja a lo que quedó pesando.
        let shown = if z >= 0.5 && self.after > 0 { lerp(self.before.max(self.after) as f32, self.after as f32, smooth(part(z, 0.5, 0.8))) as u64 } else { (self.before as f32 * if t < HIT { grown } else { 1.0 }) as u64 };
        let up = back(part(t, 0.06, 0.34));
        let label = if shown == 0 { "· · ·".into() } else { super::super::dialogs::weight(shown) };
        props::scale(&mut pen, s.p, &s.frame(vec2(0.0, 90.0 * (1.0 - up))), 316.0, &label, 5.0 * soft);
        if grown > 0.0 { props::heap(&mut pen, &s.frame(vec2(0.0, plate)), 236.0, h, 0.5 * soft + 0.2 * (1.0 - squash), sag) }
        for i in 0..n {
            // Van cayendo planas, una arriba de otra.
            let u = part(t, 0.06 + i as f32 * 0.05, 0.34 + i as f32 * 0.05);
            if u <= 0.0 || u >= 1.0 { continue }
            let side = [-1.0, 1.0][i % 2];
            self.card(s, &mut pen, i, Spot { c: vec2(side * 90.0 * (1.0 - u), lerp(-560.0, plate - h, u * u)), k: lerp(1.0, 1.5, u), a: side * 0.5 * (1.0 - u) }, lerp(1.0, 0.1, smooth(u)));
        }
        pen.flush(s.p);
        s.cat(feet, &q, |_, _, _, _| {});
        // Rayas de fuerza a los costados en cada golpe.
        let force = part(hit, 0.0, 0.34);
        if hit > 0.0 && force < 1.0 {
            for d in [-1.0f32, 1.0] {
                let (x, y) = (d * (150.0 + 14.0 * force + 20.0 * (1.0 - squash)), plate - h * 0.5);
                pen.stroke(&[vec2(x + d * 14.0, y - 20.0), vec2(x, y), vec2(x + d * 14.0, y + 20.0)], &s.frame(Vec2::ZERO), 4.4, 0.8, s.mark.gamma_multiply(1.0 - force * force));
            }
            s.dust(vec2(0.0, 0.0), 150.0, force);
        }
        if z >= 0.5 { for i in 0..6 { let u = part(z, 0.5, 1.1); let d = [-1.0, 1.0][i % 2]; self.card(s, &mut pen, i, Spot { c: vec2(d * (110.0 + (90.0 + 40.0 * i as f32) * u), plate - 20.0 - (170.0 + 30.0 * i as f32) * u * (1.0 - u) * 2.2 + 40.0 * u * u), k: 0.34 * (1.0 - u), a: d * u * (4.0 + i as f32) }, 1.0) } }
        pen.flush(s.p);
        self.saved(s, z - self.lead());
        (vec2(0.0, feet.y), s.at(vec2(120.0, -330.0)))
    }
    /// Cuánto bajó, en un cartelito.
    fn saved(&self, s: &Set, l: f32) {
        if self.before == 0 || self.after == 0 || self.after >= self.before { return }
        let pct = ((1.0 - self.after as f32 / self.before as f32) * 100.0).round() as u32;
        let k = back(part(l, -0.28, 0.0));
        if pct == 0 || k <= 0.02 { return }
        let mut pen = s.pen();
        let f = s.frame(vec2(204.0, -58.0)).turn(0.1 + 0.03 * (s.time * 3.0).sin()).scale(k, k);
        let ring: Vec<Pos2> = (0..32).map(|i| f.at(Vec2::angled(i as f32 / 32.0 * TAU) * if i % 2 == 0 { 50.0 } else { 42.0 })).collect();
        pen.fan(&ring, f.o, GREEN);
        pen.line(&ring, true, 3.4, 1.0, INK);
        props::text(&mut pen, s.p, &f, Vec2::ZERO, &format!("−{pct} %"), 25.0, INK);
        pen.flush(s.p);
    }

    // ——— Una foto por cada una ———

    pub(super) fn shoot(&mut self, s: &mut Set) -> Mark {
        let (t, z) = (s.t, s.z);
        let me = vec2(-4.0, 0.0);
        let lens = vec2(158.0, 150.0);
        if z > self.lead() {
            self.album(s, usize::MAX);
            // Suelta la cámara, que cae al lado.
            let l = z - self.lead();
            let u = part(l, 0.0, 0.34);
            let hop = 26.0 * bump(l, 0.34, 0.56) + 8.0 * bump(l, 0.56, 0.7);
            let from = me + (lens - FLOOR) * U;
            let mut pen = s.pen();
            fx::ground(s.p, s.at(vec2(-196.0, 0.0)), vec2(50.0, 6.0) * s.k * u, 0.8);
            props::camera(&mut pen, &s.frame(vec2(lerp(from.x, -196.0, u), lerp(from.y, -30.0, u * u) - hop)).turn(-0.07 - 0.13 * u).scale(0.76, 0.76));
            pen.flush(s.p);
            return self.leap(s, me, l);
        }
        let b = ((t - 0.5) / CLICK).max(-1.0);
        let (i, u) = if b < 0.0 { (0, 0.0) } else { (b as usize, b.fract()) };
        // Con más tiempo que hojas, saca otra por las dudas.
        let live = b >= 0.0 && z < 0.0;
        let mut q = Pose { time: s.time, ..Pose::default() };
        let up = stay(t, 0.44, 0.58, 900.0, 901.0);
        q.arms = [0, 1].map(|i| blend(hold()[i], shutter(i), up));
        q.squeeze = (up > 0.7) as u8 as f32;
        let kick = bump(u, 0.52, 0.86) * live as u8 as f32;
        q.lean = 0.05 * kick;
        q.squash = 0.06 * kick;
        self.fall(s, &mut q, me);
        let q = self.blend(1, t, q);
        let mut pen = s.pen();
        let m = self.total.min(9);
        let live_i = if live { i } else { usize::MAX };
        self.stack(s, &mut pen, m, |j| b >= 0.0 && (j < i.min(m) || j == live_i) && !(self.end.is_none() && j + 1 == m && i >= m));
        self.album(s, if live { i } else { 0 });
        let shot = if live { i + (u > 0.52) as usize } else if z >= 0.0 { self.total } else { 0 };
        self.count(s, vec2(-232.0, 20.0), self.total.saturating_sub(shot), smooth(part(t, 0.3, 0.45)));
        let sp = s.cat(me, &q, |l, _, pen, sp| if l == Layer::Hold {
            props::camera(pen, &Frame::new(sp.skin.at(lerp(vec2(200.0, 262.0), lens, up)), sp.skin.k * lerp(0.8, 0.94, up)).turn(-0.07 * up));
        });
        if live {
            let at = sp.skin.at(lens);
            // El lente la chupa.
            if u < 0.5 {
                let j = i % m;
                let to = Spot { c: (at - s.o) / s.k + vec2(-40.0, 6.0), k: 0.62, a: -0.5 };
                let f = glide(self.heap(j), to, smooth(u / 0.46), 70.0);
                self.bent(s.p, &mut pen, j, &swallow(self.corners(s, j, f), at, 15.0 * s.k, part(u, 0.2, 0.5)), 0.0);
                pen.flush(s.p);
            }
            let f = part(u, 0.5, 0.95);
            if f > 0.0 && f < 1.0 {
                fx::glow(s.p, at, 280.0 * s.k * (0.55 + 0.6 * ease(f)), Color32::from_rgb(255, 250, 224).gamma_multiply(1.0 - f));
                rays(&mut pen, at, (58.0 * s.k, 104.0 * s.k), (-PI, PI * 0.8), 10, f, s.mark);
            }
            pen.flush(s.p);
            s.shout(me + vec2([74.0, -104.0][i % 2], -262.0), "¡CLIC!", 38.0, [0.16, -0.18][i % 2], (u - 0.5) / 0.5, [YELLOW, Color32::WHITE][i % 2]);
        }
        (me, s.at(vec2(150.0, -230.0)))
    }
    /// Lugar de cada foto terminada.
    fn hung(i: usize) -> Spot {
        let r = |k| rnd(i as u32, k) - 0.5;
        Spot { c: vec2(232.0 + 46.0 * r(41), -66.0 - 3.5 * (i % 10) as f32 + 12.0 * r(42)), k: 0.86, a: 0.42 * r(43) }
    }
    /// Las que ya sacó, a la derecha. La última todavía viene volando y revelándose.
    fn album(&self, s: &Set, live: usize) {
        let b = ((s.t - 0.5) / CLICK).max(0.0);
        let n = if live == usize::MAX { ((self.out.unwrap_or(s.t) - 0.5) / CLICK).round() as usize } else { b as usize + 1 };
        let mut pen = s.pen();
        for i in n.saturating_sub(10)..n {
            let u = if live == usize::MAX { 1.0 } else { part(b - i as f32, 0.6, 1.5) };
            if u <= 0.0 { continue }
            let dev = if live == usize::MAX { 1.0 } else { part(b - i as f32, 0.9, 2.2) };
            let at = glide(Spot { c: vec2(-34.0, -128.0), k: 0.3, a: -0.2 }, Self::hung(i), smooth(u), 84.0);
            let size = { let d = self.dims(i % self.total.min(self.art.len().max(1))); d * (96.0 / d.max_elem()) };
            let f = s.frame(at.c).turn(at.a).scale(at.k, at.k);
            snapshot(s.p, &mut pen, &f, size, self.tex(i % self.total).map(|t| t.0), i, &self.tag, dev);
        }
        pen.flush(s.p);
    }

    // ——— Las dibuja ———

    pub(super) fn trace(&mut self, s: &mut Set) -> Mark {
        let (t, z) = (s.t, s.z);
        let me = vec2(-104.0, 0.0);
        let b = ((t - 0.5) / DRAW).max(0.0);
        let (n, u) = (b as usize, b.fract());
        let board = vec2(172.0, -150.0);
        let mut pen = s.pen();
        // El tablero baja como una persiana.
        let show = back(part(t, 0.16, 0.5)) * if z >= 0.0 { 1.0 - smooth(part(z, 0.0, 0.2)) } else { 1.0 };
        let i = (n + self.seed as usize) % DOODLES.len();
        let drawn = part(u, 0.06, 0.68);
        let slip = if z < 0.0 { smooth(part(u, 0.86, 1.0)) } else { 0.0 };
        if show > 0.02 {
            for (d, a) in [(vec2(-70.0, -6.0), 0.12), (vec2(70.0, -6.0), -0.12)] { pen.stroke(&[board + d + vec2(0.0, 60.0), board + d + vec2(-230.0 * a, 158.0)], &s.frame(Vec2::ZERO), 9.0, 1.0, INK) }
            let f = s.frame(board).scale(1.0, show);
            props::pill(&mut pen, &f, Vec2::ZERO, vec2(214.0, 236.0), 8.0, LILAC, 3.6);
            pen.tile(&[vec2(-94.0, -106.0), vec2(94.0, -106.0), vec2(94.0, 106.0), vec2(-94.0, 106.0)], &f, PAPER, 2.8);
            let grid = mix(PAPER, BLUE, 0.3);
            for k in 1..8 { let x = -94.0 + 23.5 * k as f32; pen.stroke(&[vec2(x, -103.0), vec2(x, 103.0)], &f, 1.3, 1.0, grid) }
            for k in 1..9 { let y = -106.0 + 23.5 * k as f32; pen.stroke(&[vec2(-91.0, y), vec2(91.0, y)], &f, 1.3, 1.0, grid) }
            pen.flush(s.p);
        }
        if z > self.lead() { return self.leap(s, me, z - self.lead()) }
        // El dibujo, repartido parejo para que la punta vaya siempre a la misma velocidad.
        let even = spread(DOODLES[i], 96);
        let at = |v: Vec2| board + v * 1.42 - vec2(0.0, 240.0 * slip * slip);
        let tip = at(even[(drawn * 96.0) as usize]);
        let work = stay(t, 0.46, 0.62, 900.0, 901.0) * (1.0 - part(u, 0.68, 0.76));
        let mut q = Pose { time: s.time, ..Pose::default() };
        let to = (tip - me) / U + FLOOR;
        q.tail = tails(CURL, tip_at(to), smooth(work));
        q.thick = lerp(q.thick, vec2(24.0, 16.0), work);
        q.wag = 1.0 - work;
        let d = to - FACE;
        q.look = vec2(d.x / d.length().max(90.0), d.y / d.length().max(90.0) * 1.2);
        q.blep = work;
        q.lean = 0.03 * work;
        if u > 0.7 && t > 0.6 { q.joy = 1.0; q.mouth = vec2(14.0, 14.0) * stay(u, 0.7, 0.74, 0.86, 0.94) }
        self.fall(s, &mut q, me);
        let q = self.blend(1, t, q);
        if show > 0.9 && drawn > 0.0 && slip < 1.0 && z < 0.0 {
            let clip = s.p.with_clip_rect(s.p.clip_rect().intersect(Rect::from_min_max(s.at(board - vec2(93.0, 104.0)), s.at(board + vec2(93.0, 104.0)))));
            let k = (drawn * 96.0) as usize;
            let f = s.frame(Vec2::ZERO);
            if drawn >= 1.0 {
                let pop = back(part(u, 0.7, 0.8));
                let fr = Frame::new(s.at(at(Vec2::ZERO)), s.k * 1.42 * lerp(0.9, 1.0, pop));
                if pop > 0.05 { pen.fill(&flat(DOODLES[i]), &fr, [RED, YELLOW, BLUE, ORANGE, LILAC, GREEN][i]) }
                pen.zoomed(fr.unit(), |pen| pen.trace(&flat(DOODLES[i]), &fr, 4.0, INK));
            } else if k > 0 { pen.stroke(&even[..=k].iter().map(|v| at(*v)).collect::<Vec<_>>(), &f, 5.4, 0.8, cat::DIP) }
            // Nudos con sus palancas, como en un programa de dibujo.
            for j in (0..96).step_by(12) {
                let a = part(drawn * 96.0, j as f32, j as f32 + 5.0) * (1.0 - part(u, 0.68, 0.76));
                if a <= 0.0 { continue }
                let (c, dir) = (at(even[j]), (even[j + 1] - even[j]).normalized() * 25.0 * back(a));
                pen.stroke(&[c - dir, c + dir], &f, 1.8, 1.0, cat::DIP);
                for e in [c - dir, c + dir] { pen.oval(e, Vec2::splat(3.6), 0.0, &f, cat::DIP, 0.0) }
                let r = 5.2 * back(a);
                pen.tile(&[c + vec2(-r, -r), c + vec2(r, -r), c + vec2(r, r), c + vec2(-r, r)], &f, Color32::WHITE, 2.4);
            }
            pen.flush(&clip);
        }
        s.cat(me, &q, |_, _, _, _| {});
        (me, s.at(vec2(40.0, -230.0)))
    }

    // ——— Se las toma ———

    pub(super) fn slurp(&mut self, s: &mut Set) -> Mark {
        let (t, z) = (s.t, s.z);
        let me = vec2(112.0, 0.0);
        if z > self.lead() { return self.leap(s, me, z - self.lead()) }
        const ROUND: f32 = 1.75;
        let b = ((t - 0.55) / ROUND).max(0.0);
        let (n, u) = (b as usize, b.fract() * ROUND);
        let page = Spot { c: vec2(-168.0, -112.0), k: 1.45, a: -0.05 };
        // Cuando queda en blanco se va volando y entra otra.
        let (out, inn) = (smooth(part(u, 1.48, ROUND)), if n == 0 { back(part(t, 0.14, 0.46)) } else { smooth(part(u, 0.0, 0.16)) });
        let sip = if t > 0.6 && z < 0.0 { stay(u, 0.1, 0.24, 1.42, 1.56) } else { 0.0 };
        let mut q = Pose { time: s.time, ..Pose::default() };
        q.look = vec2(-0.9, 0.25);
        q.lean = -0.05 * sip;
        q.mouth = vec2(9.0 + 1.6 * (s.time * 30.0).sin(), 11.0 + 1.6 * (s.time * 30.0).cos()) * sip;
        q.blush = 1.0 + 0.5 * sip;
        q.squash = 0.008 * (s.time * 30.0).sin() * sip;
        q.body = swell(sit(0.0, 0.0, 0.0), full(), 0.55 * if z < 0.0 { smooth(part(t, 0.9, 2.0)) } else { 1.0 - smooth(part(z, 0.0, 0.2)) });
        if sip < 0.1 && t > 0.7 { q.blep = 1.0; q.joy = 1.0 }
        if z >= 0.0 { q.squash += -0.1 * bump(z, 0.0, 0.16) + 0.14 * bump(z, 0.12, 0.34); q.joy = 1.0; q.blep = 1.0; q.mouth = Vec2::ZERO }
        self.fall(s, &mut q, me);
        let q = self.blend(1 + (z >= 0.0) as u8, t, q);
        let mut pen = s.pen();
        let away = if z >= 0.0 { smooth(part(z, 0.0, 0.3)) } else { out };
        let at = Spot { c: page.c + vec2(-150.0 * away - 260.0 * (1.0 - inn), -190.0 * away * away), k: page.k * (1.0 - 0.6 * away), a: page.a - 0.8 * away - 0.4 * (1.0 - inn) };
        if away < 1.0 {
            let size = vec2(110.0, 146.0);
            let f = s.frame(at.c).turn(at.a).scale(at.k, at.k);
            fx::ground(s.p, s.at(vec2(-168.0, 0.0)), vec2(84.0, 7.0) * s.k * inn * (1.0 - away), 0.8);
            pen.zoomed(f.unit(), |pen| {
                let (x, y, c) = (size.x / 2.0, size.y / 2.0, 20.0);
                pen.tile(&[vec2(-x, -y), vec2(x - c, -y), vec2(x, c - y), vec2(x, y), vec2(-x, y)], &f, Color32::WHITE, 3.0);
                pen.tile(&[vec2(x - c, -y), vec2(x - c + 1.0, c - y - 1.0), vec2(x, c - y)], &f, cat::DIP, 2.6);
            });
        }
        pen.flush(s.p);
        // Las letras del documento, que despegan del renglón y van a la boca en fila.
        let text: Vec<char> = { let w = self.words.lock().unwrap_or_else(|e| e.into_inner()); if w.is_empty() { "La letra chica dice que el gato se queda con todo el queso y la mitad de los sillones ".chars().collect() } else { w.chars().collect() } };
        let f = s.frame(at.c).turn(at.a).scale(at.k, at.k);
        let skin = Skin::new(s.at(me), CAT * s.k, &q);
        let mouth = skin.face(vec2(0.0, 32.0));
        const COLS: usize = 10;
        const W: f32 = 9.2;
        if z < 0.0 && t > 0.3 {
            for r in 0..ROWS {
                let y = -42.0 + 20.0 * r as f32;
                let (a, e) = (f.at(vec2(-46.0, y)), f.at(vec2(-46.0 + W * COLS as f32, y)));
                let bend = [e, e + vec2(52.0, 40.0 * (r as f32 * 1.7).sin()) * s.k, mouth + vec2(-84.0, 34.0) * s.k, mouth];
                let path = super::super::ink::wire(&bend.map(|p| p.to_vec2()), 18);
                let tail: f32 = path.windows(2).map(|p| (p[1] - p[0]).length()).sum();
                let row = (e - a).length();
                let go = (u - 0.16 - r as f32 * 0.085).max(0.0);
                let run = (go / 0.8).powf(1.7) * (row + tail) * 1.05;
                for c in 0..COLS {
                    let ch = text[(n * ROWS * COLS + r * COLS + c) % text.len()];
                    if ch.is_whitespace() { continue }
                    let x = (c as f32 + 0.5) / COLS as f32 * row + run;
                    if x > row + tail { continue }
                    let (p, d) = if x < row { (a.lerp(e, x / row), (e - a).normalized()) } else { along(&path, x - row) };
                    // Fuera de la hoja culebrean como un fideo.
                    let free = ((x - row) / (50.0 * s.k)).clamp(0.0, 1.0) * ((row + tail - x) / (40.0 * s.k)).clamp(0.0, 1.0);
                    let p = p + vec2(-d.y, d.x) * (x / (22.0 * s.k) - t * 13.0).sin() * 7.0 * s.k * free;
                    let k = 1.0 + 0.6 * free;
                    let fr = Frame::new(p, s.k * k).turn(d.angle() + 0.3 * free * (x / (15.0 * s.k) - t * 9.0).sin());
                    let col = if free > 0.05 { [cat::DIP, RED, Color32::from_rgb(137, 106, 208), Color32::from_rgb(226, 126, 44)][(r + c) % 4] } else { INK };
                    letter(s.p, &fr, ch, 16.5, if free > 0.0 { mix(INK, col, free) } else { INK });
                }
            }
        }
        s.cat(me, &q, |_, _, _, _| {});
        if sip > 0.5 {
            let v = (t * 2.6).fract();
            s.shout(me + vec2(110.0, -250.0), "slurp", 32.0, 0.16, if n % 2 == 0 && u < 1.2 { part(u, 0.3, 1.2) } else { 0.0 }, YELLOW);
            for d in [-1.0f32, 1.0] { pen.line(&[mouth + vec2(d * (18.0 + 8.0 * v), -8.0) * s.k, mouth + vec2(d * (22.0 + 8.0 * v), 2.0) * s.k, mouth + vec2(d * (18.0 + 8.0 * v), 12.0) * s.k], false, 2.6, 0.5, INK.gamma_multiply(1.0 - v)) }
        }
        pen.flush(s.p);
        s.shout(me + vec2(108.0, -236.0), "¡GLUP!", 48.0, 0.14, (z - 0.02) / 0.6, Color32::WHITE);
        (me, s.at(vec2(200.0, -230.0)))
    }

    // ——— Reparte ———

    pub(super) fn deal(&mut self, s: &mut Set, cols: usize, rows: usize) -> Mark {
        let (t, z) = (s.t, s.z);
        let me = vec2(-150.0, 0.0);
        let per = cols * rows;
        let size = if cols > rows { vec2(268.0, 190.0) } else { vec2(204.0, 268.0) };
        let table = vec2(148.0, -size.y / 2.0 - 18.0);
        let cell = size / vec2(cols as f32, rows as f32);
        const EACH: f32 = 0.12;
        let b = ((t - 0.62) / EACH).max(0.0);
        let sent = if z >= 0.0 { ((self.out.unwrap_or(t) - 0.62) / EACH) as usize } else { b as usize };
        let mut pen = s.pen();
        let gone = smooth(part(z, 0.0, 0.25));
        let show = back(part(t, 0.16, 0.48)) * (1.0 - gone);
        fx::ground(s.p, s.at(vec2(148.0, 0.0)), vec2(size.x * 0.46, 7.0) * s.k * show, 0.7);
        let round = sent / per;
        for back_i in [2, 1, 0] {
            // Las que ya se llenaron quedan atrás.
            if back_i > round || show < 0.02 { continue }
            let f = s.frame(table + vec2(9.0, -7.0) * back_i as f32).turn(0.03 * back_i as f32).scale(show, show);
            let h = size / 2.0;
            pen.tile(&[vec2(-h.x, -h.y), vec2(h.x, -h.y), h, vec2(-h.x, h.y)], &f, Color32::WHITE, 3.6);
            if back_i > 0 {
                let first = (round - back_i) * per;
                cells(s.p, &mut pen, &f, size, (cols, rows), first..first + per, &|i| (self.tex(i % self.total).map(|t| t.0), self.dims(i % self.total)));
                continue;
            }
            for j in 0..per {
                let c = vec2((j % cols) as f32 + 0.5, (j / cols) as f32 + 0.5) * cell - h;
                let k = (cell * 0.42).min(cell - Vec2::splat(9.0));
                pen.tile(&[c + vec2(-k.x, -k.y), c + vec2(k.x, -k.y), c + k, c + vec2(-k.x, k.y)], &f, mix(Color32::WHITE, BLUE, 0.16), 0.0);
            }
        }
        let place = |j: usize| {
            let d = self.dims(j % self.total);
            let q = j % per;
            Spot { c: table - size / 2.0 + vec2((q % cols) as f32 + 0.5, (q / cols) as f32 + 0.5) * cell, k: ((cell.x - 12.0) / d.x).min((cell.y - 12.0) / d.y), a: 0.05 * (rnd(j as u32, 61) - 0.5) }
        };
        let hand = me + (vec2(318.0, 196.0) - FLOOR) * U;
        if show > 0.9 || z >= 0.0 {
            for j in (sent - sent % per)..=sent {
                let u = if z >= 0.0 { 1.0 } else { part((b - j as f32) * EACH, 0.0, 0.3) };
                if u <= 0.0 || t < 0.62 { continue }
                let to = place(j);
                let at = glide(Spot { c: hand, k: 0.55, a: -2.4 }, to, smooth(u), 96.0);
                self.card(s, &mut pen, j % self.total, Spot { k: at.k * (1.0 + 0.12 * bump(u, 0.8, 1.0)) * (1.0 - gone), ..at }, 1.0);
            }
        }
        pen.flush(s.p);
        if z > self.lead() { return self.leap(s, me, z - self.lead()) }
        let mut q = Pose { time: s.time, ..Pose::default() };
        let w = (b * TAU).sin() * stay(t, 0.5, 0.62, 900.0, 901.0);
        q.arms[1] = blend(q.arms[1], reach(1, vec2(312.0 + 18.0 * w, 196.0 + 16.0 * w)), stay(t, 0.46, 0.6, 900.0, 901.0));
        q.arms[0] = blend(q.arms[0], hold()[0], stay(t, 0.46, 0.6, 900.0, 901.0));
        q.look = vec2(0.92, 0.1 + 0.5 * w);
        q.lips = Lips::Cat;
        q.blep = 1.0;
        q.lean = 0.02 * w;
        self.fall(s, &mut q, me);
        let q = self.blend(1, t, q);
        let me2 = &*self;
        s.cat(me, &q, |l, p, pen, sp| if l == Layer::Hold && t > 0.5 {
            // El mazo contra la panza.
            for k in (0..4).rev() { me2.print(p, pen, &Frame::new(sp.skin.at(vec2(150.0 + 3.0 * k as f32, 270.0 - 3.0 * k as f32)), sp.skin.k * 0.62).turn(-0.12 + 0.05 * k as f32), k % me2.total) }
        });
        (me, s.at(vec2(0.0, -230.0)))
    }

    // ——— Hojea ———

    pub(super) fn open(&mut self, s: &mut Set) -> Mark {
        let t = s.t;
        let mut q = Pose { time: s.time, ..Pose::default() };
        q.arms = hold();
        let flip = (t * 2.3).fract();
        q.look = vec2(lerp(0.7, -0.7, smooth(flip)), 0.9);
        q.wide = stay((t * 0.4).fract(), 0.4, 0.44, 0.7, 0.74);
        self.fall(s, &mut q, Vec2::ZERO);
        let q = self.blend(1, t, q);
        let tag = self.tag.clone();
        s.cat(Vec2::ZERO, &q, |l, p, pen, sp| if l == Layer::Hold && t > 0.36 { props::book(pen, p, &sp.skin, sp.skin.angle(), flip, &tag) });
        (Vec2::ZERO, s.at(vec2(120.0, -230.0)))
    }

    // ——— Terminó ———

    /// Se agacha, salta con lo que hizo en alto y cae contento. Si va con candado o con firma, se los pone.
    fn leap(&mut self, s: &Set, me: Vec2, l: f32) -> Mark {
        let air = part(l, 0.18, 0.64);
        let hop = 4.0 * air * (1.0 - air);
        let up = stay(l, 0.12, 0.28, 900.0, 901.0);
        let mut q = Pose { time: s.time, ..Pose::default() };
        q.arms[1] = blend(q.arms[1], [vec2(290.0, 258.0), vec2(336.0, 250.0), vec2(360.0, 200.0), vec2(338.0, 142.0)], up);
        q.arms[0] = blend(q.arms[0], cat::up()[0], stay(l, 0.12, 0.28, 0.66, 0.96));
        q.joy = (l > 0.1) as u8 as f32;
        q.mouth = vec2(17.0, 20.0) * stay(l, 0.14, 0.24, 1.3, 1.6);
        q.wag = 1.0 + hop;
        if hop > 0.0 { q = Pose::mix(&q, &Pose { time: s.time, arms: [cat::up()[0], q.arms[1]], ..Pose::jump() }, smooth((hop * 2.4).min(1.0))) }
        q.lift = 148.0 * hop;
        q.squash = 0.2 * bump(l, 0.0, 0.2) - 0.08 * bump(l, 0.18, 0.36) + 0.2 * bump(l, 0.64, 0.86) - 0.05 * bump(l, 0.86, 1.0);
        let c = l - 1.0;
        let sign = c - self.locked();
        // Dónde queda lo que tiene en la mano, visto desde su propio cuadro.
        let sway = SWAY + 0.03 * (s.time * 2.6).sin() * part(l, 0.9, 1.2);
        let gift = |q: &Pose| { let k = Skin::new(s.at(me), CAT * s.k, q); k.at(q.arms[1][3]) + vec2(38.0, -84.0) * U * s.k };
        let pts = scribble();
        if self.seal && sign > -0.12 && sign < 0.9 {
            let w = part(sign, 0.05, 0.42);
            let on = Frame::new(gift(&q), s.k * 0.92).turn(sway).at(line(&pts, w));
            let to = (on - s.at(me)) / (U * s.k) + FLOOR;
            let k = stay(sign, -0.12, 0.04, 0.42, 0.6);
            q.tail = tails(CURL, tip_at(to), k);
            q.thick = lerp(q.thick, vec2(24.0, 17.0), k);
            q.wag = 1.0 - k;
            q.over = (k > 0.3) as u8 as f32;
            if k > 0.4 { q.joy = 0.0; q.blep = 1.0; q.mouth = Vec2::ZERO; q.look = vec2(0.8, -0.8) }
        }
        if self.lock && c > 0.2 && c < 0.75 { q.wink = 1.0; q.joy = 0.0; q.look = vec2(0.7, -0.6); q.mouth = vec2(12.0, 10.0) }
        let q = self.blend(5, s.t, q);

        fx::ground(s.p, s.at(me), vec2(96.0, 8.0) * s.k * (1.0 - 0.45 * hop), 0.8 * (1.0 - 0.5 * hop));
        s.dust(me, 90.0, part(l, 0.64, 1.1));
        let mut pen = s.pen();
        let (at, pop) = (gift(&q), back(part(l, 0.12, 0.34)));
        let over = self.seal && sign > -0.12 && sign < 0.55;
        let object = self.gift(None);
        // Dónde van el sello y el candado sobre lo que muestra.
        let corner = object.size() / 2.0 - vec2(24.0, 26.0);
        if !matches!(self.end, Some(End::Quiet)) { self.party(s, &mut pen, me.x, part(l, 0.42, 2.2)) }
        // Destello detrás de todo.
        let beam = stay(l, 0.16, 0.4, 900.0, 901.0);
        for i in 0..12 {
            let a = i as f32 / 12.0 * TAU + s.time * 0.35;
            let r = s.k * (150.0 + 16.0 * (s.time * 3.0 + i as f32).sin()) * beam;
            if r > 2.0 { s.p.add(egui::Shape::convex_polygon(vec![at, at + Vec2::angled(a - 0.09) * r, at + Vec2::angled(a + 0.09) * r], YELLOW.gamma_multiply(if pal().t > 0.5 { 0.16 } else { 0.3 }), egui::Stroke::NONE)); }
        }
        let show = |pen: &mut Pen| {
            if pop < 0.03 { return }
            let f = Frame::new(at, s.k * 0.92 * pop).turn(sway + 0.5 * (1.0 - part(l, 0.12, 0.4)));
            object.draw(s.p, pen, &f, !(self.seal && sign > 0.0) && !(self.lock && c > 0.0));
            if self.seal && sign > 0.05 {
                props::write(pen, &|v: Vec2| f.at(v), &pts.iter().map(|q| rub(*q)).collect::<Vec<_>>(), part(sign, 0.05, 0.42), 5.0);
                let w = part(sign, 0.5, 0.6);
                if w > 0.0 { wax(pen, &f.shift(corner).scale(lerp(2.4, 0.9, w * w), lerp(2.4, 0.9, w * w))) }
                rays(pen, f.at(corner), (34.0 * s.k, 70.0 * s.k), (0.0, TAU * 0.9), 9, part(sign, 0.6, 0.95), s.mark);
            }
            if self.lock && c > 0.0 {
                // Si además va firmado, el candado queda del otro lado.
                let to = if self.seal { vec2(-corner.x * 0.4, corner.y + 8.0) } else { corner };
                let w = part(c, 0.0, 0.2);
                let f = f.shift(vec2(to.x, lerp(-330.0, to.y, w * w)));
                padlock(pen, &f.scale(0.56, 0.56), 1.0 - part(c, 0.2, 0.26));
                rays(pen, f.o, (40.0 * s.k, 84.0 * s.k), (0.0, TAU * 0.9), 9, part(c, 0.24, 0.56), s.mark);
            }
            pen.flush(s.p);
        };
        if !over { show(&mut pen) }
        s.cat(me, &q, |_, _, _, _| {});
        if over {
            // Mientras firma, la hoja queda atrás de la punta de la cola.
            show(&mut pen);
            let k = Skin::new(s.at(me), CAT * s.k, &q);
            cat::limb(&mut pen, &k, &super::super::ink::wire(&q.tail, 9)[18..], vec2(20.0, 17.0), 3.5, cat::Paw::Ink(0.3, q.dip));
            pen.flush(s.p);
        }
        if self.lock { s.shout(me + vec2(244.0, -262.0), "¡CLAC!", 38.0, 0.16, (c - 0.22) / 0.5, YELLOW) }
        for i in 0..5 {
            let u = (s.time * 0.7 + rnd(i, 7)).fract();
            let d = Vec2::angled(i as f32 * 1.26 + 0.4) * vec2(96.0, 106.0) * s.k;
            spark(&mut pen, at + d, 13.0 * s.k * (u * PI).sin() * stay(l, 0.3, 0.5, 900.0, 901.0), u * 1.3, [YELLOW, Color32::WHITE][i as usize % 2]);
        }
        pen.flush(s.p);
        (me, at)
    }
    /// Papelitos desde los dos costados, con su contorno como todo lo demás. Pasan por detrás de él.
    fn party(&self, s: &Set, pen: &mut Pen, x: f32, t: f32) {
        if t <= 0.0 || t >= 1.0 { return }
        for i in 0..44u32 {
            let r = |k| rnd(i ^ self.seed, k);
            let (side, v, w) = (if i % 2 == 0 { -1.0 } else { 1.0 }, r(82), r(83));
            // Suben frenándose con el aire y después caen planeando.
            let far = 1.0 - (1.0 - t).powi(4);
            let dir = Vec2::angled(-PI * (0.5 - side * (0.02 + 0.2 * r(81))));
            let c = vec2(x + side * 236.0, 0.0) + vec2(-dir.x, dir.y) * (210.0 + 330.0 * v) * far + vec2((s.time * 3.0 + i as f32).sin() * 11.0 * t, 330.0 * t * t);
            let f = s.frame(c).turn(r(84) * TAU + t * 11.0 * (w - 0.5)).scale(1.0, (t * 15.0 + v * 6.0).cos().abs().max(0.2));
            let a = ((1.0 - t) * 5.0).min(1.0);
            let q = [vec2(-8.0, -4.4), vec2(8.0, -4.4), vec2(8.0, 4.4), vec2(-8.0, 4.4)];
            pen.tile(&q, &f, [RED, YELLOW, BLUE, GREEN, LILAC][i as usize % 5].gamma_multiply(a), 0.0);
            // De noche el contorno no se distingue del fondo y ensucia.
            if pal().t < 0.5 { for j in 0..4 { pen.stroke(&[q[j], q[(j + 1) % 4]], &f, 2.4, 1.0, INK.gamma_multiply(a)) } }
        }
        pen.flush(s.p);
    }

    /// Algo salió mal: se atraganta y escupe un bollo.
    pub(super) fn choke(&mut self, s: &mut Set) -> Mark {
        let (t, z) = (s.t, s.z);
        let me = vec2(20.0, 0.0);
        fx::ground(s.p, s.at(me), vec2(110.0, 8.0) * s.k, 0.8);
        let mut pen = s.pen();
        if z < 1.75 {
            let heave = bump(z, 0.05, 0.42) * 0.8 + bump(z, 0.46, 0.92);
            let spit = stay(z, 0.76, 0.84, 1.1, 1.3);
            cat::cough(s.p, s.at(me), CAT * s.k, s.time, heave, spit, cat::DIP);
            self.phase = 6;
            self.last = None;
        } else {
            // Se sienta y mira para otro lado.
            let q = Pose { time: s.time, look: vec2(if z < 2.5 { 0.9 } else { 0.0 }, -0.3), lips: Lips::Flat, blush: 1.5, squash: 0.14 * bump(z, 1.75, 2.0), ..Pose::default() };
            let q = self.blend(7, t, q);
            s.cat(me, &q, |_, _, _, _| {});
            s.dust(me, 80.0, part(z, 1.75, 2.1));
        }
        let f = z - 0.82;
        if f > 0.0 {
            let y = if f < 0.34 { -74.0 + 500.0 * f * f } else { -22.0 - 48.0 * ((f - 0.34) * 5.0).sin().abs() * (1.0 - part(f, 0.34, 1.0)) };
            let x = me.x - 120.0 - 110.0 * ease(part(f, 0.0, 1.2));
            props::ball(&mut pen, &s.frame(vec2(x, y)).turn(-6.0 * ease(part(f, 0.0, 1.2))));
            crumbs(&mut pen, s.at(vec2(me.x - 108.0, -80.0)), s.k, f / 0.7, self.seed, 8, RED);
            rays(&mut pen, s.at(vec2(me.x - 104.0, -84.0)), (28.0 * s.k, 70.0 * s.k), (PI * 0.75, PI * 1.3), 4, f / 0.35, s.mark);
        }
        pen.flush(s.p);
        s.shout(me + vec2(-96.0, -226.0), "¡COF!", 40.0, -0.16, (z - 0.1) / 0.5, Color32::WHITE);
        s.shout(me + vec2(-120.0, -250.0), "¡PUAJ!", 48.0, 0.12, (z - 0.8) / 0.8, YELLOW);
        (me, s.at(vec2(0.0, -200.0)))
    }
}

/// Foto con marco blanco del tamaño que sea. `dev` de 0 a 1: se va revelando.
#[allow(clippy::too_many_arguments)]
pub fn snapshot(p: &Painter, pen: &mut Pen, f: &Frame, size: Vec2, tex: Option<TextureId>, i: usize, tag: &str, dev: f32) {
    pen.zoomed(f.unit(), |pen| {
        let h = size / 2.0;
        let foot = if tag.is_empty() { 8.0 } else { 27.0 };
        let q = |x: f32, y: f32| vec2(x, y - (foot - 8.0) / 2.0);
        pen.tile(&[q(-h.x - 8.0, -h.y - 8.0), q(h.x + 8.0, -h.y - 8.0), q(h.x + 8.0, h.y + foot), q(-h.x - 8.0, h.y + foot)], f, Color32::WHITE, 3.4);
    });
    let foot = if tag.is_empty() { 0.0 } else { 9.5 };
    picture(p, pen, &f.shift(vec2(0.0, -foot)), size, tex, i);
    pen.zoomed(f.unit(), |pen| {
        let h = size / 2.0;
        if dev < 1.0 { pen.tile(&[vec2(-h.x, -h.y - foot), vec2(h.x, -h.y - foot), vec2(h.x, h.y - foot), vec2(-h.x, h.y - foot)], f, Color32::from_rgb(74, 66, 84).gamma_multiply(1.0 - dev), 0.0) }
        props::text(pen, p, f, vec2(0.0, h.y - foot + 13.0), tag, 17.0, INK);
    });
}
/// Una imagen con su borde. Si todavía no se dibujó va un paisaje.
pub fn picture(p: &Painter, pen: &mut Pen, f: &Frame, size: Vec2, tex: Option<TextureId>, i: usize) {
    pen.zoomed(f.unit(), |pen| {
        let h = size / 2.0;
        let frame = [vec2(-h.x, -h.y), vec2(h.x, -h.y), h, vec2(-h.x, h.y)];
        match tex {
            Some(t) => {
                pen.flush(p);
                let mut m = egui::Mesh::with_texture(t);
                for (v, uv) in frame.into_iter().zip([pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)]) { m.vertices.push(egui::epaint::Vertex { pos: f.at(v), uv, color: Color32::WHITE }) }
                m.add_triangle(0, 1, 2);
                m.add_triangle(0, 2, 3);
                p.add(m);
            }
            None => {
                let hue = [(Color32::from_rgb(207, 230, 247), GREEN, YELLOW), (Color32::from_rgb(251, 217, 196), LILAC, RED), (Color32::from_rgb(230, 240, 214), BLUE, ORANGE)][i % 3];
                pen.tile(&frame, f, hue.0, 0.0);
                pen.oval(vec2(h.x * 0.42, -h.y * 0.4), Vec2::splat(h.y * 0.26), 0.0, f, hue.2, 0.0);
                pen.tile(&[vec2(-h.x, h.y), vec2(-h.x, h.y * 0.7), vec2(-h.x * 0.35, -h.y * 0.25), vec2(h.x * 0.25, h.y)], f, hue.1, 0.0);
                pen.tile(&[vec2(0.0, h.y), vec2(h.x * 0.55, h.y * 0.1), vec2(h.x, h.y * 0.6), h], f, hue.1, 0.0);
            }
        }
        for j in 0..4 { pen.stroke(&[frame[j], frame[(j + 1) % 4]], f, 2.2, 0.94, INK) }
    });
}
/// Hojas repartidas en columnas y filas adentro de otra. `what` da la imagen y la medida de cada una.
pub fn cells(p: &Painter, pen: &mut Pen, f: &Frame, size: Vec2, (cols, rows): (usize, usize), which: std::ops::Range<usize>, what: &dyn Fn(usize) -> (Option<TextureId>, Vec2)) {
    let cell = size / vec2(cols as f32, rows as f32);
    let gap = (cell.min_elem() * 0.1).min(12.0);
    for (j, i) in which.enumerate() {
        let (tex, d) = what(i);
        let c = vec2((j % cols) as f32 + 0.5, (j / cols) as f32 + 0.5) * cell - size / 2.0;
        picture(p, pen, &f.shift(c), d * ((cell.x - gap) / d.x).min((cell.y - gap) / d.y), tex, i);
    }
}
/// Una letra suelta, centrada en el origen.
fn letter(p: &Painter, f: &Frame, c: char, size: f32, col: Color32) {
    let g = p.layout_no_wrap(c.into(), theme::strong(size * f.unit()), col);
    let (h, (s, q)) = (g.size() / 2.0, f.angle().sin_cos());
    p.add(TextShape::new(f.o - vec2(h.x * q - h.y * s, h.x * s + h.y * q), g, col).with_angle(f.angle()).with_override_text_color(col));
}
/// Punto y dirección a `x` del principio de una línea.
fn along(p: &[Vec2], x: f32) -> (Pos2, Vec2) {
    let mut left = x;
    for w in p.windows(2) {
        let d = w[1] - w[0];
        let l = d.length();
        if left <= l { return ((w[0] + d * (left / l.max(1e-3))).to_pos2(), d / l.max(1e-3)) }
        left -= l;
    }
    (p[p.len() - 1].to_pos2(), Vec2::X)
}
/// Contorno de un dibujo en `n + 1` puntos a la misma distancia. Vuelve al principio.
fn spread(d: &'static str, n: usize) -> Vec<Vec2> {
    let mut pts = flat(d).outline();
    pts.push(pts[0]);
    let len: f32 = pts.windows(2).map(|a| (a[1] - a[0]).length()).sum();
    let (mut k, mut done) = (0, 0.0);
    (0..=n).map(|j| {
        let want = len * j as f32 / n as f32;
        while k + 2 < pts.len() && done + (pts[k + 1] - pts[k]).length() < want { done += (pts[k + 1] - pts[k]).length(); k += 1 }
        lerp(pts[k], pts[k + 1], ((want - done) / (pts[k + 1] - pts[k]).length().max(1e-4)).clamp(0.0, 1.0))
    }).collect()
}
/// La rúbrica sobre la hoja que tiene en la mano.
fn rub(q: Vec2) -> Vec2 { vec2(-44.0 + 72.0 * q.x, 6.0 + 34.0 * q.y) }
fn line(p: &[Vec2], t: f32) -> Vec2 { rub(p[((p.len() - 1) as f32 * t) as usize]) }
