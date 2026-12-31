//! El lienzo: cámara, hojas animadas y pintura. Elegir y mover capas está en `pick`; escribir, en `typing`; la barra del costado, en `bar`; lo que se busca, en `marks`.
mod bar;
mod marks;
mod pick;
mod typing;

use super::blend;
use super::draw::{Art, Brush, Tf, contrast, crisp, hull, ink, mesh, middle, turn, unite};
use super::fx::{self, back, lerp};
use super::ink::{Frame, Pen};
use super::jobs::{Got, Key, Renderer, Want};
use super::props;
use super::theme::{self, Fonts, mix, pal};
use super::widgets::{dt, ease, rgb, step};
use crate::core::Res;
use crate::core::content::PageContent;
use crate::core::model::*;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use pick::{Act, Item, Rail};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

pub use crate::core::lines::obj_rect;
pub use pick::{Sel, Side};
pub use typing::Typing;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    /// Sólo mirar: nada se puede tocar.
    Read,
    Edit,
    Organize,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Select,
    Hand,
    Text,
    Pen,
    Marker,
    Eraser,
    Shape(ShapeKind),
    Redact,
    Crop,
    /// Hay algo pegado al puntero, esperando que se elija dónde va.
    Stamp,
}

enum Drag {
    Pan,
    /// Mover, agrandar o girar lo elegido.
    Shift { act: Act, from: Vec2, frame: ([f32; 4], f32), items: Vec<Item>, rails: [Vec<Rail>; 2] },
    /// Elegir con un recuadro. Lo que ya estaba elegido se conserva.
    Marquee { from: Vec2, to: Vec2, keep: Vec<Sel> },
    Draw { page: u64, pts: Vec<[f32; 2]> },
    Erase { page: u64, last: Vec2 },
    /// Marcar el recorte, correrlo o tirar de un borde.
    Crop { page: u64, act: Option<Act>, from: Vec2, was: [f32; 4], rails: [Vec<Rail>; 2] },
    Pages { grab: Vec2, at: usize },
}

/// Estado animado de una hoja.
#[derive(Clone, Copy)]
struct View {
    x: (f32, f32),
    y: (f32, f32),
    k: (f32, f32),
    ang: (f32, f32),
    a: (f32, f32),
    /// Cuánto se ve el contenido original.
    base: (f32, f32),
    /// Se hamaca al arrastrarla.
    lean: (f32, f32),
}

struct Tex {
    key: Key,
    now: TextureHandle,
    old: Option<TextureHandle>,
    born: f64,
    seen: u64,
    tone: Arc<[Color32]>,
}
/// Los colores de una hoja a grandes rasgos: alcanza para elegir una letra que se lea.
const TONE: [usize; 2] = [24, 32];
fn tone(img: &egui::ColorImage) -> Arc<[Color32]> {
    let ([w, h], [tw, th]) = (img.resolution(), TONE);
    (0..tw * th).map(|i| {
        let mut sum = [0u32; 4];
        for k in 0..9 {
            let at = |cell: usize, part: usize, cells: usize, len: usize| (((cell * 3 + part) * 2 + 1) * len / (cells * 6)).min(len - 1);
            let c = img.pixels()[at(i / tw, k / 3, th, h) * w + at(i % tw, k % 3, tw, w)].to_array();
            sum.iter_mut().zip(c).for_each(|(s, v)| *s += v as u32);
        }
        let [r, g, b, a] = sum.map(|v| (v / 9) as u8);
        Color32::from_rgba_premultiplied(r, g, b, a)
    }).collect()
}

/// Hoja borrada que se despide.
struct Ghost {
    page: Page,
    n: usize,
    tf: Tf,
    born: f64,
}

/// Capa que entra o que se desliza desde otro lugar.
struct Motion {
    born: f64,
    from: Option<([f32; 4], f32)>,
}
/// Capa que se va.
struct Gone {
    page: u64,
    /// Un objeto original se funde con la hoja: de él sólo queda el polvo.
    el: Option<Element>,
    rect: [f32; 4],
    angle: f32,
    born: f64,
    dust: bool,
}
impl Gone {
    fn new(page: u64, el: Element, born: f64, dust: bool) -> Self { Self { page, rect: el.rect, angle: el.angle, el: Some(el), born, dust } }
}

/// Un cambio que se mira antes de elegirlo.
pub enum Trial {
    Blend(Blend),
    Font(String),
}

/// Objetos originales que se dibujan sueltos sobre la hoja sin ellos.
struct Lift {
    page: u64,
    hash: u64,
    /// La hoja con esos objetos escondidos.
    hole: Box<Page>,
    pieces: Vec<Element>,
    show: bool,
}
/// Marca las texturas de hojas con objetos levantados.
const HOLE: u64 = 1 << 63;

pub struct ToolStyle {
    pub color: Rgb,
    pub width: f32,
    pub marker: Rgb,
    pub fill: Option<Rgb>,
    pub eraser: f32,
    pub text: TextStyle,
}

pub struct Canvas {
    pub mode: Mode,
    /// Al leer: la hoja entera o al ancho. Sin elegir, las acostadas van enteras.
    pub whole: Option<bool>,
    /// Tono del papel al leer.
    pub paper: u8,
    pub tool: Tool,
    pub style: ToolStyle,
    pub stamp: Option<Element>,
    /// Hoja donde está lo elegido.
    pub on: u64,
    pub sel: Vec<Sel>,
    /// Carpeta en la que se entró con doble clic: ahí se elige capa por capa.
    pub enter: u64,
    pub picked: BTreeSet<u64>,
    pub typing: Option<Typing>,
    pub crop: Option<(u64, [f32; 4])>,
    /// El recorte vale para todas las hojas.
    pub crop_all: bool,
    /// El recorte como se está viendo, y cuánto se oscurece lo demás.
    cut: Option<(u64, [f32; 4], f32)>,
    pub current: usize,
    pub contents: HashMap<(u32, usize), Res<Arc<PageContent>>>,
    pub zoom: f32,
    pub zoom_to: f32,
    /// Capa señalada desde el panel.
    pub point: Option<(u64, Sel)>,
    /// Lo que se está probando en una capa desde una lista, sin aplicarlo.
    pub trial: Option<(u64, Trial)>,
    /// Capa de más que se está probando arriba de una hoja.
    pub extra: Option<(u64, Element)>,
    /// Dónde ataja Cito lo que se borra, y el tamaño del bollo cuando llega.
    pub catch: Option<(Pos2, f32)>,
    /// Hoja que todavía viene volando, y cuánto se la ve acá.
    pub veil: Option<(u64, f32)>,
    pub resp: Option<egui::Response>,
    pub art: Art,
    pos: Vec2,
    to: Vec2,
    views: HashMap<u64, View>,
    tex: HashMap<u64, Tex>,
    holes: Vec<(u64, u32, TextureHandle)>,
    /// Hojas levantadas que no se pudieron dibujar: no se insiste.
    bad: HashSet<u64>,
    lift: Option<Lift>,
    errors: HashMap<u64, String>,
    ghosts: Vec<Ghost>,
    drag: Option<Drag>,
    anchor: Option<u64>,
    rect: Rect,
    /// La parte del lienzo que no tapan las barras.
    view: Rect,
    fit: bool,
    /// Qué hoja se ajustó a la ventana, y con qué tamaño.
    shape: Option<(u64, (f32, f32))>,
    /// El zoom sigue al tamaño de la ventana hasta que alguien lo cambia a mano.
    auto: bool,
    typing_focus: bool,
    clock: f64,
    /// Cuándo cambió la vista: las hojas salen de a una.
    wave: f64,
    last: Option<Arc<Doc>>,
    known: HashSet<u64>,
    seen: HashMap<u64, (u64, Element, bool)>,
    motions: HashMap<u64, Motion>,
    gone: Vec<Gone>,
    guides: Vec<(Vec2, Vec2)>,
    /// Medida que acompaña al puntero.
    hint: Option<String>,
    /// Lo que está bajo el puntero, y desde cuándo.
    hover: Option<(u64, Sel, f64)>,
    halo: Option<(u64, [f32; 4], f32, f32)>,
    pop: (u64, f64),
    /// Trazo al que se le suman los siguientes.
    ink: Option<(u64, u64)>,
    bar: bar::Bar,
    /// Lo que se está buscando.
    pub found: marks::Found,
}

