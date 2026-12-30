//! Las escenas: lo que hace Cito mientras la aplicación trabaja. Se come las hojas, las aplasta, las fotografía
//! o se las toma como sopa, y cuando está te lo da en la mano. Las hojas que se ven son las del documento.
mod acts;

use super::cat::{self, FLOOR, Layer, Pose, Spots, TALL};
use super::fx::{self, back, lerp, part, rnd, smooth};
use super::ink::{Frame, INK, Pen};
use super::jobs::color_image;
use super::props;
use super::theme::{self, mix, pal};
use super::widgets::{self, ease};
use crate::app::App;
use crate::core::model::Doc;
use crate::core::render;
use eframe::egui::{self, Color32, Id, Painter, Pos2, Rect, Sense, TextureHandle, TextureId, Vec2, epaint::TextShape, pos2, vec2};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Qué le toca hacer.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// Se come las hojas y devuelve un archivo.
    Eat,
    /// Se sienta encima hasta que baja de peso.
    Press,
    /// Una foto por cada una.
    Shoot,
    /// Dibuja con la cola.
    Trace,
    /// Se toma las letras.
    Slurp,
    /// Reparte las hojas como cartas, en columnas y filas.
    Deal(u8, u8),
    /// Hojea lo que está por mostrar.
    Open,
}
/// Cómo terminó el trabajo.
pub enum End {
    Good { text: String, file: Option<PathBuf> },
    Bad(String),
    /// Lo que se hizo ya está en pantalla: no hace falta avisar.
    Quiet,
}

/// Cómo se ve lo que entrega.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Page,
    /// Una foto adentro de una hoja.
    Bound,
    /// Abanico de hasta tres.
    Photos,
    /// Varias hojas en una.
    Grid(usize, usize),
}
/// El archivo terminado: de la mano de Cito al aviso.
pub struct Gift {
    look: Look,
    art: Vec<(Option<TextureHandle>, Vec2)>,
    tag: String,
    color: Color32,
    from: Option<(Pos2, f32)>,
}
impl Gift {
    const FLY: f32 = 0.5;
    fn size(&self) -> Vec2 {
        match self.look { Look::Page => self.art[0].1, Look::Bound => vec2(104.0, 146.0), Look::Photos => vec2(if self.art.len() > 1 { 150.0 } else { 104.0 }, 128.0), Look::Grid(c, r) => if c > r { vec2(150.0, 106.0) } else { vec2(106.0, 150.0) } }
    }
    /// Lugar que ocupa en el aviso.
    pub fn slot(&self) -> Vec2 { self.size() * (46.0 / self.size().max_elem()) }
    /// `named` le pone la etiqueta con el formato.
    fn draw(&self, p: &Painter, pen: &mut Pen, f: &Frame, named: bool) {
        let tag = if named { self.tag.as_str() } else { "" };
        let tex = |i: usize| self.art[i % self.art.len()].0.as_ref().map(|t| t.id());
        let leaf = |pen: &mut Pen, tex, ruled, tag| props::leaf(pen, p, f, &props::Leaf { size: self.size(), tex, ruled, tag, color: self.color });
        match self.look {
            Look::Page => leaf(pen, tex(0), true, tag),
            Look::Bound => {
                leaf(pen, None, false, "");
                let d = self.art[0].1;
                let d = d * (82.0 / d.x).min(104.0 / d.y);
                acts::picture(p, pen, f, d, tex(0), 0);
                if !tag.is_empty() { leaf_tag(p, pen, f, self.size(), tag, self.color) }
            }
            Look::Photos => {
                let n = self.art.len().min(3);
                for j in (0..n).rev() {
                    let d = self.art[j].1;
                    let (x, a) = if n == 1 { (0.0, 0.0) } else { ([0.0, 34.0, -34.0][j], [0.0, 0.24, -0.24][j]) };
                    acts::snapshot(p, pen, &f.shift(vec2(x, if j == 0 { 0.0 } else { 6.0 })).turn(a), d * (104.0 / d.max_elem()), tex(j), j, if j == 0 { tag } else { "" }, 1.0);
                }
            }
            Look::Grid(c, r) => {
                leaf(pen, None, false, "");
                acts::cells(p, pen, f, self.size(), (c, r), 0..c * r, &|i| (tex(i), self.art[i % self.art.len()].1));
                if !tag.is_empty() { leaf_tag(p, pen, f, self.size(), tag, self.color) }
            }
        }
    }
    /// `t` son los segundos desde que apareció el aviso.
    pub fn paint(&self, p: &Painter, slot: Rect, t: f32) {
        let k = slot.width() / self.size().x;
        let u = if theme::calm() || self.from.is_none() { 1.0 } else { part(t, 0.0, Self::FLY) };
        let (from, big) = self.from.unwrap_or((slot.center(), k));
        let s = smooth(u);
        let land = t - Self::FLY;
        let bump = if land > 0.0 && self.from.is_some() { 1.0 + 0.32 * (-land * 9.0).exp() * (land * 24.0).sin() } else { 1.0 };
        let c = from + (slot.center() - from) * s - vec2(0.0, 70.0 * 4.0 * u * (1.0 - u));
        let k = lerp(big, k, s) * bump;
        let mut pen = Pen::new(p, k.max(0.42));
        // En chico la etiqueta no se lee: queda sólo la esquina de color.
        self.draw(p, &mut pen, &Frame::new(c, k).turn(lerp(acts::SWAY, 0.0, s) - 0.5 * (u * std::f32::consts::PI).sin()), k > 0.55);
        pen.flush(p);
    }
}
fn leaf_tag(p: &Painter, pen: &mut Pen, f: &Frame, size: Vec2, tag: &str, color: Color32) {
    pen.zoomed(f.unit(), |pen| {
        let w = 16.0 + tag.chars().count() as f32 * 13.5;
        let c = vec2(size.x / 2.0 - w / 2.0 + 10.0, size.y / 2.0 - 25.0);
        props::pill(pen, f, c, vec2(w, 30.0), 7.0, color, 3.0);
        props::text(pen, p, f, c, tag, 21.0, Color32::WHITE);
    });
}

