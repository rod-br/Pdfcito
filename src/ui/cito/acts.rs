//! Lo que Cito hace: rutinas para cuando nadie le pide nada y reacciones para cuando pasa algo.
//! Cada una es un guion: con el tiempo que lleva, arma la pose y pone la utilería.
use super::super::cat::*;
use super::super::fx::{back, lerp, part, rnd, smooth};
use super::super::ink::{At, Frame, INK, Pen, flat, wire};
use super::super::props::{self, *};
use super::super::theme::mix;
use super::super::widgets::ease;
use eframe::egui::{Color32, Painter, Pos2, Rect, Vec2, vec2};
use std::f32::consts::{PI, TAU};

pub type Prop = Box<dyn Fn(&Painter, &mut Pen, &Spots)>;
pub type Scenery = Box<dyn Fn(&Painter, &mut Pen, &Frame)>;

/// Lo que tiene en las manos mientras una ventana pregunta algo.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hold {
    Nothing,
    Sheet,
    Lock,
    Sign,
    Stamp,
    Photos,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    // De base: duran lo que haga falta.
    Idle,
    Read,
    Loaf,
    Photo,
    Carry(Hold),
    Beg,
    Nap,
    // Lo que se le ocurre solo.
    Ball,
    Butterfly,
    Plane,
    Groom,
    Stretch,
    Hunt,
    Carton,
    Mate,
    Type,
    Music,
    Push,
    Wave,
    Tail,
    Sketch,
    Hat,
    Sneeze,
    Soap,
    Mole,
    // Reacciones. El número dice para qué lado.
    Toss,
    Twice,
    Turn(i8),
    Rewind(i8),
    Stamp,
    Dye,
    Oops,
    Flash,
    Lock,
    Cover,
    Nod,
    /// No con la cabeza.
    Nope,
    /// Se prendió o se apagó la luz.
    Light(bool),
    Lens,
    /// Te ayuda a buscar, y sella lo que se cambió todo junto.
    Seek,
    Swap,
    Purr,
    Poke,
    Held,
    /// Copia en el aire el trazo que estás haciendo.
    Copy,
}
/// Las que salen al azar, con cuánto le tiran. Las primeras necesitan piso.
pub const PLAYS: [(Act, f32); 18] = [
    (Act::Ball, 1.0), (Act::Carton, 0.9), (Act::Push, 1.0), (Act::Mole, 0.7), (Act::Hunt, 1.4), (Act::Butterfly, 1.0), (Act::Plane, 1.0), (Act::Groom, 1.0), (Act::Stretch, 0.7),
    (Act::Mate, 1.1), (Act::Type, 0.8), (Act::Music, 1.0), (Act::Wave, 0.4), (Act::Tail, 1.0), (Act::Sketch, 1.1), (Act::Hat, 0.7), (Act::Sneeze, 0.6), (Act::Soap, 0.9),
];
pub const FLOOR_ONLY: usize = 5;

#[derive(Clone, Copy, PartialEq)]
pub enum Body {
    Whole,
    Curled,
    Cough(f32, f32),
}

pub struct Play {
    /// Segundos desde que empezó.
    pub t: f32,
    pub time: f32,
    pub seed: u32,
    /// El puntero, visto desde el cuadro del gato.
    pub mouse: Option<Vec2>,
    /// Hace cuánto golpeó cada mano, cuando teclea a la par.
    pub taps: Option<[f32; 2]>,
    /// El trazo que está copiando y hace cuánto se soltó.
    pub trail: (std::rc::Rc<Vec<Vec2>>, f32),
    /// Color de lo que se dibuja suelto en el aire: tiene que verse en los dos temas.
    pub mark: Color32,
    pub q: Pose,
    pub body: Body,
    pub back: Vec<Scenery>,
    pub props: Vec<(Layer, Prop)>,
    pub front: Vec<Scenery>,
    pub done: bool,
    /// Corrimiento sobre el piso.
    pub dx: f32,
    /// Lo que baja del piso no se ve.
    pub floor: bool,
    /// Los ojos no están ocupados: siguen al puntero, pasean y parpadean.
    pub free: bool,
    /// Lo que deja puesto al terminar.
    pub leaves: Option<Act>,
}

/// Donde ataja las cosas.
pub const PAW: Vec2 = vec2(262.0, 236.0);

pub fn bump(t: f32, a: f32, b: f32) -> f32 { if t <= a || t >= b { 0.0 } else { (part(t, a, b) * PI).sin() } }
/// Sube entre `a` y `b`, se queda, y baja entre `c` y `d`.
pub fn stay(t: f32, a: f32, b: f32, c: f32, d: f32) -> f32 { smooth(part(t, a, b)) * (1.0 - smooth(part(t, c, d))) }
pub fn blend(a: Arm, b: Arm, t: f32) -> Arm { std::array::from_fn(|i| lerp(a[i], b[i], t)) }
pub fn tails(a: Tail, b: Tail, t: f32) -> Tail { std::array::from_fn(|i| lerp(a[i], b[i], t)) }
/// Un punto que avanza por una curva, con la dirección que lleva.
fn ride(p: &[Vec2], t: f32) -> (Vec2, f32) {
    let n = p.len() - 1;
    let x = t.clamp(0.0, 1.0) * n as f32;
    let i = (x as usize).min(n - 1);
    (lerp(p[i], p[i + 1], x - i as f32), (p[i + 1] - p[i]).angle())
}