pub const GAP: f32 = 30.0;
const CELL: Vec2 = vec2(196.0, 262.0);

impl Default for Canvas {
    fn default() -> Self {
        Self {
            mode: Mode::Edit,
            whole: None,
            paper: 0,
            tool: Tool::Select,
            style: ToolStyle { color: [220, 45, 32], width: 2.5, marker: [255, 214, 64], fill: None, eraser: 14.0, text: TextStyle::default() },
            stamp: None, on: 0, sel: vec![], enter: 0, picked: BTreeSet::new(), typing: None, crop: None, crop_all: false, cut: None, current: 0, contents: HashMap::new(),
            zoom: 1.0, zoom_to: 1.0, point: None, trial: None, extra: None, catch: None, veil: None, resp: None, art: Art::default(), pos: Vec2::ZERO, to: Vec2::ZERO, views: HashMap::new(),
            tex: HashMap::new(), holes: vec![], bad: HashSet::new(), lift: None, errors: HashMap::new(), ghosts: vec![], drag: None, anchor: None, rect: Rect::NOTHING,
            view: Rect::NOTHING, fit: true, shape: None, auto: true, typing_focus: false, clock: 0.0, wave: -9.0, last: None, known: HashSet::new(), seen: HashMap::new(),
            motions: HashMap::new(), gone: vec![], guides: vec![], hint: None, hover: None, halo: None, pop: (0, 0.0), ink: None, bar: Default::default(), found: Default::default(),
        }
    }
}

/// Huella de lo que se ve del contenido original: mientras no cambie, la textura sirve.
fn page_hash(p: &Page, doc: &Doc) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    match p.kind {
        PageKind::Blank => 0u8.hash(&mut h),
        PageKind::Image { asset, fit, margin } => (1u8, asset, fit as u8, margin.to_bits()).hash(&mut h),
        PageKind::Pdf { src, index } => {
            (2u8, src, index).hash(&mut h);
            doc.native.iter().filter(|n| n.src == src && n.on != n.initial).for_each(|n| n.id.hash(&mut h));
        }
    }
    [p.size.0, p.size.1, p.xf.s, p.xf.dx, p.xf.dy].map(f32::to_bits).hash(&mut h);
    let mut paper = false;
    for e in p.edits.iter().filter(|e| !e.is_noop()) {
        (e.obj, e.gone()).hash(&mut h);
        if e.gone() { continue }
        [e.d.0, e.d.1, e.s.0, e.s.1, e.angle, e.opacity].map(f32::to_bits).hash(&mut h);
        (e.color, &e.text, e.blend).hash(&mut h);
        paper |= e.blend != Blend::Normal;
    }
    if paper { (p.bg, p.below() == 0).hash(&mut h) }
    h.finish()
}

impl Canvas {
    pub fn contents_of(&self, p: &Page) -> Option<&Arc<PageContent>> {
        let PageKind::Pdf { src, index } = p.kind else { return None };
        self.contents.get(&(src, index))?.as_ref().ok()
    }
    pub fn busy(&self) -> bool {
        self.drag.is_some() || self.typing.is_some()
    }
    /// Hay algo agarrado con el mouse.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    /// El trazo de lápiz que se está haciendo.
    pub fn drawn(&self) -> Option<&[[f32; 2]]> {
        match &self.drag { Some(Drag::Draw { pts, .. }) if self.tool == Tool::Pen => Some(pts), _ => None }
    }
    pub fn set_mode(&mut self, m: Mode, doc: &Doc) {
        if self.mode == m { return }
        self.mode = m;
        self.clear();
        self.typing = None;
        self.crop = None;
        self.tool = Tool::Select;
        self.picked.clear();
        self.wave = self.clock;
        self.fit();
        self.zoom_to = self.best(doc);
        self.focus(doc, self.current);
    }

    /// Lleva la cámara a una página.
    pub fn focus(&mut self, doc: &Doc, i: usize) {
        self.current = i.min(doc.pages.len().saturating_sub(1));
        let t = self.targets(doc, None);
        let Some((c, k)) = t.get(self.current) else { return };
        let h = doc.pages[self.current].shown_size().1 * k;
        let view = self.view.height() / self.zoom_to;
        self.to = vec2(if self.mode != Mode::Organize { c.x } else { 0.0 }, if h > view - 40.0 { c.y - h / 2.0 + view / 2.0 - 24.0 / self.zoom_to } else { c.y });
    }
    pub fn fit(&mut self) {
        (self.fit, self.auto) = (true, true);
    }
    /// Zoom con el que se trabaja cómodo en esta ventana.
    fn best(&self, doc: &Doc) -> f32 {
        let v = self.view.size();
        let Some(p) = doc.pages.get(self.current.min(doc.pages.len().saturating_sub(1))) else { return 1.0 };
        let (w, h) = p.shown_size();
        match self.mode {
            // Al ancho, pero sin que las letras queden enormes.
            Mode::Read => {
                let wide = ((v.x - 40.0) / w).min(1.6);
                if self.is_whole(p) { wide.min((v.y - 40.0) / h).clamp(0.1, 6.0) } else { wide.clamp(0.1, 6.0) }
            }
            Mode::Edit => ((v.x - 40.0) / w).min(((v.y - 56.0) / h).max(1.5)).clamp(0.1, 6.0),
            // Con pocas hojas, miniaturas más grandes; en una ventana angosta entran siempre dos por fila.
            Mode::Organize => [1.7, 1.5, 1.3, 1.15].into_iter().find(|z| {
                let cols = ((v.x / z - 24.0) / CELL.x).floor();
                cols >= 1.0 && (doc.pages.len() as f32 / cols).ceil() * CELL.y * z <= v.y - 90.0
            }).unwrap_or(1.0).min((v.x - 12.0) / (2.0 * CELL.x + 24.0)),
        }
    }

    pub fn is_whole(&self, p: &Page) -> bool {
        let (w, h) = p.shown_size();
        self.whole.unwrap_or(w > h)
    }