/// Alto de Cito y cuántas unidades de escena mide una del cuadro donde está dibujado.
const CAT: f32 = 240.0;
const U: f32 = CAT / TALL;
/// Lo que tarda en abrirse y en cerrarse.
const OPEN: f32 = 0.34;
const SHUT: f32 = 0.42;

pub struct Show {
    id: u64,
    pub kind: Kind,
    text: String,
    /// Con qué sale: PDF, PNG, SVG…
    tag: String,
    /// Si entran imágenes, de qué formato viene cada una.
    was: Option<Vec<String>>,
    total: usize,
    prog: Option<Arc<AtomicU32>>,
    pub lock: bool,
    pub seal: bool,
    /// Cuánto pesaba, y cuánto quedó pesando.
    pub before: u64,
    after: u64,
    /// Las hojas de verdad, a medida que se dibujan.
    art: Vec<Option<TextureHandle>>,
    /// Letras del documento, para la sopa.
    pub words: Arc<Mutex<String>>,
    from: Option<Pos2>,
    /// Segundos reales desde que empezó, y el reloj de la escena.
    wait: f32,
    clock: f32,
    rate: f32,
    hint: bool,
    end: Option<End>,
    /// Cuándo empezó el final y cuándo empezó a cerrarse.
    out: Option<f32>,
    shut: Option<f32>,
    hurry: bool,
    seed: u32,
    /// Para encadenar una pose con otra cuando cambia el guion.
    last: Option<Pose>,
    join: Option<(Pose, f32)>,
    phase: u8,
    /// Dónde quedó parado, de qué alto y con qué en la mano.
    left: Left,
}
#[derive(Clone, Copy)]
struct Left {
    feet: Pos2,
    size: f32,
    hand: (Pos2, f32),
}

