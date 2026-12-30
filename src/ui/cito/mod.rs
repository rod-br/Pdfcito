//! Cito, el gato que te acompaña. Es uno solo para toda la aplicación: cada pantalla le dice dónde sentarse
//! y él se las arregla para llegar, entretenerse, comentar y reaccionar a lo que va pasando.
pub mod acts;
mod lines;

use super::canvas::Tool;
use super::cat::{self, FLOOR, Pose, TALL};
use super::fx::{self, back, lerp, part, rnd, smooth};
use super::ink::{INK, Pen};
use super::props;
use super::theme::{self, mix, pal};
use super::widgets::{self, ease, step};
use crate::app::App;
pub use acts::{Act, Hold};
use acts::{Body, FLOOR_ONLY, PLAYS, Play};
use eframe::egui::{self, Color32, Id, Order, Pos2, Rangef, Rect, Sense, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

/// Dónde está ahora.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    /// En el inicio, leyendo arriba de la pila.
    Pile,
    /// En el borde de abajo del documento.
    Desk,
    /// Sentado en el borde de una ventana que pregunta algo.
    Card(Hold),
    /// Con la cámara, esperando fotos.
    Lobby,
    /// Hay archivos por caer: los pide con las patas arriba.
    Drop,
}
impl Place {
    fn same(self, o: Self) -> bool { std::mem::discriminant(&self) == std::mem::discriminant(&o) }
}

#[derive(Clone, Copy)]
pub struct Seat {
    pub place: Place,
    pub feet: Pos2,
    pub size: f32,
    /// Por dónde puede andar, si puede.
    pub walk: Option<Rangef>,
    /// Algo donde también se puede parar.
    pub shelf: Option<Rect>,
    /// Donde entran él y lo que dice.
    pub room: Rect,
}
impl Seat {
    /// Dónde apoya si anda por `x`: al lado de la barra flotante si entra, y si no, sentado arriba. Nunca la tapa.
    fn spot(&self, x: f32) -> Pos2 {
        let half = self.size * 0.42;
        let Some(r) = self.shelf.filter(|r| r.width() > half * 2.0 && r.x_range().expand(half).contains(x)) else { return pos2(x, self.feet.y) };
        let side = if x > r.center().x { r.right() + half } else { r.left() - half };
        if !r.x_range().contains(x) && self.walk.is_some_and(|w| w.contains(side)) { return pos2(side, self.feet.y) }
        pos2(x.clamp(r.left() + half * 0.8, r.right() - half * 0.8), r.top() + 1.0)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Go {
    Here,
    /// Va de un salto. Los tiempos son desde que se agacha.
    Hop { from: Pos2, size: f32, at: f64, time: f32 },
    /// Cae, a esta velocidad.
    Fall(f32),
    /// Lo tienen agarrado.
    Held,
}
const CROUCH: f32 = 0.11;

struct Talk {
    text: String,
    tip: bool,
    born: f64,
    end: f64,
}
/// Letras por segundo.
const PACE: f32 = 36.0;

pub struct Cito {
    seat: Option<Seat>,
    was: Option<Seat>,
    pos: Pos2,
    size: f32,
    go: Go,

    act: Act,
    since: f64,
    seed: u32,
    /// Lo que le toca por algo que pasó.
    wish: Option<Act>,
    /// Cómo descansa entre una cosa y otra.
    rest: Act,
    recent: VecDeque<Act>,
    next: f64,
    /// Cuándo cabeceó por última vez, para no parecer un muñequito de auto.
    nod: f64,
    /// La última pose dibujada, y desde cuál viene y cuándo cambió.
    shown: Option<Pose>,
    from: Option<(Pose, f64)>,
    curled: bool,
    /// Vuelve de algo que salió mal: no está para festejos.
    glum: bool,

    /// Color de la cola, a cuál va, y el último que se vio en la barra.
    dip: Color32,
    dip_to: Color32,
    ink: Option<(u8, Color32, f64)>,
    hat: f64,
    stain: f64,
    squash: (f32, f32),
    /// Cuánto está escondido bajo el borde.
    low: (f32, f32),
    swing: (f32, f32),
    dust: Option<(Pos2, f64)>,
    look: Vec2,
    gaze: (Vec2, f64),
    blink: f64,

    /// La última vez que la persona tocó algo, y la última que tecleó con cada mano.
    stir: f64,
    moved: f64,
    tap: [f64; 2],
    hand: usize,
    /// Teclea a la par.
    along: bool,
    trail: Rc<Vec<Vec2>>,
    trail_end: f64,
    near: bool,
    pet: (f32, f64),
    clicks: (u32, f64),

    talk: Option<Talk>,
    quiet: f64,
    greeted: bool,
    said: HashSet<String>,
    dice: u32,
}
impl Default for Cito {
    fn default() -> Self {
        let dice = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.subsec_nanos() ^ d.as_secs() as u32);
        Self {
            seat: None, was: None, pos: Pos2::ZERO, size: 100.0, go: Go::Here, act: Act::Idle, since: 0.0, seed: dice, wish: None, rest: Act::Idle, recent: VecDeque::new(), next: 0.0, nod: -99.0, shown: None, from: None, curled: false, glum: false,
            dip: cat::DIP, dip_to: cat::DIP, ink: None, hat: 0.0, stain: 0.0, squash: (0.0, 0.0), low: (0.0, 0.0), swing: (0.0, 0.0), dust: None, look: vec2(0.6, 0.0), gaze: (vec2(0.6, 0.0), 0.0), blink: 2.0,
            stir: 0.0, moved: -9.0, tap: [-9.0; 2], hand: 0, along: false, trail: Rc::default(), trail_end: -9.0, near: false, pet: (0.0, -9.0), clicks: (0, -9.0), talk: None, quiet: 0.0, greeted: false, said: HashSet::new(), dice,
        }
    }
}

/// Las que no terminan solas: se pueden cortar cuando aparece algo mejor.
fn resting(a: Act) -> bool { matches!(a, Act::Idle | Act::Read | Act::Loaf | Act::Photo | Act::Carry(_) | Act::Beg) }
/// Lleva un trazo al tamaño en que lo dibuja con la cola, centrado.
fn fit(pts: &[[f32; 2]]) -> Vec<Vec2> {
    let r = Rect::from_points(&pts.iter().map(|p| pos2(p[0], p[1])).collect::<Vec<_>>());
    let k = (92.0 / r.width().max(r.height()).max(1.0)).min(1.6);
    // Con ochenta puntos alcanza para algo así de chico.
    let n = pts.len().div_ceil(80).max(1);
    pts.iter().step_by(n).chain(pts.last()).map(|p| (pos2(p[0], p[1]) - r.center()) * k).collect()
}
/// Qué cara pone ante cada paso del historial.
pub fn mood(glyph: &str) -> Option<Act> {
    Some(match glyph {
        ic::TRASH => Act::Toss,
        ic::FILE_PLUS | ic::COPY => Act::Twice,
        ic::ARROW_CLOCKWISE => Act::Turn(1),
        ic::IMAGE | ic::CROP => Act::Flash,
        ic::LOCK | ic::LOCK_OPEN => Act::Lock,
        ic::EYE_CLOSED | ic::EYE_SLASH => Act::Cover,
        ic::FOLDER_PLUS | ic::STACK | ic::STACK_PLUS | ic::ARROWS_DOWN_UP | ic::SCRIBBLE | ic::CIRCLES_THREE | ic::DROP_SIMPLE | ic::PENCIL_LINE => Act::Nod,
        _ => return None,
    })
}

impl Cito {
    /// Cada pantalla pide que se siente ahí. Vale el último pedido del cuadro.
    pub fn sit(&mut self, s: Seat) { self.seat = Some(s) }
    /// No hay lugar para él: se va hasta que lo vuelvan a sentar.
    pub fn leave(&mut self) { self.seat = None }
    /// Va a atajar un bollo: dónde, y de qué tamaño le entra en la pata.
    pub fn catch(&self) -> Option<(Pos2, f32)> {
        let k = self.size / TALL;
        (self.act == Act::Toss && matches!(self.go, Go::Here)).then(|| (self.pos + (acts::PAW - FLOOR) * k, 26.0 * k))
    }
    /// Pasó algo que merece una reacción.
    pub fn react(&mut self, a: Act) { self.wish = Some(a) }
    /// Viene de una escena: sigue desde donde estaba y va a su lugar de un salto.
    pub fn arrive(&mut self, from: Pos2, size: f32, pose: Option<Pose>, glum: bool, now: f64) {
        self.glum = glum;
        (self.pos, self.size, self.go, self.low, self.wish) = (from, size, Go::Here, (0.0, 0.0), None);
        (self.act, self.since, self.shown, self.from, self.curled) = (self.rest, now, pose, pose.map(|q| (q, now)), false);
        self.was = Some(Seat { place: Place::Drop, feet: from, size, walk: None, shelf: None, room: Rect::EVERYTHING });
    }
    /// Dice algo puntual, si no lo callaron.
    pub fn say(&mut self, text: impl Into<String>, now: f64) { self.speak(text.into(), false, now) }

