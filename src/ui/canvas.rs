//! El lienzo: cámara, páginas animadas, selección y herramientas.
use super::jobs::{Got, Key, Renderer, Want};
use super::theme::{self, Fonts, mix, pal};
use super::widgets::{dt, ease, rgb, step};
use crate::core::content::{ObjKind, PageContent};
use crate::core::export::{self, Outline};
use crate::core::fonts;
use crate::core::model::*;
use crate::core::{Res, content};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
    emath::TSTransform, epaint::TextShape, pos2, text::LayoutJob, vec2,
};
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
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
    Shape(ShapeKind),
    Redact,
    Crop,
    /// Hay algo pegado al puntero, esperando que se elija dónde va.
    Stamp,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sel {
    El(u64),
    Obj(usize),
}

/// Texto que se está escribiendo sobre la hoja.
pub enum Typing {
    El { page: u64, id: u64 },
    Obj { page: u64, obj: usize, text: String, before: String },
}

enum Drag {
    Pan,
    Move { page: u64, from: Vec2, rect: [f32; 4], sel: Sel, moved: bool },
    Size { page: u64, handle: (i8, i8), rect: [f32; 4], size: f32, sel: Sel },
    Spin { page: u64, id: u64 },
    Draw { page: u64, pts: Vec<[f32; 2]> },
    Pages { grab: Vec2, at: usize },
}

/// Estado animado de una hoja.
struct View {
    x: (f32, f32),
    y: (f32, f32),
    k: (f32, f32),
    ang: (f32, f32),
    a: (f32, f32),
}

struct Tex {
    key: Key,
    now: TextureHandle,
    old: Option<TextureHandle>,
    born: f64,
    seen: u64,
}

/// Hoja borrada que se despide.
struct Ghost {
    at: Pos2,
    size: Vec2,
    k: f32,
    ang: f32,
    tex: Option<TextureHandle>,
    born: f64,
}

/// De espacio base de la página a pantalla.
#[derive(Clone, Copy)]
pub struct Tf {
    pub c: Pos2,
    pub size: (f32, f32),
    pub k: f32,
    pub ang: f32,
}
impl Tf {
    pub fn to(&self, x: f32, y: f32) -> Pos2 {
        self.c + turn(vec2(x - self.size.0 / 2.0, y - self.size.1 / 2.0) * self.k, self.ang)
    }
    pub fn back(&self, p: Pos2) -> Vec2 {
        turn(p - self.c, -self.ang) / self.k + vec2(self.size.0, self.size.1) / 2.0
    }
    fn quad(&self, r: [f32; 4], angle: f32) -> [Pos2; 4] {
        let c = vec2(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| {
            let p = c + turn(vec2(r[2] / 2.0 * a, r[3] / 2.0 * b), angle.to_radians());
            self.to(p.x, p.y)
        })
    }
}
fn turn(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}

pub struct ToolStyle {
    pub color: Rgb,
    pub width: f32,
    pub marker: Rgb,
    pub fill: Option<Rgb>,
    pub text: TextStyle,
}

pub struct Canvas {
    pub mode: Mode,
    pub tool: Tool,
    pub style: ToolStyle,
    pub stamp: Option<(Kind, Vec2)>,
    pub sel: Option<(u64, Sel)>,
    pub picked: BTreeSet<u64>,
    pub typing: Option<Typing>,
    pub crop: Option<(u64, [f32; 4])>,
    pub current: usize,
    pub contents: HashMap<(u32, usize), Res<Arc<PageContent>>>,
    pos: Vec2,
    to: Vec2,
    pub zoom: f32,
    pub zoom_to: f32,
    views: HashMap<u64, View>,
    tex: HashMap<u64, Tex>,
    assets: HashMap<u32, Option<TextureHandle>>,
    errors: HashMap<u64, String>,
    ghosts: Vec<Ghost>,
    drag: Option<Drag>,
    anchor: Option<u64>,
    rect: Rect,
    fit: bool,
    typing_focus: bool,
}

pub const GAP: f32 = 30.0;
const CELL: Vec2 = vec2(196.0, 262.0);

impl Default for Canvas {
    fn default() -> Self {
        Self {
            mode: Mode::Edit,
            tool: Tool::Select,
            style: ToolStyle { color: [220, 45, 32], width: 2.5, marker: [255, 214, 64], fill: None, text: TextStyle::default() },
            stamp: None, sel: None, picked: BTreeSet::new(), typing: None, crop: None, current: 0, contents: HashMap::new(),
            pos: Vec2::ZERO, to: Vec2::ZERO, zoom: 1.0, zoom_to: 1.0, views: HashMap::new(), tex: HashMap::new(), assets: HashMap::new(),
            errors: HashMap::new(), ghosts: vec![], drag: None, anchor: None, rect: Rect::NOTHING, fit: true, typing_focus: false,
        }
    }
}

fn page_hash(p: &Page) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    format!("{:?}{:?}{:?}{:?}{:?}", p.kind, p.size, p.xf, p.bg, p.edits).hash(&mut h);
    h.finish()
}

/// Rectángulo en pantalla de un objeto original, con sus ediciones y el acomodo de la hoja.
pub fn obj_rect(p: &Page, i: usize, o: &content::Obj) -> [f32; 4] {
    let r = p.edit(i).map_or(o.rect, |e| e.apply(o.rect));
    [r[0] * p.xf.s + p.xf.dx, r[1] * p.xf.s + p.xf.dy, r[2] * p.xf.s, r[3] * p.xf.s]
}

fn inside(e: &Element, p: Vec2, pad: f32) -> bool {
    let c = e.center();
    let v = turn(p - vec2(c.0, c.1), -e.angle.to_radians());
    v.x.abs() <= e.rect[2] / 2.0 + pad && v.y.abs() <= e.rect[3] / 2.0 + pad
}

fn norm(a: Vec2, b: Vec2) -> [f32; 4] {
    [a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs()]
}

impl Canvas {
    pub fn contents_of(&self, p: &Page) -> Option<&Arc<PageContent>> {
        let PageKind::Pdf { src, index } = p.kind else { return None };
        self.contents.get(&(src, index))?.as_ref().ok()
    }
    pub fn busy(&self) -> bool {
        self.drag.is_some() || self.typing.is_some()
    }
    pub fn thumb(&self, page: u64) -> Option<&TextureHandle> {
        self.tex.get(&page).map(|t| &t.now)
    }

    pub fn set_mode(&mut self, m: Mode, doc: &Doc) {
        if self.mode == m {
            return;
        }
        self.mode = m;
        self.sel = None;
        self.typing = None;
        self.crop = None;
        self.tool = Tool::Select;
        self.picked.clear();
        self.fit = true;
        self.focus(doc, self.current);
    }

    /// Lleva la cámara a una página.
    pub fn focus(&mut self, doc: &Doc, i: usize) {
        self.current = i.min(doc.pages.len().saturating_sub(1));
        let t = self.targets(doc, None);
        let Some((c, k)) = t.get(self.current) else { return };
        let h = doc.pages[self.current].shown_size().1 * k;
        let view = self.rect.height() / self.zoom_to;
        self.to = vec2(if self.mode == Mode::Edit { c.x } else { 0.0 }, if h > view - 40.0 { c.y - h / 2.0 + view / 2.0 - 24.0 / self.zoom_to } else { c.y });
    }
    pub fn fit(&mut self) {
        self.fit = true;
    }