/// Dónde se dibuja y en qué momento va.
struct Set<'a> {
    p: &'a Painter,
    /// El medio del piso.
    o: Pos2,
    k: f32,
    /// Reloj de la escena y del final, que es negativo mientras no empieza.
    t: f32,
    z: f32,
    time: f32,
    /// Color de lo que se dibuja suelto sobre el fondo.
    mark: Color32,
    bg: Color32,
}
impl Set<'_> {
    fn at(&self, v: Vec2) -> Pos2 { self.o + v * self.k }
    fn frame(&self, v: Vec2) -> Frame { Frame::new(self.at(v), self.k) }
    fn pen(&self) -> Pen { Pen::new(self.p, self.k) }
    fn cat(&self, at: Vec2, q: &Pose, add: impl FnMut(Layer, &Painter, &mut Pen, &Spots)) -> Spots { cat::paint_with(self.p, self.at(at), CAT * self.k, q, add) }
    /// Onomatopeya, como en las historietas: aparece y se va de golpe. `u` va de 0 a 1.
    fn shout(&self, at: Vec2, t: &str, size: f32, a: f32, u: f32, col: Color32) {
        let k = back(part(u, 0.0, 0.22)) * (1.0 - part(u, 0.84, 1.0).powi(2)) * self.k;
        if u <= 0.0 || u >= 1.0 || k * size < 3.0 { return }
        let g = self.p.layout_no_wrap(t.into(), theme::display(size * k), col);
        let a = a + 0.05 * (1.0 - part(u, 0.0, 0.4)) * (u * 60.0).sin();
        let (h, (s, c)) = (g.size() / 2.0, a.sin_cos());
        let o = self.at(at - vec2(0.0, 16.0 * u)) - vec2(h.x * c - h.y * s, h.x * s + h.y * c);
        for i in 0..12 {
            let d = Vec2::angled(i as f32 * std::f32::consts::TAU / 12.0) * 3.4 * self.k;
            self.p.add(TextShape::new(o + d, g.clone(), INK).with_angle(a).with_override_text_color(INK));
        }
        self.p.add(TextShape::new(o, g, col).with_angle(a).with_override_text_color(col));
    }
    /// Nubecita de polvo contra el piso.
    fn dust(&self, at: Vec2, w: f32, t: f32) {
        if t <= 0.0 || t >= 1.0 { return }
        for i in 0..10u32 {
            let (d, r) = (if i % 2 == 0 { -1.0 } else { 1.0 }, rnd(i, 21));
            let c = at + vec2(d * w * (0.55 + 0.75 * ease(t) * (0.4 + r)), -6.0 - 34.0 * r * t);
            self.p.circle_filled(self.at(c), 13.0 * self.k * (1.0 - t) * (0.6 + 0.8 * r), mix(self.bg, self.mark, 0.24).gamma_multiply(1.0 - t));
        }
    }
}

fn tint(k: Kind) -> Color32 {
    let (l, d) = match k {
        Kind::Eat => (0xFDE3E0, 0x42222D),
        Kind::Press => (0xE4EFD6, 0x1B392F),
        Kind::Shoot => (0xFDEEC2, 0x2C2A55),
        Kind::Trace => (0xEBE3FA, 0x38244F),
        Kind::Slurp | Kind::Open => (0xFBF0DC, 0x3D2B26),
        Kind::Deal(..) => (0xDFE9FB, 0x1D3154),
    };
    let c = |h: u32| Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
    mix(c(l), c(d), pal().t)
}
/// Pavadas para mientras tanto.
fn chatter(k: Kind, photos: bool) -> &'static [&'static str] {
    match k {
        Kind::Eat if photos => &["Las crocantes son las mejores.", "Ésta sabe a vacaciones.", "Mastico y encuaderno."],
        Kind::Eat => &["Ñam.", "Masticando la letra chica…", "Ésta tiene gusto a factura.", "Los márgenes los dejo para el final.", "Ojo con los ganchitos.", "Digiriendo tipografías…"],
        Kind::Press => &["Chau, kilobytes.", "Sentadita terapéutica.", "Un rebote más.", "Esto no duele, creo.", "Aflojá, papel."],
        Kind::Shoot => &["Digan «píxel».", "Nadie cierre los ojos.", "Ésa salió divina.", "Otra, por las dudas."],
        Kind::Trace => &["Una curva por acá…", "Con la cola, sin regla.", "Puro pulso.", "Los nudos van solos."],
        Kind::Slurp => &["Sopa de letras.", "Las eñes son lo más rico.", "Sorbiendo renglones…", "Cuidado, que quema."],
        Kind::Deal(..) => &["Reparto yo.", "Nadie mire las cartas.", "Entran, entran.", "Un poquito más juntas."],
        Kind::Open => &["A ver qué trajiste…", "Pasando las tapas…", "Oliendo papel nuevo."],
    }
}