    /// Centro y escala que le tocan a cada página. Con `hold`, las que se arrastran dejan lugar en `at`.
    fn targets(&self, doc: &Doc, hold: Option<(&BTreeSet<u64>, usize)>) -> Vec<(Vec2, f32)> {
        let mut out = vec![(Vec2::ZERO, 1.0); doc.pages.len()];
        match self.mode {
            Mode::Read | Mode::Edit => {
                let mut y = 0.0;
                for (i, p) in doc.pages.iter().enumerate() {
                    let h = p.shown_size().1;
                    out[i] = (vec2(0.0, y + h / 2.0), 1.0);
                    y += h + GAP;
                }
            }
            Mode::Organize => {
                let cols = self.cols();
                for (slot, i) in order(doc, hold).into_iter().enumerate() {
                    let (w, h) = doc.pages[i].shown_size();
                    let k = ((CELL.x - 34.0) / w).min((CELL.y - 60.0) / h);
                    let c = vec2(((slot % cols) as f32 - (cols - 1) as f32 / 2.0) * CELL.x, (slot / cols) as f32 * CELL.y + CELL.y / 2.0);
                    out[i] = (c, k);
                }
            }
        }
        out
    }
    fn cols(&self) -> usize {
        ((self.view.width() / self.zoom_to - 24.0) / CELL.x + 0.01).floor().max(1.0) as usize
    }