    pub fn show(app: &mut App, ctx: &egui::Context) {
        let mut me = std::mem::take(&mut app.cito);
        me.frame(app, ctx);
        app.cito = me;
    }

    fn roll(&mut self) -> f32 {
        self.dice = self.dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        rnd(self.dice, 77)
    }
    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        let i = (self.roll() * list.len() as f32) as usize;
        list[i.min(list.len() - 1)]
    }
    fn start(&mut self, a: Act, now: f64) {
        self.from = self.shown.map(|q| (q, now));
        (self.act, self.since, self.along) = (a, now, false);
        self.seed = self.dice ^ (self.roll() * 9999.0) as u32;
    }
    fn land(&mut self, force: f32, now: f64) {
        (self.go, self.glum) = (Go::Here, false);
        self.squash = (force, 0.0);
        self.dust = Some((self.pos, now));
    }
    fn speak(&mut self, text: String, tip: bool, now: f64) {
        let n = text.chars().count() as f64;
        self.talk = Some(Talk { text, tip, born: now, end: now + n / PACE as f64 + 2.6 + n * 0.045 });
    }
    /// Lo que hace en cada lugar cuando no hace nada.
    fn base(&self, p: Place) -> Act {
        match p { Place::Pile => Act::Read, Place::Desk => self.rest, Place::Card(h) => Act::Carry(h), Place::Lobby => Act::Photo, Place::Drop => Act::Beg }
    }
    /// Se le ocurre algo que no haya hecho hace poco.
    fn idea(&mut self, s: &Seat, hunt: bool, now: f64) -> Act {
        let floor = matches!(s.place, Place::Desk | Place::Lobby);
        let list: Vec<(Act, f32)> = PLAYS.iter().enumerate()
            .filter(|(i, (a, _))| (floor || *i >= FLOOR_ONLY) && !self.recent.contains(a) && !(now < self.hat && matches!(a, Act::Hat | Act::Music)) && (*a != Act::Hunt || hunt))
            .map(|(_, p)| *p).collect();
        let mut left = self.roll() * list.iter().map(|p| p.1).sum::<f32>();
        let a = list.iter().find(|p| { left -= p.1; left <= 0.0 }).or(list.last()).map_or(Act::Stretch, |p| p.0);
        self.recent.push_back(a);
        if self.recent.len() > 6 { self.recent.pop_front(); }
        a
    }
    /// Un consejo que venga al caso o una pavada. No repite hasta que se queda sin repertorio.
    fn line(&mut self, app: &mut App) -> (String, bool) {
        let tips = lines::tips(app);
        let mut fresh: Vec<_> = tips.iter().filter(|(i, _)| app.set.told >> i & 1 == 0).copied().collect();
        if fresh.is_empty() && self.roll() < 0.25 { fresh = tips }
        if !fresh.is_empty() && self.roll() < 0.55 {
            let (i, t) = fresh[((self.roll() * fresh.len() as f32) as usize).min(fresh.len() - 1)];
            app.set.told |= 1 << i;
            app.save_settings();
            return (t.into(), true);
        }
        let about: Vec<String> = lines::about(app).into_iter().filter(|t| !self.said.contains(t)).collect();
        let t = if !about.is_empty() && self.roll() < 0.45 { about[((self.roll() * about.len() as f32) as usize).min(about.len() - 1)].clone() } else {
            let mut left: Vec<&str> = lines::jokes().iter().filter(|t| !self.said.contains(**t)).copied().collect();
            if left.is_empty() { self.said.clear(); left = lines::jokes().to_vec() }
            self.pick(&left).to_string()
        };
        self.said.insert(t.clone());
        (t, false)
    }