impl Show {
    pub fn new(kind: Kind, text: impl Into<String>, tag: impl Into<String>, total: usize) -> Self {
        static ID: AtomicU32 = AtomicU32::new(1);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        Self {
            id: id as u64, kind, text: text.into(), tag: tag.into(), was: None, total: total.max(1), prog: None, lock: false, seal: false, before: 0, after: 0, art: vec![], words: Default::default(), from: None,
            wait: 0.0, clock: 0.0, rate: 1.1, hint: false, end: None, out: None, shut: None, hurry: false, seed: id * 7919, last: None, join: None, phase: 0, left: Left { feet: Pos2::ZERO, size: CAT, hand: (Pos2::ZERO, 1.0) },
        }
    }
    /// A qué velocidad va, y si hace falta contar que se puede saltear.
    pub fn pace(mut self, rate: f32, hint: bool) -> Self { (self.rate, self.hint) = (rate, hint); self }
    /// De 0 a 1000, a medida que se avanza.
    pub fn progress(mut self, p: Arc<AtomicU32>) -> Self { self.prog = Some(p); self }
    /// Entran fotos: con sus miniaturas, y de qué formato vienen si cambian.
    pub fn photos(mut self, art: Vec<Option<TextureHandle>>, was: Vec<String>) -> Self {
        (self.art, self.was) = (art, Some(was));
        self
    }
    /// Entran hojas de un documento: las primeras se dibujan aparte y van apareciendo.
    pub fn pages(mut self, jobs: &super::jobs::Jobs, doc: &Doc, pages: &[usize]) -> Self {
        let id = self.id;
        self.art = vec![None; pages.len().min(6)];
        for (j, i) in pages.iter().copied().take(6).enumerate() {
            let doc = doc.clone();
            jobs.run(move || {
                let img = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let (w, h) = doc.pages[i].shown_size();
                    render::full(&doc, i, 420.0 / w.max(h)).ok().map(|i| color_image(&i))
                })).ok().flatten();
                Box::new(move |app: &mut App, ctx: &egui::Context| if let (Some(s), Some(img)) = (app.busy.as_mut().filter(|s| s.id == id), img) {
                    s.art[j] = Some(ctx.load_texture(format!("escena-{j}"), img, egui::TextureOptions::LINEAR));
                })
            });
        }
        self
    }
    pub fn finish(&mut self, e: End) {
        if self.end.is_some() { return }
        if let End::Good { file: Some(f), .. } = &e { self.after = std::fs::metadata(f).map_or(0, |m| m.len()) }
        self.end = Some(e);
    }
    pub fn over(&self) -> bool { self.end.is_some() }
    /// Terminó su número y se está cerrando.
    pub fn closing(&self) -> bool { self.shut.is_some() }
    /// Está ocupando toda la pantalla.
    pub fn covers(&self) -> bool { self.shut.is_none() && self.visible(false) }
    /// Lo que entrega cuando sale bien.
    fn gift(&self, hand: Option<(Pos2, f32)>) -> Gift {
        let look = match self.kind { Kind::Shoot => Look::Photos, Kind::Deal(c, r) => Look::Grid(c as usize, r as usize), _ if self.was.is_some() => Look::Bound, _ => Look::Page };
        let n = match look { Look::Photos => self.total.min(3), Look::Grid(..) => self.total.min(self.art.len().max(1)), _ => 1 };
        // Del texto queda sólo el texto.
        let art = (0..n).map(|i| (self.art.get(i).cloned().flatten().filter(|_| self.kind != Kind::Slurp), self.dims(i))).collect();
        Gift { look, art, tag: self.tag.clone(), color: self.color(), from: hand }
    }
    /// Lo que se abre en un parpadeo no merece una escena, ni un cartel que apenas se llega a ver.
    fn visible(&self, still: bool) -> bool { self.wait > if still || self.kind == Kind::Open { 0.35 } else { 0.0 } }
    fn bad(&self) -> bool { matches!(self.end, Some(End::Bad(_))) }

    /// Teclas mientras actúa: sirven para apurarlo y nada pasa al documento.
    pub fn keys(&mut self, ctx: &egui::Context) {
        if self.shut.is_some() { return }
        ctx.input_mut(|i| {
            if [egui::Key::Escape, egui::Key::Enter, egui::Key::Space].iter().any(|k| i.key_pressed(*k)) && self.wait > 0.3 { self.hurry = true }
            i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) | egui::Event::PasteImage(_)));
        });
    }

    /// Un cuadro: avanza, dibuja y, cuando termina, deja el aviso.
    pub fn run(app: &mut App, ctx: &egui::Context) {
        let Some(mut s) = app.busy.take() else { return };
        let still = theme::calm() || !app.set.scenes;
        let dt = widgets::dt(ctx);
        s.wait += dt;
        ctx.request_repaint();
        if !s.visible(still) || (still && s.end.is_some()) {
            if s.end.is_none() { app.busy = Some(s) } else { s.settle(app, ctx, None) }
            return;
        }
        let view = ctx.content_rect();
        let layer = egui::LayerId::new(egui::Order::Foreground, Id::unique("escena"));
        ctx.move_to_top(layer);
        let u = egui::Ui::new(ctx.clone(), Id::unique("escena-ui"), egui::UiBuilder::new().layer_id(layer).max_rect(view));
        let tap = u.interact(view, Id::unique("escena-tapa"), Sense::click_and_drag());
        if still {
            app.cito.leave();
            s.still(&u, view);
            app.busy = Some(s);
            return;
        }
        if s.from.is_none() { s.from = Some(ctx.input(|i| i.pointer.latest_pos()).filter(|m| view.contains(*m)).unwrap_or(view.center())) }
        if tap.clicked() && s.wait > 0.3 { s.hurry = true }
        s.advance(dt * s.rate * if s.hurry { 2.4 } else { 1.0 });
        // Mientras actúa no está en su lugar. Cuando se cierra el telón vuelve solo.
        if s.shut.is_none() { app.cito.leave() }
        let stays = app.set.buddy || app.screen == crate::app::Screen::Home;
        let chat = app.set.talk > 0;
        s.paint(u.painter(), view, ctx.input(|i| i.time) as f32, stays, chat);
        match s.shut {
            None => app.busy = Some(s),
            Some(t0) => {
                // Al empezar a cerrarse deja el aviso y vuelve a su lugar de un salto.
                if !std::mem::replace(&mut s.hurry, true) || s.phase != 9 {
                    s.phase = 9;
                    let glum = s.bad();
                    s.settle(app, ctx, Some(s.left.hand));
                    if stays { app.cito.arrive(s.left.feet, s.left.size, s.last, glum, ctx.input(|i| i.time)) } else { app.cito.leave() }
                }
                if s.clock - t0 < SHUT { app.busy = Some(s) }
            }
        }
    }

    /// Lo que queda cuando termina: el aviso, o la ventana que siga.
    fn settle(&mut self, app: &mut App, ctx: &egui::Context, hand: Option<(Pos2, f32)>) {
        match self.end.take() {
            Some(End::Good { text, file }) => {
                if hand.is_none() { app.celebrate(ctx) }
                app.toast(text, true, file, Some(self.gift(hand)));
            }
            Some(End::Bad(e)) => {
                if hand.is_none() { app.cito.react(super::cito::Act::Oops) }
                app.toast(e, false, None, None);
            }
            _ => {}
        }
        // Queda marcado como terminado mientras se cierra.
        self.end = Some(End::Quiet);
    }

    /// Corre el reloj y pasa de una parte a la otra.
    pub fn advance(&mut self, dt: f32) {
        self.clock += dt;
        let t = self.clock;
        if self.out.is_none() && self.end.is_some() {
            let go = if self.bad() { t > 0.75 } else { t > if self.hurry { 0.5 } else { self.intro() } && (self.hurry || self.on_beat(dt)) };
            if go { self.out = Some(t) }
        }
        if let (Some(o), None) = (self.out, self.shut) {
            if t - o > self.finale() || (self.hurry && !self.bad()) || (self.hurry && t - o > 0.9) { self.shut = Some(t) }
        }
    }

    pub fn paint(&mut self, p: &Painter, view: Rect, time: f32, stays: bool, chat: bool) {
        let k = scale(view);
        let t = self.clock;
        let bg = tint(self.kind);
        let bg = if self.bad() { mix(bg, mix(Color32::from_rgb(233, 232, 238), Color32::from_rgb(38, 38, 46), pal().t), self.out.map_or(0.0, |o| smooth(part(t - o, 0.0, 0.4)))) } else { bg };
        let o = pos2(view.center().x, view.center().y + 92.0 * k);
        // El iris se abre desde donde hiciste clic y se cierra sobre él.
        let far = |c: Pos2| [view.left_top(), view.right_top(), view.left_bottom(), view.right_bottom()].iter().map(|q| (*q - c).length()).fold(0.0, f32::max) + 8.0;
        let from = self.from.unwrap_or(o - vec2(0.0, 110.0 * k));
        let (c, r) = match self.shut {
            Some(s) => { let c = self.left.feet - vec2(0.0, self.left.size * 0.45); (c, far(c) * (1.0 - smooth(part(t - s, 0.0, SHUT))).powf(1.3)) }
            None => { let u = part(t, 0.0, OPEN); (from, far(from) * u * u * (3.0 - 2.0 * u)) }
        };
        if r > 1.0 {
            p.circle_filled(c, r, bg);
            p.circle_stroke(c, r, egui::Stroke::new(4.0 * k.max(0.7), INK));
        }
        if let Some(s) = self.shut {
            // Si no tiene adónde volver se va con el círculo.
            let left = 1.0 - smooth(part(t - s, 0.0, SHUT));
            if !stays && left > 0.02 { cat::paint(p, self.left.feet - vec2(0.0, 0.45 * self.left.size * (1.0 - left)), self.left.size * left, &Pose { time, joy: 1.0, ..self.last.unwrap_or_default() }); }
            return;
        }
        // Entra cuando el telón ya tapó casi todo.
        if t < 0.17 { return }
        let s = Set { p, o, k, t, z: self.out.map_or(-1.0, |o| t - o), time, mark: pal().ink, bg };
        self.backdrop(&s, view);
        // La pila es alta: esa escena se mira desde más lejos.
        let mut z = Set { k: k * if self.kind == Kind::Press && !(self.bad() && s.z >= 0.0) { 0.8 } else { 1.0 }, ..s };
        let (at, hand) = if self.bad() && s.z >= 0.0 { self.choke(&mut z) } else {
            match self.kind {
                Kind::Eat => self.eat(&mut z),
                Kind::Press => self.press(&mut z),
                Kind::Shoot => self.shoot(&mut z),
                Kind::Trace => self.trace(&mut z),
                Kind::Slurp => self.slurp(&mut z),
                Kind::Deal(c, r) => self.deal(&mut z, c as usize, r as usize),
                Kind::Open => self.open(&mut z),
            }
        };
        self.left = Left { feet: z.at(at), size: CAT * z.k, hand: (hand, 0.92 * z.k) };
        self.caption(&s, view, chat);
    }

    /// Encadena lo que venía haciendo con lo que hace ahora, sin saltos.
    fn blend(&mut self, phase: u8, t: f32, q: Pose) -> Pose {
        if phase != self.phase {
            self.join = self.last.map(|a| (a, t));
            self.phase = phase;
        }
        let out = match &self.join { Some((a, t0)) if t - t0 < 0.14 && t >= *t0 => Pose::mix(a, &q, smooth((t - t0) / 0.14)), _ => q };
        self.last = Some(out);
        out
    }

    /// Foco de luz, papelitos en el aire y la sombra del piso.
    fn backdrop(&self, s: &Set, view: Rect) {
        let a = smooth(part(s.t, 0.16, 0.42));
        // De noche se aclara sin perder el color.
        let glow = if pal().t > 0.5 { let c = |v: u8| (v as f32 * 1.3 + 7.0).min(255.0) as u8; Color32::from_rgb(c(s.bg.r()), c(s.bg.g()), c(s.bg.b())) } else { mix(s.bg, Color32::WHITE, 0.5) };
        let r = 262.0 * s.k * (0.9 + 0.1 * a) * (1.0 + 0.012 * (s.time * 1.3).sin());
        s.p.circle_filled(s.at(vec2(0.0, -118.0)), r * lerp(0.6, 1.0, back(part(s.t, 0.16, 0.5))), mix(s.bg, glow, a));
        let col = mix(s.bg, s.mark, 0.16).gamma_multiply(a);
        for i in 0..16u32 {
            let (x, y, v) = (rnd(i, 101), rnd(i, 102), rnd(i, 103));
            let u = (y + s.time * (0.012 + 0.02 * v)).fract();
            let c = pos2(lerp(view.left(), view.right(), x) + (s.time * 0.5 + i as f32).sin() * 9.0 * s.k, lerp(view.bottom() + 20.0, view.top() - 20.0, u));
            let r = (3.0 + 5.0 * v) * s.k;
            match i % 3 {
                0 => { s.p.circle_filled(c, r * 0.6, col); }
                1 => fx::star(s.p, c, r * 1.5, s.time * 0.3 + i as f32, col),
                _ => { s.p.circle_stroke(c, r * 0.8, egui::Stroke::new(1.6 * s.k, col)); }
            }
        }
    }

    fn caption(&self, s: &Set, view: Rect, chat: bool) {
        let a = smooth(part(s.t, 0.2, 0.45));
        if a <= 0.0 { return }
        let p = pal();
        let sub = mix(s.bg, p.ink, 0.72);
        let from = if self.bad() { 1.0 } else { self.lead() + 0.2 };
        let done = s.z > from;
        let wide = (view.width() - 48.0).min(560.0 * s.k.max(0.8));
        let (title, line, at) = match (&self.end, done) {
            (Some(End::Good { text, file }), true) => (text.clone(), file.as_ref().and_then(|f| f.file_name()).map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(), s.z - from),
            (Some(End::Bad(e)), true) => ("Se me atragantó".into(), e.clone(), s.z - from),
            (Some(End::Quiet), true) if self.kind != Kind::Open => ("¡Listo!".into(), String::new(), s.z - from),
            _ => {
                let list = chatter(self.kind, self.was.is_some());
                let n = (s.t / 1.7) as usize;
                let first = rnd(self.seed, 5);
                let line = if chat { list[((first * list.len() as f32) as usize + n) % list.len()].to_string() } else { String::new() };
                (self.text.clone(), line, (s.t - n as f32 * 1.7) * if n == 0 { 1.0 } else { 1.4 })
            }
        };
        let size = (27.0 * s.k).max(19.0);
        let col = p.ink.gamma_multiply(a);
        let mut y = s.at(vec2(0.0, 44.0)).y;
        let high = s.p.layout(title.clone(), theme::display(size), col, wide).size().y;
        // Cuando está listo el título pega un saltito, sin mover lo de abajo.
        let g = s.p.layout(title, theme::display(size * if done { 0.8 + 0.2 * back(part(at, 0.0, 0.3)) } else { 1.0 }), col, wide);
        s.p.galley(pos2(view.center().x - g.size().x / 2.0, y + (high - g.size().y) / 2.0 + 14.0 * (1.0 - a)), g, col);
        y += high + 5.0 * s.k;
        if !line.is_empty() {
            let u = smooth(part(at, 0.0, 0.24));
            let mut job = egui::text::LayoutJob::simple(line, theme::body((16.0 * s.k).max(14.0)), sub, wide);
            job.halign = egui::Align::Center;
            let g = s.p.layout_job(job);
            s.p.galley(pos2(view.center().x, y + 9.0 * (1.0 - u)), g.clone(), sub.gamma_multiply(a * u));
            if done { return }
            y += g.size().y;
        }
        if let (Some(v), false) = (&self.prog, done) {
            let bar = Rect::from_center_size(pos2(view.center().x, y + 18.0 * s.k), vec2((230.0 * s.k).max(150.0), 7.0));
            let v = v.load(Ordering::Relaxed) as f32 / 1000.0;
            let v = widgets::spring(s.p.ctx(), Id::unique(("escena-avance", self.id)), v, 11.0, 0.0);
            s.p.rect_filled(bar, 4, mix(s.bg, p.ink, 0.13 * a));
            s.p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * v.clamp(0.0, 1.0), bar.height())), 4, p.red.gamma_multiply(a));
        }
        let tip = part(s.t, 1.0, 1.4) * (1.0 - part(s.z, 0.0, 0.2));
        if self.hint && tip > 0.0 { s.p.text(pos2(view.center().x, view.bottom() - 26.0), egui::Align2::CENTER_CENTER, "Clic para saltear", theme::body(13.0), sub.gamma_multiply(0.8 * tip)); }
    }

    /// Con «menos movimiento»: una tarjeta quieta con lo que está haciendo.
    fn still(&self, u: &egui::Ui, view: Rect) {
        let (c, p) = (pal(), u.painter());
        p.rect_filled(view, 0, c.desk.gamma_multiply(0.82));
        let r = Rect::from_center_size(view.center(), vec2(320.0, 268.0));
        p.add(theme::shadow(40, 16, 0.2).as_shape(r, 24));
        p.rect_filled(r, 24, c.surface);
        cat::paint(p, pos2(r.center().x - 4.0, r.top() + 172.0), 128.0, &Pose { arms: cat::hold(), wag: 0.0, ..Pose::default() });
        p.text(pos2(r.center().x, r.bottom() - 54.0), egui::Align2::CENTER_CENTER, &self.text, theme::strong(15.0), c.ink);
        if let Some(v) = &self.prog {
            let bar = Rect::from_center_size(pos2(r.center().x, r.bottom() - 28.0), vec2(220.0, 6.0));
            p.rect_filled(bar, 3, c.line);
            p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * v.load(Ordering::Relaxed) as f32 / 1000.0, 6.0)), 3, c.red);
        }
    }
    fn tex(&self, i: usize) -> Option<(TextureId, Vec2)> {
        let n = self.art.len();
        if n == 0 { return None }
        self.art[i % n].as_ref().map(|t| (t.id(), t.resolution_vec2()))
    }
}

/// La escena entera entra en un cuadro de 760×560.
pub fn scale(view: Rect) -> f32 { (view.width() / 760.0).min(view.height() / 560.0).clamp(0.5, 1.25) }

/// Para probar las escenas fuera de la aplicación: la deja como estaría en ese momento, con el trabajo terminado en `end`.
pub fn seek(s: &mut Show, to: f32, end: f32, how: impl FnOnce() -> End, after: u64) {
    let mut how = Some(how);
    while s.clock < to {
        if s.clock >= end { if let Some(h) = how.take() { s.finish(h()); s.after = after } }
        s.advance(1.0 / 60.0);
    }
}
pub fn dress(s: &mut Show, art: Vec<Option<TextureHandle>>, before: u64, seed: u32) { (s.art, s.before, s.seed) = (art, before, seed) }