impl Play {
    pub fn new(t: f32, time: f32, seed: u32, mouse: Option<Vec2>, mark: Color32, dip: Color32) -> Self {
        Self { t, time, seed, mouse, taps: None, trail: Default::default(), mark, q: Pose { time, dip, ..Pose::default() }, body: Body::Whole, back: vec![], props: vec![], front: vec![], done: false, dx: 0.0, floor: false, free: false, leaves: None }
    }
    fn prop(&mut self, l: Layer, f: impl Fn(&Painter, &mut Pen, &Spots) + 'static) { self.props.push((l, Box::new(f))) }
    fn before(&mut self, f: impl Fn(&Painter, &mut Pen, &Frame) + 'static) { self.back.push(Box::new(f)) }
    fn after(&mut self, f: impl Fn(&Painter, &mut Pen, &Frame) + 'static) { self.front.push(Box::new(f)) }
    /// Mira un punto de su propio cuadro.
    fn see(&mut self, to: Vec2) {
        let d = to - FACE - vec2(self.dx, -self.q.rise - self.q.lift);
        let l = d.length().max(90.0);
        self.q.look = vec2(d.x / l, d.y / l * 1.2);
    }
    fn arm(&mut self, i: usize, to: Vec2, t: f32) { self.q.arms[i] = blend(self.q.arms[i], reach(i, to), t) }
    /// Toma la pose `b` en la medida `t`, sin perder la hora ni la tinta.
    fn toward(&mut self, b: Pose, t: f32) {
        let b = Pose { time: self.time, dip: self.q.dip, ..b };
        self.q = Pose::mix(&self.q, &b, t);
    }

    pub fn run(&mut self, a: Act) {
        match a {
            Act::Idle => self.idle(),
            Act::Read => self.read(),
            Act::Loaf => { self.toward(Pose { squash: 0.03, ..Pose::press() }, 1.0); self.q.lids = if (self.time * 0.13).fract() > 0.8 { 0.55 } else { 0.0 }; self.q.look = vec2(0.5, 0.2) }
            Act::Photo => self.photo(),
            Act::Carry(h) => self.carry(h),
            Act::Beg => self.beg(),
            Act::Nap => self.nap(),
            Act::Ball => self.ball(),
            Act::Butterfly => self.butterfly(),
            Act::Plane => self.plane(),
            Act::Groom => self.groom(),
            Act::Stretch => self.stretch(),
            Act::Hunt => self.hunt(),
            Act::Carton => self.carton(),
            Act::Mate => self.mate(),
            Act::Type => self.typing(),
            Act::Music => self.music(),
            Act::Push => self.push(),
            Act::Wave => self.wave(),
            Act::Tail => self.tail(),
            Act::Sketch => self.sketch(),
            Act::Hat => self.hat(),
            Act::Sneeze => self.sneeze(),
            Act::Soap => self.soap(),
            Act::Mole => self.mole(),
            Act::Toss => self.toss(),
            Act::Twice => self.twice(),
            Act::Turn(d) => self.turn(d as f32),
            Act::Rewind(d) => self.rewind(d as f32),
            Act::Stamp | Act::Swap => self.stamp(),
            Act::Dye => self.dye(),
            Act::Oops => self.oops(),
            Act::Flash => self.flash(),
            Act::Lock => self.lock(),
            Act::Cover => self.cover(),
            Act::Nod => self.nod(),
            Act::Nope => self.nope(),
            Act::Light(on) => if on { self.dazzled() } else { self.dusk() },
            Act::Lens | Act::Seek => self.lens(),
            Act::Purr => self.purr(),
            Act::Poke => self.poke(),
            Act::Held => self.held(),
            Act::Copy => self.copy(),
        }
    }

    /// Lo pasa al lienzo, con los pies en `feet`. `hat` es el gorro que le quedó puesto de antes.
    pub fn paint(&self, p: &Painter, feet: Pos2, size: f32, hat: bool) -> Spots {
        let k = size / TALL;
        let w = world(feet, k);
        let p = &if self.floor { p.with_clip_rect(p.clip_rect().intersect(Rect::everything_above(feet.y + 2.0 * k))) } else { p.clone() };
        let around = |list: &[Scenery]| {
            let mut pen = Pen::new(p, k);
            for f in list { f(p, &mut pen, &w) }
            pen.flush(p);
        };
        around(&self.back);
        let on = feet + vec2(self.dx * k, 0.0);
        let s = match self.body {
            Body::Whole => paint_with(p, on, size, &self.q, |l, p, pen, s| {
                for (_, f) in self.props.iter().filter(|x| x.0 == l) { f(p, pen, s) }
                if hat && l == Layer::Front { cap(pen, s, 1.0) }
            }),
            Body::Curled => {
                let s = curled(p, on, size, self.time, self.q.dip);
                let mut pen = Pen::new(p, k);
                nightcap(&mut pen, &Frame::new(s.skin.face(vec2(-3.0, -61.0)), s.skin.k * 0.98).turn(s.skin.angle() - 0.05), (self.time * 1.6).sin());
                pen.flush(p);
                s
            }
            Body::Cough(heave, spit) => cough(p, on, size, self.time, heave, spit, self.q.dip),
        };
        around(&self.front);
        s
    }

    // ——— De base ———

    fn idle(&mut self) {
        self.free = true;
        let (n, u) = ((self.time / 5.3).floor() as u32, (self.time / 5.3).fract());
        if rnd(n, 32) > 0.45 { self.q.tilt = (rnd(n, 31) - 0.5) * 0.24 * stay(u, 0.1, 0.2, 0.7, 0.82) }
    }
    fn read(&mut self) {
        self.q.arms = hold();
        let (n, u) = ((self.time / 6.4).floor() as u32, (self.time / 6.4).fract());
        // Pasa la hoja, lee un renglón y otro, y cada tanto te relojea.
        let flip = part(u, 0.02, 0.13);
        if u < 0.62 || rnd(n, 33) < 0.35 {
            let line = (u * 5.0).fract();
            self.q.look = vec2(lerp(-0.55, 0.6, line.min(0.85) / 0.85), 0.85);
        } else {
            self.free = true;
            if rnd(n, 34) > 0.6 { self.q.wide = stay(u, 0.66, 0.7, 0.9, 0.96) }
        }
        self.prop(Layer::Hold, move |p, pen, s| book(pen, p, &s.skin, s.skin.angle(), flip, "PDF"));
    }
    fn photo(&mut self) {
        let u = self.t % 5.2;
        let up = stay(u, 1.6, 2.0, 3.5, 3.9);
        self.free = up < 0.1;
        self.q.arms = [blend(hold()[0], shutter(0), up), blend(hold()[1], shutter(1), up)];
        self.q.squeeze = (up > 0.7) as u8 as f32;
        self.prop(Layer::Hold, move |_, pen, s| camera(pen, &Frame::new(s.skin.at(lerp(vec2(200.0, 262.0), vec2(158.0, 150.0), up)), s.skin.k * lerp(0.8, 0.94, up)).turn(-0.07 * up)));
        self.snap(u - 2.6);
        let out = u - 2.9;
        if out > 0.0 {
            // La foto sale, se revela y se va con la brisa.
            let (i, k) = (self.seed.wrapping_add((self.t / 5.2) as u32), back(part(out, 0.0, 0.4)));
            let away = smooth(part(out, 1.7, 2.3));
            let c = vec2(330.0 + 60.0 * k, 300.0 - 26.0 * (out * 2.0).sin() * k - 120.0 * away);
            self.after(move |p, pen, w| props::photo(pen, p, &Frame::new(w.at(c), w.unit() * k * (1.0 - away)).turn(0.2 + away), ["JPG", "PNG", "HEIC", "WEBP"][i as usize % 4], i, None, part(out, 0.3, 1.2)));
        }
    }
    /// Fogonazo de la cámara.
    fn snap(&mut self, t: f32) {
        if !(0.0..0.45).contains(&t) { return }
        self.after(move |p, pen, w| {
            let at = w.at(vec2(158.0, 150.0));
            let a = 1.0 - part(t, 0.0, 0.45);
            pen.flush(p);
            crate::ui::fx::glow(p, at, 210.0 * w.unit() * (0.6 + 0.6 * ease(1.0 - a)), Color32::from_rgb(255, 250, 222).gamma_multiply(0.92 * a));
        });
    }
    fn beg(&mut self) {
        let s = (self.time * 9.0).sin();
        self.toward(Pose { squash: s * 0.012, lean: (self.time * 4.5).sin() * 0.03, ..Pose::beg() }, 1.0);
        self.q.arms = self.q.arms.map(|a| a.map(|p| p + vec2(0.0, s * 5.0)));
        if let Some(m) = self.mouse { self.see(m) }
    }
    fn carry(&mut self, h: Hold) {
        self.free = true;
        let time = self.time;
        match h {
            Hold::Nothing => {}
            Hold::Sheet => {
                self.q.arms = hold();
                // Se relame mirando la hoja.
                let u = (time / 3.7).fract();
                if u > 0.5 { self.free = false; self.q.look = vec2(0.0, 1.3); self.q.blep = stay(u, 0.55, 0.6, 0.85, 0.92) }
                self.prop(Layer::Hold, |p, pen, s| sheet(pen, p, &Frame::new(s.skin.at(vec2(200.0, 268.0)), s.skin.k * 1.05).turn(-0.05), &Sheet::default()));
            }
            Hold::Lock => {
                self.q.arms = hold();
                self.q.lips = Lips::Flat;
                let open = stay((time / 3.2).fract(), 0.1, 0.2, 0.5, 0.56);
                self.prop(Layer::Hold, move |_, pen, s| padlock(pen, &Frame::new(s.skin.at(vec2(201.0, 274.0)), s.skin.k * 0.86), open));
            }
            Hold::Sign => {
                self.q.arms = hold();
                let u = (time / 3.6).fract();
                let pts = scribble();
                let t = part(u, 0.05, 0.6);
                let end = pts[((pts.len() - 1) as f32 * t) as usize];
                let on = move |q: Vec2| vec2(158.0 + q.x * 86.0, 268.0 + q.y * 36.0);
                self.q.over = (u > 0.025 && u < 0.68) as u8 as f32;
                self.q.tail = tails(CURL, round_to(on(end)), stay(u, 0.0, 0.07, 0.62, 0.72));
                self.q.wag = 0.0;
                self.q.thick = vec2(24.0, 16.0);
                self.free = false;
                self.q.look = vec2(0.2, 1.2);
                self.q.blep = (u < 0.65) as u8 as f32;
                self.q.joy = (u > 0.7) as u8 as f32;
                self.prop(Layer::Hold, move |_, pen, s| {
                    pen.tile(&[vec2(140.0, 236.0), vec2(262.0, 238.0), vec2(262.0, 322.0), vec2(140.0, 320.0)], &s.skin, Color32::WHITE, 3.5);
                    let at = |q: Vec2| s.skin.at(on(q));
                    write(pen, &at, &pts, t, 4.0);
                });
            }
            Hold::Stamp => {
                let u = (time / 1.9).fract();
                let y = lerp(0.0, 62.0, stay(u, 0.35, 0.55, 0.6, 0.68)) - 8.0 * bump(u, 0.68, 0.8);
                self.arm(1, vec2(236.0, 232.0 - y), 1.0);
                self.free = false;
                self.q.look = vec2(0.3, 1.1);
                self.q.squash = 0.03 * bump(u, 0.68, 0.85);
                self.prop(Layer::Front, move |_, pen, s| props::stamp(pen, &Frame::new(s.skin.at(vec2(236.0, 262.0 - y)), s.skin.k * 0.9)));
                self.after(move |_, pen, w| rays(pen, w.at(vec2(236.0, 292.0)), (22.0 * w.unit(), 52.0 * w.unit()), (-PI, 0.0), 5, part(u, 0.68, 0.92), INK));
            }
            Hold::Photos => {
                let s = (time * 1.8).sin();
                self.arm(0, vec2(100.0, 214.0 + s * 8.0), 1.0);
                self.arm(1, vec2(300.0, 214.0 - s * 8.0), 1.0);
                self.free = false;
                self.q.look = vec2(if s > 0.0 { 0.95 } else { -0.95 }, -0.1);
                for (i, x) in [100.0f32, 300.0].into_iter().enumerate() {
                    self.prop(Layer::Front, move |p, pen, sp| props::photo(pen, p, &Frame::new(sp.skin.at(vec2(x, 180.0 + s * [8.0, -8.0][i])), sp.skin.k * 0.95).turn([-0.16, 0.16][i]), ["PDF", "JPG"][i], i as u32, None, 1.0));
                }
            }
        }
    }
    /// Bosteza, se enrosca y sueña. Se despierta cuando el que lo maneja le dice que terminó.
    fn nap(&mut self) {
        let t = self.t;
        if t < 1.5 {
            let y = stay(t, 0.1, 0.5, 1.0, 1.4);
            self.toward(Pose { mouth: vec2(17.0, 27.0), lids: 0.0, body: sit(0.0, -8.0, 14.0), rise: 14.0, ..Pose::default() }, y);
            self.q.lids = 1.0 - 0.9 * smooth(part(t, 0.0, 0.3));
            self.arm(1, vec2(244.0, 196.0), y);
            return;
        }
        self.body = Body::Curled;
        let (time, col) = (self.time, self.mark);
        self.after(move |_, pen, w| {
            for i in 0..3 {
                let u = (time * 0.22 + i as f32 / 3.0).fract();
                zed(pen, w.at(vec2(206.0 + 56.0 * u + (u * 9.0).sin() * 9.0, 148.0 - 148.0 * u)), (6.0 + 13.0 * u) * w.unit(), -0.15, col.gamma_multiply(((1.0 - u) * 3.0).min(u * 6.0).min(1.0)));
            }
        });
    }
    fn held(&mut self) {
        // Colgado del cogote, resignado.
        let s = (self.time * 5.0).sin();
        self.toward(Pose { body: leap(), stand: 1.0, soles: 0.0, wide: 1.0, mouth: vec2(8.0, 9.0), look: vec2(0.0, 0.8), squash: -0.07, ..Pose::default() }, 1.0);
        self.q.arms = [0, 1].map(|i| reach(i, vec2([116.0, 284.0][i], 322.0 + s * [3.0, -3.0][i])));
        self.q.tail = std::array::from_fn(|i| lerp(LOW[i], TALLEST[i], 0.2));
    }

    // ——— Lo que se le ocurre ———

    fn ball(&mut self) {
        let t = self.t;
        const L: Vec2 = vec2(118.0, 322.0);
        const R: Vec2 = vec2(282.0, 322.0);
        const BEAT: f32 = 0.5;
        const N: f32 = 7.0;
        let up = 0.9 + BEAT * N;
        let (at, spin) = if t < 0.9 {
            let u = ease(t / 0.9);
            (vec2(lerp(580.0, R.x, u), R.y - 46.0 * (t * 7.0).sin().abs() * (1.0 - u)), -9.0 * u)
        } else if t < up {
            let x = (t - 0.9) / BEAT;
            let f = x.fract();
            let (a, b, s) = if (x as u32).is_multiple_of(2) { (R, L, -1.0) } else { (L, R, 1.0) };
            (lerp(a, b, f) - vec2(0.0, 230.0 * f * (1.0 - f)), s * f * 5.0)
        } else if t < up + 0.8 {
            // Se le va para arriba.
            let f = (t - up) / 0.8;
            (vec2(lerp(L.x, 196.0, f), lerp(L.y, 36.0, f) - 620.0 * f * (1.0 - f)), f * 9.0)
        } else {
            let f = t - up - 0.8;
            (vec2(196.0 - 330.0 * f, 36.0 - 210.0 * f + 700.0 * f * f), -f * 8.0)
        };
        self.see(at);
        self.q.wide = stay(t, 0.2, 0.5, up + 0.75, up + 0.8);
        for (i, c) in [L, R].into_iter().enumerate() {
            let near = (1.0 - (at - c).length() / 120.0).clamp(0.0, 1.0);
            if t > 0.7 && t < up + 0.2 { self.arm(i, c + vec2([10.0, -10.0][i], -24.0 - 26.0 * near), 0.55 + 0.45 * near) }
        }
        self.q.lean = ((at.x - 200.0) / 1600.0).clamp(-0.06, 0.06);
        let hit = t - up - 0.8;
        if hit > 0.0 {
            self.q.squash = 0.2 * bump(hit, 0.0, 0.22) - 0.05 * bump(hit, 0.22, 0.4);
            self.q.squeeze = (hit < 0.45) as u8 as f32;
            if hit > 0.45 { self.q.look = vec2(0.0, 0.0); self.q.lips = Lips::Flat; self.q.lids = 0.62 }
            let col = self.mark;
            self.after(move |_, pen, w| rays(pen, w.at(vec2(196.0, 62.0)), (30.0 * w.unit(), 80.0 * w.unit()), (-PI * 0.95, -PI * 0.05), 6, hit / 0.4, col));
        }
        self.after(move |_, pen, w| if at.y < 700.0 { props::ball(pen, &Frame::new(w.at(at), w.unit() * 0.95).turn(spin)) });
        self.done = hit > 1.7;
    }
    fn butterfly(&mut self) {
        let t = self.t;
        let loose = |t: f32| vec2(200.0 + 165.0 * (t * 1.25).sin(), 40.0 + 58.0 * (t * 2.3 + 1.0).sin());
        const NOSE: Vec2 = vec2(200.0, 150.0);
        let mut at = lerp(vec2(560.0, -40.0), loose(t), smooth(part(t, 0.0, 1.1)));
        at = lerp(at, NOSE, smooth(part(t, 4.4, 5.3)));
        at += vec2(300.0, -330.0) * ease(part(t, 7.0, 8.4)) * part(t, 7.0, 8.4);
        let on = t > 5.3 && t < 7.0;
        let flap = if on { 0.55 + 0.45 * (t * 3.0).sin() } else { 0.5 + 0.5 * (t * 21.0).sin() };
        let col = [LILAC, YELLOW, PINK, GREEN, ORANGE][self.seed as usize % 5];
        self.see(at);
        self.q.wide = stay(t, 0.3, 0.6, 7.0, 7.1);
        // Manotazo al aire.
        let grab = bump(t, 2.5, 3.3);
        self.q.arms = blend2(self.q.arms, up_(), smooth(grab * 1.4));
        self.q.body = sit(0.0, -14.0 * grab, 30.0 * grab);
        self.q.rise = 30.0 * grab;
        self.q.lift = 44.0 * bump(t, 2.65, 3.15);
        self.q.squash = 0.07 * bump(t, 2.35, 2.65) + 0.1 * bump(t, 3.15, 3.4);
        self.q.lean = ((at.x - 200.0) / 900.0) * grab;
        if on { self.q.cross = smooth(part(t, 5.3, 5.6)); self.q.look = vec2(0.0, 0.5); self.q.wag = 0.2 }
        let s = t - 7.0;
        if s > -0.6 {
            // Le hace cosquillas.
            let ah = stay(s, -0.6, -0.05, 0.0, 0.05);
            self.q.mouth = vec2(9.0, 12.0) * ah + vec2(15.0, 20.0) * bump(s, 0.0, 0.35);
            self.q.squeeze = (s > -0.12 && s < 0.4) as u8 as f32;
            self.q.squash += -0.05 * ah + 0.17 * bump(s, 0.0, 0.3);
            if s > 0.7 { self.q.joy = 1.0 }
            let seed = self.seed;
            self.after(move |_, pen, w| crumbs(pen, w.at(vec2(200.0, 190.0)), w.unit(), s / 0.8, seed, 7, col));
        }
        let lean = if on { 0.0 } else { (t * 1.25).cos() * 0.35 };
        self.after(move |_, pen, w| props::butterfly(pen, &Frame::new(w.at(at), w.unit() * 0.92).turn(lean), flap, col));
        self.done = t > 8.6;
    }
    fn plane(&mut self) {
        let t = self.t;
        let go = 1.15;
        let path = wire(&[
            vec2(292.0, 128.0), vec2(400.0, 96.0), vec2(520.0, 60.0), vec2(500.0, -30.0), vec2(470.0, -130.0), vec2(150.0, -130.0), vec2(20.0, -40.0), vec2(-90.0, 40.0), vec2(-60.0, 90.0), vec2(-10.0, 84.0),
            vec2(60.0, 80.0), vec2(110.0, 78.0), vec2(152.0, 74.0),
        ], 16);
        let u = part(t, go, go + 2.1);
        let hit = t - go - 2.1;
        let wind = stay(t, 0.45, 0.85, 1.0, go);
        let hand = lerp(vec2(286.0, 176.0), vec2(322.0, 120.0), wind) + vec2(-30.0, 10.0) * bump(t, go - 0.05, go + 0.35);
        self.arm(1, hand, stay(t, 0.0, 0.3, go + 0.2, go + 0.6));
        let (at, a) = if t < go { (hand + vec2(4.0, -26.0), -0.25 - 0.2 * wind) } else { ride(&path, u) };
        self.see(at);
        if t < go { self.q.wink = wind; self.q.blep = wind }
        if u > 0.0 && u < 1.0 { self.q.wide = smooth(part(u, 0.55, 0.75)); self.q.tilt = lerp(0.1, -0.1, u) }
        if hit > 0.0 {
            // Vuelve y se le clava en la frente.
            self.q.squash = 0.12 * bump(hit, 0.0, 0.25);
            self.q.squeeze = (hit < 0.3) as u8 as f32;
            if hit > 0.3 { self.q.look = vec2(-0.5, -1.0); self.q.lips = Lips::Flat }
            if hit > 1.3 { self.q.look = Vec2::ZERO; self.q.lids = 0.6 }
        }
        let off = smooth(part(hit, 2.1, 2.7));
        let rest = 0.32 + (hit * 14.0).sin() * 0.12 * (1.0 - part(hit, 0.0, 0.8));
        self.after(move |_, pen, w| {
            let k = w.unit() * if t < 0.2 { back(t / 0.2) } else { 1.05 };
            let f = if hit > 0.0 { Frame::new(w.at(vec2(128.0 - 60.0 * off, 72.0 + 280.0 * off * off)), k * (1.0 - off)).turn(rest + off * 2.0) } else { Frame::new(w.at(at), k).turn(a) };
            if u > 0.02 && u < 1.0 {
                // Estela.
                for j in 1..7 { let (q, _) = ride(&path, u - j as f32 * 0.028); if u - j as f32 * 0.028 > 0.0 { pen.oval(q, Vec2::splat(3.4 - 0.4 * j as f32), 0.0, w, BLUE.gamma_multiply(0.8 - 0.1 * j as f32), 0.0) } }
            }
            props::plane(pen, &f);
        });
        self.done = hit > 2.8;
    }
    fn groom(&mut self) {
        let t = self.t;
        let on = stay(t, 0.0, 0.4, 4.5, 5.0);
        let wash = part(t, 2.0, 2.3);
        let (a, b) = ((t * 9.0).sin(), (t * 8.0).sin());
        let paw = lerp(vec2(170.0, 206.0 + a * 7.0), vec2(134.0 + b * 8.0, 128.0 + b * 26.0), smooth(wash));
        self.arm(0, paw, on);
        let bent = [vec2(108.0, 270.0), vec2(44.0, 246.0), vec2(62.0, 164.0) + (paw - vec2(134.0, 128.0)) * 0.5, paw];
        self.q.arms[0] = blend(self.q.arms[0], bent, on * smooth(wash));
        self.q.blep = on * (1.0 - wash) * (0.75 + 0.35 * a.max(0.0));
        self.q.lids = 1.0 - on;
        self.q.tilt = on * lerp(-0.05, -0.16 + b * 0.05, wash);
        self.q.ear = b * 5.0 * wash * on;
        self.done = t > 5.0;
    }
    fn stretch(&mut self) {
        let t = self.t;
        let up = stay(t, 0.15, 0.8, 1.7, 2.1);
        self.toward(Pose { body: sit(0.0, -14.0, 34.0), rise: 34.0, lids: 0.0, mouth: vec2(17.0, 28.0), arms: up_(), tail: TALLEST, ..Pose::default() }, up);
        self.q.lean = (t * 26.0).sin() * 0.012 * up;
        if t > 2.1 { self.q.tilt = (t * 30.0).sin() * 0.09 * (1.0 - part(t, 2.1, 2.7)); self.q.lids = 0.3 + 0.7 * part(t, 2.4, 2.8) }
        self.done = t > 2.9;
    }
    fn hunt(&mut self) {
        let t = self.t;
        let m = self.mouse.unwrap_or(vec2(-60.0, 200.0));
        let side = if m.x < 200.0 { -1.0 } else { 1.0 };
        let far = ((m.x - 200.0).abs() - 60.0).clamp(30.0, 150.0) * side;
        let low = stay(t, 0.0, 0.3, 1.7, 1.8);
        self.q.wide = stay(t, 0.0, 0.2, 2.3, 2.5);
        self.see(m);
        // El meneo antes del salto.
        self.q.squash = 0.17 * low;
        self.q.lean = side * 0.05 * low + (t * 19.0).sin() * 0.022 * stay(t, 0.7, 0.9, 1.65, 1.75);
        self.q.tail = std::array::from_fn(|i| lerp(CURL[i], TALLEST[i], low));
        self.q.wag = 1.0 + 1.6 * low;
        let (go, home) = (part(t, 1.8, 2.15), part(t, 3.5, 3.85));
        self.dx = far * (smooth(go) - smooth(home));
        self.q.lift = 260.0 * (go * (1.0 - go) + 0.8 * home * (1.0 - home));
        self.q.squash += 0.2 * bump(t, 2.15, 2.4) + 0.14 * bump(t, 3.85, 4.05);
        let grab = stay(t, 1.75, 1.95, 3.2, 3.4);
        let at = lerp(vec2(200.0 + side * 90.0, 190.0), vec2(200.0 + side * 30.0, 316.0), smooth(part(t, 2.0, 2.15)));
        for i in 0..2 { self.arm(i, at + vec2([-22.0, 22.0][i] * (1.0 + 1.3 * part(t, 2.6, 2.8)), 0.0), grab) }
        if t > 2.5 { self.q.look = vec2(side * 0.1, 1.3); self.q.lips = Lips::Flat }
        if t > 3.1 { self.q.look = Vec2::ZERO }
        self.done = t > 4.2;
    }
    fn carton(&mut self) {
        let t = self.t;
        let fall = part(t, 0.0, 0.32);
        let drop = -330.0 * (1.0 - fall * fall);
        let land = bump(t, 0.32, 0.6);
        // Entra, se asoma, se esconde y sale de golpe.
        let (inn, out) = (part(t, 0.75, 1.2), part(t, 8.0, 8.45));
        let deep = -26.0 * smooth(inn) - 228.0 * stay(t, 3.4, 3.8, 6.3, 6.45) + 186.0 * stay(t, 4.9, 5.2, 5.9, 6.2) + 34.0 * bump(t, 6.4, 6.8);
        self.q.lift = deep * (1.0 - smooth(out)) + 560.0 * (inn * (1.0 - inn) + out * (1.0 - out));
        let inside = stay(t, 0.75, 1.0, 8.1, 8.4);
        self.q.body = sit(0.0, -34.0 * inside, 0.0);
        self.q.soles = 1.0 - inside;
        // Adentro, la cola se junta para no asomar por el costado.
        self.q.tail = tails(CURL, tip_at(vec2(296.0, 128.0)).map(|q| vec2(200.0 + (q.x - 200.0) * 0.7, q.y)), inside);
        self.q.wag = 1.0 - 0.8 * inside;
        self.floor = true;
        if t < 0.7 { self.see(vec2(200.0, 60.0)); self.q.wide = 1.0 }
        self.q.squash = 0.12 * bump(t, 0.55, 0.76) + 0.16 * bump(t, 8.45, 8.7);
        if t > 1.2 && t < 3.4 {
            for i in 0..2 { self.arm(i, vec2([112.0, 288.0][i], 196.0), stay(t, 1.2, 1.5, 3.2, 3.4)) }
            self.q.look = vec2(if t < 2.2 { -0.9 } else { 0.9 }, 0.2);
        }
        if t > 4.7 && t < 6.2 { self.q.wide = 1.0; self.q.look = vec2(((t - 4.9) * 4.0).sin(), 0.0) }
        if t > 6.4 { self.q.joy = 1.0; self.q.mouth = vec2(17.0, 20.0) * stay(t, 6.4, 6.5, 7.8, 8.0); self.q.arms = blend2(self.q.arms, up_(), stay(t, 6.4, 6.6, 7.6, 7.9)) }
        let open = 1.0 - 0.94 * stay(t, 3.7, 4.0, 6.3, 6.4) + 0.3 * stay(t, 4.9, 5.1, 5.9, 6.1);
        let shake = (t * 34.0).sin() * 5.0 * stay(t, 4.2, 4.3, 4.7, 4.8);
        let gone = part(t, 8.8, 9.05);
        let f = move |w: &Frame| Frame::new(w.at(vec2(200.0 + shake, 353.0 + drop)), w.unit() * 1.3).scale(1.0 + 0.09 * land + 0.2 * gone, (1.0 - 0.12 * land) * (1.0 - gone));
        if gone < 1.0 {
            self.before(move |_, pen, w| props::carton(pen, &f(w), false, open));
            self.after(move |_, pen, w| props::carton(pen, &f(w), true, open));
        }
        let (a, b, seed) = (part(t, 6.4, 7.5), part(t, 8.85, 9.4), self.seed);
        self.after(move |_, pen, w| { crumbs(pen, w.at(vec2(200.0, 210.0)), w.unit() * 1.5, a, seed, 14, YELLOW); crumbs(pen, w.at(vec2(200.0, 330.0)), w.unit() * 1.3, b, seed ^ 9, 8, ORANGE) });
        self.done = t > 9.4;
    }
    fn mate(&mut self) {
        let t = self.t;
        let on = stay(t, 0.0, 0.4, 7.4, 7.8);
        // Dos sorbos largos y el ruidito del final.
        let sip = stay(t, 1.0, 1.35, 2.7, 3.0) + stay(t, 4.0, 4.35, 6.0, 6.3);
        let at = lerp(vec2(196.0, 272.0), vec2(182.0, 248.0), sip);
        for i in 0..2 { self.arm(i, at + vec2([-34.0, 34.0][i], 4.0), on) }
        self.q.lids = 1.0 - sip;
        self.q.lips = Lips::Flat;
        self.q.blush = 1.0 + 0.35 * sip;
        self.free = sip < 0.1;
        self.q.joy = stay(t, 6.4, 6.5, 7.6, 7.8);
        if t > 6.4 { self.q.lips = Lips::Cat }
        self.q.squash = 0.01 * (t * 40.0).sin() * stay(t, 5.4, 5.5, 5.9, 6.0);
        let (pop, time, col) = (back(part(t, 0.1, 0.4)) * (1.0 - part(t, 7.5, 7.8)), self.time, self.mark);
        if pop > 0.02 {
            self.prop(Layer::Hold, move |_, pen, s| gourd(pen, &Frame::new(s.skin.at(at), s.skin.k * 0.95 * pop).turn(-0.1 * sip)));
            self.after(move |_, pen, w| {
                if sip < 0.5 { steam(pen, w.at(at - vec2(0.0, 40.0)), w.unit(), time, mix(col, Color32::from_gray(150), 0.6)) }
                rays(pen, w.at(vec2(214.0, 184.0)), (16.0 * w.unit(), 38.0 * w.unit()), (-0.8, 0.5), 3, part(t, 5.3, 5.8), INK);
            });
        }
        self.done = t > 7.9;
    }
    /// Teclea con vos. Cada golpe de tecla baja una mano.
    fn typing(&mut self) {
        let t = self.t;
        let live = self.taps;
        // A la par: sigue mientras sigas, y se va cuando hace rato que no tocás una tecla.
        let last = live.map_or(0.0, |v| v[0].min(v[1]));
        let end = if live.is_some() { if last > 2.6 { t - (last - 2.6) } else { t + 1.0 } } else { 6.0 };
        let on = stay(t, 0.0, 0.35, end, end + 0.4);
        let think = if live.is_some() { stay(last, 1.1, 1.3, 2.4, 2.6) } else { stay(t, 3.0, 3.2, 3.9, 4.1) };
        let hit = |i: usize| match live {
            Some(v) => (1.0 - v[i] / 0.16).clamp(0.0, 1.0),
            None => ((t * 11.0 + i as f32 * PI).sin() * (t * 3.1 + i as f32).cos().abs()).max(0.0) * (1.0 - think),
        };
        for i in 0..2 { self.arm(i, vec2([168.0, 232.0][i], 258.0 - 24.0 * hit(i)), on) }
        self.q.look = lerp(vec2((t * 2.6).sin() * 0.5, 0.95), vec2(-0.6, -1.0), think);
        self.q.lips = if think > 0.5 { Lips::Flat } else { Lips::Cat };
        self.q.blep = on * (1.0 - think);
        self.q.squash = 0.006 * (t * 22.0).sin() * (1.0 - think) * on;
        let up = back(part(t, 0.0, 0.35)) * (1.0 - smooth(part(t, end, end + 0.35)));
        if live.is_none() { self.q.wide = bump(t, 4.0, 4.7) }
        // A la par, las letras salen sólo mientras vas escribiendo.
        let lively = if live.is_some() { 1.0 - part(last, 0.3, 0.9) } else { 1.0 };
        let (col, seed) = (self.mark, self.seed);
        if up > 0.02 {
            self.prop(Layer::Front, move |_, pen, s| laptop(pen, &Frame::new(s.world.at(vec2(200.0, 352.0 - 40.0 * up)), s.skin.k * (0.6 + 0.4 * up))));
            self.after(move |p, pen, w| {
                if think > 0.4 { props::text(pen, p, w, vec2(288.0, 44.0 - 10.0 * think), "?", 58.0, col) }
                for i in 0..6u32 {
                    // Letritas que saltan del teclado.
                    let u = t * 0.62 + i as f32 / 6.0;
                    let n = seed ^ (u.floor() as u32 * 6 + i);
                    let (u, side) = (u.fract(), if i % 2 == 0 { -1.0 } else { 1.0 });
                    let a = ((1.0 - u) * 2.5).min(u * 7.0).min(1.0) * on * (1.0 - think) * lively;
                    if a < 0.02 { continue }
                    let at = vec2(200.0 + side * (96.0 + 62.0 * u + 22.0 * rnd(n, 9)), 282.0 - 190.0 * u - 40.0 * rnd(n, 10));
                    let f = w.shift(at).turn(side * (u * 1.4 - 0.4) * (0.4 + rnd(n, 11)));
                    props::text(pen, p, &f, Vec2::ZERO, ["a", "ñ", "R", "e", "§", "k", "&", "o", "T", "m"][n as usize % 10], 30.0 + 12.0 * rnd(n, 12), [RED, BLUE, YELLOW, LILAC][n as usize % 4].gamma_multiply(a));
                }
            });
        }
        self.done = t > end + 0.5;
    }
    /// Tu trazo, chiquito, hecho con la cola.
    fn copy(&mut self) {
        let (pts, left) = self.trail.clone();
        let Some(end) = pts.last().copied() else { self.done = true; return };
        let o = vec2(346.0, 50.0);
        let on = stay(self.t, 0.0, 0.22, 99.0, 100.0) * (1.0 - smooth(part(left, 0.15, 0.5)));
        self.q.tail = tip_at(lerp(CURL[9], o + end, on));
        self.q.wag = 1.0 - on;
        self.q.thick = lerp(self.q.thick, vec2(24.0, 17.0), on);
        self.see(o + end);
        self.q.blep = on;
        self.q.joy = (left > 0.3) as u8 as f32;
        let col = self.q.dip;
        self.after(move |_, pen, w| {
            let f = Frame::new(w.at(o - vec2(0.0, 60.0 * left * left)), w.unit());
            if pts.len() > 1 { pen.stroke(&pts, &f, 5.0, 0.7, col.gamma_multiply(1.0 - part(left, 0.5, 1.1))) }
        });
        self.done = left > 1.1;
    }
    fn music(&mut self) {
        let t = self.t;
        let on = stay(t, 0.2, 0.5, 7.2, 7.5);
        let b = t * TAU * 1.0;
        self.q.squash = 0.045 * (b * 2.0).cos() * on;
        self.q.lean = 0.075 * b.sin() * on;
        self.q.tilt = 0.13 * b.sin() * on;
        self.q.joy = (on > 0.5) as u8 as f32;
        self.q.wag = 1.0 + 1.4 * on;
        for i in 0..2 {
            let s = [1.0, -1.0][i] * b.sin() * on;
            let fist = [vec2([106.0, 294.0][i], 284.0), vec2([102.0, 298.0][i], 264.0), vec2([108.0, 292.0][i], 236.0 - 10.0 * s), vec2([122.0, 278.0][i], 214.0 - 20.0 * s)];
            self.q.arms[i] = blend(self.q.arms[i], fist, on);
        }
        let col = [RED, BLUE, GREEN, LILAC][self.seed as usize % 4];
        let (pop, mark, seed) = (back(part(t, 0.05, 0.35)) * (1.0 - part(t, 7.3, 7.55)), self.mark, self.seed);
        if pop > 0.02 { self.prop(Layer::Front, move |_, pen, s| phones(pen, &|q: Vec2| s.skin.face(q * vec2(1.0, pop) - vec2(0.0, 60.0 * (1.0 - pop))), col)) }
        self.after(move |_, pen, w| for i in 0..4 {
            let u = (t * 0.36 + i as f32 / 4.0).fract();
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            let at = vec2(200.0 + side * (120.0 + 70.0 * u) + (u * 10.0 + i as f32).sin() * 12.0, 120.0 - 170.0 * u);
            note(pen, w.at(at), (12.0 + 5.0 * rnd(seed ^ i, 5)) * w.unit(), (u * 7.0).sin() * 0.3, i % 3 == 0, mark.gamma_multiply(on * ((1.0 - u) * 3.0).min(u * 6.0).min(1.0)));
        });
        self.done = t > 7.7;
    }
    fn push(&mut self) {
        let t = self.t;
        // Empuja, te mira, empuja, te mira… y chau taza.
        let step = |a: f32| smooth(part(t, a, a + 0.35));
        let slide = 24.0 * (step(1.0) + step(2.3)) + 34.0 * step(3.7);
        let x = 352.0 + slide;
        let fall = part(t, 4.0, 4.55);
        let show = back(part(t, 0.0, 0.35));
        let on = stay(t, 0.55, 0.9, 4.4, 4.8);
        self.arm(1, vec2(x - 38.0, 292.0), on);
        self.q.lean = 0.05 * on;
        let peek = stay(t, 1.4, 1.5, 2.1, 2.2) + stay(t, 2.7, 2.8, 3.5, 3.6);
        self.see(vec2(x, 300.0));
        if peek > 0.4 { self.q.look = vec2(0.0, 0.0); self.q.lips = Lips::Flat }
        self.floor = true;
        if fall > 0.0 && t < 5.2 { self.q.look = vec2(0.75, 1.3); self.q.wide = bump(t, 4.5, 5.1) }
        // «Yo no fui.»
        if t > 5.2 { self.q.look = vec2(-0.95, -0.6); self.q.lips = Lips::Flat; self.q.tilt = -0.05 }
        let crash = t - 4.7;
        let (col, seed) = (self.mark, self.seed);
        self.after(move |p, pen, w| {
            let clip = p.with_clip_rect(eframe::egui::Rect::everything_above(w.at(vec2(0.0, 354.0)).y));
            pen.flush(p);
            if fall < 1.0 { props::mug(pen, &Frame::new(w.at(vec2(x + 26.0 * fall, 321.0 + 330.0 * fall * fall)), w.unit() * show).turn(1.5 * fall)) }
            pen.flush(&clip);
            if (0.0..0.7).contains(&crash) {
                rays(pen, w.at(vec2(426.0, 358.0)), (24.0 * w.unit(), 84.0 * w.unit()), (-PI * 0.92, -PI * 0.08), 6, crash / 0.5, col);
                crumbs(pen, w.at(vec2(426.0, 350.0)), w.unit() * 1.1, crash / 0.7, seed, 8, YELLOW);
                pen.flush(&clip);
            }
        });
        let whistle = t - 5.5;
        self.after(move |_, pen, w| if whistle > 0.0 { let u = (whistle * 0.8).fract(); note(pen, w.at(vec2(120.0 - 60.0 * u, 160.0 - 110.0 * u)), 13.0 * w.unit(), 0.2, false, col.gamma_multiply((1.0 - u) * u * 4.0)) });
        self.done = t > 7.4;
    }
    fn wave(&mut self) {
        let t = self.t;
        let on = stay(t, 0.0, 0.3, 1.7, 2.1);
        self.arm(1, vec2(322.0 + (t * 13.0).sin() * 20.0, 138.0), on);
        self.q.joy = (on > 0.5) as u8 as f32;
        self.q.mouth = vec2(14.0, 15.0) * on;
        self.q.tilt = -0.07 * on;
        self.done = t > 2.2;
    }
    fn tail(&mut self) {
        let t = self.t;
        let on = stay(t, 0.0, 0.7, 6.3, 6.9);
        let caught = t - 3.4;
        let mut tip = vec2(204.0 + 66.0 * (t * 2.6).sin(), 236.0 + 26.0 * (t * 4.1).cos());
        if caught > 0.0 { tip = lerp(tip, vec2(200.0, 262.0), smooth(caught / 0.12)); tip = lerp(tip, vec2(200.0, 214.0), smooth(part(caught, 0.5, 0.8))) }
        self.q.tail = tails(CURL, round_to(tip), on * (1.0 - smooth(part(caught, 1.3, 1.8))));
        self.q.over = (t > 0.35 && caught < 1.55) as u8 as f32;
        self.q.wag = 0.25;
        self.see(tip);
        self.q.wide = stay(t, 0.3, 0.6, 3.9, 4.1);
        for a in [1.5f32, 2.3, 3.2] {
            // Aplauso en el aire: la punta siempre se va un poquito antes.
            let k = if caught > 0.0 { stay(caught, 0.0, 0.05, 1.3, 1.5) } else { bump(t, a - 0.25, a + 0.4) };
            let shut = if caught > 0.0 { 1.0 } else { bump(t, a - 0.1, a + 0.25) };
            for i in 0..2 { self.arm(i, tip + vec2([-1.0, 1.0][i] * lerp(56.0, 17.0, shut), 16.0), k) }
        }
        if caught > 0.5 { self.q.mouth = vec2(13.0, 13.0) * stay(caught, 0.5, 0.6, 0.9, 1.0); self.q.squeeze = (caught > 0.85 && caught < 1.3) as u8 as f32 }
        self.q.squash = 0.1 * bump(caught, 0.85, 1.1);
        self.q.stain = smooth(part(caught, 0.8, 0.9));
        if caught > 1.6 { self.q.look = Vec2::ZERO; self.q.lips = Lips::Flat; self.q.lids = if caught < 2.9 { 0.6 } else { 1.0 } }
        if self.done { return }
        self.done = t > 7.0;
        if self.done { self.leaves = Some(Act::Tail) }
    }
    fn sketch(&mut self) {
        let t = self.t;
        let i = self.seed as usize % DOODLES.len();
        let mut pts = flat(DOODLES[i]).outline();
        pts.push(pts[0]);
        // Se reparte parejo, así la punta va siempre a la misma velocidad.
        let len: f32 = pts.windows(2).map(|a| (a[1] - a[0]).length()).sum();
        let mut even = vec![];
        let (mut k, mut done) = (0, 0.0);
        for j in 0..=90 {
            let want = len * j as f32 / 90.0;
            while k + 2 < pts.len() && done + (pts[k + 1] - pts[k]).length() < want { done += (pts[k + 1] - pts[k]).length(); k += 1 }
            even.push(lerp(pts[k], pts[k + 1], ((want - done) / (pts[k + 1] - pts[k]).length().max(1e-4)).clamp(0.0, 1.0)));
        }
        let o = vec2(388.0, 92.0);
        let u = part(t, 0.5, 3.0);
        let tip = o + even[(u * 90.0) as usize] * 0.92;
        let on = stay(t, 0.0, 0.5, 3.0, 3.5);
        self.q.tail = tip_at(lerp(CURL[9], tip, on));
        self.q.wag = 1.0 - on;
        self.q.thick = lerp(self.q.thick, vec2(24.0, 17.0), on);
        self.see(tip);
        self.q.blep = on;
        let up = part(t, 3.0, 5.0);
        self.q.joy = (t > 3.2) as u8 as f32;
        self.q.mouth = vec2(15.0, 16.0) * stay(t, 3.2, 3.3, 4.4, 4.7);
        let (dip, col, seed) = (self.q.dip, [RED, YELLOW, BLUE, PINK, LILAC, GREEN][i], self.seed);
        self.after(move |_, pen, w| {
            if u <= 0.0 || up >= 1.0 { return }
            let pop = if up > 0.0 { 1.0 + 0.25 * bump(up, 0.0, 0.16) } else { 1.0 };
            let f = Frame::new(w.at(o - vec2(0.0, 130.0 * up * up)), w.unit() * 0.92 * pop * (1.0 - smooth(part(up, 0.7, 1.0)))).turn((up * 7.0).sin() * 0.16);
            if up > 0.0 { pen.fill(&flat(DOODLES[i]), &f, col) }
            if u >= 1.0 { pen.zoomed(f.unit(), |pen| pen.trace(&flat(DOODLES[i]), &f, 5.0, dip)) } else { write(pen, &f, &even, u, 5.0); }
            if up > 0.0 { for j in 0..4 { let z = (up * 2.2 - j as f32 * 0.2).clamp(0.0, 1.0); spark(pen, f.at(Vec2::angled(j as f32 * 1.6 + seed as f32) * 88.0), 13.0 * w.unit() * (z * PI).sin(), z, YELLOW) } }
        });
        self.done = t > 5.1;
    }
    fn hat(&mut self) {
        let t = self.t;
        let fall = part(t, 0.0, 1.5);
        let at = vec2(200.0 + (t * 4.2).sin() * 74.0 * (1.0 - fall), lerp(-250.0, 40.0, fall));
        self.see(at);
        self.q.wide = stay(t, 0.2, 0.4, 1.7, 1.8);
        let on = t - 1.5;
        self.q.squash = 0.14 * bump(on, 0.0, 0.25) - 0.04 * bump(on, 0.25, 0.45);
        if on > 0.5 { self.q.joy = 1.0; self.q.body = sit(4.0, 0.0, 8.0 * stay(on, 0.5, 0.8, 1.6, 1.9)); self.q.rise = 8.0 * stay(on, 0.5, 0.8, 1.6, 1.9) }
        let a = (t * 4.2 + 1.2).sin() * 0.55 * (1.0 - fall);
        if on < 0.0 {
            self.after(move |p, pen, w| sheet(pen, p, &Frame::new(w.at(at), w.unit() * 0.95).turn(a), &Sheet { tag: "", ..Default::default() }));
        } else {
            self.prop(Layer::Front, move |_, pen, s| cap(pen, s, back(on / 0.25)));
            self.after(move |_, pen, w| for j in 0..5 { let z = part(on, 0.05 + j as f32 * 0.07, 0.75 + j as f32 * 0.07); spark(pen, w.at(vec2(200.0, 40.0) + Vec2::angled(-0.3 - j as f32 * 0.65) * 105.0), 16.0 * w.unit() * (z * PI).sin(), z * 1.4, YELLOW) });
        }
        self.done = t > 3.6;
        if self.done { self.leaves = Some(Act::Hat) }
    }
    fn sneeze(&mut self) {
        let t = self.t;
        // Ah… ah… ¡achís!
        let ah = [0.1f32, 0.75, 1.4].iter().enumerate().map(|(i, a)| bump(t, *a, a + 0.6) * (0.5 + 0.25 * i as f32)).sum::<f32>();
        let go = t - 1.95;
        if go < 0.0 {
            self.q.tilt = -0.1 * ah;
            self.q.mouth = vec2(7.0 + 7.0 * ah, 16.0 * ah);
            self.q.lids = 1.0 - 0.7 * ah.min(1.0);
            self.q.look = vec2(0.0, -0.9);
            self.q.squash = -0.07 * ah;
        } else {
            self.q.squash = 0.2 * bump(go, 0.0, 0.35);
            self.q.squeeze = (go < 0.5) as u8 as f32;
            self.q.mouth = vec2(20.0, 24.0) * (1.0 - part(go, 0.15, 0.35));
            self.q.tilt = 0.1 * bump(go, 0.0, 0.4);
            self.dx = 24.0 * bump(go, 0.0, 0.8);
            self.q.ear = 14.0 * bump(go, 0.0, 0.3);
            if go > 0.5 { self.q.blush = 1.5; self.q.look = vec2(0.8, 0.8) }
            let seed = self.seed;
            self.after(move |_, pen, w| {
                crumbs(pen, w.at(vec2(200.0, 200.0)), w.unit() * 1.9, go / 1.1, seed, 18, YELLOW);
                crumbs(pen, w.at(vec2(200.0, 200.0)), w.unit() * 1.4, go / 0.9, seed ^ 5, 9, BLUE);
            });
        }
        self.done = go > 2.0;
    }
    fn soap(&mut self) {
        let t = self.t;
        let on = stay(t, 0.0, 0.4, 3.4, 3.8);
        let wand = vec2(258.0, 206.0);
        self.arm(1, wand + vec2(18.0, 44.0), on);
        let blow = stay(t, 0.8, 1.0, 1.5, 1.7) + stay(t, 2.0, 2.2, 2.9, 3.1);
        self.q.body = sit(9.0 * on * (1.0 - blow), 0.0, 0.0);
        self.q.mouth = vec2(5.0, 6.0) * blow;
        self.q.look = vec2(0.8, 0.0);
        self.q.lids = 1.0 - 0.45 * blow;
        self.q.tilt = 0.06 * on;
        let last = t - 4.9;
        if t > 3.4 {
            self.q.look = vec2(0.0, -0.2);
            self.q.wide = stay(t, 3.4, 3.7, 4.95, 5.0);
            self.q.cross = stay(t, 4.2, 4.6, 4.85, 4.9);
            self.q.squeeze = (last > 0.0 && last < 0.35) as u8 as f32;
            if last > 0.6 { self.q.joy = 1.0; self.q.mouth = vec2(14.0, 14.0) }
        }
        let (seed, mark) = (self.seed, self.mark);
        self.after(move |p, pen, w| {
            if on > 0.05 {
                pen.stroke(&[wand + vec2(16.0, 46.0), wand + vec2(3.0, 15.0)], w, 5.0, 0.9, INK);
                let f = Frame::new(w.at(wand), w.unit());
                let ring = super::super::ink::oval(Vec2::ZERO, vec2(12.0, 15.0), 0.2, w.unit(), &f);
                pen.line(&ring, true, 4.5, 1.0, RED);
            }
            for i in 0..9 {
                let born = if i < 4 { 0.85 + i as f32 * 0.17 } else { 2.05 + (i - 4) as f32 * 0.17 };
                let age = t - born;
                let life = 1.9 + 1.4 * rnd(seed ^ i, 6);
                let c = wand + vec2(14.0, 0.0) + vec2((40.0 + 95.0 * rnd(seed ^ i, 9)) * (1.0 - (-age * 1.5).exp()) + 16.0 * (age * 1.7 + i as f32).sin() * age.min(1.0), -(34.0 + 58.0 * rnd(seed ^ i, 7)) * age);
                let r = (10.0 + 17.0 * rnd(seed ^ i, 8)) * back(age / 0.35) * w.unit();
                if age > 0.0 && age < life { props::soap(pen, w.at(c), r, 1.0) }
                pen.flush(p);
                rays(pen, w.at(c), (r * 0.6, r * 1.3), (0.0, TAU * 0.86), 7, (age - life) / 0.25, mark);
            }
            // Una baja despacito hasta la nariz.
            let u = part(t, 3.3, 4.5);
            let c = lerp(vec2(330.0, -40.0), vec2(200.0, 142.0), smooth(u)) + vec2((t * 3.0).sin() * 20.0 * (1.0 - u), 0.0);
            if u > 0.0 && last < 0.0 { props::soap(pen, w.at(c), 25.0 * w.unit(), 1.0) }
            rays(pen, w.at(c), (18.0 * w.unit(), 44.0 * w.unit()), (0.0, TAU * 0.86), 8, last / 0.3, mark);
        });
        self.done = t > 6.4;
    }
    fn mole(&mut self) {
        let t = self.t;
        self.floor = true;
        // Se esconde bajo el borde y aparece en otro lado.
        let sink = |a: f32| smooth(part(t, a, a + 0.3));
        let rise = |a: f32| back(part(t, a, a + 0.35));
        let low = match t { x if x < 1.1 => sink(0.35), x if x < 2.6 => 1.0 - 0.62 * rise(1.1) + 0.62 * sink(2.0), x if x < 3.6 => 1.0 - 0.62 * rise(2.7), _ => 0.38 + 0.62 * sink(3.6) - rise(4.0) };
        let side = [-1.0, 1.0][self.seed as usize % 2];
        self.dx = match t { x if x < 0.9 => 0.0, x if x < 2.5 => -170.0 * side, x if x < 3.9 => 60.0 * side, _ => 0.0 };
        self.q.lift = -345.0 * low;
        self.q.wide = (t > 1.0 && t < 4.0) as u8 as f32;
        self.q.look = vec2(if t < 2.4 { 0.9 * side } else { -0.8 * side }, 0.1);
        if t > 4.0 { self.q.joy = 1.0; self.q.mouth = vec2(16.0, 17.0) * stay(t, 4.0, 4.1, 5.0, 5.2); self.q.arms = blend2(self.q.arms, up_(), stay(t, 4.0, 4.2, 4.9, 5.2)) }
        self.q.squash = 0.1 * bump(t, 0.1, 0.4) - 0.06 * bump(t, 4.0, 4.4);
        self.done = t > 5.3;
    }

    // ——— Reacciones ———

    fn toss(&mut self) {
        // Primero lo espera con los brazos abiertos; cuando llega, lo ataja y lo tira.
        let t = self.t - 0.54;
        if t < 0.0 {
            let on = smooth(part(self.t, 0.0, 0.22));
            for (i, x) in [(0, 118.0), (1, 296.0)] { self.arm(i, vec2(x, 196.0), on) }
            self.q.wide = on;
            self.q.look = vec2(-0.5, -0.8) * on;
            self.q.squash = -0.05 * on;
            return;
        }
        let hit = t - 0.3;
        let at = if hit < 0.0 { PAW } else { PAW + vec2(-620.0 * hit, -420.0 * hit + 820.0 * hit * hit) };
        self.arm(0, vec2(118.0, 196.0), 1.0 - smooth(part(t, 0.0, 0.2)));
        self.arm(1, lerp(vec2(310.0, 194.0), vec2(190.0, 226.0), smooth(part(t, 0.18, 0.36))), 1.0 - smooth(part(t, 0.55, 0.85)));
        self.q.squash = 0.07 * bump(t, 0.0, 0.18);
        self.see(at);
        self.q.lips = Lips::Flat;
        self.q.lean = -0.05 * bump(t, 0.2, 0.7);
        let seed = self.seed;
        self.after(move |_, pen, w| { props::ball(pen, &Frame::new(w.at(at), w.unit() * 0.9).turn(-9.0 * hit.max(0.0))); crumbs(pen, w.at(vec2(250.0, 230.0)), w.unit(), hit / 0.6, seed, 6, RED) });
        self.done = t > 1.0;
    }
    fn twice(&mut self) {
        let t = self.t;
        let on = stay(t, 0.0, 0.2, 1.2, 1.5);
        self.arm(0, vec2(76.0, 196.0), on);
        self.arm(1, vec2(324.0, 196.0), stay(t, 0.3, 0.5, 1.2, 1.5));
        self.q.wide = stay(t, 0.3, 0.45, 0.8, 0.9);
        self.q.joy = (t > 0.9) as u8 as f32;
        self.q.look = vec2(if t < 0.35 { -0.9 } else { 0.9 }, 0.0);
        let (a, b) = (on, back(part(t, 0.35, 0.6)) * (1.0 - part(t, 1.2, 1.45)));
        self.after(move |p, pen, w| {
            for (x, k, r) in [(70.0, a, -0.13), (330.0, b, 0.13)] { if k > 0.02 { sheet(pen, p, &Frame::new(w.at(vec2(x, 146.0)), w.unit() * k).turn(r), &Sheet::default()) } }
            for j in 0..4 { let z = part(t, 0.4 + j as f32 * 0.06, 0.95 + j as f32 * 0.06); spark(pen, w.at(vec2(330.0, 146.0) + Vec2::angled(j as f32 * 1.7 - 0.8) * 78.0), 14.0 * w.unit() * (z * PI).sin(), z, YELLOW) }
        });
        self.done = t > 1.55;
    }
    fn turn(&mut self, d: f32) {
        let t = self.t;
        let u = back(part(t, 0.1, 0.5));
        let on = stay(t, 0.0, 0.2, 0.95, 1.3);
        self.q.tilt = d * 0.34 * u * on;
        self.q.lean = d * 0.05 * on;
        self.q.look = vec2(d * 0.5, -1.0);
        self.q.wide = on;
        self.after(move |p, pen, w| sheet(pen, p, &Frame::new(w.at(vec2(200.0, 4.0)), w.unit() * 0.72 * on).turn(d * PI / 2.0 * u), &Sheet { tag: "", ..Default::default() }));
        self.done = t > 1.35;
    }
    fn rewind(&mut self, d: f32) {
        let t = self.t;
        let on = stay(t, 0.0, 0.15, 0.6, 0.85);
        self.q.look = vec2(d * 0.95, 0.0);
        self.q.lean = d * 0.09 * on;
        self.q.tilt = d * 0.08 * on;
        self.q.ear = -d * 5.0 * on;
        let col = self.mark;
        self.after(move |_, pen, w| {
            // Flecha que da la vuelta.
            let (r, a) = (31.0, d * (t * 7.0));
            let arc: Vec<Vec2> = (0..=16).map(|i| vec2(200.0, 14.0) + Vec2::angled(a + d * i as f32 / 16.0 * 4.6) * r).collect();
            let end = arc[16];
            let dir = Vec2::angled(a + d * 4.6 + d * PI / 2.0);
            let c = col.gamma_multiply(on);
            pen.stroke(&arc, w, 6.0, 0.5, c);
            for s in [-0.75f32, 0.75] { let (sn, cs) = s.sin_cos(); pen.stroke(&[end + dir * 3.0, end + dir * 3.0 - vec2(dir.x * cs - dir.y * sn, dir.x * sn + dir.y * cs) * 17.0], w, 6.0, 0.8, c) }
        });
        self.done = t > 0.9;
    }
    fn stamp(&mut self) {
        let t = self.t;
        let hit = t - 0.5;
        let y = lerp(200.0, 298.0, part(t, 0.38, 0.5)) - 60.0 * smooth(part(t, 0.7, 0.95));
        self.arm(1, vec2(318.0, y - 30.0), stay(t, 0.0, 0.2, 1.1, 1.4));
        self.see(vec2(320.0, 320.0));
        self.q.squash = 0.07 * bump(hit, 0.0, 0.25);
        self.q.joy = (t > 0.95) as u8 as f32;
        let k = back(part(t, 0.0, 0.2)) * (1.0 - part(t, 1.35, 1.55));
        let col = self.mark;
        self.after(move |p, pen, w| {
            let f = Frame::new(w.at(vec2(330.0, 326.0)), w.unit() * 0.9 * k);
            folder(pen, p, &f, "", YELLOW);
            if hit > 0.0 { pen.zoomed(f.unit(), |pen| pen.stroke(&[vec2(-15.0, 15.0), vec2(-4.0, 26.0), vec2(17.0, 3.0)], &f, 7.0, 0.8, RED)) }
            props::stamp(pen, &Frame::new(w.at(vec2(326.0, y)), w.unit() * k).turn(0.05));
            rays(pen, w.at(vec2(330.0, 318.0)), (52.0 * w.unit(), 92.0 * w.unit()), (-PI, 0.0), 7, hit / 0.4, col);
        });
        self.done = t > 1.6;
    }
    /// Le cae una gota del color nuevo en la cola. El color lo cambia quien lo maneja, a los 0,4 s.
    fn dye(&mut self) {
        let t = self.t;
        let hit = t - 0.4;
        let tip = CURL[9];
        self.see(tip + vec2(0.0, -160.0 * (1.0 - part(t, 0.0, 0.4))));
        self.q.wide = stay(t, 0.0, 0.1, 0.9, 1.1);
        self.q.joy = (t > 1.1) as u8 as f32;
        self.q.wag = 1.0 + 1.5 * bump(hit, 0.0, 0.9);
        let col = self.q.dip;
        self.after(move |_, pen, w| {
            if hit < 0.0 { let u = part(t, 0.0, 0.4); drop(pen, &Frame::new(w.at(tip + vec2(-2.0, -230.0 * (1.0 - u * u))), w.unit() * 0.9 * (u * 4.0).min(1.0)), col) }
            for i in 0..7 {
                let u = hit / 0.5;
                if !(0.0..1.0).contains(&u) { break }
                let d = Vec2::angled(-PI * (0.06 + 0.14 * i as f32 + 0.06 * rnd(i, 14)));
                pen.oval(tip + d * (38.0 + 46.0 * rnd(i, 15)) * ease(u) + vec2(0.0, 84.0 * u * u), Vec2::splat((4.0 + 5.0 * rnd(i, 16)) * (1.0 - u * u)), 0.0, w, col, 0.0);
            }
        });
        self.done = t > 1.7;
    }
    fn oops(&mut self) {
        let t = self.t;
        let heave = bump(t, 0.1, 0.55) * 0.8 + bump(t, 0.6, 1.15);
        let spit = stay(t, 0.95, 1.05, 1.25, 1.45);
        self.body = Body::Cough(heave, spit);
        let f = t - 1.02;
        let (seed, col) = (self.seed, self.mark);
        self.after(move |_, pen, w| {
            if f < 0.0 { return }
            let y = if f < 0.36 { 262.0 + 480.0 * f * f } else { 324.0 - 60.0 * ((f - 0.36) * 5.0).sin().abs() * (1.0 - part(f, 0.36, 1.0)) };
            let x = 40.0 - 150.0 * ease(part(f, 0.0, 1.2));
            props::ball(pen, &Frame::new(w.at(vec2(x, y)), w.unit() * 0.95).turn(-6.0 * ease(part(f, 0.0, 1.2))));
            crumbs(pen, w.at(vec2(60.0, 260.0)), w.unit(), f / 0.7, seed, 6, RED);
            rays(pen, w.at(vec2(70.0, 250.0)), (26.0 * w.unit(), 62.0 * w.unit()), (PI * 0.75, PI * 1.3), 4, f / 0.35, col);
        });
        self.done = t > 2.3;
    }
    fn flash(&mut self) {
        let t = self.t;
        let up = stay(t, 0.0, 0.25, 0.95, 1.2);
        self.q.arms = [0, 1].map(|i| blend(self.q.arms[i], shutter(i), up));
        self.q.squeeze = (up > 0.7) as u8 as f32;
        if up > 0.02 { self.prop(Layer::Hold, move |_, pen, s| camera(pen, &Frame::new(s.skin.at(lerp(vec2(158.0, 262.0), vec2(158.0, 150.0), up)), s.skin.k * 0.94 * up).turn(-0.07))) }
        self.snap(t - 0.5);
        self.done = t > 1.25;
    }
    fn lock(&mut self) {
        let t = self.t;
        let on = back(part(t, 0.0, 0.2)) * (1.0 - part(t, 1.1, 1.3));
        self.q.arms = [0, 1].map(|i| blend(self.q.arms[i], hold()[i], stay(t, 0.0, 0.15, 1.1, 1.3)));
        let open = 1.0 - part(t, 0.4, 0.48);
        self.q.look = vec2(0.0, if t < 0.8 { 1.2 } else { 0.0 });
        self.q.squash = 0.06 * bump(t, 0.46, 0.7);
        self.q.wink = (t > 0.8) as u8 as f32;
        if on > 0.02 { self.prop(Layer::Hold, move |_, pen, s| { padlock(pen, &Frame::new(s.skin.at(vec2(201.0, 274.0)), s.skin.k * 0.86 * on), open); for a in [-0.35, PI - 0.35] { rays(pen, s.skin.at(vec2(201.0, 262.0)), (66.0 * s.skin.k, 96.0 * s.skin.k), (a, a + 0.7), 3, part(t, 0.48, 0.85), INK) } }) }
        self.done = t > 1.35;
    }
    fn cover(&mut self) {
        let t = self.t;
        let on = stay(t, 0.0, 0.18, 1.5, 1.75);
        // Espía por abajo de una mano.
        let peek = stay(t, 0.8, 0.95, 1.25, 1.4);
        self.arm(0, vec2(160.0, 154.0 + 34.0 * peek), on);
        self.arm(1, vec2(240.0, 154.0), on);
        self.q.wink = (on > 0.5) as u8 as f32;
        self.q.lids = 1.0 - stay(t, 0.05, 0.18, 0.82, 0.95) - stay(t, 1.25, 1.38, 1.5, 1.7);
        self.q.look = vec2(0.0, 0.0);
        self.q.lips = Lips::Flat;
        self.q.blush = 1.4;
        self.done = t > 1.8;
    }
    fn nod(&mut self) {
        let t = self.t;
        self.q.joy = 1.0 - part(t, 0.95, 1.0);
        self.q.squash = 0.06 * (bump(t, 0.05, 0.35) + bump(t, 0.4, 0.7));
        self.q.mouth = vec2(12.0, 11.0) * stay(t, 0.0, 0.1, 0.7, 0.9);
        self.done = t > 1.0;
    }
    fn nope(&mut self) {
        let t = self.t;
        let (on, s) = (stay(t, 0.0, 0.12, 0.8, 1.05), (t * 17.0).sin());
        self.q.tilt = 0.1 * s * on;
        self.q.look = vec2(0.85 * s, 0.1) * on;
        self.q.ear = 5.0 * s * on;
        if t < 1.0 { self.q.lips = Lips::Flat }
        self.done = t > 1.15;
    }
    /// Encandilado: se tapa con una pata y va abriendo los ojos de a poco.
    fn dazzled(&mut self) {
        let t = self.t;
        let on = stay(t, 0.0, 0.14, 1.0, 1.35);
        self.arm(1, vec2(226.0, 126.0), on);
        self.q.tilt = -0.07 * on;
        self.q.squash = 0.05 * bump(t, 0.0, 0.3);
        self.q.squeeze = (t < 0.7) as u8 as f32;
        self.q.lids = lerp(0.2, 1.0, smooth(part(t, 0.7, 1.4)));
        self.q.look = vec2(0.3, 0.3) * on;
        if t < 1.1 { self.q.lips = Lips::Flat }
        self.done = t > 1.5;
    }
    /// A oscuras se le agrandan las pupilas y mira para todos lados.
    fn dusk(&mut self) {
        let t = self.t;
        let on = stay(t, 0.1, 0.4, 2.1, 2.5);
        self.q.wide = on;
        self.q.look = vec2(lerp(-0.9, 0.9, smooth(part(t, 0.9, 1.2))) * (1.0 - part(t, 1.8, 2.0)), -0.25) * on;
        self.q.tilt = 0.06 * lerp(-1.0, 1.0, smooth(part(t, 0.9, 1.25))) * on;
        self.q.lids = 1.0 - bump(t, 0.5, 0.64) - bump(t, 1.62, 1.76);
        self.q.ear = 6.0 * bump(t, 1.0, 1.3);
        self.done = t > 2.6;
    }
    fn lens(&mut self) {
        let t = self.t;
        let on = stay(t, 0.0, 0.3, 2.3, 2.6);
        let at = vec2(241.0, 153.0);
        self.arm(1, vec2(290.0, 222.0), on);
        let look = vec2((t * 2.4).sin() * 0.7, (t * 1.7).cos() * 0.5);
        self.q.look = look;
        self.q.blep = on;
        if on > 0.05 {
            self.prop(Layer::Front, move |_, pen, s| {
                let f = Frame::new(s.skin.at(lerp(vec2(300.0, 260.0), at, on)), s.skin.k * on);
                pen.zoomed(f.unit(), |pen| {
                    pen.oval(Vec2::ZERO, Vec2::splat(47.0), 0.0, &f, Color32::WHITE, 0.0);
                    pen.oval(look * 13.0, Vec2::splat(26.0), 0.0, &f, INK, 0.0);
                    pen.oval(look * 13.0 - vec2(8.0, 9.0), Vec2::splat(7.5), 0.0, &f, Color32::WHITE, 0.0);
                });
                props::lens(pen, &f, 47.0);
            });
        }
        self.done = t > 2.7;
    }
    fn purr(&mut self) {
        let t = self.t;
        self.q.joy = 1.0;
        self.q.blush = 1.35;
        self.q.wag = 1.8;
        self.q.squash = 0.028 + 0.004 * (t * 60.0).sin();
        if let Some(m) = self.mouse { self.q.lean = ((m.x - 200.0) / 1500.0).clamp(-0.08, 0.08); self.q.tilt = ((m.x - 200.0) / 700.0).clamp(-0.16, 0.16) }
        self.after(move |_, pen, w| for i in 0..3 {
            let u = t * 0.75 - i as f32 * 0.33;
            if u < 0.0 { continue }
            let u = u.fract();
            let x = [118.0, 292.0, 206.0][i] + (u * 7.0 + i as f32).sin() * 13.0;
            heart(pen, &Frame::new(w.at(vec2(x, 60.0 - 130.0 * u)), w.unit() * (0.7 + 0.5 * u) * ((1.0 - u) * 4.0).min(1.0) * back(u * 5.0)).turn((u * 6.0).sin() * 0.2), RED, 2.8);
        });
        self.done = t > 1.6;
    }
    fn poke(&mut self) {
        let t = self.t;
        self.q.squash = 0.18 * bump(t, 0.0, 0.2) - 0.09 * bump(t, 0.2, 0.42) + 0.04 * bump(t, 0.42, 0.6);
        self.q.wide = stay(t, 0.0, 0.05, 0.5, 0.65);
        self.q.mouth = vec2(9.0, 10.0) * stay(t, 0.0, 0.05, 0.3, 0.4);
        self.q.ear = 10.0 * bump(t, 0.0, 0.3);
        self.free = true;
        self.done = t > 0.7;
    }
}
/// Las manos con la cámara puesta en el ojo.
pub fn shutter(i: usize) -> Arm {
    let mut a = reach(i, [vec2(96.0, 206.0), vec2(226.0, 204.0)][i]);
    a[0] = [vec2(122.0, 290.0), vec2(278.0, 290.0)][i];
    a
}
fn up_() -> [Arm; 2] { super::super::cat::up() }
fn blend2(a: [Arm; 2], b: [Arm; 2], t: f32) -> [Arm; 2] { [blend(a[0], b[0], t), blend(a[1], b[1], t)] }
/// El gorro de papel, puesto.
pub fn cap(pen: &mut Pen, s: &Spots, k: f32) {
    let o = s.skin.face(vec2(-2.0, -56.0));
    paper_hat(pen, &Frame::new(o, s.skin.k * 1.06).turn(s.skin.angle() - 0.06).scale(lerp(1.3, 1.0, k), k));
}