    fn frame(&mut self, app: &mut App, ctx: &egui::Context) {
        let calm = theme::calm();
        let (now, dt) = (ctx.input(|i| i.time), widgets::dt(ctx));
        let Some(seat) = self.seat.take().filter(|s| app.set.buddy || matches!(s.place, Place::Pile | Place::Drop)) else {
            (self.was, self.talk, self.wish, self.go) = (None, None, None, Go::Here);
            return;
        };
        let talk = if app.set.buddy { app.set.talk } else { 0 };
        let (stir, keys, down, mouse, speed, focused) = ctx.input(|i| {
            let key = |e: &egui::Event| matches!(e, egui::Event::Text(_) | egui::Event::Key { key: egui::Key::Backspace | egui::Key::Enter | egui::Key::Delete, pressed: true, .. });
            (!i.events.is_empty(), i.events.iter().filter(|e| key(e)).count(), i.pointer.any_down(), i.pointer.latest_pos(), i.pointer.velocity(), i.focused)
        });
        if stir || self.stir == 0.0 { self.stir = now }
        if speed.length() > 4.0 { self.moved = now }

        // ——— Dónde está ———
        let goal = match seat.walk { Some(w) => { seat.spot(lerp(w.min, w.max.max(w.min), app.set.buddy_x.clamp(0.0, 1.0))) } None => seat.feet };
        let same = self.was.is_some_and(|w| w.place.same(seat.place));
        match (self.was, self.go) {
            (None, _) => {
                (self.pos, self.size) = (goal, seat.size);
                self.shown = None;
                self.start(self.base(seat.place), now);
                if self.next < now { self.next = now + 7.0 + 5.0 * self.roll() as f64 }
                if !calm && seat.walk.is_some() { self.low = (1.0, 0.0) }
                if !calm && seat.walk.is_none() { self.pos.y = ctx.content_rect().top() - 12.0; self.go = Go::Fall(0.0) }
            }
            _ if calm => (self.pos, self.size, self.go, self.low) = (goal, seat.size, Go::Here, (0.0, 0.0)),
            (_, Go::Here) if !same || ((goal - self.pos).length() > 60.0 && seat.place != Place::Pile) => {
                self.go = Go::Hop { from: self.pos, size: self.size, at: now, time: (0.42 + (goal - self.pos).length() / 2600.0).min(0.75) };
                self.low = (0.0, 0.0);
                // Deja lo que estaba haciendo.
                if !resting(self.act) { self.start(self.base(seat.place), now) }
            }
            (_, Go::Hop { .. }) if !same => self.go = Go::Hop { from: self.pos, size: self.size, at: now - CROUCH as f64, time: (0.36 + (goal - self.pos).length() / 2600.0).min(0.7) },
            _ => {}
        }
        self.was = Some(seat);
        let mut fly = 0.0;
        let mut way = 0.0;
        match self.go {
            Go::Here => (self.pos, self.size) = (goal, seat.size),
            Go::Hop { from, size, at, time } => {
                let u = ((now - at) as f32 - CROUCH) / time;
                let d = goal - from;
                way = (d.x / 260.0).clamp(-1.0, 1.0);
                if u >= 1.0 {
                    (self.pos, self.size) = (goal, seat.size);
                    self.land(0.2, now);
                } else if u > 0.0 {
                    fly = (u * 7.0).min(1.0).min((1.0 - u) * 9.0);
                    self.pos = from + d * u - vec2(0.0, (34.0 + d.length() * 0.2).min(170.0) * 4.0 * u * (1.0 - u));
                    self.size = lerp(size, seat.size, smooth(u));
                }
            }
            Go::Fall(v) => {
                let v = v + 3000.0 * dt;
                self.pos.y += v * dt;
                self.size = lerp(self.size, seat.size, 1.0 - (-dt * 12.0).exp());
                fly = 1.0;
                let floor = if seat.walk.is_some() { seat.spot(self.pos.x).y } else { goal.y };
                if self.pos.y >= floor { self.pos.y = floor; self.land((v / 6500.0).clamp(0.1, 0.28), now) } else { self.go = Go::Fall(v) }
            }
            Go::Held => {}
        }
        let here = self.go == Go::Here;
        let k = self.size / TALL;

        // ——— Qué pasa alrededor ———
        let ed = app.ed.as_ref().filter(|_| seat.place == Place::Desk);
        let writing = ctx.egui_wants_keyboard_input() || ed.is_some_and(|e| e.canvas.typing.is_some());
        let mut pen_down = false;
        if let Some(ed) = ed {
            if let Some(pts) = ed.canvas.drawn().filter(|p| p.len() > 3) {
                pen_down = true;
                self.trail = Rc::new(fit(pts));
                self.trail_end = now;
            }
            // La cola siempre lleva la tinta que tenés en la mano.
            let s = &ed.canvas.style;
            let (kind, c) = match ed.canvas.tool { Tool::Marker => (1, s.marker), Tool::Text => (2, s.text.color), _ => (0, s.color) };
            let c = widgets::rgb(c);
            match &mut self.ink {
                // Cambiar de herramienta no es cambiar de color.
                Some((k, was, _)) if *k == kind && *was != c => self.ink = Some((kind, c, now)),
                Some((k, _, at)) if *k == kind && *at > 0.0 && now - *at > 0.35 && !down => {
                    *at = 0.0;
                    if c != self.dip { self.dip_to = c; if calm { self.dip = c } else { self.wish = Some(Act::Dye) } }
                }
                Some((k, ..)) if *k == kind => {}
                _ => self.ink = Some((kind, c, 0.0)),
            }
            let near = ed.canvas.zoom > 4.0;
            if near && !self.near && !writing && !calm { self.wish = Some(Act::Lens) }
            self.near = near;
        }
        // No molesta: si estás dibujando o arrastrando cerca, se agacha.
        let zone = Rect::from_min_max(self.pos - vec2(self.size * 0.62, self.size * 1.25), self.pos + vec2(self.size * 0.62, 30.0));
        let close = mouse.is_some_and(|m| zone.contains(m));
        let duck = here && close && ed.is_some_and(|e| e.canvas.dragging() || !matches!(e.canvas.tool, Tool::Select | Tool::Hand | Tool::Text) || (e.canvas.typing.is_some() && !writing));
        if !calm { step(&mut self.low.0, &mut self.low.1, duck as u8 as f32, dt, 17.0, 0.12) }

        // ——— Qué hace ———
        let base = self.base(seat.place);
        let asleep = self.act == Act::Nap;
        let t = (now - self.since) as f32;
        if calm {
            (self.wish, self.from) = (None, None);
            if self.act != base { self.start(base, now); self.from = None }
        } else if self.go == Go::Held {
            if self.act != Act::Held { self.start(Act::Held, now) }
        } else if let Some(a) = self.wish.take() {
            // Un cabeceo no interrumpe nada; lo demás sí.
            let free = resting(self.act) || asleep;
            if a != Act::Nod || (free && now - self.nod > 14.0) {
                if a == Act::Nod { self.nod = now }
                if a == Act::Dye { self.dip = self.dip_now(now) }
                self.start(a, now);
                if a == self.act && matches!(a, Act::Rewind(_)) { self.since -= 0.08 }
                self.next = self.next.max(now + 9.0);
                let odds = [0.0, 0.22, 0.5][talk.min(2) as usize];
                let list = lines::remark(a);
                if !list.is_empty() && self.talk.is_none() && self.roll() < odds { let s = self.pick(list).to_string(); self.speak(s, false, now + 0.5) }
            }
        } else if asleep && stir && self.stir > self.since + 0.4 {
            self.start(Act::Stretch, now);
            if talk > 0 && t > 6.0 && self.roll() < 0.4 { let s = self.pick(&lines::WOKEN).to_string(); self.speak(s, false, now + 1.4) }
        } else if keys > 0 && writing && here {
            self.hand ^= 1;
            self.tap[self.hand] = now;
            match (seat.place, self.act) {
                // Una clave no se mira.
                (Place::Card(Hold::Lock), a) if a != Act::Cover => self.start(Act::Cover, now),
                (Place::Desk, a) if resting(a) => { self.start(Act::Type, now); self.along = true }
                _ => {}
            }
        } else if resting(self.act) {
            let idle = matches!(seat.place, Place::Pile | Place::Desk | Place::Lobby) && here;
            if pen_down {
                // Moja la cola en la misma tinta.
                if let Some((_, c, _)) = self.ink { (self.dip, self.dip_to) = (c, c) }
                self.start(Act::Copy, now)
            }
            else if self.act != base { self.start(base, now) }
            else if idle && now - self.stir > 75.0 { self.start(Act::Nap, now) }
            else if idle && now > self.next {
                if down || writing || self.low.0 > 0.1 || self.talk.is_some() { self.next = now + 2.0 } else {
                    let hunt = mouse.is_some_and(|m| (m.x - self.pos.x).abs() < self.size * 4.0 && (self.pos.y - m.y).abs() < self.size * 2.2) && now - self.moved < 4.0;
                    let a = self.idea(&seat, hunt, now);
                    self.start(a, now);
                }
            }
        } else if self.act == Act::Held { self.start(base, now) }
        if self.act == Act::Dye && now - self.since > 0.4 { self.dip = self.dip_to }

        // ——— El guion ———
        let feet = self.pos + vec2(0.0, self.low.0 * self.size * 0.7);
        let eyes = |m: Pos2| (m - feet) / k + FLOOR;
        let petting = now - self.pet.1 < 0.5;
        let mut play = self.play(now, mouse.map(eyes), calm);
        if play.done && !(self.act == Act::Purr && petting) {
            match play.leaves { Some(Act::Hat) => self.hat = now + 80.0, Some(Act::Tail) => self.stain = now + 45.0, _ => {} }
            if PLAYS.iter().any(|p| p.0 == self.act) { self.next = now + 10.0 + 16.0 * self.roll() as f64 }
            self.rest = match self.roll() { x if x < 0.56 => Act::Idle, x if x < 0.8 => Act::Loaf, _ => Act::Read };
            self.start(self.base(seat.place), now);
            play = self.play(now, mouse.map(eyes), calm);
        }
        if self.act == Act::Dye && now - self.since < 0.4 { play.q.dip = self.dip }
        self.liven(&mut play, now, dt, fly, way, mouse.map(eyes), calm);

        // ——— Al lienzo ———
        let order = match (self.go, seat.place) { (Go::Here, Place::Card(_)) => Order::Foreground, (Go::Here, p) if p != Place::Drop => Order::Middle, _ => Order::Tooltip };
        let layer = egui::LayerId::new(order, Id::unique("cito"));
        if order != Order::Middle { ctx.move_to_top(layer) }
        let u = egui::Ui::new(ctx.clone(), Id::unique("cito-ui"), egui::UiBuilder::new().layer_id(layer).max_rect(ctx.content_rect()));
        let mut p = u.painter().clone();
        // Sobre el documento no pisa los paneles, y cuando se agacha desaparece detrás del borde.
        if seat.walk.is_some() && here { p.set_clip_rect(Rect::from_min_max(seat.room.min, pos2(seat.room.right(), self.pos.y + 1.0))) }
        if seat.walk.is_none() && !calm || seat.place == Place::Pile {
            let up = ((goal.y - self.pos.y) / self.size).clamp(0.0, 1.0);
            fx::ground(&p, goal, vec2(self.size * 0.36, self.size * 0.03) * (1.0 - up * 0.5), 0.75 * (1.0 - up));
        }
        if let Some((at, t0)) = self.dust {
            let u = (now - t0) as f32 / 0.55;
            if u >= 1.0 { self.dust = None }
            for i in 0..8u32 {
                let (d, r) = (if i % 2 == 0 { -1.0 } else { 1.0 }, rnd(i, 21));
                let c = at + vec2(d * (0.22 + 0.36 * ease(u.min(1.0)) * (0.5 + r)), -(0.03 + 0.12 * r * u)) * self.size;
                p.circle_filled(c, self.size * 0.05 * (1.0 - u).max(0.0) * (0.6 + 0.8 * r), pal().muted.gamma_multiply(0.42 * (1.0 - u).max(0.0)));
            }
        }
        let hat = now < self.hat && !matches!(self.act, Act::Hat | Act::Music | Act::Nap | Act::Oops);
        let s = play.paint(&p, feet, self.size, hat);
        let curled = play.body != Body::Whole;
        if curled != self.curled { self.curled = curled; self.dust = Some((self.pos, now)); if !curled { self.squash = (0.16, 0.0) } }
        self.shown = (!curled).then_some(play.q);

        // ——— Con las manos ———
        if (here || self.go == Go::Held) && self.low.0 < 0.3 && seat.place != Place::Drop {
            let (w, h) = if curled { (0.92, 0.55) } else { (0.66, 0.92) };
            let r = Rect::from_min_max(self.pos - vec2(w / 2.0, h) * self.size, self.pos + vec2(w / 2.0 * self.size, 0.0));
            let resp = u.interact(r, Id::unique("cito-cuerpo"), Sense::click_and_drag());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Cito, el gato"));
            if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand) }
            if resp.clicked() { self.poke(app, talk, now) }
            if resp.drag_started_by(egui::PointerButton::Primary) && !calm {
                self.go = Go::Held;
                self.talk = None;
                self.stir = now;
            }
            if self.go == Go::Held {
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                if let Some(m) = mouse {
                    // Cuelga del cogote: el puntero lo lleva y el cuerpo llega después.
                    let a = self.swing.0;
                    let to = m + vec2(-146.0 * a.sin(), (FLOOR.y - 76.0) - 146.0 * (1.0 - a.cos())) * k;
                    self.pos += (to - self.pos) * (1.0 - (-dt * 26.0).exp());
                }
                step(&mut self.swing.0, &mut self.swing.1, (-speed.x / 1500.0).clamp(-0.6, 0.6), dt, 11.0, 0.7);
                if resp.drag_stopped() || !down { self.release(app, &seat, talk, now) }
            } else { self.swing = (0.0, 0.0) }
            // Caricias: pasarle el puntero por la cabeza, sin apretar.
            let head = Rect::from_min_max(r.min, pos2(r.right(), lerp(r.top(), r.bottom(), 0.55)));
            if resp.hovered() && !down && mouse.is_some_and(|m| head.contains(m)) && !calm {
                self.pet.0 += speed.length() * dt;
                if speed.length() > 30.0 { self.pet.1 = now }
            }
            if now - self.pet.1 > 0.6 { self.pet.0 = 0.0 }
            if self.pet.0 > self.size * 2.0 && self.act != Act::Purr && self.go == Go::Here {
                if self.act != Act::Nap || t > 2.0 { self.start(Act::Purr, now) }
                self.pet.0 = 0.0;
                if talk > 0 && self.talk.is_none() && self.roll() < 0.6 { let s = self.pick(&lines::PETTED).to_string(); self.speak(s, false, now + 0.3) }
            }
            resp.context_menu(|ui| self.menu(ui, app, &seat, now));
        } else if self.go == Go::Held { self.release(app, &seat, talk, now) }

        // ——— Lo que dice ———
        let shy = down || writing || self.low.0 > 0.2 || !here || !(resting(self.act) || self.act == Act::Nap) || matches!(seat.place, Place::Card(_) | Place::Drop);
        if !self.greeted && here && matches!(seat.place, Place::Pile | Place::Desk) && t > 0.5 {
            self.greeted = true;
            self.quiet = now + [0.0, 45.0, 16.0][talk.min(2) as usize];
            const MET: u64 = 1 << 63;
            if talk > 0 { let s = lines::hello(app.set.told & MET == 0); self.speak(s, false, now + 0.25) }
            if app.set.told & MET == 0 { app.set.told |= MET; app.save_settings() }
        }
        if talk > 0 && now > self.quiet && !shy && self.talk.is_none() {
            self.rest_voice(talk, now);
            if self.act == Act::Nap { if t > 5.0 { let s = self.pick(&lines::DREAMS).to_string(); self.speak(s, false, now) } }
            else { let (s, tip) = self.line(app); self.speak(s, tip, now) }
        }
        if (talk == 0 && self.go != Go::Here) || self.low.0 > 0.6 { self.talk = None }
        self.bubble(&u, &seat, s.head, now, calm);

        // Quieto respira a treinta cuadros; lo que se mueve en serio va a los que dé la pantalla.
        if !calm {
            let lively = !resting(self.act) && self.act != Act::Nap || self.go != Go::Here || self.from.is_some() || self.talk.is_some() || self.dust.is_some() || self.squash.0 != 0.0 || (self.low.0 - duck as u8 as f32).abs() > 0.01;
            if lively && focused { ctx.request_repaint() } else { ctx.request_repaint_after_secs(if self.act == Act::Nap { 0.07 } else if focused { 0.033 } else { 0.08 }) }
        } else if self.talk.is_some() { ctx.request_repaint_after_secs(0.25) }
    }

    fn dip_now(&self, now: f64) -> Color32 { if self.act == Act::Dye && now - self.since > 0.4 { self.dip_to } else { self.dip } }
    fn rest_voice(&mut self, talk: u8, now: f64) {
        let r = self.roll() as f64;
        self.quiet = now + if talk >= 2 { 40.0 + 50.0 * r } else { 150.0 + 150.0 * r };
    }

    fn play(&self, now: f64, mouse: Option<Vec2>, calm: bool) -> Play {
        let (t, time) = if calm { (0.0, 0.8) } else { ((now - self.since) as f32, (now % 3600.0) as f32) };
        let dip = if self.act == Act::Dye { self.dip_to } else { self.dip };
        let mut p = Play::new(t, time, self.seed, mouse, pal().ink, dip);
        if self.along { p.taps = Some(self.tap.map(|x| (now - x) as f32)) }
        p.trail = (self.trail.clone(), (now - self.trail_end) as f32);
        p.run(self.act);
        p
    }

    /// Lo que lo hace parecer vivo por encima del guion: respira, parpadea, sigue el puntero y encadena una pose con otra.
    #[allow(clippy::too_many_arguments)]
    fn liven(&mut self, play: &mut Play, now: f64, dt: f32, fly: f32, way: f32, mouse: Option<Vec2>, calm: bool) {
        if calm { play.q.wag = 0.0; return }
        let q = &mut play.q;
        let time = q.time;
        if play.free {
            if now > self.gaze.1 {
                let r = self.roll();
                let to = [vec2(0.72, 0.0), vec2(-0.72, 0.0), vec2(0.0, 0.1), vec2(0.55, -0.6), vec2(-0.6, -0.5), vec2(0.4, 0.7), vec2(0.72, 0.0)][((r * 7.0) as usize).min(6)];
                self.gaze = (to, now + 1.3 + 3.2 * self.roll() as f64);
            }
            let to = match mouse.filter(|m| now - self.moved < 2.8 && (*m - cat::FACE).length() < 2600.0) {
                Some(m) => { let d = m - cat::FACE; let l = d.length().max(140.0); vec2(d.x / l, d.y / l) }
                None => self.gaze.0,
            };
            self.look += (to - self.look) * (1.0 - (-dt * 11.0).exp());
            q.look = self.look;
        } else { self.look = q.look }
        if now > self.blink + 0.16 {
            let r = self.roll();
            self.blink = now + if r < 0.18 { 0.12 } else { 1.4 + 4.4 * r as f64 };
        }
        let shut = part((now - self.blink) as f32, 0.0, 0.15);
        if q.lids > 0.5 && q.joy < 0.5 { q.lids *= 1.0 - 0.96 * (shut * std::f32::consts::PI).sin() }
        q.squash += (time * 2.2).sin() * 0.007;
        // Cada tanto mueve la oreja sin querer.
        let e = (time * 0.17).fract();
        if e < 0.03 { q.ear += (e / 0.03 * std::f32::consts::TAU).sin() * 7.0 }

        if let Some(s) = self.talk.as_ref().filter(|s| now > s.born && q.mouth.y < 2.0 && self.act != Act::Nap) {
            let n = s.text.chars().count() as f32;
            if ((now - s.born) as f32) < n / PACE {
                let m = (time * 15.0).sin().abs() * (0.6 + 0.4 * (time * 6.1).sin());
                q.mouth = vec2(8.0 + 3.0 * m, 2.0 + 10.0 * m);
                q.blep = 0.0;
            }
        }
        if now < self.stain { q.stain = q.stain.max(((self.stain - now) as f32 / 1.5).min(1.0)) }
        if self.low.0 > 0.02 {
            let l = self.low.0.min(1.0);
            q.wide = q.wide.max(smooth(l * 1.5));
            q.joy *= 1.0 - l;
            if let Some(m) = mouse { let d = m - cat::FACE; q.look = d / d.length().max(120.0) }
        }
        let mut hop = Pose { time, dip: q.dip, ..Pose::jump() };
        if let Go::Hop { at, .. } = self.go {
            let u = (now - at) as f32 / CROUCH;
            if u < 1.0 { q.squash += 0.2 * smooth(u) }
        }
        if let Go::Fall(_) = self.go { (hop.joy, hop.wide, hop.look, hop.mouth) = (0.0, 1.0, vec2(0.0, 1.0), vec2(11.0, 14.0)) }
        if self.glum { (hop.joy, hop.look, hop.lips, hop.mouth, hop.blush) = (0.0, vec2(way.signum() * 0.8, 0.5), cat::Lips::Flat, Vec2::ZERO, 1.5) }
        (hop.turn, hop.lean) = (way * 0.16, way * 0.05);
        if fly > 0.0 { *q = Pose::mix(q, &hop, smooth(fly)); play.dx = 0.0 }
        if let Some((a, t0)) = &self.from {
            let u = (now - t0) as f32 / 0.24;
            if u < 1.0 && play.body == Body::Whole { *q = Pose::mix(a, q, smooth(u)) } else { self.from = None }
        }
        if self.go == Go::Held { q.turn += self.swing.0 }
        step(&mut self.squash.0, &mut self.squash.1, 0.0, dt, 20.0, 0.66);
        q.squash += self.squash.0;
    }

    fn poke(&mut self, app: &mut App, talk: u8, now: f64) {
        self.clicks = (if now - self.clicks.1 < 1.6 { self.clicks.0 + 1 } else { 1 }, now);
        self.stir = now;
        if self.act == Act::Nap { return self.start(Act::Stretch, now) }
        let fed_up = self.clicks.0 >= 5;
        self.start(if fed_up { Act::Cover } else { Act::Poke }, now);
        if talk == 0 { return }
        if fed_up { let s = self.pick(&lines::FED_UP).to_string(); self.clicks.0 = 0; self.speak(s, false, now) }
        else if self.clicks.0 == 1 && self.roll() < 0.5 { let s = self.pick(&lines::POKED).to_string(); self.speak(s, false, now) }
        else { let (s, tip) = self.line(app); self.speak(s, tip, now) }
    }
    /// Lo soltaron: cae ahí mismo o, si ahí no hay dónde pararse, vuelve de un salto.
    fn release(&mut self, app: &mut App, seat: &Seat, talk: u8, now: f64) {
        self.swing = (0.0, 0.0);
        self.next = self.next.max(now + 8.0);
        let Some(w) = seat.walk else {
            self.go = Go::Hop { from: self.pos, size: self.size, at: now - CROUCH as f64, time: 0.5 };
            return;
        };
        self.pos.x = self.pos.x.clamp(w.min, w.max.max(w.min));
        app.set.buddy_x = ((self.pos.x - w.min) / (w.max - w.min).max(1.0)).clamp(0.0, 1.0);
        app.save_settings();
        let spot = seat.spot(self.pos.x);
        self.pos.y = self.pos.y.min(spot.y);
        // Si ahí abajo hay una barra, cae al costado o justo encima.
        if (spot.x - self.pos.x).abs() > 2.0 {
            self.go = Go::Hop { from: self.pos, size: self.size, at: now - CROUCH as f64, time: 0.34 };
            return;
        }
        self.go = Go::Fall(0.0);
        if talk > 0 && self.roll() < 0.55 { let s = self.pick(&lines::DROPPED).to_string(); self.speak(s, false, now + 0.8) }
    }

    fn menu(&mut self, ui: &mut egui::Ui, app: &mut App, seat: &Seat, now: f64) {
        widgets::menu_look(ui, 214.0);
        if widgets::item(ui, ic::CHAT_CIRCLE_DOTS, "Contame algo", "", true) {
            let (s, tip) = self.line(app);
            self.speak(s, tip, now);
        }
        if !theme::calm() {
            if widgets::item(ui, ic::YARN, "Jugá un rato", "", true) { let a = self.idea(seat, false, now); self.start(a, now); self.stir = now }
            let nap = self.act == Act::Nap;
            if widgets::item(ui, if nap { ic::SUN_HORIZON } else { ic::MOON_STARS }, if nap { "Despertate" } else { "A dormir" }, "", true) {
                self.start(if nap { Act::Stretch } else { Act::Nap }, now);
                // Que el mismo clic no lo despierte.
                if !nap { self.since += 0.8 }
            }
        }
        ui.separator();
        let mute = app.set.talk == 0;
        if widgets::item(ui, if mute { ic::CHAT_CIRCLE } else { ic::CHAT_CIRCLE_SLASH }, if mute { "Podés comentar" } else { "Sin comentarios" }, "", true) {
            app.set.talk = if mute { 1 } else { 0 };
            app.save_settings();
            self.talk = None;
            if mute { self.speak("Tenía tanto para decir.".into(), false, now) }
        }
        if widgets::item(ui, ic::EYE_SLASH, "Esconder a Cito", "", true) {
            app.set.buddy = false;
            app.save_settings();
            app.say("Cito se fue a pasear. Vuelve desde Ajustes.");
        }
        if widgets::item(ui, ic::GEAR_SIX, "Ajustes", "", true) { app.dialog = Some(super::dialogs::Dialog::Settings) }
    }

    fn bubble(&mut self, u: &egui::Ui, seat: &Seat, head: Pos2, now: f64, calm: bool) {
        let Some(s) = &mut self.talk else { return };
        let age = (now - s.born) as f32;
        if age < 0.0 { return }
        let p = pal();
        let n = if calm { usize::MAX } else { ((age - 0.12) * PACE).max(0.0) as usize };
        let cut = s.text.char_indices().nth(n).map_or(s.text.len(), |c| c.0);
        let mut job = egui::text::LayoutJob::default();
        let look = |color| egui::TextFormat { font_id: theme::body(14.0), color, line_height: Some(19.0), ..Default::default() };
        job.append(&s.text[..cut], 0.0, look(p.ink));
        job.append(&s.text[cut..], 0.0, look(Color32::TRANSPARENT));
        job.wrap.max_width = 224.0f32.min(seat.room.width() - 60.0).max(90.0);
        let g = u.painter().layout_job(job);
        let icon = if s.tip { 23.0 } else { 0.0 };
        let size = g.size() + vec2(28.0 + icon, 20.0);
        let room = seat.room.intersect(u.ctx().content_rect()).shrink(8.0);
        let top = head.y - self.size * 0.36;
        // Arriba de la cabeza; si no entra, al costado donde haya lugar.
        let (r, tail) = if top - 16.0 - size.y > room.top() {
            let x = (head.x - size.x * if head.x > room.center().x { 0.66 } else { 0.34 }).clamp(room.left(), (room.right() - size.x).max(room.left()));
            (Rect::from_min_size(pos2(x, top - 16.0 - size.y), size), pos2(head.x, top - 1.0))
        } else {
            let left = head.x - room.left() > room.right() - head.x;
            let x = if left { head.x - self.size * 0.36 - 16.0 - size.x } else { head.x + self.size * 0.36 + 16.0 };
            let y = (head.y - size.y * 0.6).max(room.top());
            (Rect::from_min_size(pos2(x, y), size), pos2(head.x + self.size * if left { -0.33 } else { 0.33 }, head.y + 2.0))
        };
        let pop = if calm { 1.0 } else { back(part(age, 0.0, 0.26)) * (1.0 - smooth(part(now as f32 - s.end as f32, 0.0, 0.14))) };
        if pop > 0.04 {
            let grow = |q: Pos2| tail + (q - tail) * pop;
            let b = Rect::from_min_max(grow(r.min), grow(r.max));
            let q = u.painter().clone();
            q.add(theme::shadow(18, 5, 0.13 * pop.min(1.0)).as_shape(b, 18));
            let mut pen = Pen::new(&q, 0.62);
            props::bubble(&mut pen, b, tail, p.surface, mix(INK, p.ink, p.t));
            pen.flush(&q);
            let mut q = q;
            q.set_opacity(part(pop, 0.7, 1.0));
            if s.tip { q.text(pos2(b.left() + 23.0, b.top() + 20.0), egui::Align2::CENTER_CENTER, ic::LIGHTBULB, theme::filled(17.0), p.yellow); }
            q.galley(b.min + vec2(14.0 + icon, 10.0), g, p.ink);
        }
        let resp = u.interact(r, Id::unique("cito-globo"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        // Con el puntero encima espera a que termines de leer.
        if resp.hovered() { s.end = s.end.max(now + 1.2) }
        if resp.clicked() { s.end = s.end.min(now) }
        if now > s.end + 0.15 { self.talk = None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_repeats_soon() {
        let mut c = Cito::default();
        let s = Seat { place: Place::Desk, feet: Pos2::ZERO, size: 90.0, walk: None, shelf: None, room: Rect::EVERYTHING };
        let list: Vec<Act> = (0..400).map(|_| c.idea(&s, true, 0.0)).collect();
        for w in list.windows(6) { assert_eq!(w.iter().filter(|a| **a == w[5]).count(), 1, "{w:?}") }
        // Con tiempo salen todas, y en la pila ninguna que necesite piso.
        for (a, _) in PLAYS { assert!(list.contains(&a), "{a:?}") }
        let pile = Seat { place: Place::Pile, ..s };
        for _ in 0..200 { let a = c.idea(&pile, true, 0.0); assert!(!PLAYS[..FLOOR_ONLY].iter().any(|p| p.0 == a), "{a:?}") }
    }
    #[test]
    fn small_copy_of_a_stroke() {
        let long: Vec<[f32; 2]> = (0..500).map(|i| [i as f32 * 3.0, (i as f32 * 0.1).sin() * 40.0]).collect();
        let v = fit(&long);
        assert!(v.len() < 90 && v.iter().all(|p| p.x.abs() < 47.0 && p.y.abs() < 47.0));
        assert_eq!(fit(&[[5.0, 5.0], [5.0, 5.0]]), vec![Vec2::ZERO; 3]);
    }
    #[test]
    fn every_routine_ends() {
        for (a, _) in PLAYS {
            let end = (0..240).map(|i| i as f32 * 0.05).find(|t| { let mut p = Play::new(*t, *t, 3, Some(vec2(0.0, 200.0)), INK, cat::DIP); p.run(a); p.done });
            assert!(end.is_some_and(|t| t > 1.5), "{a:?} {end:?}");
        }
    }
}