    pub fn receive(&mut self, ctx: &egui::Context, r: &Renderer) {
        let now = ctx.input(|i| i.time);
        for g in r.got() {
            match g {
                Got::Page(k, Ok(img)) if k.page & HOLE != 0 => {
                    let t = ctx.load_texture("hueco", img, TextureOptions::LINEAR);
                    self.holes.retain(|h| h.0 != k.hash);
                    if self.holes.len() > 3 { self.holes.drain(..1); }
                    self.holes.push((k.hash, k.scale, t));
                }
                Got::Page(k, Ok(img)) => {
                    let (page, tone) = (k.page, tone(&img));
                    self.errors.remove(&page);
                    let t = ctx.load_texture(format!("p{page}"), img, TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR });
                    // Si lo levantado ya se veía en su lugar, no hay nada que fundir.
                    let ready = self.lift.as_ref().is_some_and(|l| l.page == page && l.show);
                    let old = self.tex.remove(&page).map(|o| (o.key.hash == k.hash || ready, o.now));
                    let (old, born) = match old { None => (None, now), Some((true, _)) => (None, -1.0), Some((false, t)) => (Some(t), now) };
                    self.tex.insert(page, Tex { key: k, now: t, old, born, seen: ctx.cumulative_pass_nr(), tone });
                }
                Got::Page(k, Err(e)) => { if k.page & HOLE == 0 { self.errors.insert(k.page, e); } else { self.bad.insert(k.hash); } }
                Got::Tile { hash, scale, img } => self.art.receive(ctx, hash, scale, img),
                Got::Content(s, i, r) => { self.contents.insert((s, i), r); }
                // Una hoja que no se deja leer no tiene nada para encontrar.
                Got::Words(s, i, r) => self.learn(s, i, r.unwrap_or_default()),
            }
        }
    }

    /// Dibuja todo y atiende al puntero. `view` es la parte libre de barras. Devuelve si el documento cambió.
    pub fn show(&mut self, ui: &mut Ui, view: Rect, doc: &mut Doc, snap: &Arc<Doc>, r: &Renderer, fonts: &mut Fonts) -> bool {
        let rect = ui.available_rect_before_wrap();
        let was = self.view;
        let chosen = if was != view { self.chosen(doc) } else { None };
        (self.rect, self.view) = (rect, view);
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.clock = now;
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(rect));
        ui.set_clip_rect(rect);

        self.picked.retain(|id| doc.pages.iter().any(|p| p.id == *id));
        self.keep_valid(doc);
        // Si la hoja cambió de forma (se recortó, se giró o se deshizo), se vuelve a acomodar.
        let shape = doc.pages.get(self.current).map(|p| (p.id, p.shown_size()));
        self.fit |= self.auto && self.mode != Mode::Organize && self.shape.zip(shape).is_some_and(|(a, b)| a.0 == b.0 && a.1 != b.1);
        self.shape = shape;
        if !doc.pages.is_empty() && (self.fit || was != view) {
            let top = self.to.y - was.height() / 2.0 / self.zoom_to;
            if self.fit || self.auto { self.zoom_to = self.best(doc) }
            if std::mem::take(&mut self.fit) {
                self.focus(doc, self.current);
                if self.views.is_empty() { (self.zoom, self.pos) = (self.zoom_to * 0.94, self.to + vec2(0.0, -40.0)) }
            } else if was.is_positive() {
                // Cambió el lugar libre: lo de arriba se queda arriba, nada pega un salto y lo elegido no se tapa, ni con la barrita de las hojas.
                self.pos += (view.center() - was.center()) / self.zoom;
                self.to.y = top + view.height() / 2.0 / self.zoom_to;
                if let (Some(a), Some(b)) = (chosen, self.chosen(doc)) && a.intersects(was) {
                    self.to.y += (b.bottom() + 66.0 - view.bottom()).min(b.top() - 16.0 - view.top()).max(0.0) / self.zoom_to;
                }
            }
        }
        self.camera(ui, &resp, doc);

        // Hojas que ya no están: se despiden desde donde se las veía.
        let gone: Vec<u64> = self.views.keys().copied().filter(|id| !doc.pages.iter().any(|p| p.id == *id)).collect();
        for id in gone {
            let v = self.views.remove(&id).unwrap();
            let Some((n, page)) = self.last.as_ref().and_then(|d| d.pages.iter().position(|p| p.id == id).map(|n| (n, d.pages[n].clone()))) else { continue };
            let tf = self.tf_of(&v, page.size);
            let wait = self.ghosts.iter().filter(|g| now - g.born < 0.05).count().min(8) as f64 * 0.04;
            if self.rect.expand(200.0).contains(tf.c) && !theme::calm() { self.ghosts.push(Ghost { page, n: n + 1, tf, born: now + wait }) }
        }

        // Una copia se despega de la hoja de la que salió.
        let twins: HashMap<u64, u64> = if self.views.is_empty() || theme::calm() { HashMap::new() } else {
            doc.pages.iter().filter(|p| !self.views.contains_key(&p.id) && (p.kind != PageKind::Blank || !p.elements.is_empty())).filter_map(|p| {
                let h = page_hash(p, doc);
                doc.pages.iter().find(|o| self.views.contains_key(&o.id) && o.elements.len() == p.elements.len() && page_hash(o, doc) == h).map(|o| (p.id, o.id))
            }).collect()
        };
        // Resortes de cada hoja.
        let hold = match &self.drag { Some(Drag::Pages { at, .. }) => Some((&self.picked, *at)), _ => None };
        let targets = self.targets(doc, hold);
        let d = dt(&ctx);
        let mut moving = self.zoom != self.zoom_to || self.pos != self.to;
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let mut stack = 0.0;
        for (i, p) in doc.pages.iter().enumerate() {
            let (mut c, mut k) = targets[i];
            let (mut speed, mut lean) = (13.0, 0.0);
            let fresh = !self.views.contains_key(&p.id);
            let from = twins.get(&p.id).and_then(|o| {
                // Ya se sabe cómo se ve: no hace falta esperar a que se dibuje de nuevo.
                if let Some(t) = self.tex.get(o) {
                    let t = Tex { key: Key { page: p.id, ..t.key.clone() }, now: t.now.clone(), old: None, born: -1.0, seen: t.seen, tone: t.tone.clone() };
                    self.tex.insert(p.id, t);
                }
                self.views.get(o).map(|o| View { k: (o.k.0 * 1.04, 0.0), lean: (0.05, 0.0), ..*o })
            });
            let v = self.views.entry(p.id).or_insert(from.unwrap_or(View {
                x: (c.x, 0.0), y: (c.y + 30.0, 0.0), k: (k * 0.86, 0.0), ang: (p.turns as f32, 0.0), a: (0.0, 0.0), base: (!p.base.hidden as u8 as f32, 0.0), lean: (0.0, 0.0),
            }));
            if let (Some(Drag::Pages { grab, .. }), Some(m), true) = (&self.drag, pointer, self.picked.contains(&p.id)) {
                c = (m - view.center()) / self.zoom + self.pos - *grab + Vec2::splat(stack * 9.0);
                k *= 1.06;
                lean = (v.x.1 * 0.00028).clamp(-0.2, 0.2) + stack * 0.025;
                stack += 1.0;
                speed = 26.0;
            } else if !fresh && !theme::calm() && now - self.wave < (i.abs_diff(self.current) as f64 * 0.02).min(0.26) {
                // Al cambiar de vista cada una sale un poquito después que su vecina.
                moving = true;
                continue;
            }
            // Las lejanas saltan directo: nadie las ve y evita animar cientos.
            if !fresh && (v.y.0 - c.y).abs() > rect.height() / self.zoom * 3.0 { v.y = (c.y, 0.0) }
            step(&mut v.x.0, &mut v.x.1, c.x, d, speed, 0.28);
            step(&mut v.y.0, &mut v.y.1, c.y, d, speed, 0.28);
            step(&mut v.k.0, &mut v.k.1, k, d, 15.0, 0.25);
            step(&mut v.ang.0, &mut v.ang.1, p.turns as f32, d, 13.0, 0.3);
            step(&mut v.a.0, &mut v.a.1, 1.0, d, 14.0, 0.0);
            step(&mut v.base.0, &mut v.base.1, !p.base.hidden as u8 as f32, d, 16.0, 0.0);
            step(&mut v.lean.0, &mut v.lean.1, lean, d, 14.0, 0.5);
            moving |= [v.x, v.y, v.k, v.ang, v.a, v.base, v.lean].iter().any(|s| s.1 != 0.0);
        }
        if moving { ctx.request_repaint() }

        let tfs: Vec<Tf> = doc.pages.iter().map(|p| self.tf_of(&self.views[&p.id], p.size)).collect();
        let visible: Vec<usize> = (0..doc.pages.len()).filter(|i| {
            let (w, h) = doc.pages[*i].shown_size();
            Rect::from_center_size(tfs[*i].c, vec2(w, h) * tfs[*i].k + Vec2::splat(60.0)).intersects(rect)
        }).collect();
        if self.mode != Mode::Organize && !doc.pages.is_empty() {
            let mid = view.top() + view.height() * 0.42;
            self.current = visible.iter().copied().min_by_key(|i| {
                let half = doc.pages[*i].shown_size().1 * tfs[*i].k / 2.0;
                ((mid - tfs[*i].c.y).abs() - half).max(0.0) as i64
            }).unwrap_or(self.current).min(doc.pages.len() - 1);
        }

        // Primero lo que cambió desde afuera; después, lo que haga el puntero.
        let new = self.last.as_ref().is_none_or(|l| !Arc::ptr_eq(l, snap));
        if new || visible.iter().any(|i| !self.known.contains(&doc.pages[*i].id)) { self.notice(doc, &visible, now) }
        if new { self.last = Some(snap.clone()) }
        let mut changed = self.interact(ui, &resp, doc, &tfs, &visible);
        if changed { self.notice(doc, &visible, now) }
        self.plan(doc, now);

        if self.catch.is_none() { for g in &self.ghosts { self.paint_ghost(ui, g, doc.pages.len(), now, fonts) } }
        // Lo arrastrado va arriba de todo.
        let dragging = matches!(self.drag, Some(Drag::Pages { .. }));
        let mut draw_order = visible.clone();
        draw_order.sort_by_key(|i| dragging && self.picked.contains(&doc.pages[*i].id));
        let total = doc.pages.len();
        for i in draw_order {
            // Se pudo borrar una página en este mismo cuadro.
            let Some(p) = doc.pages.get(i) else { continue };
            self.paint_page(ui, p, tfs[i], i, total, fonts, moving, now);
            if self.mode == Mode::Read && self.paper > 0 && !blend::broken() {
                // El tono multiplica: el papel se tiñe y la tinta sigue negra.
                let tint = if self.paper == 1 { Color32::from_rgb(250, 236, 206) } else { Color32::from_rgb(196, 196, 202) };
                let quad = tfs[i].quad(tfs[i].page(), 0.0);
                blend::group(ui.painter(), blend::around(&quad), 1.0, Blend::Multiply, |q| { q.add(Shape::convex_polygon(quad.to_vec(), tint, Stroke::NONE)); });
            }
        }
        // Hecha un bollo, vuela por arriba de las demás.
        if self.catch.is_some() { for g in &self.ghosts { self.paint_ghost(ui, g, doc.pages.len(), now, fonts) } }
        self.ghosts.retain(|g| now - g.born < if self.catch.is_some() { FLY } else { 0.28 });
        self.gone.retain(|g| now - g.born < FLY);
        self.motions.retain(|_, m| now - m.born < 0.4);
        if !self.gone.is_empty() || !self.motions.is_empty() || !self.ghosts.is_empty() { ctx.request_repaint() }
        self.glow(ui, doc, &tfs, &visible, fonts, now);
        self.overlay(ui, doc, &tfs, &visible, fonts, now);
        changed |= self.type_over(ui, doc, &tfs, fonts);
        self.slide(ui, doc, now);
        self.request(&ctx, doc, snap, r, &tfs, &visible);
        self.resp = Some(resp);
        changed
    }

    fn tf_of(&self, v: &View, size: (f32, f32)) -> Tf {
        Tf {
            c: self.view.center() + (vec2(v.x.0, v.y.0) - self.pos) * self.zoom,
            size,
            k: v.k.0 * self.zoom,
            ang: v.ang.0 * std::f32::consts::FRAC_PI_2 + v.lean.0,
        }
    }
    /// Dónde va a quedar lo elegido cuando la cámara termine de moverse.
    fn chosen(&self, doc: &Doc) -> Option<Rect> {
        if self.mode != Mode::Edit { return None }
        let i = self.page_of(doc)?;
        let (p, (c, k)) = (&doc.pages[i], *self.targets(doc, None).get(i)?);
        let (r, angle) = self.frame(p)?;
        let tf = Tf { c: self.view.center() + (c - self.to) * self.zoom_to, size: p.size, k: k * self.zoom_to, ang: p.turns as f32 * std::f32::consts::FRAC_PI_2 };
        Some(Rect::from_points(&tf.quad(r, angle)))
    }
    /// Ya se la ve dibujada, no sólo el papel.
    pub fn sharp(&self, p: &Page) -> bool { p.kind == PageKind::Blank || self.errors.contains_key(&p.id) || self.tex.get(&p.id).is_some_and(|t| self.clock - t.born > 0.2) }
    /// Dónde se ve una hoja ahora mismo.
    pub fn place(&self, p: &Page) -> Option<Tf> {
        self.views.get(&p.id).map(|v| self.tf_of(v, p.size))
    }
    /// El color que se ve, más o menos, en un punto de la hoja.
    fn under(&self, p: &Page, at: Vec2) -> Rgb {
        let paper = p.bg.unwrap_or([255; 3]);
        let filled = p.elements[p.below()..].iter().rev().filter(|e| !e.hidden && e.opacity > 0.5).find_map(|e| {
            let q = turn(at - middle(e.rect), -e.angle.to_radians()).abs();
            match e.kind { Kind::Shape { fill, .. } if q.x < e.rect[2] / 2.0 && q.y < e.rect[3] / 2.0 => fill, _ => None }
        });
        filled.unwrap_or_else(|| {
            let cell = |v: f32, n: usize| ((v * n as f32).max(0.0) as usize).min(n - 1);
            let c = self.tex.get(&p.id).map_or(Color32::TRANSPARENT, |t| t.tone[cell(at.y / p.size.1, TONE[1]) * TONE[0] + cell(at.x / p.size.0, TONE[0])]);
            let c = rgb(paper).blend(c);
            [c.r(), c.g(), c.b()]
        })
    }
    /// El centro de lo que se ve de una hoja, en puntos de la hoja.
    pub fn heart(&self, p: &Page) -> Vec2 {
        let seen = self.place(p).map(|tf| (tf, Rect::from_points(&tf.quad(tf.page(), 0.0)).intersect(self.view))).filter(|(_, r)| r.is_positive());
        seen.map_or(vec2(p.size.0, p.size.1) / 2.0, |(tf, r)| tf.back(r.center()))
    }

    fn camera(&mut self, ui: &Ui, resp: &egui::Response, doc: &Doc) {
        let ctx = ui.ctx();
        if resp.contains_pointer() {
            let (scroll, zoom, m) = ctx.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.hover_pos()));
            if zoom != 1.0 {
                self.zoom_by(zoom, m);
            } else if scroll != Vec2::ZERO {
                self.to -= scroll / self.zoom_to;
                // El desplazamiento ya viene suavizado: sin segunda inercia.
                self.pos -= scroll / self.zoom;
            }
        }
        let (lo, hi) = self.span(doc);
        self.to.y = self.to.y.clamp(lo, hi);
        let wide = doc.pages.iter().map(|p| p.shown_size().0).fold(0.0, f32::max) / 2.0;
        let slack = if self.mode != Mode::Organize { (wide - self.view.width() / 2.0 / self.zoom_to + 60.0 / self.zoom_to).max(0.0) } else { 0.0 };
        self.to.x = self.to.x.clamp(-slack, slack);
        // A una hoja lejana se llega desde cerca, sin sobrevolar todas las del medio.
        let (far, way) = (self.view.height() / self.zoom * 2.5, self.to.y - self.pos.y);
        if way.abs() > far && self.clock - self.wave > 0.6 { self.pos.y = self.to.y - far * way.signum() }
        let t = if theme::calm() { 1.0 } else { 1.0 - (-dt(ctx) * 16.0).exp() };
        self.zoom += (self.zoom_to - self.zoom) * t;
        self.pos += (self.to - self.pos) * t;
        if (self.zoom - self.zoom_to).abs() < self.zoom_to * 0.0006 { self.zoom = self.zoom_to }
        if (self.pos - self.to).length() * self.zoom < 0.15 { self.pos = self.to }
    }
    /// Corre la vista, en puntos de pantalla.
    pub fn pan(&mut self, d: Vec2) {
        self.to += d / self.zoom_to;
    }
    /// Lo que se ve de una hoja, ya dibujado.
    pub fn texture(&self, page: u64) -> Option<&TextureHandle> {
        self.tex.get(&page).map(|t| &t.now)
    }
    pub fn zoom_by(&mut self, f: f32, at: Option<Pos2>) {
        let z = (self.zoom_to * f).clamp(0.12, 12.0);
        if let Some(m) = at {
            // El punto bajo el puntero queda quieto.
            let v = m - self.view.center();
            self.to += v / self.zoom_to - v / z;
        }
        self.zoom_to = z;
        self.auto = false;
    }

    /// Lo que cambió solo (deshacer, alinear, pegar…) entra, sale o se desliza en vez de saltar.
    fn notice(&mut self, doc: &Doc, visible: &[usize], now: f64) {
        let direct = matches!(self.drag, Some(Drag::Shift { .. } | Drag::Erase { .. })) || theme::calm();
        let writing = match &self.typing { Some(Typing::El { id, .. }) => *id, _ => 0 };
        for p in visible.iter().filter_map(|i| doc.pages.get(*i)) {
            let known = !self.known.insert(p.id);
            let mut here = HashSet::with_capacity(p.elements.len());
            for e in &p.elements {
                here.insert(e.id);
                let on = p.shown(e);
                let was = self.pose(e.id, now);
                match self.seen.get_mut(&e.id) {
                    Some((page, old, lit)) if *page == p.id => {
                        if *lit != on && !direct {
                            if on { self.motions.insert(e.id, Motion { born: now, from: None }); } else { self.gone.push(Gone::new(p.id, old.clone(), now, false)) }
                        }
                        *lit = on;
                        if old != e {
                            let from = was.unwrap_or((old.rect, old.angle));
                            if !direct && from != (e.rect, e.angle) && e.id != writing { self.motions.insert(e.id, Motion { born: now, from: Some(from) }); }
                            *old = e.clone();
                        }
                    }
                    _ => {
                        self.seen.insert(e.id, (p.id, e.clone(), on));
                        if known && !direct && on && e.id != writing { self.motions.insert(e.id, Motion { born: now, from: None }); }
                    }
                }
            }
            let left: Vec<u64> = self.seen.iter().filter(|(id, s)| s.0 == p.id && !here.contains(id) && **id < PIECE).map(|(id, _)| *id).collect();
            for id in left {
                let (page, el, on) = self.seen.remove(&id).unwrap();
                if on && !direct { self.gone.push(Gone::new(page, el, now, true)) }
            }
            // Un objeto original que se borró, y no porque otra capa ocupe su lugar.
            let Some((old, pc)) = self.last.as_ref().and_then(|d| d.pages.iter().find(|o| o.id == p.id)).zip(self.contents_of(p)) else { continue };
            if old.elements.len() < p.elements.len() { continue }
            let left: Vec<_> = p.edits.iter().filter(|e| e.delete && !old.edit(e.obj).is_some_and(|o| o.delete)).take(12).map(|e| (obj_rect(old, pc, e.obj), e.angle)).collect();
            for (rect, angle) in left {
                if !self.gone.iter().any(|g| g.page == p.id && g.rect == rect) { self.gone.push(Gone { page: p.id, el: None, rect, angle, born: now, dust: true }) }
            }
        }
    }
    /// Esta capa ya se ve como tiene que verse: que no se anime.
    fn still(&mut self, page: u64, e: &Element) {
        self.seen.insert(e.id, (page, e.clone(), true));
        self.motions.remove(&e.id);
    }
    /// Por dónde va una capa que se está deslizando.
    fn pose(&self, id: u64, now: f64) -> Option<([f32; 4], f32)> {
        let m = self.motions.get(&id)?;
        let (from, a) = m.from?;
        let (_, e, _) = self.seen.get(&id)?;
        let t = ease(((now - m.born) as f32 / 0.3).clamp(0.0, 1.0));
        Some((std::array::from_fn(|i| lerp(from[i], e.rect[i], t)), lerp(a, e.angle, t)))
    }
    /// Cómo se dibuja una capa en este instante: dónde, y cuánto se ve.
    fn moved<'a>(&self, tf: Tf, e: &'a Element, now: f64) -> (Tf, Cow<'a, Element>, f32) {
        let Some(m) = self.motions.get(&e.id) else { return (tf, Cow::Borrowed(e), 1.0) };
        let t = (now - m.born) as f32;
        match m.from {
            None => {
                let a = (t / 0.16).clamp(0.0, 1.0);
                // Las que cubren todo sólo aparecen: saltar se vería raro.
                let big = matches!(e.kind, Kind::Adjust { .. }) || e.rect[2] * e.rect[3] > tf.size.0 * tf.size.1 * 0.6;
                let s = if big { 1.0 } else { lerp(0.78, 1.0, back(t / 0.32)) };
                (tf.about(middle(e.rect), s), Cow::Borrowed(e), if big { (t / 0.35).clamp(0.0, 1.0) } else { a })
            }
            Some(_) => {
                let Some((mut r, angle)) = self.pose(e.id, now) else { return (tf, Cow::Borrowed(e), 1.0) };
                if matches!(e.kind, Kind::Text { .. }) {
                    // Cambiarle el ancho lo volvería a partir en renglones: sólo se corre.
                    let c = middle(r);
                    r = [c.x - e.rect[2] / 2.0, c.y - e.rect[3] / 2.0, e.rect[2], e.rect[3]];
                }
                (tf, Cow::Owned(Element { rect: r, angle, ..e.clone() }), 1.0)
            }
        }
    }

    /// Qué objetos originales se dibujan sueltos: los elegidos, el que se reescribe o el que está por agarrarse.
    fn plan(&mut self, doc: &Doc, now: f64) {
        let old = self.lift.take();
        if self.mode != Mode::Edit { return }
        let of = |s: &Sel| if let Sel::Obj(o) = s { Some(*o) } else { None };
        let (page, objs, typing) = match &self.typing {
            Some(Typing::Original { page, sel: Sel::Obj(o), .. }) => (*page, vec![*o], true),
            _ => (self.on, self.sel.iter().filter_map(of).collect::<Vec<_>>(), false),
        };
        let ahead = objs.is_empty();
        let (page, objs) = match self.hover.filter(|h| ahead && self.drag.is_none() && now - h.2 > 0.1) {
            Some((p, Sel::Obj(o), _)) => (p, vec![o]),
            _ => (page, objs),
        };
        if objs.is_empty() || objs.len() > 60 { return }
        let Some(p) = doc.pages.iter().find(|p| p.id == page) else { return };
        let mut hole = Box::new(p.clone());
        for o in &objs { hole.edit_mut(*o).hidden = true }
        let hash = page_hash(&hole, doc);
        let pieces: Vec<Element> = if typing { vec![] } else { objs.iter().filter(|o| !p.edit(**o).is_some_and(|e| e.gone())).filter_map(|o| self.piece(p, *o)).collect() };
        let dragging = matches!(self.drag, Some(Drag::Shift { .. }));
        let stale = self.tex.get(&p.id).is_none_or(|t| t.key.hash != page_hash(p, doc));
        let ready = self.holes.iter().any(|h| h.0 == hash) && pieces.iter().all(|e| self.art.piece_ready(e));
        // También se deslizan cuando los mueve otra cosa que no es el puntero.
        for e in &pieces {
            let was = self.pose(e.id, now);
            if let Some((_, old, _)) = self.seen.insert(e.id, (p.id, e.clone(), true)).filter(|s| (s.1.rect, s.1.angle) != (e.rect, e.angle)) {
                if dragging || theme::calm() { self.motions.remove(&e.id); } else { self.motions.insert(e.id, Motion { born: now, from: Some(was.unwrap_or((old.rect, old.angle))) }); }
            }
        }
        let gliding = pieces.iter().any(|e| self.motions.contains_key(&e.id));
        // Una vez suelto, se queda así hasta que llega la hoja con el cambio hecho.
        let held = old.is_some_and(|l| l.show && l.hash == hash);
        let show = ready && !ahead && (dragging || typing || gliding || (stale && (held || p.edits.iter().any(|e| objs.contains(&e.obj)))));
        self.lift = Some(Lift { page, hash, hole, pieces, show });
    }

    fn request(&mut self, ctx: &egui::Context, doc: &Doc, snap: &Arc<Doc>, r: &Renderer, tfs: &[Tf], visible: &[usize]) {
        let mut want = vec![];
        let pass = ctx.cumulative_pass_nr();
        let side = ctx.input(|i| i.max_texture_side) as f32;
        let ppp = ctx.pixels_per_point();
        let mut order = visible.to_vec();
        order.sort_by_key(|i| self.current.abs_diff(*i));
        // Las dos vecinas ya quedan listas para cuando se llegue a ellas.
        if self.mode != Mode::Organize {
            order.extend([self.current.wrapping_add(1), self.current.wrapping_sub(1)].into_iter().filter(|i| *i < doc.pages.len() && !visible.contains(i)));
        }
        let total = doc.pages.len();
        // Lo que está en la mano, antes que nada.
        if let Some(l) = &self.lift {
            if let Some(i) = visible.iter().copied().find(|i| doc.pages.get(*i).is_some_and(|p| p.id == l.page)) {
                let k = tfs[i].k / self.zoom * self.zoom_to * ppp;
                l.pieces.iter().for_each(|e| self.art.want(e, snap, k, i + 1, total, pass, side, &mut want));
                let scale = crisp(k, l.hole.size, side);
                if !self.bad.contains(&l.hash) && !self.holes.iter().any(|h| h.0 == l.hash && h.1 >= scale) {
                    want.push(Want::Page(Key { page: l.page | HOLE, hash: l.hash, scale }, snap.clone(), l.hole.clone()));
                }
            }
        }
        // La foto que se está por ubicar se tiene que ver antes de soltarla.
        if let (Some(e), Some(i)) = (&self.stamp, visible.first()) { self.art.want(e, snap, tfs[*i].k * ppp, i + 1, total, pass, side, &mut want) }
        for i in order {
            let Some(p) = doc.pages.get(i) else { continue };
            let k = tfs[i].k / self.zoom * self.zoom_to * ppp;
            for e in &p.elements { self.art.want(e, snap, k, i + 1, total, pass, side, &mut want) }
            if let PageKind::Pdf { src, index } = p.kind {
                if self.mode == Mode::Edit && !self.contents.contains_key(&(src, index)) {
                    want.extend(doc.sources.get(&src).map(|s| Want::Content(src, index, s.clone())));
                }
            }
            // Lo que se soltó de otra hoja también se puede reescribir.
            for e in &p.elements {
                if let Kind::Object { src, index, .. } = &e.kind {
                    if self.mode == Mode::Edit && !self.contents.contains_key(&(*src, *index)) {
                        want.extend(doc.sources.get(src).map(|s| Want::Content(*src, *index, s.clone())));
                    }
                }
            }
            if p.kind == PageKind::Blank { continue }
            let key = Key { page: p.id, hash: page_hash(p, doc), scale: crisp(k, p.size, side) };
            let have = self.tex.get_mut(&p.id);
            let ok = have.as_ref().is_some_and(|t| t.key.hash == key.hash && t.key.scale >= key.scale && t.key.scale <= key.scale * 4);
            if let Some(t) = have { t.seen = pass }
            if !ok && !(self.errors.contains_key(&p.id) && self.tex.get(&p.id).is_none_or(|t| t.key.hash == key.hash)) {
                let first = self.tex.is_empty();
                let key = if first { Key { scale: key.scale.min(100), ..key } } else { key };
                want.push(Want::Page(key, snap.clone(), Box::new(p.clone())));
            }
        }
        // Miniaturas de las demás, para que al organizar ya vuelen dibujadas.
        for p in doc.pages.iter().skip(self.current.saturating_sub(20)).take(60) {
            if !self.tex.contains_key(&p.id) && !self.errors.contains_key(&p.id) && p.kind != PageKind::Blank {
                want.push(Want::Page(Key { page: p.id, hash: page_hash(p, doc), scale: 40 }, snap.clone(), Box::new(p.clone())));
            }
        }
        self.unread(doc, &mut want);
        r.want(want);
        self.art.sweep(pass);
        if self.tex.len() > 90 {
            let mut seen: Vec<u64> = self.tex.values().map(|t| t.seen).collect();
            seen.sort_unstable();
            let cut = seen[seen.len() - 70];
            self.tex.retain(|_, t| t.seen >= cut);
        }
        if self.seen.len() > 6000 {
            self.seen.clear();
            self.known.clear();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_page(&self, ui: &Ui, p: &Page, tf: Tf, i: usize, total: usize, fonts: &mut Fonts, moving: bool, now: f64) {
        let c = pal();
        let v = &self.views[&p.id];
        let alpha = v.a.0.clamp(0.0, 1.0) * self.veil.filter(|v| v.0 == p.id).map_or(1.0, |v| v.1);
        let (w, h) = p.shown_size();
        let up = Rect::from_center_size(tf.c, vec2(w, h) * tf.k);
        let picked = self.mode == Mode::Organize && self.picked.contains(&p.id);
        let held = picked && matches!(self.drag, Some(Drag::Pages { .. }));
        let settled = (v.ang.0 - v.ang.0.round()).abs() < 0.004 && v.lean.0.abs() < 0.004;
        let s = if held { theme::shadow(38, 18, 0.32) } else { theme::shadow(20, 6, 0.13) };
        let mut shape = egui::Shadow { color: s.color.gamma_multiply(alpha), ..s }.as_shape(if settled { up } else { Rect::from_center_size(tf.c, vec2(tf.size.0, tf.size.1) * tf.k) }, 2);
        if !settled { shape = shape.with_angle(tf.ang) }
        ui.painter().add(shape);

        let clip = if settled { ui.clip_rect().intersect(up) } else { ui.clip_rect() };
        self.sheet(&ui.painter().with_clip_rect(clip), p, tf, i + 1, total, alpha, fonts, moving, now);
        for g in self.gone.iter().filter(|g| g.page == p.id) {
            let t = (now - g.born) as f32;
            if let Some(el) = g.el.as_ref().filter(|_| t < 0.2) {
                let mut b = Brush { art: &self.art, fonts, n: i + 1, total, moving: true };
                let tf = if g.dust { tf.about(middle(el.rect), 1.0 - 0.25 * ease(t / 0.2)) } else { tf };
                b.layer(&ui.painter().with_clip_rect(clip), tf, el, el.mode(), el.opacity * (1.0 - t / 0.2) * alpha);
            }
            if g.dust && !g.el.as_ref().is_some_and(|e| matches!(e.kind, Kind::Adjust { .. })) {
                let q = blend::around(&tf.quad(g.rect, g.angle));
                fx::puff(ui.painter(), q, t / 0.5, (g.rect[0] * 7.0 + g.rect[1] * 13.0) as u32);
                if let Some(to) = self.catch { crumple(ui.painter(), q.center(), q.size().min_elem().clamp(26.0, 260.0) * 0.45, to, t) }
            }
        }
        if self.mode == Mode::Organize {
            let n = pos2(up.center().x, up.bottom() + 17.0);
            let a = ui.ctx().animate_bool_with_time(Id::unique(("sel", p.id)), picked, 0.14);
            if a > 0.0 {
                if settled { ui.painter().rect_stroke(up.expand(2.0 + 3.0 * a), 5, Stroke::new(2.5 * a, c.blue), StrokeKind::Outside); }
                ui.painter().rect_filled(Rect::from_center_size(n, vec2(34.0, 21.0) * (0.7 + 0.3 * a)), 11, c.blue.gamma_multiply(a));
            }
            ui.painter().text(n, Align2::CENTER_CENTER, i + 1, theme::strong(13.0), mix(c.muted, c.surface, a).gamma_multiply(alpha));
        }
    }

    /// Una hoja entera: papel, capas de abajo, contenido original y capas de arriba.
    #[allow(clippy::too_many_arguments)]
    pub fn sheet(&self, q: &Painter, p: &Page, tf: Tf, n: usize, total: usize, alpha: f32, fonts: &mut Fonts, moving: bool, now: f64) {
        let quad = tf.quad(tf.page(), 0.0);
        q.add(Shape::convex_polygon(quad.to_vec(), rgb(p.bg.unwrap_or([255; 3])).gamma_multiply(alpha), Stroke::NONE));
        let mut b = Brush { art: &self.art, fonts, n, total, moving };
        let hidden = match &self.typing { Some(Typing::El { id, .. } | Typing::Original { sel: Sel::El(id), .. }) => *id, _ => 0 };
        let put = |b: &mut Brush, e: &Element| {
            if e.id == hidden || !p.shown(e) { return }
            let (tf, e, a) = self.moved(tf, e, now);
            let mut mode = e.mode();
            let mut e = e;
            match self.trial.as_ref().filter(|t| t.0 == e.id).map(|t| &t.1) {
                Some(Trial::Blend(b)) => mode = *b,
                Some(Trial::Font(f)) => if let Kind::Text { style, .. } = &mut e.to_mut().kind { style.font = f.clone() },
                None => {}
            }
            b.layer(q, tf, &e, mode, e.opacity * alpha * a);
        };
        let (under, over) = p.elements.split_at(p.below());
        under.iter().for_each(|e| put(&mut b, e));
        let seen = self.views.get(&p.id).map_or(!p.base.hidden as u8 as f32, |v| v.base.0.clamp(0.0, 1.0));
        if seen > 0.002 {
            blend::group(q, blend::around(&quad), p.base.opacity * seen, p.base.blend, |q| {
                if let Some(l) = self.lift.as_ref().filter(|l| l.page == p.id && l.show) {
                    if let Some(h) = self.holes.iter().find(|h| h.0 == l.hash) { q.add(mesh(&quad, &h.2, Color32::WHITE.gamma_multiply(alpha))); }
                    for e in &l.pieces {
                        let (tf, e, a) = self.moved(tf, e, now);
                        b.layer(q, tf, &e, e.mode(), e.opacity * alpha * a);
                    }
                    return;
                }
                self.original(q, p, tf, &quad, alpha, now);
            });
        }
        over.iter().for_each(|e| put(&mut b, e));
        if let Some((_, e)) = self.extra.as_ref().filter(|e| e.0 == p.id) { b.layer(q, tf, e, e.mode(), e.opacity * alpha) }
    }

    /// El contenido del archivo, ya dibujado en una textura.
    fn original(&self, q: &Painter, p: &Page, tf: Tf, quad: &[Pos2; 4], alpha: f32, now: f64) {
        let white = Color32::WHITE.gamma_multiply(alpha);
        match self.tex.get(&p.id) {
            Some(t) => {
                let f = if theme::calm() { 1.0 } else { ((now - t.born) as f32 / 0.2).clamp(0.0, 1.0) };
                if f < 1.0 {
                    if let Some(o) = &t.old { q.add(mesh(quad, o, white.gamma_multiply(1.0 - f * f))); }
                    q.ctx().request_repaint();
                }
                q.add(mesh(quad, &t.now, white.gamma_multiply(ease(f))));
            }
            None if self.errors.contains_key(&p.id) => {
                q.text(tf.c, Align2::CENTER_CENTER, format!("{}\n{}", egui_phosphor::regular::WARNING, self.errors[&p.id]), theme::body(13.0), pal().red);
            }
            None if p.kind != PageKind::Blank => {
                // Renglones que laten mientras se dibuja.
                for k in 0..7 {
                    let a = 0.5 + 0.5 * ((now as f32 * 4.0) - k as f32 * 0.6).sin();
                    let (y, len) = (0.1 + k as f32 * 0.055, [0.5, 0.8, 0.76, 0.8, 0.62, 0.78, 0.4][k]);
                    let r = tf.quad([p.size.0 * 0.1, p.size.1 * y, p.size.0 * len, p.size.1 * 0.018], 0.0);
                    q.add(Shape::convex_polygon(r.to_vec(), Color32::from_gray(226).gamma_multiply(alpha * (0.4 + 0.6 * a)), Stroke::NONE));
                }
                q.ctx().request_repaint();
            }
            None => {}
        }
    }

    /// Una hoja borrada se hace un bollo que ataja Cito o, si no está, se achica y se va.
    fn paint_ghost(&self, ui: &Ui, g: &Ghost, total: usize, now: f64, fonts: &mut Fonts) {
        let t = ((now - g.born) as f32).max(0.0);
        let k = ease((t / if self.catch.is_some() { 0.16 } else { 0.28 }).min(1.0));
        let (tf, a) = if self.catch.is_some() {
            (Tf { k: g.tf.k * (1.0 - 0.5 * k), ang: g.tf.ang + k * 0.3, ..g.tf }, 1.0 - fx::part(t, 0.09, 0.16))
        } else {
            (Tf { k: g.tf.k * (1.0 - 0.35 * k), ang: g.tf.ang + k * 0.12, ..g.tf }, 1.0 - k)
        };
        if a > 0.0 { self.sheet(ui.painter(), &g.page, tf, g.n, total, a.clamp(0.0, 1.0), fonts, true, now) }
        if let Some(to) = self.catch { crumple(ui.painter(), g.tf.c, g.tf.size.0.min(g.tf.size.1) * g.tf.k * 0.32, to, t) }
    }

    fn organize(&mut self, ctx: &egui::Context, resp: &egui::Response, doc: &mut Doc, tfs: &[Tf], under: Option<usize>, m: Pos2, mods: egui::Modifiers) -> bool {
        if under.is_some() && resp.hovered() { ctx.set_cursor_icon(if self.drag.is_some() { CursorIcon::Grabbing } else { CursorIcon::Grab }) }
        if resp.secondary_clicked() {
            if let Some(id) = under.map(|i| doc.pages[i].id).filter(|id| !self.picked.contains(id)) { self.picked = [id].into() }
        }
        if resp.clicked() {
            match under {
                None => self.picked.clear(),
                Some(i) => {
                    let id = doc.pages[i].id;
                    self.current = i;
                    if mods.shift && self.anchor.is_some() {
                        let a = doc.pages.iter().position(|p| Some(p.id) == self.anchor).unwrap_or(i);
                        self.picked.extend(doc.pages[a.min(i)..=a.max(i)].iter().map(|p| p.id));
                    } else if mods.command {
                        if !self.picked.remove(&id) { self.picked.insert(id); }
                        self.anchor = Some(id);
                    } else {
                        self.picked = [id].into();
                        self.anchor = Some(id);
                    }
                }
            }
        }
        if resp.double_clicked() {
            if let Some(i) = under {
                self.current = i;
                self.set_mode(Mode::Edit, doc);
                return false;
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            let start = ctx.input(|i| i.pointer.press_origin()).unwrap_or(m);
            match (0..doc.pages.len()).find(|i| over(&doc.pages[*i], &tfs[*i], start)) {
                Some(i) => {
                    let id = doc.pages[i].id;
                    if !self.picked.contains(&id) { self.picked = [id].into() }
                    self.anchor = Some(id);
                    self.drag = Some(Drag::Pages { grab: (start - tfs[i].c) / self.zoom, at: i });
                }
                None => self.drag = Some(Drag::Pan),
            }
        }
        if let Some(Drag::Pages { at, .. }) = &mut self.drag {
            // Lugar en la grilla más cercano al puntero.
            let w = (m - self.view.center()) / self.zoom + self.pos;
            let cols = ((self.view.width() / self.zoom_to - 24.0) / CELL.x + 0.01).floor().max(1.0);
            let row = (w.y / CELL.y).floor().max(0.0);
            let col = (w.x / CELL.x + cols / 2.0).floor().clamp(0.0, cols - 1.0);
            *at = ((row * cols + col) as usize).min(doc.pages.len() - self.picked.len().min(doc.pages.len()));
            // Cerca del borde, la mesa se corre sola.
            let edge = 60.0;
            let push = if m.y < self.view.top() + edge { m.y - self.view.top() - edge } else if m.y > self.view.bottom() - edge { m.y - self.view.bottom() + edge } else { 0.0 };
            self.to.y += push * dt(ctx) * 12.0 / self.zoom;
            ctx.request_repaint();
            if resp.drag_stopped() || !ctx.input(|i| i.pointer.primary_down()) {
                let ord = order(doc, Some((&self.picked, *at)));
                self.drag = None;
                if ord.iter().enumerate().any(|(a, b)| a != *b) {
                    let mut old: Vec<Option<Page>> = std::mem::take(&mut doc.pages).into_iter().map(Some).collect();
                    doc.pages = ord.into_iter().map(|i| old[i].take().unwrap()).collect();
                    return true;
                }
            }
        }
        false
    }
}

/// Lo que tarda algo borrado en llegar a las patas de Cito.
pub const FLY: f64 = 0.56;
/// Un bollo de papel que vuela en globo desde `from`, donde mide `r`, hasta que lo atajan.
fn crumple(p: &Painter, from: Pos2, r: f32, (to, small): (Pos2, f32), t: f32) {
    if t < 0.06 || t as f64 >= FLY { return }
    let u = fx::part(t, 0.13, FLY as f32);
    let k = fx::smooth(u);
    let up = (to - from).length().min(420.0) * 0.4 * (u * std::f32::consts::PI).sin();
    let unit = fx::back(fx::part(t, 0.06, 0.16)) * lerp(r, small, k) / 29.0;
    let mut pen = Pen::new(p, unit);
    props::ball(&mut pen, &Frame::new(from.lerp(to, k) - vec2(0.0, up), unit).turn(5.5 * u * u));
    pen.flush(p);
}

/// Desde acá, los identificadores son de objetos originales vistos como capa.
const PIECE: u64 = 1 << 62;

fn over(p: &Page, tf: &Tf, m: Pos2) -> bool {
    let b = tf.back(m);
    b.x >= 0.0 && b.y >= 0.0 && b.x <= p.size.0 && b.y <= p.size.1
}
fn order(doc: &Doc, hold: Option<(&BTreeSet<u64>, usize)>) -> Vec<usize> {
    let Some((set, at)) = hold else { return (0..doc.pages.len()).collect() };
    let (mut held, mut rest) = (vec![], vec![]);
    for (i, p) in doc.pages.iter().enumerate() {
        if set.contains(&p.id) { held.push(i) } else { rest.push(i) }
    }
    let at = at.min(rest.len());
    rest.splice(at..at, held);
    rest
}