    /// Centro y escala que le tocan a cada página. Con `hold`, las que se arrastran dejan lugar en `at`.
    fn targets(&self, doc: &Doc, hold: Option<(&BTreeSet<u64>, usize)>) -> Vec<(Vec2, f32)> {
        let mut out = vec![(Vec2::ZERO, 1.0); doc.pages.len()];
        match self.mode {
            Mode::Edit => {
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
        ((self.rect.width() / self.zoom_to - 24.0) / CELL.x).floor().max(1.0) as usize
    }

    pub fn receive(&mut self, ctx: &egui::Context, r: &Renderer) {
        let now = ctx.input(|i| i.time);
        for g in r.got() {
            match g {
                Got::Page(k, Ok(img)) => {
                    let page = k.page;
                    self.errors.remove(&page);
                    let t = ctx.load_texture(format!("p{page}"), img, TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR });
                    let old = self.tex.remove(&page).filter(|o| o.key.hash != k.hash).map(|o| o.now);
                    self.tex.insert(page, Tex { key: k, now: t, old, born: now, seen: ctx.cumulative_pass_nr() });
                }
                Got::Page(k, Err(e)) => { self.errors.insert(k.page, e); }
                Got::Asset(id, r) => { self.assets.insert(id, r.ok().map(|i| ctx.load_texture(format!("a{id}"), i, TextureOptions::LINEAR))); }
                Got::Content(s, i, r) => { self.contents.insert((s, i), r); }
            }
        }
    }

    /// Dibuja todo y atiende al puntero. Devuelve si el documento cambió.
    pub fn show(&mut self, ui: &mut Ui, doc: &mut Doc, snap: &Arc<Doc>, r: &Renderer, fonts: &mut Fonts) -> bool {
        let rect = ui.available_rect_before_wrap();
        let resized = self.rect.size() != rect.size();
        self.rect = rect;
        let ctx = ui.ctx().clone();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(rect));
        ui.set_clip_rect(rect);
        let mut changed = false;

        self.picked.retain(|id| doc.pages.iter().any(|p| p.id == *id));
        if self.sel.is_some_and(|(p, s)| !doc.pages.iter().any(|x| x.id == p && match s { Sel::El(e) => x.elements.iter().any(|y| y.id == e), Sel::Obj(o) => !x.edit(o).is_some_and(|e| e.delete) })) {
            self.sel = None;
        }

        if self.fit || (resized && self.mode == Mode::Organize) {
            if let Some(p) = doc.pages.get(self.current) {
                let (w, h) = p.shown_size();
                self.zoom_to = match self.mode {
                    Mode::Edit => ((rect.width() - 150.0) / w).min(1.6).max(((rect.height() - 60.0) / h).min(0.9)).clamp(0.1, 4.0),
                    Mode::Organize => {
                        // Con pocas hojas, miniaturas más grandes.
                        [1.7, 1.5, 1.3, 1.15].into_iter().find(|z| {
                            let cols = ((rect.width() / z - 24.0) / CELL.x).floor().max(1.0) as usize;
                            doc.pages.len().div_ceil(cols) as f32 * CELL.y * z <= rect.height() - 90.0
                        }).unwrap_or(1.0)
                    }
                };
                let first = self.views.is_empty();
                self.focus(doc, self.current);
                if first {
                    (self.zoom, self.pos) = (self.zoom_to * 0.94, self.to + vec2(0.0, -40.0));
                }
                self.fit = false;
            }
        }
        self.camera(ui, &resp, doc);

        // Resortes de cada hoja.
        let hold = match &self.drag { Some(Drag::Pages { at, .. }) => Some((&self.picked, *at)), _ => None };
        let targets = self.targets(doc, hold);
        let d = dt(&ctx);
        let mut moving = self.zoom != self.zoom_to || self.pos != self.to;
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let mut stack = 0.0;
        let now = ctx.input(|i| i.time);
        let gone: Vec<u64> = self.views.keys().copied().filter(|id| !doc.pages.iter().any(|p| p.id == *id)).collect();
        for id in gone {
            let v = self.views.remove(&id).unwrap();
            let tex = self.tex.remove(&id).map(|t| t.now);
            self.ghosts.push(Ghost { at: pos2(v.x.0, v.y.0), size: tex.as_ref().map_or(vec2(1.0, 1.4), |t| t.resolution_vec2()), k: v.k.0, ang: v.ang.0, tex, born: now });
        }
        for (i, p) in doc.pages.iter().enumerate() {
            let (mut c, mut k) = targets[i];
            let mut speed = 13.0;
            if let (Some(Drag::Pages { grab, .. }), Some(m), true) = (&self.drag, pointer, self.picked.contains(&p.id)) {
                c = (m - rect.center()) / self.zoom + self.pos - *grab + Vec2::splat(stack * 9.0);
                k *= 1.06;
                stack += 1.0;
                speed = 26.0;
            }
            let fresh = !self.views.contains_key(&p.id);
            let v = self.views.entry(p.id).or_insert(View { x: (c.x, 0.0), y: (c.y + 30.0, 0.0), k: (k * 0.86, 0.0), ang: (p.turns as f32, 0.0), a: (0.0, 0.0) });
            // Las lejanas saltan directo: nadie las ve y evita animar cientos.
            if !fresh && (v.y.0 - c.y).abs() > rect.height() / self.zoom * 3.0 {
                v.y = (c.y, 0.0);
            }
            step(&mut v.x.0, &mut v.x.1, c.x, d, speed, 0.28);
            step(&mut v.y.0, &mut v.y.1, c.y, d, speed, 0.28);
            step(&mut v.k.0, &mut v.k.1, k, d, 15.0, 0.25);
            step(&mut v.ang.0, &mut v.ang.1, p.turns as f32, d, 13.0, 0.3);
            step(&mut v.a.0, &mut v.a.1, 1.0, d, 14.0, 0.0);
            moving |= v.x.1 != 0.0 || v.y.1 != 0.0 || v.k.1 != 0.0 || v.ang.1 != 0.0 || v.a.1 != 0.0;
        }
        if moving {
            ctx.request_repaint();
        }

        let tfs: Vec<Tf> = doc.pages.iter().map(|p| self.tf(p)).collect();
        let visible: Vec<usize> = (0..doc.pages.len()).filter(|i| {
            let (w, h) = doc.pages[*i].shown_size();
            Rect::from_center_size(tfs[*i].c, vec2(w, h) * tfs[*i].k + Vec2::splat(60.0)).intersects(rect)
        }).collect();
        if self.mode == Mode::Edit && !doc.pages.is_empty() {
            let mid = rect.top() + rect.height() * 0.42;
            self.current = visible.iter().copied().min_by_key(|i| {
                let half = doc.pages[*i].shown_size().1 * tfs[*i].k / 2.0;
                ((mid - tfs[*i].c.y).abs() - half).max(0.0) as i64
            }).unwrap_or(self.current).min(doc.pages.len() - 1);
        }

        changed |= self.interact(ui, &resp, doc, &tfs, &visible);

        // Lo arrastrado va arriba de todo.
        let dragging = matches!(self.drag, Some(Drag::Pages { .. }));
        let mut draw_order = visible.clone();
        draw_order.sort_by_key(|i| dragging && self.picked.contains(&doc.pages[*i].id));
        self.ghosts.retain(|g| now - g.born < 0.28);
        for g in &self.ghosts {
            let t = ((now - g.born) / 0.28) as f32;
            let c = rect.center() + (g.at.to_vec2() - self.pos) * self.zoom;
            let h = A4.1 * g.k * self.zoom * (1.0 - 0.35 * ease(t));
            let tf = Tf { c, size: (h * g.size.x / g.size.y, h), k: 1.0, ang: g.ang * std::f32::consts::FRAC_PI_2 + t * 0.12 };
            textured(ui, &tf.quad([0.0, 0.0, tf.size.0, tf.size.1], 0.0), g.tex.as_ref(), Color32::WHITE.gamma_multiply(1.0 - ease(t)));
            ctx.request_repaint();
        }
        let total = doc.pages.len();
        for i in draw_order {
            // Se pudo borrar una página en este mismo cuadro.
            let Some(p) = doc.pages.get(i) else { continue };
            self.paint_page(ui, p, tfs[i], i, total, fonts, moving);
        }
        self.overlay(ui, doc, &tfs, &visible);
        changed |= self.type_over(ui, doc, &tfs, fonts);
        self.request(&ctx, doc, snap, r, &tfs, &visible);
        changed
    }

    fn tf(&self, p: &Page) -> Tf {
        let v = &self.views[&p.id];
        Tf {
            c: self.rect.center() + (vec2(v.x.0, v.y.0) - self.pos) * self.zoom,
            size: p.size,
            k: v.k.0 * self.zoom,
            ang: v.ang.0 * std::f32::consts::FRAC_PI_2,
        }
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
        let bottom = self.targets(doc, None).iter().zip(&doc.pages).map(|((c, k), p)| c.y + p.shown_size().1 * k / 2.0).fold(0.0, f32::max);
        let half = self.rect.size() / 2.0 / self.zoom_to;
        let wide = doc.pages.iter().map(|p| p.shown_size().0).fold(0.0, f32::max) / 2.0;
        let lo = (half.y - 30.0 / self.zoom_to).min(bottom / 2.0);
        self.to.y = self.to.y.clamp(lo, (bottom - half.y + 90.0 / self.zoom_to).max(lo));
        let slack = if self.mode == Mode::Edit { (wide - half.x + 60.0 / self.zoom_to).max(0.0) } else { 0.0 };
        self.to.x = self.to.x.clamp(-slack, slack);
        let t = if theme::calm() { 1.0 } else { 1.0 - (-dt(ctx) * 16.0).exp() };
        self.zoom += (self.zoom_to - self.zoom) * t;
        self.pos += (self.to - self.pos) * t;
        if (self.zoom - self.zoom_to).abs() < self.zoom_to * 0.0006 { self.zoom = self.zoom_to }
        if (self.pos - self.to).length() * self.zoom < 0.15 { self.pos = self.to }
    }
    pub fn zoom_by(&mut self, f: f32, at: Option<Pos2>) {
        let z = (self.zoom_to * f).clamp(0.12, 8.0);
        if let Some(m) = at {
            // El punto bajo el puntero queda quieto.
            let v = m - self.rect.center();
            self.to += v / self.zoom_to - v / z;
        }
        self.zoom_to = z;
    }

    fn request(&mut self, ctx: &egui::Context, doc: &Doc, snap: &Arc<Doc>, r: &Renderer, tfs: &[Tf], visible: &[usize]) {
        let mut want = vec![];
        let pass = ctx.cumulative_pass_nr();
        let side = ctx.input(|i| i.max_texture_side) as f32;
        let near = |i: &usize| self.current.abs_diff(*i);
        let mut order = visible.to_vec();
        order.sort_by_key(near);
        // Las dos vecinas ya quedan listas para cuando se llegue a ellas.
        if self.mode == Mode::Edit {
            order.extend([self.current.wrapping_add(1), self.current.wrapping_sub(1)].into_iter().filter(|i| *i < doc.pages.len() && !visible.contains(i)));
        }
        for i in order {
            let Some(p) = doc.pages.get(i) else { continue };
            for a in p.elements.iter().filter_map(|e| if let Kind::Image { asset } = e.kind { Some(asset) } else { None }) {
                if !self.assets.contains_key(&a) {
                    want.extend(doc.assets.get(&a).map(|x| Want::Asset(a, x.clone())));
                }
            }
            if let PageKind::Pdf { src, index } = p.kind {
                if self.mode == Mode::Edit && !self.contents.contains_key(&(src, index)) {
                    want.extend(doc.sources.get(&src).map(|s| Want::Content(src, index, s.clone())));
                }
            }
            let k = tfs[i].k / self.zoom * self.zoom_to * ctx.pixels_per_point();
            let max = (side.min(8192.0) / p.size.0.max(p.size.1)).min((24e6 / (p.size.0 * p.size.1)).sqrt());
            let s = [0.2f32, 0.4, 0.75, 1.0, 1.5, 2.0, 3.0, 4.5, 7.0].into_iter().find(|s| *s >= k * 0.98).unwrap_or(9.0).min(max);
            let key = Key { page: p.id, hash: page_hash(p), scale: (s * 100.0) as u32 };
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
        let first = self.current.saturating_sub(20);
        for p in doc.pages.iter().skip(first).take(60) {
            if !self.tex.contains_key(&p.id) && !self.errors.contains_key(&p.id) && !matches!(p.kind, PageKind::Blank) {
                want.push(Want::Page(Key { page: p.id, hash: page_hash(p), scale: 40 }, snap.clone(), Box::new(p.clone())));
            }
        }
        r.want(want);
        if self.tex.len() > 90 {
            let mut seen: Vec<u64> = self.tex.values().map(|t| t.seen).collect();
            seen.sort_unstable();
            let cut = seen[seen.len() - 70];
            self.tex.retain(|_, t| t.seen >= cut);
        }
    }

    fn paint_page(&self, ui: &Ui, p: &Page, tf: Tf, i: usize, total: usize, fonts: &mut Fonts, moving: bool) {
        let c = pal();
        let v = &self.views[&p.id];
        let alpha = v.a.0.clamp(0.0, 1.0);
        let (w, h) = p.shown_size();
        let up = Rect::from_center_size(tf.c, vec2(w, h) * tf.k);
        let picked = self.mode == Mode::Organize && self.picked.contains(&p.id);
        let held = picked && matches!(self.drag, Some(Drag::Pages { .. }));
        let settled = (v.ang.0 - v.ang.0.round()).abs() < 0.03;
        if settled {
            let s = if held { theme::shadow(38, 18, 0.32) } else { theme::shadow(20, 6, 0.13) };
            ui.painter().add(egui::Shadow { color: s.color.gamma_multiply(alpha), ..s }.as_shape(up, 2));
        }
        let quad = tf.quad([0.0, 0.0, p.size.0, p.size.1], 0.0);
        let white = Color32::WHITE.gamma_multiply(alpha);
        ui.painter().add(Shape::convex_polygon(quad.to_vec(), white, Stroke::NONE));
        let now = ui.input(|i| i.time);
        match self.tex.get(&p.id) {
            Some(t) => {
                let f = if theme::calm() || matches!(self.drag, Some(Drag::Move { .. } | Drag::Size { .. })) { 1.0 } else { ((now - t.born) as f32 / 0.18).clamp(0.0, 1.0) };
                if f < 1.0 {
                    if let Some(o) = &t.old { textured(ui, &quad, Some(o), white) }
                    ui.ctx().request_repaint();
                }
                textured(ui, &quad, Some(&t.now), white.gamma_multiply(if t.old.is_some() || t.key.scale > 100 { f.max(0.001) } else { ease(f) }));
            }
            None if self.errors.contains_key(&p.id) => {
                ui.painter().text(tf.c, Align2::CENTER_CENTER, format!("{}\n{}", egui_phosphor::regular::WARNING, self.errors[&p.id]), theme::body(13.0), c.red);
            }
            None if !matches!(p.kind, PageKind::Blank) => {
                // Renglones que laten mientras se dibuja.
                for k in 0..7 {
                    let a = 0.5 + 0.5 * ((now as f32 * 4.0) - k as f32 * 0.6).sin();
                    let (y, len) = (0.1 + k as f32 * 0.055, [0.5, 0.8, 0.76, 0.8, 0.62, 0.78, 0.4][k]);
                    let q = tf.quad([p.size.0 * 0.1, p.size.1 * y, p.size.0 * len, p.size.1 * 0.018], 0.0);
                    ui.painter().add(Shape::convex_polygon(q.to_vec(), Color32::from_gray(226).gamma_multiply(alpha * (0.4 + 0.6 * a)), Stroke::NONE));
                }
                ui.ctx().request_repaint();
            }
            None => {}
        }

        let clip = if settled { ui.clip_rect().intersect(up) } else { ui.clip_rect() };
        let painter = ui.painter().with_clip_rect(clip);
        for e in &p.elements {
            if matches!(&self.typing, Some(Typing::El { id, .. }) if *id == e.id) {
                continue;
            }
            self.paint_element(&painter, tf, e, i + 1, total, fonts, moving, alpha);
        }
        if self.mode == Mode::Organize {
            let n = pos2(up.center().x, up.bottom() + 17.0);
            let a = ui.ctx().animate_bool_with_time(Id::unique(("sel", p.id)), picked, 0.14);
            if a > 0.0 {
                ui.painter().rect_stroke(up.expand(2.0 + 3.0 * a), 5, Stroke::new(2.5 * a, c.blue), StrokeKind::Outside);
                ui.painter().rect_filled(Rect::from_center_size(n, vec2(34.0, 21.0) * (0.7 + 0.3 * a)), 11, c.blue.gamma_multiply(a));
            }
            ui.painter().text(n, Align2::CENTER_CENTER, i + 1, theme::strong(13.0), mix(c.muted, c.surface, a).gamma_multiply(alpha));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_element(&self, painter: &egui::Painter, tf: Tf, e: &Element, n: usize, total: usize, fonts: &mut Fonts, moving: bool, alpha: f32) {
        let op = e.opacity * alpha;
        let [x, y, w, h] = e.rect;
        let c = vec2(x + w / 2.0, y + h / 2.0);
        let at = |lx: f32, ly: f32| {
            let p = c + turn(vec2(lx - w / 2.0, ly - h / 2.0), e.angle.to_radians());
            tf.to(p.x, p.y)
        };
        let fill = |col: Color32| Shape::convex_polygon(tf.quad(e.rect, e.angle).to_vec(), col, Stroke::NONE);
        match &e.kind {
            Kind::Object { .. } | Kind::Adjust { .. } => {}
            Kind::Image { asset } => match self.assets.get(asset) {
                Some(Some(t)) => {
                    painter.add(mesh(&tf.quad(e.rect, e.angle), t, Color32::WHITE.gamma_multiply(op)));
                }
                _ => { painter.add(fill(Color32::from_gray(228).gamma_multiply(op))); }
            },
            Kind::Highlight { color } => { painter.add(fill(rgb(*color).gamma_multiply(0.42 * op))); }
            Kind::Redact => { painter.add(fill(Color32::BLACK.gamma_multiply(alpha))); }
            Kind::Ink { strokes, color, width } => {
                let col = rgb(*color).gamma_multiply(op);
                for s in strokes.iter() {
                    ink(painter, s.iter().map(|p| (at(p[0] * w, p[1] * h), width * p[2] * tf.k)), col);
                }
            }
            Kind::Shape { shape, stroke, width, fill: inner, flip } => {
                let st = Stroke::new(width * tf.k, stroke.map_or(Color32::TRANSPARENT, |c| rgb(c).gamma_multiply(op)));
                for o in export::shape_lines(*shape, w as f64, h as f64, *width as f64, *flip) {
                    let closed = match o {
                        Outline::Poly(pts) => {
                            let pts: Vec<_> = pts.iter().map(|p| (at(p.0 as f32, p.1 as f32), st.width)).collect();
                            ink(painter, pts.into_iter(), st.color);
                            continue;
                        }
                        Outline::Rect => vec![at(0.0, 0.0), at(w, 0.0), at(w, h), at(0.0, h)],
                        Outline::Ellipse => (0..72).map(|i| { let a = i as f32 / 72.0 * std::f32::consts::TAU; at(w / 2.0 * (1.0 + a.cos()), h / 2.0 * (1.0 + a.sin())) }).collect(),
                    };
                    if let Some(f) = inner { painter.add(Shape::convex_polygon(closed.clone(), rgb(*f).gamma_multiply(op), Stroke::NONE)); }
                    if stroke.is_some() && *width > 0.0 { painter.add(Shape::closed_line(closed, st)); }
                }
            }
            Kind::Text { text, style } => {
                if let Some(b) = style.bg { painter.add(fill(rgb(b).gamma_multiply(op))); }
                let fam = fonts.family(painter.ctx(), &style.font);
                let face = fonts::face(&style.font);
                let col = rgb(style.color).gamma_multiply(op);
                let ang = tf.ang + e.angle.to_radians();
                // Mientras la cámara se mueve se reusan tamaños redondos: no se rehace el atlas de letras en cada cuadro.
                let real = style.size * tf.k;
                let q = if moving { 2f32.powf((real.log2() * 2.0).round() / 2.0) } else { real }.clamp(1.0, 400.0);
                for (line, lx, base, lw) in export::text_lines(style, &expand(text, n, total), w) {
                    if line.trim().is_empty() { continue }
                    let g = galley(painter, &line, fam.clone(), q, col, lw * q / style.size);
                    let asc = g.rows.first().and_then(|r| r.glyphs.first()).map_or(face.ascent * q, |g| g.pos.y);
                    let p = at(lx, base) - turn(vec2(0.0, asc * real / q), ang);
                    let mut t = TextShape::new(Pos2::ZERO, g, col).with_angle(ang);
                    t.transform(TSTransform::new(p.to_vec2(), real / q));
                    painter.add(t);
                    if style.underline {
                        let th = style.size * style.line * 0.05;
                        painter.line_segment([at(lx, base + th * 1.9), at(lx + lw, base + th * 1.9)], Stroke::new(th * tf.k, col));
                    }
                }
            }
        }
    }

    fn overlay(&self, ui: &Ui, doc: &Doc, tfs: &[Tf], visible: &[usize]) {
        let c = pal();
        let paint = ui.painter();
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let line = |r: [f32; 4], tf: Tf, a: f32, s: Stroke| { paint.add(Shape::closed_line(tf.quad(r, a).to_vec(), s)); };
        for i in visible.iter().copied().filter(|i| *i < doc.pages.len()) {
            let (p, tf) = (&doc.pages[i], tfs[i]);
            // Aviso suave de qué se puede tocar.
            if self.mode == Mode::Edit && self.tool == Tool::Select && self.drag.is_none() && self.typing.is_none() {
                if let Some(m) = pointer.filter(|m| self.rect.contains(*m) && ui.ctx().layer_id_at(*m) == Some(ui.layer_id())) {
                    let b = tf.back(m);
                    if let Some(s) = self.hit(p, b, 3.0 / tf.k).filter(|s| self.sel != Some((p.id, *s))) {
                        if let Some((r, a)) = self.sel_rect(p, s) {
                            line(r, tf, a, Stroke::new(1.3, c.blue.gamma_multiply(0.65)));
                        }
                    }
                }
            }
            if let Some((r, a)) = self.sel.filter(|s| s.0 == p.id).and_then(|s| self.sel_rect(p, s.1)) {
                let r = padded(r, tf);
                if self.typing.is_none() {
                    line(r, tf, a, Stroke::new(1.6, c.blue));
                    let is_el = matches!(self.sel, Some((_, Sel::El(_))));
                    for (hx, hy) in handles(is_el) {
                        let at = handle_pos(tf, r, a, hx, hy);
                        let near = pointer.is_some_and(|m| m.distance(at) < 11.0);
                        paint.circle(at, if near { 6.0 } else { 4.6 }, Color32::WHITE, Stroke::new(1.8, c.blue));
                    }
                    if is_el {
                        let (from, k) = spin_pos(tf, r, a);
                        paint.line_segment([from, k], Stroke::new(1.3, c.blue));
                        paint.circle(k, 7.5, c.blue, Stroke::new(1.5, Color32::WHITE));
                        paint.text(k, Align2::CENTER_CENTER, egui_phosphor::regular::ARROW_CLOCKWISE, theme::body(10.0), Color32::WHITE);
                    }
                }
            }
            if let Some((id, r)) = self.crop.filter(|c| c.0 == p.id) {
                let _ = id;
                let (w, h) = p.size;
                let dark = Color32::from_black_alpha(125);
                for q in [[0.0, 0.0, w, r[1]], [0.0, r[1] + r[3], w, h - r[1] - r[3]], [0.0, r[1], r[0], r[3]], [r[0] + r[2], r[1], w - r[0] - r[2], r[3]]] {
                    if q[2] > 0.0 && q[3] > 0.0 { paint.add(Shape::convex_polygon(tf.quad(q, 0.0).to_vec(), dark, Stroke::NONE)); }
                }
                line(r, tf, 0.0, Stroke::new(2.0, Color32::WHITE));
                for t in [1.0 / 3.0, 2.0 / 3.0] {
                    paint.line_segment([tf.to(r[0] + r[2] * t, r[1]), tf.to(r[0] + r[2] * t, r[1] + r[3])], Stroke::new(1.0, Color32::from_white_alpha(120)));
                    paint.line_segment([tf.to(r[0], r[1] + r[3] * t), tf.to(r[0] + r[2], r[1] + r[3] * t)], Stroke::new(1.0, Color32::from_white_alpha(120)));
                }
            }
            if let Some(Drag::Draw { page, pts }) = self.drag.as_ref().filter(|_| true) {
                if *page == p.id && !pts.is_empty() {
                    let (a, b) = (Vec2::from(pts[0]), Vec2::from(*pts.last().unwrap()));
                    let r = norm(a, b);
                    let quad = tf.quad(r, 0.0).to_vec();
                    match self.tool {
                        Tool::Pen => ink(paint, pts.iter().map(|q| (tf.to(q[0], q[1]), self.style.width * tf.k)), rgb(self.style.color)),
                        Tool::Marker => { paint.add(Shape::convex_polygon(quad, rgb(self.style.marker).gamma_multiply(0.42), Stroke::NONE)); }
                        Tool::Redact => { paint.add(Shape::convex_polygon(quad, Color32::from_black_alpha(210), Stroke::NONE)); }
                        Tool::Shape(s) => {
                            let e = self.shape(0, s, a, b);
                            self.paint_element_plain(paint, tf, &e);
                        }
                        _ => { paint.add(Shape::closed_line(quad, Stroke::new(1.5, c.blue))); }
                    }
                }
            }
        }
        if let (Tool::Stamp, Some((kind, size)), Some(m)) = (self.tool, &self.stamp, pointer.filter(|m| self.rect.contains(*m))) {
            if let Some(i) = visible.iter().find(|i| doc.pages.get(**i).is_some_and(|p| over(p, &tfs[**i], m))) {
                let tf = Tf { c: m, size: (size.x, size.y), k: tfs[*i].k, ang: 0.0 };
                let e = Element { opacity: 0.75, ..Element::new(0, [0.0, 0.0, size.x, size.y], kind.clone()) };
                self.paint_element_plain(paint, tf, &e);
                paint.add(Shape::closed_line(tf.quad(e.rect, 0.0).to_vec(), Stroke::new(1.3, c.blue)));
            }
        }
    }
    /// Para vistas previas de cosas que no son texto.
    fn paint_element_plain(&self, painter: &egui::Painter, tf: Tf, e: &Element) {
        if let Kind::Text { style, text } = &e.kind {
            painter.text(tf.c, Align2::CENTER_CENTER, text, egui::FontId::new(style.size * tf.k, egui::FontFamily::Name(style.font.as_str().into())), rgb(style.color).gamma_multiply(e.opacity));
            return;
        }
        // Las formas no usan fuentes: alcanza con una familia vacía.
        thread_local!(static NONE: std::cell::RefCell<Option<Fonts>> = const { std::cell::RefCell::new(None) });
        NONE.with(|n| {
            let mut n = n.borrow_mut();
            let f = n.get_or_insert_with(Fonts::none);
            self.paint_element(painter, tf, e, 1, 1, f, true, 1.0);
        });
    }

    pub fn sel_rect(&self, p: &Page, s: Sel) -> Option<([f32; 4], f32)> {
        match s {
            Sel::El(id) => p.elements.iter().find(|e| e.id == id).map(|e| (e.rect, e.angle)),
            Sel::Obj(i) => self.contents_of(p)?.objects.get(i).map(|o| (obj_rect(p, i, o), 0.0)),
        }
    }

    /// Qué hay bajo el puntero: primero lo agregado, después lo original (lo más chico gana).
    fn hit(&self, p: &Page, b: Vec2, pad: f32) -> Option<Sel> {
        if let Some(e) = p.elements.iter().rev().find(|e| inside(e, b, pad)) {
            return Some(Sel::El(e.id));
        }
        let page = p.size.0 * p.size.1;
        self.contents_of(p)?
            .objects
            .iter()
            .enumerate()
            .filter(|(i, _)| !p.edit(*i).is_some_and(|e| e.delete))
            .map(|(i, o)| (i, o, obj_rect(p, i, o)))
            .filter(|(_, _, r)| b.x >= r[0] - pad && b.y >= r[1] - pad && b.x <= r[0] + r[2] + pad && b.y <= r[1] + r[3] + pad)
            .filter(|(_, o, r)| o.kind != ObjKind::Path || r[2] * r[3] < page * 0.9)
            .min_by(|a, b| (a.2[2] * a.2[3]).total_cmp(&(b.2[2] * b.2[3])))
            .map(|(i, ..)| Sel::Obj(i))
    }

    fn shape(&self, id: u64, s: ShapeKind, a: Vec2, b: Vec2) -> Element {
        let mut rect = norm(a, b);
        let mut flip = (a.x > b.x) != (a.y > b.y);
        let mut angle = 0.0;
        if matches!(s, ShapeKind::Line | ShapeKind::Arrow) {
            // Como línea horizontal girada: así la flecha apunta siempre a donde se soltó.
            let (d, m) = (b - a, (a + b) / 2.0);
            let len = d.length().max(1.0);
            rect = [m.x - len / 2.0, m.y - 0.5, len, 1.0];
            angle = d.y.atan2(d.x).to_degrees();
            flip = false;
        }
        Element { angle, ..Element::new(id, rect, Kind::Shape { shape: s, stroke: Some(self.style.color), width: self.style.width, fill: self.style.fill, flip }) }
    }

    fn interact(&mut self, ui: &Ui, resp: &egui::Response, doc: &mut Doc, tfs: &[Tf], visible: &[usize]) -> bool {
        let ctx = ui.ctx().clone();
        let mut changed = false;
        let (m, mods, space) = ctx.input(|i| (i.pointer.interact_pos(), i.modifiers, i.key_down(egui::Key::Space)));
        let Some(m) = m else { return false };
        let under = visible.iter().copied().rev().find(|i| over(&doc.pages[*i], &tfs[*i], m));
        let hovering = resp.hovered() || resp.dragged();
        let pan = self.tool == Tool::Hand || (space && self.typing.is_none());

        if resp.drag_started_by(egui::PointerButton::Middle) || (resp.drag_started() && pan) {
            self.drag = Some(Drag::Pan);
        }
        if let Some(Drag::Pan) = self.drag {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
            let d = resp.drag_delta() / self.zoom;
            self.to -= d;
            self.pos -= d;
            if resp.drag_stopped() { self.drag = None }
            return false;
        }
        if pan && hovering { ctx.set_cursor_icon(CursorIcon::Grab) }
        if pan { return false }

        if self.mode == Mode::Organize {
            return self.organize(&ctx, resp, doc, tfs, under, m, mods);
        }

        // Manijas de lo seleccionado: mandan sobre lo que haya abajo.
        let start = ctx.input(|i| i.pointer.press_origin()).unwrap_or(m);
        let mut grip = None;
        if let (Some((pid, s)), None, Tool::Select) = (self.sel, &self.typing, self.tool) {
            if let Some(i) = visible.iter().copied().find(|i| doc.pages[*i].id == pid) {
                if let Some((r, a)) = self.sel_rect(&doc.pages[i], s) {
                    let q = if self.drag.is_some() || resp.drag_started() { start } else { m };
                    let is_el = matches!(s, Sel::El(_));
                    let o = padded(r, tfs[i]);
                    if is_el && spin_pos(tfs[i], o, a).1.distance(q) < 13.0 {
                        grip = Some((i, r, None));
                    } else if let Some(h) = handles(is_el).into_iter().find(|h| handle_pos(tfs[i], o, a, h.0, h.1).distance(q) < 11.0) {
                        grip = Some((i, r, Some(h)));
                    }
                }
            }
        }
        if hovering && self.drag.is_none() {
            let cur = match (self.tool, grip) {
                (_, Some((_, _, None))) => CursorIcon::Grab,
                (_, Some((_, _, Some((0, _))))) => CursorIcon::ResizeVertical,
                (_, Some((_, _, Some((_, 0))))) => CursorIcon::ResizeHorizontal,
                (_, Some((_, _, Some((x, y))))) => if x == y { CursorIcon::ResizeNwSe } else { CursorIcon::ResizeNeSw },
                (Tool::Text, _) => CursorIcon::Text,
                (Tool::Select, _) => {
                    let h = under.and_then(|i| self.hit(&doc.pages[i], tfs[i].back(m), 3.0 / tfs[i].k));
                    if h.is_some() { CursorIcon::Move } else { CursorIcon::Default }
                }
                (Tool::Stamp, _) => CursorIcon::None,
                _ => CursorIcon::Crosshair,
            };
            if cur != CursorIcon::None || under.is_some() { ctx.set_cursor_icon(cur) }
        }

        let begin = resp.drag_started_by(egui::PointerButton::Primary);
        if begin {
            let at = visible.iter().copied().rev().find(|i| over(&doc.pages[*i], &tfs[*i], start));
            if let (Some((i, r, h)), Some((pid, s))) = (grip, self.sel) {
                let size = match s { Sel::El(id) => doc.pages[i].elements.iter().find(|e| e.id == id).and_then(|e| if let Kind::Text { style, .. } = &e.kind { Some(style.size) } else { None }).unwrap_or(0.0), _ => 0.0 };
                self.drag = Some(match (h, s) {
                    (None, Sel::El(id)) => Drag::Spin { page: pid, id },
                    (h, s) => Drag::Size { page: pid, handle: h.unwrap_or((1, 1)), rect: r, size, sel: s },
                });
            } else if let Some(i) = at {
                let (p, b) = (&doc.pages[i], tfs[i].back(start));
                match self.tool {
                    Tool::Select => {
                        // Si ya hay algo elegido bajo el puntero, se mueve eso.
                        let keep = self.sel.filter(|s| s.0 == p.id).filter(|s| self.sel_rect(p, s.1).is_some_and(|(r, _)| Rect::from_min_size(pos2(r[0], r[1]), vec2(r[2], r[3])).expand(3.0).contains(b.to_pos2())));
                        let s = keep.map(|s| s.1).or_else(|| self.hit(p, b, 3.0 / tfs[i].k));
                        self.sel = s.map(|s| (p.id, s));
                        self.drag = Some(match s {
                            Some(s) => Drag::Move { page: p.id, from: b, rect: self.sel_rect(p, s).unwrap().0, sel: s, moved: false },
                            None => Drag::Pan,
                        });
                    }
                    Tool::Stamp | Tool::Text | Tool::Hand => {}
                    _ => self.drag = Some(Drag::Draw { page: p.id, pts: vec![b.into()] }),
                }
            } else {
                self.sel = None;
                self.drag = Some(Drag::Pan);
            }
        }

        if resp.dragged() {
            changed |= self.drag_on(&ctx, doc, tfs, m, mods);
        }
        if resp.drag_stopped() {
            changed |= self.drop(doc);
        }

        if resp.double_clicked() && self.tool == Tool::Select {
            if let Some(i) = under {
                if let Some(s) = self.hit(&doc.pages[i], tfs[i].back(m), 3.0 / tfs[i].k) {
                    self.start_typing(doc, i, s);
                }
            }
        } else if resp.clicked() {
            let was_typing = self.typing.is_some();
            match (self.tool, under) {
                (Tool::Text, Some(i)) if !was_typing => {
                    let b = tfs[i].back(m);
                    let id = doc.id();
                    let style = self.style.text.clone();
                    let h = style.size * style.line;
                    let w = (220.0f32).min(doc.pages[i].shown_size().0 - 20.0);
                    // Con la hoja girada, el texto nace derecho para quien mira.
                    let angle = -(doc.pages[i].turns.rem_euclid(4) as f32) * 90.0;
                    let c = b + turn(vec2(w / 2.0, 0.0), angle.to_radians());
                    doc.pages[i].elements.push(Element { angle, ..Element::new(id, [c.x - w / 2.0, c.y - h / 2.0, w, h], Kind::Text { text: String::new(), style }) });
                    self.sel = Some((doc.pages[i].id, Sel::El(id)));
                    self.typing = Some(Typing::El { page: doc.pages[i].id, id });
                    self.typing_focus = true;
                    self.tool = Tool::Select;
                    changed = true;
                }
                (Tool::Stamp, Some(i)) => {
                    if let Some((kind, size)) = self.stamp.take() {
                        let b = tfs[i].back(m);
                        let id = doc.id();
                        let angle = -(doc.pages[i].turns.rem_euclid(4) as f32) * 90.0;
                        doc.pages[i].elements.push(Element { angle, ..Element::new(id, [b.x - size.x / 2.0, b.y - size.y / 2.0, size.x, size.y], kind) });
                        self.sel = Some((doc.pages[i].id, Sel::El(id)));
                        changed = true;
                    }
                    self.tool = Tool::Select;
                }
                (Tool::Shape(s @ (ShapeKind::Check | ShapeKind::Cross)), Some(i)) => {
                    let b = tfs[i].back(m);
                    let id = doc.id();
                    let mut e = self.shape(id, s, b - Vec2::splat(8.0), b + Vec2::splat(8.0));
                    if let Kind::Shape { flip, .. } = &mut e.kind { *flip = false }
                    doc.pages[i].elements.push(e);
                    changed = true;
                }
                (Tool::Select, u) => self.sel = u.and_then(|i| self.hit(&doc.pages[i], tfs[i].back(m), 3.0 / tfs[i].k).map(|s| (doc.pages[i].id, s))),
                _ => {}
            }
        }
        changed
    }

    pub fn start_typing(&mut self, doc: &Doc, i: usize, s: Sel) {
        let p = &doc.pages[i];
        self.typing = match s {
            Sel::El(id) if p.elements.iter().any(|e| e.id == id && matches!(e.kind, Kind::Text { .. })) => Some(Typing::El { page: p.id, id }),
            Sel::Obj(obj) => self.contents_of(p).and_then(|c| c.objects.get(obj)).and_then(|o| match &o.kind {
                ObjKind::Text { text, .. } => {
                    let text = p.edit(obj).and_then(|e| e.text.clone()).unwrap_or_else(|| text.trim_end().to_string());
                    Some(Typing::Obj { page: p.id, obj, before: text.clone(), text })
                }
                _ => None,
            }),
            _ => None,
        };
        self.typing_focus = self.typing.is_some();
        self.sel = Some((p.id, s));
    }

    fn drag_on(&mut self, ctx: &egui::Context, doc: &mut Doc, tfs: &[Tf], m: Pos2, mods: egui::Modifiers) -> bool {
        let page = match &self.drag {
            Some(Drag::Move { page, .. } | Drag::Size { page, .. } | Drag::Spin { page, .. } | Drag::Draw { page, .. }) => *page,
            _ => return false,
        };
        let Some(i) = doc.pages.iter().position(|p| p.id == page) else { return false };
        let b = tfs[i].back(m);
        let xf = doc.pages[i].xf;
        let pc = self.contents_of(&doc.pages[i]).cloned();
        let orig = |s: Sel| if let Sel::Obj(o) = s { pc.as_ref().and_then(|c| c.objects.get(o)).map(|o| o.rect) } else { None };
        match self.drag.as_mut().unwrap() {
            Drag::Move { from, rect, sel, moved, .. } => {
                let mut d = b - *from;
                if mods.shift { if d.x.abs() > d.y.abs() { d.y = 0.0 } else { d.x = 0.0 } }
                *moved |= d.length() > 0.5;
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                let (mut x, mut y) = (rect[0] + d.x, rect[1] + d.y);
                // Imán al centro de la hoja.
                let (w, h) = doc.pages[i].size;
                let snap = 5.0 / tfs[i].k;
                if !mods.alt {
                    if (x + rect[2] / 2.0 - w / 2.0).abs() < snap { x = (w - rect[2]) / 2.0 }
                    if (y + rect[3] / 2.0 - h / 2.0).abs() < snap { y = (h - rect[3]) / 2.0 }
                }
                match *sel {
                    Sel::El(id) => if let Some(e) = doc.pages[i].elements.iter_mut().find(|e| e.id == id) { (e.rect[0], e.rect[1]) = (x, y) },
                    Sel::Obj(o) => if let Some(r) = orig(*sel) {
                        doc.pages[i].edit_mut(o).d = ((x - xf.dx) / xf.s - r[0], (y - xf.dy) / xf.s - r[1]);
                    },
                }
                true
            }
            Drag::Spin { id, .. } => {
                if let Some(e) = doc.pages[i].elements.iter_mut().find(|e| e.id == *id) {
                    let c = e.center();
                    let v = b - vec2(c.0, c.1);
                    let mut a = v.x.atan2(-v.y).to_degrees();
                    let near = (a / 45.0).round() * 45.0;
                    if mods.shift || (a - near).abs() < 4.0 { a = near }
                    e.angle = a;
                }
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                true
            }
            Drag::Size { handle: (hx, hy), rect, size, sel, .. } => {
                let (hx, hy, rect, size, sel) = (*hx as f32, *hy as f32, *rect, *size, *sel);
                let el = if let Sel::El(id) = sel { doc.pages[i].elements.iter().find(|e| e.id == id) } else { None };
                let ang = el.map_or(0.0, |e| e.angle).to_radians();
                let is_text = el.is_some_and(|e| matches!(e.kind, Kind::Text { .. }));
                let free = el.is_some_and(|e| matches!(e.kind, Kind::Shape { .. } | Kind::Highlight { .. } | Kind::Redact)) != mods.shift;
                let native_text = matches!(sel, Sel::Obj(_));
                let c = vec2(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
                let half = vec2(rect[2], rect[3]) / 2.0;
                // La esquina opuesta queda fija, aun con el elemento girado.
                let fixed = vec2(-hx * half.x, -hy * half.y);
                let v = turn(b - c, -ang) - fixed - vec2(hx, hy) * AIR / tfs[i].k;
                let mut w = if hx != 0.0 { (v.x * hx).max(4.0) } else { rect[2] };
                let mut h = if hy != 0.0 { (v.y * hy).max(if rect[3] <= 1.0 { rect[3] } else { 4.0 }) } else { rect[3] };
                if hx != 0.0 && hy != 0.0 && (!free || native_text) {
                    let k = (w / rect[2]).max(h / rect[3]).max(0.05);
                    (w, h) = (rect[2] * k, rect[3] * k);
                }
                let nc = c + turn(fixed + vec2(if hx != 0.0 { hx * w / 2.0 } else { 0.0 }, if hy != 0.0 { hy * h / 2.0 } else { 0.0 }), ang);
                let new = [nc.x - w / 2.0, nc.y - h / 2.0, w, h];
                match sel {
                    Sel::El(id) => if let Some(e) = doc.pages[i].elements.iter_mut().find(|e| e.id == id) {
                        e.rect = new;
                        if is_text {
                            if let Kind::Text { style, text } = &mut e.kind {
                                if hx != 0.0 && hy != 0.0 { style.size = (size * h / rect[3]).clamp(2.0, 800.0) }
                                e.rect[3] = export::text_height(style, text, w);
                            }
                        }
                    },
                    Sel::Obj(o) => if let Some(r) = orig(sel) {
                        let e = doc.pages[i].edit_mut(o);
                        e.s = (w / xf.s / r[2].max(0.01), h / xf.s / r[3].max(0.01));
                        e.d = ((new[0] - xf.dx) / xf.s - r[0], (new[1] - xf.dy) / xf.s - r[1]);
                    },
                }
                true
            }
            Drag::Draw { pts, .. } => {
                let mut b = b;
                if mods.shift && self.tool != Tool::Pen {
                    let d = b - Vec2::from(pts[0]);
                    let s = d.x.abs().max(d.y.abs());
                    b = Vec2::from(pts[0]) + if matches!(self.tool, Tool::Shape(ShapeKind::Line | ShapeKind::Arrow)) {
                        let a = (d.angle() / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
                        Vec2::angled(a) * d.length()
                    } else { vec2(s * d.x.signum(), s * d.y.signum()) };
                }
                if self.tool == Tool::Pen {
                    if (Vec2::from(*pts.last().unwrap()) - b).length_sq() > (1.2 / tfs[i].k).powi(2) { pts.push(b.into()) }
                } else {
                    pts.truncate(1);
                    pts.push(b.into());
                }
                ctx.request_repaint();
                false
            }
            _ => false,
        }
    }

    fn drop(&mut self, doc: &mut Doc) -> bool {
        let Some(Drag::Draw { page, pts }) = self.drag.take() else { return false };
        let Some(i) = doc.pages.iter().position(|p| p.id == page) else { return false };
        let (a, b) = (Vec2::from(pts[0]), Vec2::from(*pts.last().unwrap()));
        let r = norm(a, b);
        if self.tool != Tool::Pen && r[2].hypot(r[3]) < 3.0 {
            return false;
        }
        let id = doc.id();
        let el = |id, kind, rect| Element::new(id, rect, kind);
        match self.tool {
            Tool::Pen => {
                if let Some((strokes, rect)) = normalize(&[pts]) {
                    doc.pages[i].elements.push(el(id, Kind::Ink { strokes: strokes.into(), color: self.style.color, width: self.style.width }, rect));
                }
            }
            Tool::Marker => {
                // Si hay renglones debajo, se resaltan ellos y no el rectángulo suelto.
                let color = self.style.marker;
                let p = &doc.pages[i];
                let mut rows: Vec<[f32; 4]> = self.contents_of(p).map(|c| c.objects.iter().enumerate().filter(|(k, o)| matches!(o.kind, ObjKind::Text { .. }) && !p.edit(*k).is_some_and(|e| e.delete)).map(|(k, o)| obj_rect(p, k, o)).collect()).unwrap_or_default();
                rows.retain(|t| { let m = t[1] + t[3] / 2.0; m > r[1] - t[3] * 0.35 && m < r[1] + r[3] + t[3] * 0.35 && t[0] < r[0] + r[2] && t[0] + t[2] > r[0] });
                if rows.is_empty() {
                    doc.pages[i].elements.push(el(id, Kind::Highlight { color }, r));
                }
                for t in rows {
                    let (x0, x1) = (t[0].max(r[0]), (t[0] + t[2]).min(r[0] + r[2]));
                    let id = doc.id();
                    doc.pages[i].elements.push(el(id, Kind::Highlight { color }, [x0 - 1.0, t[1] - 0.5, x1 - x0 + 2.0, t[3] + 1.0]));
                }
            }
            Tool::Redact => doc.pages[i].elements.push(el(id, Kind::Redact, r)),
            Tool::Crop => { self.crop = Some((page, clamp_rect(r, doc.pages[i].size))); return false }
            Tool::Shape(s) => {
                let e = self.shape(id, s, a, b);
                doc.pages[i].elements.push(e);
                self.sel = Some((page, Sel::El(id)));
                self.tool = Tool::Select;
            }
            _ => return false,
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn organize(&mut self, ctx: &egui::Context, resp: &egui::Response, doc: &mut Doc, tfs: &[Tf], under: Option<usize>, m: Pos2, mods: egui::Modifiers) -> bool {
        if under.is_some() && resp.hovered() { ctx.set_cursor_icon(if self.drag.is_some() { CursorIcon::Grabbing } else { CursorIcon::Grab }) }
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
            let w = (m - self.rect.center()) / self.zoom + self.pos;
            let cols = ((self.rect.width() / self.zoom_to - 24.0) / CELL.x).floor().max(1.0);
            let row = (w.y / CELL.y).floor().max(0.0);
            let col = (w.x / CELL.x + cols / 2.0).floor().clamp(0.0, cols - 1.0);
            *at = ((row * cols + col) as usize).min(doc.pages.len() - self.picked.len().min(doc.pages.len()));
            // Cerca del borde, la mesa se corre sola.
            let edge = 60.0;
            let push = if m.y < self.rect.top() + edge { m.y - self.rect.top() - edge } else if m.y > self.rect.bottom() - edge { m.y - self.rect.bottom() + edge } else { 0.0 };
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

    /// Editor de texto sobre la hoja.
    fn type_over(&mut self, ui: &mut Ui, doc: &mut Doc, tfs: &[Tf], fonts: &mut Fonts) -> bool {
        let Some(mut typing) = self.typing.take() else { return false };
        let ctx = ui.ctx().clone();
        let (page, id) = match &typing { Typing::El { page, id } => (*page, *id), Typing::Obj { page, obj, .. } => (*page, *obj as u64) };
        let Some(i) = doc.pages.iter().position(|p| p.id == page) else { return false };
        let tf = tfs[i];
        let edit_id = Id::unique(("escribir", page, id));
        let mut changed = false;
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let c = pal();
        let ring = |ui: &Ui, r: Rect| { ui.painter().rect_stroke(r.expand(4.0), 4, Stroke::new(1.8, c.blue), StrokeKind::Outside); };
        let r = match &mut typing {
            Typing::El { id, .. } => {
                let Some(e) = doc.pages[i].elements.iter_mut().find(|e| e.id == *id) else { return false };
                let center = e.center();
                let Kind::Text { text, style } = &mut e.kind else { return false };
                let fam = fonts.family(&ctx, &style.font);
                let size = style.size * tf.k;
                let c0 = tf.to(center.0, center.1);
                let rect = Rect::from_center_size(c0, vec2(e.rect[2], e.rect[3]) * tf.k);
                if let Some(b) = style.bg { ui.painter().rect_filled(rect, 0, rgb(b)); }
                ring(ui, rect);
                let lh = style.size * style.line * tf.k;
                let (col, al) = (rgb(style.color), match style.align { Align::Left => egui::Align::LEFT, Align::Center => egui::Align::Center, Align::Right => egui::Align::RIGHT });
                let mut layout = |ui: &Ui, s: &dyn egui::TextBuffer, w: f32| {
                    let mut j = LayoutJob::default();
                    j.halign = al;
                    j.wrap.max_width = w;
                    j.append(s.as_str(), 0.0, egui::TextFormat { font_id: egui::FontId::new(size, fam.clone()), color: col, line_height: Some(lh), ..Default::default() });
                    ui.fonts_mut(|f| f.layout_job(j))
                };
                ui.visuals_mut().text_cursor.stroke = Stroke::new(2.0, c.blue);
                let out = ui.put(rect, egui::TextEdit::multiline(text).id(edit_id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).desired_width(rect.width()).desired_rows(1).align(Align2([al, egui::Align::TOP])).layouter(&mut layout));
                if out.changed() {
                    let h = export::text_height(style, text, e.rect[2]);
                    // Crece hacia abajo, también si está girado.
                    let d = turn(vec2(0.0, (h - e.rect[3]) / 2.0), e.angle.to_radians());
                    e.rect = [e.rect[0] + d.x, e.rect[1] + d.y - (h - e.rect[3]) / 2.0, e.rect[2], h];
                    changed = true;
                }
                out
            }
            Typing::Obj { obj, text, .. } => {
                let Some(o) = self.contents_of(&doc.pages[i]).and_then(|c| c.objects.get(*obj)).cloned() else { return false };
                let ObjKind::Text { font, .. } = &o.kind else { return false };
                let r = obj_rect(&doc.pages[i], *obj, &o);
                let key = fonts::similar(font);
                let fam = fonts.family(&ctx, &key);
                let c0 = tf.to(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
                let size = (r[3] * tf.k * 0.86).max(9.0);
                let w = fonts::width(&fonts::face(&key), size, text) + size;
                let rect = Rect::from_min_size(c0 - vec2(r[2] * tf.k, r[3] * tf.k) / 2.0, vec2(w.max(r[2] * tf.k + 6.0), r[3] * tf.k));
                ui.painter().rect_filled(rect.expand(4.0), 4, Color32::WHITE);
                ring(ui, rect);
                ui.visuals_mut().text_cursor.stroke = Stroke::new(2.0, c.blue);
                ui.put(rect, egui::TextEdit::singleline(text).id(edit_id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).desired_width(rect.width()).font(egui::FontId::new(size, fam)).text_color(Color32::from_rgb(20, 24, 34)))
            }
        };
        if std::mem::take(&mut self.typing_focus) {
            r.request_focus();
            self.typing = Some(typing);
            return changed;
        }
        if !(esc || r.lost_focus() || !r.has_focus()) {
            self.typing = Some(typing);
            return changed;
        }
        // Terminó: un cuadro vacío no se guarda, y un texto original decide con qué fuente queda.
        match typing {
            Typing::El { id, .. } => {
                let p = &mut doc.pages[i];
                let n = p.elements.len();
                p.elements.retain(|e| e.id != id || !matches!(&e.kind, Kind::Text { text, .. } if text.trim().is_empty()));
                changed |= n != p.elements.len();
            }
            Typing::Obj { obj, text, before, .. } if text != before && !esc => {
                self.replace_text(doc, i, obj, &text);
                changed = true;
            }
            _ => {}
        }
        changed
    }

    /// Cambia un texto original. Usa su propia fuente si puede; si no, pasa a ser un cuadro editable.
    pub fn replace_text(&mut self, doc: &mut Doc, i: usize, obj: usize, text: &str) {
        let Some(pc) = self.contents_of(&doc.pages[i]).cloned() else { return };
        if text.trim().is_empty() {
            doc.pages[i].edit_mut(obj).delete = true;
            self.sel = None;
        } else if pc.can_encode(obj, text) {
            doc.pages[i].edit_mut(obj).text = Some(text.into());
        } else {
            self.convert(doc, i, obj, Some(text));
        }
    }

    /// Pasa un texto original a cuadro editable, en el mismo lugar y con la fuente más parecida.
    pub fn convert(&mut self, doc: &mut Doc, i: usize, obj: usize, new: Option<&str>) {
        let Some(o) = self.contents_of(&doc.pages[i]).and_then(|c| c.objects.get(obj)).cloned() else { return };
        let ObjKind::Text { text, font, size, angle } = &o.kind else { return };
        let edit = doc.pages[i].edit(obj).cloned().unwrap_or(ObjEdit::new(obj));
        let r = obj_rect(&doc.pages[i], obj, &o);
        let k = doc.pages[i].xf.s * edit.s.1;
        let text = new.map(str::to_string).or(edit.text.clone()).unwrap_or(text.trim_end().into());
        let style = TextStyle { font: fonts::similar(font), size: size * k, color: edit.color.unwrap_or(o.color), ..Default::default() };
        let face = fonts::face(&style.font);
        let w = fonts::width(&face, style.size, &text) + 2.0;
        let h = style.size * style.line;
        let rect = if angle.abs() < 0.5 {
            let base = (h - (face.ascent - face.descent) * style.size) / 2.0 + face.ascent * style.size;
            [r[0], r[1] + o.ascent * k - base, w, h]
        } else {
            [r[0] + (r[2] - w) / 2.0, r[1] + (r[3] - h) / 2.0, w, h]
        };
        let id = doc.id();
        let p = &mut doc.pages[i];
        p.edit_mut(obj).delete = true;
        p.elements.push(Element { angle: *angle, ..Element::new(id, rect, Kind::Text { text, style }) });
        self.sel = Some((p.id, Sel::El(id)));
    }
}

fn over(p: &Page, tf: &Tf, m: Pos2) -> bool {
    let b = tf.back(m);
    b.x >= 0.0 && b.y >= 0.0 && b.x <= p.size.0 && b.y <= p.size.1
}
fn clamp_rect(r: [f32; 4], (w, h): (f32, f32)) -> [f32; 4] {
    let (x, y) = (r[0].clamp(0.0, w - 8.0), r[1].clamp(0.0, h - 8.0));
    [x, y, (r[0] + r[2]).min(w) - x, (r[1] + r[3]).min(h) - y]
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
/// Aire en pantalla entre lo elegido y su marco, para que las manijas no tapen.
const AIR: f32 = 5.0;
fn padded(r: [f32; 4], tf: Tf) -> [f32; 4] {
    let a = AIR / tf.k;
    [r[0] - a, r[1] - a, r[2] + 2.0 * a, r[3] + 2.0 * a]
}
fn handles(all: bool) -> Vec<(i8, i8)> {
    let mut v = vec![(-1, -1), (1, -1), (1, 1), (-1, 1)];
    if all { v.extend([(0, -1), (1, 0), (0, 1), (-1, 0)]) }
    v
}
fn handle_pos(tf: Tf, r: [f32; 4], a: f32, hx: i8, hy: i8) -> Pos2 {
    let c = vec2(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let p = c + turn(vec2(r[2] / 2.0 * hx as f32, r[3] / 2.0 * hy as f32), a.to_radians());
    tf.to(p.x, p.y)
}
fn spin_pos(tf: Tf, r: [f32; 4], a: f32) -> (Pos2, Pos2) {
    let top = handle_pos(tf, r, a, 0, -1);
    (top, top + turn(vec2(0.0, -26.0), tf.ang + a.to_radians()))
}
fn mesh(q: &[Pos2; 4], t: &TextureHandle, tint: Color32) -> Mesh {
    let mut m = Mesh::with_texture(t.id());
    for (p, uv) in q.iter().zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]) {
        m.vertices.push(egui::epaint::Vertex { pos: *p, uv: uv.into(), color: tint });
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    m
}
fn textured(ui: &Ui, q: &[Pos2; 4], t: Option<&TextureHandle>, tint: Color32) {
    match t {
        Some(t) => ui.painter().add(mesh(q, t, tint)),
        None => ui.painter().add(Shape::convex_polygon(q.to_vec(), tint, Stroke::NONE)),
    };
}
/// Trazo con grosor variable y puntas redondas.
pub fn ink(painter: &egui::Painter, pts: impl Iterator<Item = (Pos2, f32)>, col: Color32) {
    let mut last: Option<(Pos2, f32)> = None;
    let mut run: Vec<Pos2> = vec![];
    let mut w0 = 0.0;
    let flush = |run: &mut Vec<Pos2>, w: f32| {
        if run.len() > 1 { painter.add(Shape::line(std::mem::take(run), Stroke::new(w, col))); }
        run.clear();
    };
    for (p, w) in pts {
        if last.is_none() {
            painter.circle_filled(p, w / 2.0, col);
            w0 = w;
        }
        run.push(p);
        if (w - w0).abs() > w0 * 0.08 {
            flush(&mut run, (w + w0) / 2.0);
            run.push(p);
            w0 = w;
        }
        last = Some((p, w));
    }
    flush(&mut run, w0);
    if let Some((p, w)) = last { painter.circle_filled(p, w / 2.0, col); }
}
/// Texto en un renglón, con el espaciado ajustado para medir igual que en el PDF.
fn galley(painter: &egui::Painter, text: &str, fam: egui::FontFamily, size: f32, col: Color32, want: f32) -> Arc<egui::Galley> {
    let make = |extra: f32| {
        let f = egui::TextFormat { font_id: egui::FontId::new(size, fam.clone()), color: col, extra_letter_spacing: extra, ..Default::default() };
        let mut j = LayoutJob::single_section(text.to_string(), f);
        j.wrap.max_width = f32::INFINITY;
        painter.layout_job(j)
    };
    let g = make(0.0);
    let n = text.chars().count().max(1) as f32;
    let extra = (want - g.size().x) / n;
    if extra.abs() > 0.01 && extra.abs() < size * 0.2 { make(extra) } else { g }
}
/// Suaviza trazos y los lleva a coordenadas 0..1 dentro de su caja.
pub fn normalize(strokes: &[Vec<[f32; 2]>]) -> Option<(Vec<Vec<[f32; 3]>>, [f32; 4])> {
    let all: Vec<_> = strokes.iter().flatten().collect();
    let first = all.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first[0], first[1], first[0], first[1]);
    for p in &all {
        (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
    }
    let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    let out = strokes.iter().filter(|s| !s.is_empty()).map(|s| {
        smooth(s).into_iter().map(|p| [(p[0] - x0) / w, (p[1] - y0) / h, 1.0]).collect()
    }).collect();
    Some((out, [x0, y0, w, h]))
}
/// Catmull-Rom sobre los puntos del mouse.
pub fn smooth(s: &[[f32; 2]]) -> Vec<[f32; 2]> {
    if s.len() < 3 { return s.to_vec() }
    let mut out = vec![s[0]];
    for i in 0..s.len() - 1 {
        let g = |k: isize| s[(i as isize + k).clamp(0, s.len() as isize - 1) as usize];
        let (a, b, c, d) = (g(-1), g(0), g(1), g(2));
        for j in 1..=3 {
            let t = j as f32 / 3.0;
            out.push([0, 1].map(|k| 0.5 * (2.0 * b[k] + (c[k] - a[k]) * t + (2.0 * a[k] - 5.0 * b[k] + 4.0 * c[k] - d[k]) * t * t + (3.0 * b[k] - a[k] - 3.0 * c[k] + d[k]) * t * t * t)));
        }
    }
    out
}
