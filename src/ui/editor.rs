//! Editor: documento, historial, barras y paneles, acomodados al tamaño de la ventana.
mod cmd;
mod find;
mod layers;
mod past;
mod props;
mod read;

use super::canvas::{Canvas, Mode, Sel, Tool, Typing};
use super::cito::{self, Act, Place, Seat};
use super::dialogs::Dialog;
use super::draw::Tf;
use super::jobs::{Renderer, Then};
use super::moves::Flight;
use super::theme::{self, Fonts, mix, pal};
use super::widgets::{self, Dropper, Float, Look, Room, appear, spring};
use crate::app::{App, Intent, Screen};
use crate::core::content::ObjKind;
use crate::core::export;
use crate::core::fonts as docfonts;
use crate::core::images;
use crate::core::model::*;
use crate::core::store;
use cmd::Cmd;
use eframe::egui::{self, Align2, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;
use past::{Label, State, shape_glyph};
use std::path::PathBuf;
use std::sync::Arc;

/// Renglones del panel de capas que no son capas.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Special {
    Base,
    Paper,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Props,
    Layers,
    Past,
}

pub struct Editor {
    pub doc: Doc,
    pub canvas: Canvas,
    pub recent: String,
    pub path: Option<PathBuf>,
    /// Entrada de recientes que esta reemplaza.
    pub replaces: Option<String>,
    render: Renderer,
    snap: Arc<Doc>,
    base: State,
    /// Cada paso guarda cómo estaba todo antes de darlo.
    undo: Vec<(State, Label)>,
    redo: Vec<(State, Label)>,
    /// Ya se olvidaron pasos viejos.
    cut: bool,
    seen_steps: usize,
    dirty: bool,
    unsaved: Option<std::time::Instant>,
    font_filter: String,
    special: Option<Special>,
    /// Lo elegido es un renglón del PDF.
    is_text: bool,
    last_shape: ShapeKind,
    list: layers::List,
    /// Este editor y no otro: `recent` cambia con la primera edición.
    uid: String,
    /// Lo que necesita a la aplicación entera: se hace al terminar el cuadro.
    queue: Vec<Then>,
    tab: Tab,
    low: Tab,
    /// Cajón o bandeja a la vista, cuando el panel no entra fijo.
    open: bool,
    /// Sólo la hoja, sin barras.
    zen: bool,
    /// Cómo le cayó a Cito lo último que pasó.
    mood: Option<Act>,
    /// La barra flotante de más abajo, donde se puede parar.
    shelf: Rect,
    /// El número de hoja que se está escribiendo, y si recién se abrió.
    jump: Option<(String, bool)>,
    finder: find::Finder,
}

/// Quién pide el color cuando el cuentagotas se usa desde la barra.
fn dropper_id() -> Id {
    Id::unique("cuentagotas-editor")
}
fn fresh_id() -> String {
    format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()))
}
/// Las cuatro puntas de una hoja como se la ve: derecha, aunque esté girada.
fn straight(tf: Tf, p: &Page) -> [Pos2; 4] {
    let (w, h) = p.shown_size();
    let r = Rect::from_center_size(tf.c, vec2(w, h) * tf.k);
    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
}
/// Un archivo abierto y sin tocar ocupa siempre el mismo lugar en recientes, por más veces que se abra.
pub fn opened_id(files: &[PathBuf]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    files.hash(&mut h);
    format!("o-{:x}", h.finish())
}
fn state(doc: &Doc) -> State {
    State { pages: doc.pages.clone(), meta: doc.meta.clone(), name: doc.name.clone(), native: doc.native.clone() }
}

impl Editor {
    pub fn new(ctx: &egui::Context, doc: Doc, recent: Option<String>) -> Self {
        Self {
            snap: Arc::new(doc.clone()), base: state(&doc), doc, canvas: Canvas::default(), recent: recent.unwrap_or_else(fresh_id), path: None, replaces: None,
            render: Renderer::new(ctx), undo: vec![], redo: vec![], cut: false, seen_steps: 0, dirty: false, unsaved: None, font_filter: String::new(), special: None,
            is_text: false, last_shape: ShapeKind::Rect, list: Default::default(), uid: fresh_id(), queue: vec![], tab: Tab::Layers, low: Tab::Layers, open: false, zen: false, mood: None, shelf: Rect::NOTHING, jump: None, finder: Default::default(),
        }
    }
    /// El estado actual pasa a ser el punto de partida: no se puede deshacer más atrás.
    pub fn begin(&mut self) {
        self.base = state(&self.doc);
        self.snap = Arc::new(self.doc.clone());
        self.unsaved = Some(std::time::Instant::now());
    }
    /// Avisa que el documento cambió. El paso de historial se cierra cuando se suelta el mouse.
    pub fn touch(&mut self) {
        self.dirty = true;
        self.snap = Arc::new(self.doc.clone());
    }
    fn commit(&mut self) { self.commit_as(None) }
    /// Cierra el paso con un nombre propio, si ya se sabe qué fue.
    fn commit_as(&mut self, label: Option<Label>) {
        self.dirty = false;
        let now = state(&self.doc);
        if now == self.base { return }
        let label = label.unwrap_or_else(|| past::describe(&self.base, &now));
        self.mood = cito::mood(label.glyph);
        self.undo.push((std::mem::replace(&mut self.base, now), label));
        if self.undo.len() > 200 { self.undo.remove(0); self.cut = true }
        self.redo.clear();
        if let Some(rest) = self.recent.strip_prefix("o-") {
            // Primera edición: deja de ser «el archivo abierto» y pasa a ser un trabajo propio.
            self.replaces = Some(format!("o-{rest}"));
            self.recent = fresh_id();
        }
        self.unsaved = Some(std::time::Instant::now());
    }
    fn restore(&mut self, s: State) {
        (self.doc.pages, self.doc.meta, self.doc.name, self.doc.native) = (s.pages.clone(), s.meta.clone(), s.name.clone(), s.native.clone());
        self.base = s;
        self.canvas.typing = None;
        self.canvas.crop = None;
        self.dirty = false;
        self.snap = Arc::new(self.doc.clone());
        self.unsaved = Some(std::time::Instant::now());
    }
    pub fn undo(&mut self) {
        if self.dirty { self.commit() }
        if let Some((s, l)) = self.undo.pop() {
            self.redo.push((state(&self.doc), l));
            self.restore(s);
            self.mood = Some(Act::Rewind(-1));
        }
    }
    pub fn redo(&mut self) {
        if let Some((s, l)) = self.redo.pop() {
            self.undo.push((state(&self.doc), l));
            self.restore(s);
            self.mood = Some(Act::Rewind(1));
        }
    }
    pub fn mark_for_autosave(&mut self) {
        self.unsaved = Some(std::time::Instant::now());
    }
    pub fn needs_autosave(&mut self, now: bool) -> bool {
        if now && self.dirty { self.commit() }
        let due = self.unsaved.is_some_and(|t| now || t.elapsed().as_secs_f32() > 1.5) && !self.doc.pages.is_empty();
        if due { self.unsaved = None }
        due
    }
    /// Deja algo para cuando la aplicación vuelva a tener el editor en la mano.
    fn ask(&mut self, f: impl FnOnce(&mut App, &egui::Context) + Send + 'static) {
        self.queue.push(Box::new(f));
    }
    fn say(&mut self, t: &'static str) {
        self.ask(move |app, _| app.say(t));
    }
    fn fail(&mut self, e: String) {
        self.ask(move |app, _| app.failed(e));
    }

    pub fn stamp_image(&mut self, a: Asset) {
        let k = (220.0 / a.w.max(a.h) as f32).min(1.0);
        let size = vec2(a.w as f32 * k, a.h as f32 * k);
        let name = a.name.clone();
        let id = self.doc.add_asset(a);
        self.snap = Arc::new(self.doc.clone());
        self.stamp(name, Kind::Image { asset: id }, size);
    }
    /// Deja algo pegado al puntero hasta que se elige dónde va.
    pub fn stamp(&mut self, name: String, kind: Kind, size: Vec2) {
        self.canvas.set_mode(Mode::Edit, &self.doc);
        // Todavía no es una capa: el número no se cruza con ninguna.
        let id = u64::MAX - if let Kind::Image { asset } = kind { asset as u64 } else { 0 };
        self.canvas.stamp = Some(Element { name, ..Element::new(id, [0.0, 0.0, size.x, size.y], kind) });
        self.canvas.tool = Tool::Stamp;
        self.canvas.clear();
    }

    /// La hoja con la que se está trabajando: donde está lo elegido o la que se ve.
    fn focus_page(&self) -> usize {
        let i = if self.canvas.sel.is_empty() { None } else { self.canvas.page_of(&self.doc) };
        i.unwrap_or(self.canvas.current).min(self.doc.pages.len().saturating_sub(1))
    }
    /// Páginas sobre las que actúan los botones: las elegidas o la actual.
    pub fn target_pages(&self) -> Vec<usize> {
        if self.canvas.mode == Mode::Organize && !self.canvas.picked.is_empty() {
            return (0..self.doc.pages.len()).filter(|i| self.canvas.picked.contains(&self.doc.pages[*i].id)).collect();
        }
        vec![self.canvas.current.min(self.doc.pages.len().saturating_sub(1))]
    }
    fn delete_pages(&mut self) -> bool {
        let t = self.target_pages();
        if t.len() >= self.doc.pages.len() { return false }
        let mut i = 0;
        self.doc.pages.retain(|_| { i += 1; !t.contains(&(i - 1)) });
        self.canvas.picked.clear();
        self.canvas.current = self.canvas.current.min(self.doc.pages.len() - 1);
        self.touch();
        true
    }
    fn duplicate_pages(&mut self) {
        for i in self.target_pages().into_iter().rev() { self.doc.duplicate_page(i) }
        self.touch();
    }
    fn turn_pages(&mut self, d: i32) {
        for i in self.target_pages() { self.doc.pages[i].turns += d }
        self.touch();
    }
    fn blank_after(&mut self, i: usize) {
        let s = self.doc.pages[i].size;
        let p = self.doc.blank(s.0, s.1);
        self.doc.pages.insert(i + 1, p);
        self.canvas.focus(&self.doc, i + 1);
        self.touch();
    }
    fn apply_crop(&mut self) {
        let Some((pid, r)) = self.canvas.crop.take() else { return };
        if let Some(i) = self.doc.pages.iter().position(|p| p.id == pid) { self.doc.crop(i, r, self.canvas.crop_all) }
        self.canvas.tool = Tool::Select;
        self.canvas.fit();
        self.touch();
    }
    fn is_locked(&self) -> bool {
        let Some(p) = self.canvas.page_of(&self.doc).map(|i| &self.doc.pages[i]) else { return false };
        !self.canvas.sel.is_empty() && self.canvas.sel.iter().all(|s| match s {
            Sel::El(id) => p.elements.iter().find(|e| e.id == *id).is_some_and(|e| e.locked),
            Sel::Obj(o) => p.edit(*o).is_some_and(|e| e.locked),
        })
    }

    /// Color principal de lo elegido, si tiene uno.
    fn color(&self) -> Option<Rgb> {
        let p = &self.doc.pages[self.canvas.page_of(&self.doc)?];
        self.canvas.sel.iter().find_map(|s| match s {
            Sel::El(id) => match &p.elements.iter().find(|e| e.id == *id)?.kind {
                Kind::Text { style, .. } => Some(style.color),
                Kind::Ink { color, .. } | Kind::Highlight { color } | Kind::Adjust { color } => Some(*color),
                Kind::Shape { stroke, fill, .. } => stroke.or(*fill),
                Kind::Object { edit, .. } => edit.color,
                _ => None,
            },
            Sel::Obj(o) => {
                let obj = self.canvas.contents_of(p)?.objects.get(*o)?;
                (!matches!(obj.kind, ObjKind::Image | ObjKind::Group | ObjKind::Shading)).then(|| p.edit(*o).and_then(|e| e.color).unwrap_or(obj.color))
            }
        })
    }
    /// Pinta lo elegido o, si no hay nada, deja el color listo para lo próximo.
    fn paint(&mut self, c: Rgb) {
        let s = &mut self.canvas.style;
        if self.canvas.sel.is_empty() {
            if self.canvas.tool == Tool::Marker { s.marker = c } else { (s.color, s.text.color) = (c, c) }
            return;
        }
        let Some(i) = self.canvas.page_of(&self.doc) else { return };
        let p = &mut self.doc.pages[i];
        for s in self.canvas.sel.clone() {
            match s {
                Sel::El(id) => match p.elements.iter_mut().find(|e| e.id == id).map(|e| &mut e.kind) {
                    Some(Kind::Text { style, .. }) => style.color = c,
                    Some(Kind::Ink { color, .. } | Kind::Highlight { color } | Kind::Adjust { color }) => *color = c,
                    Some(Kind::Shape { stroke, fill, .. }) => if stroke.is_some() { *stroke = Some(c) } else { *fill = Some(c) },
                    Some(Kind::Object { edit, .. }) => edit.color = Some(c),
                    _ => {}
                },
                Sel::Obj(o) => p.edit_mut(o).color = Some(c),
            }
        }
        self.touch();
    }

    fn keys(&mut self, ctx: &egui::Context) {
        // Con un menú abierto o la lupa en la mano, las teclas son de ellos.
        let taken = egui::Popup::is_any_open(ctx) || Dropper::with(ctx, |d| d.wants.is_some());
        if !taken { self.seek_keys(ctx) }
        if taken || ctx.egui_wants_keyboard_input() || self.canvas.typing.is_some() { return }
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let (cmd, shift, none) = (Modifiers::COMMAND, Modifiers::SHIFT, Modifiers::NONE);
        if hit(cmd, Key::R) { let on = self.canvas.mode != Mode::Read; self.read(on) }
        if self.canvas.mode == Mode::Read { return self.read_keys(ctx) }
        if hit(cmd | shift, Key::Z) || hit(cmd, Key::Y) { self.redo() }
        if hit(cmd, Key::Z) { self.undo() }
        if hit(none, Key::Escape) {
            if self.zen { self.zen = false }
            self.canvas.tool = Tool::Select;
            self.canvas.stamp = None;
            self.canvas.crop = None;
            self.canvas.clear();
            self.canvas.picked.clear();
            self.special = None;
        }
        if hit(none, Key::Enter) && self.canvas.crop.is_some() { self.apply_crop() }
        if hit(cmd, Key::Num0) { self.canvas.fit() }
        if hit(cmd, Key::Plus) || hit(cmd, Key::Equals) { self.canvas.zoom_by(1.2, None) }
        if hit(cmd, Key::Minus) { self.canvas.zoom_by(1.0 / 1.2, None) }
        let organize = self.canvas.mode == Mode::Organize;
        if organize {
            if (hit(none, Key::Delete) || hit(none, Key::Backspace)) && !self.canvas.picked.is_empty() { self.delete_pages(); }
            if hit(cmd, Key::D) { self.duplicate_pages() }
            if hit(cmd, Key::A) { self.canvas.picked = self.doc.pages.iter().map(|p| p.id).collect() }
        } else {
            let (copy, cut, paste) = ctx.input(|i| {
                let any = |f: fn(&egui::Event) -> bool| i.events.iter().any(f);
                (any(|e| matches!(e, egui::Event::Copy)), any(|e| matches!(e, egui::Event::Cut)), any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_))))
            });
            if copy { self.run(Cmd::Copy, ctx) }
            if cut { self.run(Cmd::Cut, ctx) }
            if paste { self.paste_event(ctx) }
            for (m, k, c) in [
                (none, Key::Delete, Cmd::Delete), (none, Key::Backspace, Cmd::Delete), (cmd, Key::D, Cmd::Duplicate), (cmd, Key::A, Cmd::All),
                (cmd | shift, Key::G, Cmd::Ungroup), (cmd, Key::G, Cmd::Group), (cmd, Key::L, Cmd::Lock), (cmd, Key::H, Cmd::Hide),
                (cmd | shift, Key::ArrowUp, Cmd::Front), (cmd | shift, Key::ArrowDown, Cmd::Back), (cmd, Key::ArrowUp, Cmd::Up), (cmd, Key::ArrowDown, Cmd::Down),
                (cmd | shift, Key::CloseBracket, Cmd::Front), (cmd | shift, Key::OpenBracket, Cmd::Back), (cmd, Key::CloseBracket, Cmd::Up), (cmd, Key::OpenBracket, Cmd::Down),
                (none, Key::F2, Cmd::Rename), (cmd | shift, Key::C, Cmd::Shot),
            ] {
                if hit(m, k) { self.run(c, ctx) }
            }
        }
        let (here, last) = (self.canvas.current, self.doc.pages.len().saturating_sub(1));
        for (k, i) in [(Key::PageDown, here + 1), (Key::PageUp, here.saturating_sub(1)), (Key::Home, 0), (Key::End, last)] {
            if hit(none, k) || hit(cmd, k) { self.canvas.focus(&self.doc, i) }
        }
        // Las flechas mueven lo elegido o, si no hay nada, la vista.
        if ctx.memory(|m| m.focused().is_none()) {
            for (k, d) in [(Key::ArrowLeft, vec2(-1.0, 0.0)), (Key::ArrowRight, vec2(1.0, 0.0)), (Key::ArrowUp, vec2(0.0, -1.0)), (Key::ArrowDown, vec2(0.0, 1.0))] {
                let big = hit(shift, k);
                if !big && !hit(none, k) { continue }
                if self.canvas.sel.is_empty() {
                    self.canvas.pan(d * if big { 400.0 } else { 90.0 });
                } else {
                    let Editor { canvas, doc, .. } = self;
                    if canvas.nudge(doc, d * if big { 10.0 } else { 1.0 }) { self.touch() }
                }
            }
        }
        if organize || !ctx.input(|i| i.modifiers.is_none()) { return }
        for (k, t) in [
            (Key::V, Tool::Select), (Key::H, Tool::Hand), (Key::T, Tool::Text), (Key::P, Tool::Pen), (Key::M, Tool::Marker), (Key::E, Tool::Eraser), (Key::R, Tool::Shape(ShapeKind::Rect)),
            (Key::O, Tool::Shape(ShapeKind::Ellipse)), (Key::L, Tool::Shape(ShapeKind::Line)), (Key::A, Tool::Shape(ShapeKind::Arrow)), (Key::K, Tool::Crop), (Key::X, Tool::Redact),
        ] {
            if hit(none, k) { self.take(t) }
        }
        if hit(none, Key::I) { Dropper::with(ctx, |d| d.wants = Some(dropper_id())) }
        if hit(none, Key::F) { self.zen = !self.zen }
        // Los números dan la opacidad de lo elegido, como en los programas de dibujo.
        for (n, k) in [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() {
            if self.canvas.sel.is_empty() || !hit(none, k) { continue }
            let o = if n == 0 { 1.0 } else { n as f32 / 10.0 };
            let Some(i) = self.canvas.page_of(&self.doc) else { continue };
            let p = &mut self.doc.pages[i];
            for s in &self.canvas.sel {
                match s {
                    Sel::El(id) => if let Some(e) = p.elements.iter_mut().find(|e| e.id == *id) { e.opacity = o },
                    Sel::Obj(k) => p.edit_mut(*k).opacity = o,
                }
            }
            self.touch();
        }
    }
    /// Cambia de herramienta.
    fn take(&mut self, t: Tool) {
        if let Tool::Shape(s) = t { self.last_shape = s }
        self.canvas.tool = t;
        self.canvas.crop = None;
        if t != Tool::Select { self.canvas.clear() }
    }

    /// La primera hoja, tal como está en la mesa, para llevársela al inicio.
    pub fn leave(&self) -> Option<Flight> {
        if theme::calm() || self.canvas.current != 0 { return None }
        let p = self.doc.pages.first()?;
        Some(Flight::new(self.recent.clone(), None, straight(self.canvas.place(p)?, p), true))
    }
    /// La primera hoja con todo su detalle, en cualquier lugar.
    pub fn draw_first(&self, q: &egui::Painter, c: Pos2, w: f32, ang: f32, a: f32, fonts: &mut Fonts) {
        let Some(p) = self.doc.pages.first() else { return };
        let tf = Tf { c, size: p.size, k: w / p.shown_size().0, ang: p.turns as f32 * std::f32::consts::FRAC_PI_2 + ang };
        self.canvas.sheet(q, p, tf, 1, self.doc.pages.len(), a, fonts, true, q.ctx().input(|i| i.time));
    }

    pub fn show(app: &mut App, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let Some(mut held) = app.ed.take() else { return };
        let ed = &mut held;
        ed.canvas.receive(&ctx, &ed.render);
        if app.dialog.is_none() { ed.keys(&ctx) }
        ed.canvas.paper = app.set.paper;
        let reading = ed.canvas.mode == Mode::Read;
        let mine = [dropper_id(), Id::unique(("color", "rapido"))];
        if let Some((_, c)) = Dropper::with(&ctx, |d| d.got.take_if(|g| mine.contains(&g.0))) { ed.paint(c) }
        if !ed.canvas.sel.is_empty() || ed.canvas.mode == Mode::Organize { ed.special = None }
        ed.is_text = ed.canvas.page_of(&ed.doc).zip(ed.canvas.only()).is_some_and(|(i, s)| ed.canvas.is_line(&ed.doc.pages[i], s));

        let l = ed.layout(app, ui);
        ed.look(&ctx);
        ed.canvas.catch = app.cito.catch();
        let snap = ed.snap.clone();
        let changed = ui.float(egui::UiBuilder::new().max_rect(l.desk), |ui| {
            let Editor { canvas, doc, render, .. } = &mut *ed;
            canvas.show(ui, l.view, doc, &snap, render, &mut app.fonts)
        });
        if changed { ed.touch() }
        // La hoja que viene de «recientes» se apoya justo donde va la verdadera.
        ed.canvas.veil = app.flight.as_mut().filter(|f| !f.back && f.id == ed.recent).and_then(|f| {
            let p = ed.doc.pages.first()?;
            let mut q = ui.painter().with_clip_rect(l.desk);
            q.set_opacity(1.0);
            Some((p.id, f.land(&q, straight(ed.canvas.place(p)?, p), ed.canvas.sharp(p))?))
        });
        if ed.canvas.veil.is_none() { app.flight = None }
        if let Some(r) = ed.canvas.resp.clone() { r.context_menu(|ui| ed.menu(ui)); }
        let tried = (ed.canvas.trial.take().is_some(), ed.canvas.extra.take().is_some(), ed.canvas.point.take());
        match ed.canvas.mode {
            Mode::Edit => {
                ed.quick(ui, &l);
                ed.dock(app, ui, &l);
            }
            Mode::Organize => ed.organize_bar(app, ui, &l),
            Mode::Read => {}
        }
        ed.nav(app.set.buddy, ui, &l);
        ed.find_bar(app, ui, &l);
        if ed.canvas.mode != Mode::Read { ed.panels(app, ui, &l) }
        if reading { ed.read_bar(app, ui, &l) } else { ed.top_bar(app, ui, &l) }
        // El cambio de modo se ve en el cuadro siguiente.
        if reading != (ed.canvas.mode == Mode::Read) { ctx.request_repaint() }
        ed.way_back(ui, &l);
        // Lo que se está mirando desde un panel se ve en la hoja recién en el próximo cuadro.
        if tried != (ed.canvas.trial.is_some(), ed.canvas.extra.is_some(), ed.canvas.point) { ctx.request_repaint() }
        let down = ctx.input(|i| i.pointer.any_down());
        if ed.dirty && !down && !ed.canvas.busy() && (!ctx.egui_wants_keyboard_input() || ed.finder.focused(&ctx)) { ed.commit() }
        let queue = std::mem::take(&mut ed.queue);
        // Cito anda por el borde de abajo; donde hay una barra flotando, se sienta arriba.
        let size = if l.room == Room::Small { 66.0 } else { 92.0 };
        let shelf = if l.room == Room::Small && ed.canvas.mode == Mode::Edit { l.dock } else { ed.shelf };
        app.cito.sit(Seat {
            place: Place::Desk, feet: l.desk.right_bottom(), size, walk: Some(egui::Rangef::new(l.desk.left() + size * 0.6, l.desk.right() - size * 0.74)),
            shelf: (l.show > 0.9).then_some(shelf), room: l.desk,
        });
        if let Some(a) = ed.mood.take() { app.cito.react(a) }
        app.ed = Some(held);
        for f in queue { f(app, &ctx) }
        ctx.request_repaint_after_secs(0.8);
    }

    /// Dónde van los avisos si arriba de la mesa está la búsqueda.
    pub fn below(&self) -> Option<Pos2> { self.finder.below() }
    /// Cuánto se corrieron las barras para dejar la hoja sola.
    pub fn bare(&self, ctx: &egui::Context) -> f32 {
        spring(ctx, Id::unique("sin-barras"), self.zen as u8 as f32, 15.0, 0.1).max(0.0)
    }
    /// Con la hoja sola, el botón para volver aparece cuando se mueve el puntero.
    fn way_back(&mut self, ui: &mut Ui, l: &Lay) {
        let id = Id::unique("volver");
        let now = ui.input(|i| i.time);
        if !self.zen { ui.data_mut(|d| d.remove::<f64>(id)) }
        let since = if self.zen { ui.data_mut(|d| *d.get_temp_mut_or(id, now)) } else { now };
        let still = ui.input(|i| i.pointer.time_since_last_movement()).min((now - since) as f32);
        let p = pal();
        let text = ui.painter().layout_no_wrap("Mostrar las barras".into(), theme::strong(13.0), p.ink);
        let size = vec2(text.size().x + 88.0, 38.0);
        let home = Rect::from_min_size(pos2(l.desk.right() - size.x - 14.0, l.desk.top() + 14.0 + self.finder.cover()), size);
        let over = ui.rect_contains_pointer(home);
        let a = spring(ui.ctx(), id.with("a"), (self.zen && (still < 2.4 || over)) as u8 as f32, 16.0, 0.15);
        if a < 0.01 { return }
        let r = home.translate(vec2(0.0, (a - 1.0) * 60.0));
        let resp = ui.interact(r, id.with("b"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Mostrar las barras"));
        let h = spring(ui.ctx(), id.with("h"), resp.hovered() as u8 as f32, 24.0, 0.0);
        surface(ui, r, size.y / 2.0);
        ui.painter().rect_filled(r.shrink(1.0), size.y / 2.0, p.hover.gamma_multiply(h));
        ui.painter().text(pos2(r.left() + 22.0, r.center().y), Align2::CENTER_CENTER, ic::CORNERS_IN, theme::body(18.0 - 2.0 * h), p.ink);
        ui.painter().galley(pos2(r.left() + 38.0, r.center().y - text.size().y / 2.0), text, p.ink);
        let key = Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), Vec2::splat(22.0));
        ui.painter().rect_filled(key, 7, p.sunken);
        ui.painter().rect_stroke(key, 7, Stroke::new(1.0, p.line), StrokeKind::Inside);
        ui.painter().text(key.center(), Align2::CENTER_CENTER, "F", theme::strong(12.0), p.muted);
        widgets::ripple(ui, &resp, r, p.ink, 19);
        if resp.clicked() { self.zen = false }
    }

    /// Reparte la ventana.
    fn layout(&self, app: &App, ui: &Ui) -> Lay {
        let ctx = ui.ctx();
        let full = ui.max_rect();
        let room = widgets::room(ctx);
        let zen = self.bare(ctx);
        let show = 1.0 - zen;
        let bar = if room == Room::Small { 52.0 } else { 58.0 };
        let top = Rect::from_min_size(full.min - vec2(0.0, bar * zen), vec2(full.width(), bar));
        let body = Rect::from_min_max(top.left_bottom(), full.max);
        let open = spring(ctx, Id::unique("cajon"), self.open as u8 as f32, 17.0, 0.12).max(0.0);
        let edit = self.canvas.mode == Mode::Edit;
        let mut l = Lay { room, top, desk: body, view: body, side: Rect::NOTHING, strip: Rect::NOTHING, open, show, dock: Rect::NOTHING, cell: 38.0 };
        // Leyendo, toda la mesa es para la hoja.
        if self.canvas.mode == Mode::Read { return l }
        const KNOBS: f32 = 11.0;
        const EXTRA: f32 = 10.0 * 2.0 + 2.0 * 11.0 + 14.0;
        if room == Room::Small {
            let tabs = 46.0;
            let h = (body.height() * 0.46).clamp(180.0, 420.0);
            l.strip = Rect::from_min_max(pos2(full.left(), full.bottom() - (tabs + h * open) * show), pos2(full.right(), full.bottom() - (tabs + h * open) * show + tabs));
            l.side = Rect::from_min_size(l.strip.left_bottom(), vec2(full.width(), h));
            l.desk.max.y = l.strip.top();
            l.cell = ((full.width() - 20.0 - EXTRA) / KNOBS).clamp(23.0, 38.0);
            let d = vec2(KNOBS * l.cell + EXTRA, l.cell + 14.0);
            l.dock = Rect::from_center_size(pos2(full.center().x, l.desk.bottom() - 8.0 - d.y / 2.0 + zen * 90.0), d);
            l.view = l.desk;
            if edit { l.view.max.y = egui::lerp(l.dock.top() - 2.0..=l.desk.bottom(), zen) }
            return l;
        }
        if room == Room::Wide {
            let w = app.set.panel.clamp(256.0, 460.0f32.min(full.width() * 0.42));
            l.side = Rect::from_min_size(pos2(full.right() - w * show, body.top()), vec2(w, body.height()));
            l.desk.max.x = l.side.left();
        } else {
            l.strip = Rect::from_min_size(pos2(full.right() - 50.0 * show, body.top()), vec2(50.0, body.height()));
            let w = 290.0f32.min(full.width() * 0.5);
            l.side = Rect::from_min_size(pos2(l.strip.left() - w * open * show, body.top()), vec2(w, body.height()));
            l.desk.max.x = if open > 0.0 { l.side.left() } else { l.strip.left() };
        }
        // Con poca altura entran igual: los botones se achican.
        l.cell = ((l.desk.height() - 24.0 - EXTRA) / KNOBS).clamp(22.0, 38.0);
        let d = vec2(l.cell + 14.0, KNOBS * l.cell + EXTRA);
        l.dock = Rect::from_min_size(pos2(l.desk.left() + 14.0 - zen * 90.0, l.desk.center().y - d.y / 2.0), d);
        l.view = l.desk;
        if edit { l.view.min.x += (d.x + 18.0) * show }
        l
    }

    fn top_bar(&mut self, app: &mut App, ui: &mut Ui, l: &Lay) {
        let p = pal();
        let r = l.top;
        ui.painter().rect_filled(r, 0, p.surface);
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, p.line));
        ui.interact(r, Id::unique("barra-tapa"), Sense::click());
        let w = r.width();
        // De más a menos lugar: primero se van los nombres de los botones y después los botones van al menú.
        let (roomy, tight) = (w > 900.0, l.room == Room::Small);
        let snug = tight || w < 720.0;
        let inner = r.shrink2(vec2(if tight { 8.0 } else { 14.0 }, 0.0));
        let right = ui.float(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = if tight { 2.0 } else { 8.0 };
            if widgets::button(ui, ic::EXPORT, if w > 480.0 { "Exportar" } else { "" }, Look::Primary).on_hover_text("Ctrl+E").clicked() { app.dialog = Some(Dialog::Export(Default::default())) }
            if snug {
                let b = widgets::icon(ui, ic::DOTS_THREE_VERTICAL, "Más", false);
                egui::Popup::menu(&b).show(|ui| {
                    widgets::menu_look(ui, 210.0);
                    if widgets::item(ui, ic::BOOK_OPEN, "Modo lectura", "Ctrl+R", true) { self.read(true) }
                    if widgets::item(ui, ic::MAGNIFYING_GLASS, "Buscar y reemplazar", "Ctrl+F", true) { self.seek() }
                    if widgets::item(ui, ic::SIGNATURE, "Firmar", "", true) { app.dialog = Some(Dialog::Sign(Default::default())) }
                    if widgets::item(ui, ic::FLOPPY_DISK, "Guardar proyecto", "Ctrl+S", true) { self.ask(|app, _| app.save_project(false)) }
                    if widgets::item(ui, ic::PRINTER, "Imprimir", "Ctrl+P", true) { self.ask(|app, _| app.print()) }
                    if widgets::item(ui, ic::CORNERS_OUT, if self.zen { "Mostrar las barras" } else { "Ver sólo la hoja" }, "F", true) { self.zen = !self.zen }
                });
                let organize = self.canvas.mode == Mode::Organize;
                if tight && widgets::icon(ui, if organize { ic::PENCIL_SIMPLE } else { ic::SQUARES_FOUR }, if organize { "Editar" } else { "Organizar las hojas" }, false).clicked() {
                    self.canvas.set_mode(if organize { Mode::Edit } else { Mode::Organize }, &self.doc);
                }
            } else {
                if (if roomy { widgets::button(ui, ic::SIGNATURE, "Firmar", Look::Soft) } else { widgets::icon(ui, ic::SIGNATURE, "Firmar", false) }).clicked() { app.dialog = Some(Dialog::Sign(Default::default())) }
                if widgets::icon(ui, ic::PRINTER, "Imprimir (Ctrl+P)", false).clicked() { self.ask(|app, _| app.print()) }
                if widgets::icon(ui, ic::FLOPPY_DISK, "Guardar proyecto (Ctrl+S)", false).clicked() { self.ask(|app, _| app.save_project(false)) }
                if widgets::icon(ui, if self.zen { ic::CORNERS_IN } else { ic::CORNERS_OUT }, if self.zen { "Mostrar las barras (F)" } else { "Ver sólo la hoja (F)" }, self.zen).clicked() { self.zen = !self.zen }
                if widgets::icon(ui, ic::MAGNIFYING_GLASS, "Buscar y reemplazar (Ctrl+F)", self.finder.open).clicked() { if self.finder.open { self.found() } else { self.seek() } }
            }
            ui.min_rect().left()
        });
        let seg = Rect::from_center_size(pos2(if roomy { r.center().x } else { right - 153.0 }, r.center().y), vec2(270.0, 34.0));
        if !tight {
            ui.float(egui::UiBuilder::new().max_rect(seg), |ui| {
                let mut m = self.canvas.mode;
                if widgets::segmented(ui, "modo", &mut m, &[(Mode::Read, "Leer"), (Mode::Edit, "Editar"), (Mode::Organize, "Organizar")]) { self.canvas.set_mode(m, &self.doc) }
            });
        }
        let end = if tight { right } else { seg.left() };
        ui.float(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = if tight { 2.0 } else { 6.0 };
            // Sin la columna de la izquierda, la vuelta al inicio va acá.
            if l.room == Room::Small && widgets::icon(ui, ic::HOUSE, "Inicio", false).clicked() { self.ask(|app, _| app.screen = Screen::Home) }
            let long = (end - ui.cursor().left() - 90.0).clamp(60.0, 280.0);
            let name = egui::TextEdit::singleline(&mut self.doc.name).font(theme::display(17.0)).frame(egui::Frame::NONE).desired_width(long).min_size(vec2(0.0, 34.0)).align(Align2::LEFT_CENTER).clip_text(true);
            let resp = ui.add(name).on_hover_text("Cambiar el nombre");
            if resp.changed() { self.dirty = true }
            // Si no entra, se desvanece en vez de cortarse en seco.
            if !resp.has_focus() && ui.painter().layout_no_wrap(self.doc.name.clone(), theme::display(17.0), p.ink).size().x > resp.rect.width() {
                let r = Rect::from_min_max(pos2(resp.rect.right() - 30.0, resp.rect.top()), resp.rect.max + vec2(1.0, 0.0));
                ui.painter().add(egui::Shape::gradient_rect(r, egui::Direction::LeftToRight, [egui::Color32::TRANSPARENT, p.surface]));
            }
            let h = spring(ui.ctx(), resp.id.with("h"), if resp.has_focus() { 1.0 } else if resp.hovered() { 0.5 } else { 0.0 }, 22.0, 0.0);
            let y = resp.rect.bottom() + 2.0;
            ui.painter().hline(egui::Rangef::new(resp.rect.left(), egui::lerp(resp.rect.x_range(), h)), y, Stroke::new(2.0, mix(p.line, p.blue, h * 2.0 - 1.0).gamma_multiply(h)));
            ui.add_enabled_ui(!self.undo.is_empty() || self.dirty, |ui| if widgets::icon(ui, ic::ARROW_U_UP_LEFT, "Deshacer (Ctrl+Z)", false).clicked() { self.undo() });
            ui.add_enabled_ui(!self.redo.is_empty(), |ui| if widgets::icon(ui, ic::ARROW_U_UP_RIGHT, "Rehacer (Ctrl+Y)", false).clicked() { self.redo() });
        });
    }

    /// Barra flotante de herramientas. Los íconos crecen a medida que se acerca el puntero.
    fn dock(&mut self, app: &mut App, ui: &mut Ui, l: &Lay) {
        #[derive(PartialEq, Clone, Copy)]
        enum Knob { Tool(Tool), Shape, Image, Dropper }
        let p = pal();
        let flat = l.room == Room::Small;
        let shape = if let Tool::Shape(s) = self.canvas.tool { s } else { self.last_shape };
        let items = [
            Some((Knob::Tool(Tool::Select), ic::CURSOR, "Elegir y mover", "V")),
            Some((Knob::Tool(Tool::Hand), ic::HAND, "Recorrer", "H o espacio")),
            None,
            Some((Knob::Tool(Tool::Text), ic::TEXT_T, "Texto", "T")),
            Some((Knob::Tool(Tool::Pen), ic::PEN_NIB, "Lápiz", "P")),
            Some((Knob::Tool(Tool::Marker), ic::HIGHLIGHTER, "Resaltador", "M")),
            Some((Knob::Tool(Tool::Eraser), ic::ERASER, "Goma", "E")),
            Some((Knob::Shape, shape_glyph(shape), "Formas", "R, O, L, A")),
            Some((Knob::Image, ic::IMAGE, "Poner una imagen", "")),
            None,
            Some((Knob::Dropper, ic::EYEDROPPER, "Tomar un color", "I")),
            Some((Knob::Tool(Tool::Redact), ic::EYE_SLASH, "Censurar: borra de verdad", "X")),
            Some((Knob::Tool(Tool::Crop), ic::CROP, "Recortar la hoja", "K")),
        ];
        let active = match self.canvas.tool { Tool::Shape(_) => Knob::Shape, Tool::Stamp => Knob::Image, t => Knob::Tool(t) };
        let a = appear(ui.ctx(), Id::unique(("dock", &self.uid)), 0.1, 0.5);
        let slide = if flat { vec2(0.0, (1.0 - a) * 70.0) } else { vec2(-(1.0 - a) * 70.0, 0.0) };
        let r = l.dock.translate(slide);
        if l.show < 0.02 { return }
        ui.interact(r, Id::unique("dock-tapa"), Sense::click_and_drag());
        surface(ui, r, 17.0);
        // Eje a lo largo de la barra.
        let (cell, along) = (l.cell, if flat { vec2(1.0, 0.0) } else { vec2(0.0, 1.0) });
        let out = if flat { vec2(0.0, -1.0) } else { vec2(1.0, 0.0) };
        let start = r.min + Vec2::splat(7.0);
        let m = ui.input(|i| i.pointer.hover_pos());
        let over = m.is_some_and(|m| r.expand(12.0).contains(m)) && !self.canvas.busy();
        let near = if theme::calm() { 0.0 } else { spring(ui.ctx(), Id::unique("dock-lupa"), over as u8 as f32, 20.0, 0.0) };
        let mut at = 0.0;
        let mut cells = vec![];
        for it in items {
            match it {
                None => {
                    let c = start + along * (at + 4.5) + out.abs() * cell / 2.0;
                    let d = out * (cell / 2.0 - 7.0);
                    ui.painter().line_segment([c - d, c + d], Stroke::new(1.0, p.line));
                    at += 11.0;
                }
                Some(k) => {
                    cells.push((k, Rect::from_min_size(start + along * at, Vec2::splat(cell))));
                    at += cell + 2.0;
                }
            }
        }
        // La marca de la herramienta en uso se estira hasta la nueva.
        if let Some((_, c)) = cells.iter().find(|c| c.0.0 == active) {
            let to = (c.center() - r.min).dot(along);
            let x = spring(ui.ctx(), Id::unique("dock-a"), to, 27.0, 0.2);
            let y = spring(ui.ctx(), Id::unique("dock-b"), to, 17.0, 0.25);
            let mid = c.center() + along * ((x + y) / 2.0 - to);
            let size = Vec2::splat(cell) + along * (x - y).abs();
            ui.painter().rect_filled(Rect::from_center_size(mid, size), 11, p.blue_soft);
        }
        let mut knob = None;
        for ((k, glyph, name, key), c) in cells {
            let resp = ui.interact(c.expand2(along.abs()), Id::unique(("dock", name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            let on = spring(ui.ctx(), resp.id.with("a"), (k == active) as u8 as f32, 24.0, 0.0);
            let press = spring(ui.ctx(), resp.id.with("p"), resp.is_pointer_button_down_on() as u8 as f32, 40.0, 0.5);
            let d = m.map_or(99.0, |m| ((m - c.center()).dot(along) / cell).abs());
            let grow = near * 0.3 * (-d * d * 1.1).exp() - press * 0.16;
            let o = c.center() + out * grow.max(0.0) * cell * 0.42;
            let fg = mix(mix(p.muted, p.ink, 0.45 + grow * 1.6), p.blue, on);
            let size = cell * 0.55 * (1.0 + grow);
            widgets::ripple(ui, &resp, c, p.ink, 11);
            ui.painter().text(o, Align2::CENTER_CENTER, glyph, if on > 0.5 { theme::filled(size) } else { theme::body(size) }, fg);
            widgets::focus_ring(ui, &resp, c, 10.0);
            if k == Knob::Shape { knob = Some(c) }
            widgets::hint(ui, &resp, name, key, out);
            if resp.clicked() {
                match k {
                    Knob::Tool(t) => self.take(t),
                    Knob::Shape => self.take(Tool::Shape(shape)),
                    Knob::Image => app.pick(Intent::Stamp),
                    Knob::Dropper => Dropper::with(ui.ctx(), |d| d.wants = Some(dropper_id())),
                }
            }
        }
        // Las seis formas salen de atrás de la barra.
        let o = spring(ui.ctx(), Id::unique("formas"), matches!(self.canvas.tool, Tool::Shape(_)) as u8 as f32, 19.0, 0.3);
        if let Some(c) = knob.filter(|_| o > 0.01) {
            let list = [
                (ShapeKind::Rect, "Rectángulo (R)"), (ShapeKind::Ellipse, "Elipse (O)"), (ShapeKind::Line, "Línea (L)"), (ShapeKind::Arrow, "Flecha (A)"),
                (ShapeKind::Check, "Tilde para formularios"), (ShapeKind::Cross, "Cruz para formularios"),
            ];
            let size = vec2(list.len() as f32 * 36.0 + 14.0, 48.0);
            let to = if flat { pos2(c.center().x, r.top() - 32.0) } else { pos2(r.right() + 10.0 + size.x / 2.0, c.center().y) };
            let from = to - out * 46.0;
            let mut b = Rect::from_center_size(from.lerp(to, o), size);
            let (x0, x1) = (l.desk.left() + 6.0, l.desk.right() - 6.0);
            b = b.translate(vec2((x1 - b.right()).min(0.0).max(x0 - b.left()), 0.0));
            ui.float(egui::UiBuilder::new().max_rect(b).id_salt("formas"), |ui| {
                ui.multiply_opacity(o.clamp(0.0, 1.0));
                ui.interact(b, Id::unique("formas-tapa"), Sense::click_and_drag());
                surface(ui, b, 16.0);
                for (i, (s, tip)) in list.into_iter().enumerate() {
                    let q = Rect::from_min_size(b.min + vec2(7.0 + i as f32 * 36.0, 7.0), Vec2::splat(34.0));
                    ui.float(egui::UiBuilder::new().max_rect(q).id_salt(i), |ui| {
                        let on = self.canvas.tool == Tool::Shape(s);
                        if s != ShapeKind::Rect {
                            if widgets::icon(ui, shape_glyph(s), tip, on).clicked() { self.take(Tool::Shape(s)) }
                        } else if widgets::icon(ui, ic::RECTANGLE, tip, on).clicked() {
                            self.take(Tool::Shape(s));
                        }
                    });
                }
            });
        }
        self.crop_bar(ui, l);
    }

    /// Confirmar o dejar el recorte, siempre cerca de lo marcado.
    fn crop_bar(&mut self, ui: &mut Ui, l: &Lay) {
        let on = self.canvas.crop.is_some() && !self.canvas.dragging();
        let a = spring(ui.ctx(), Id::unique("recorte-a"), on as u8 as f32, if on { 14.0 } else { 40.0 }, 0.2);
        let Some((id, r)) = self.canvas.crop.filter(|_| on && a > 0.03) else { return };
        let Some(tf) = self.doc.pages.iter().find(|p| p.id == id).and_then(|p| self.canvas.place(p)) else { return };
        let b = super::blend::around(&tf.quad(r, 0.0));
        // Abajo del recuadro; si no hay lugar, arriba; y si tampoco, adentro.
        let (lo, hi) = (l.view.top() + 34.0, (l.view.bottom() - 92.0).max(l.view.top() + 34.0));
        let y = if b.bottom() + 42.0 <= hi { b.bottom() + 42.0 } else if b.top() - 42.0 >= lo { b.top() - 42.0 } else { (b.bottom() - 48.0).clamp(lo, hi) };
        let half = 135.0f32.min(l.view.width() / 2.0 - 8.0);
        let x = b.center().x.clamp(l.view.left() + half + 6.0, l.view.right() - half - 6.0);
        let q = Rect::from_center_size(pos2(x, y + (1.0 - a) * 12.0), vec2(270.0, 52.0));
        ui.float(egui::UiBuilder::new().max_rect(q).id_salt("recorte"), |ui| {
            ui.multiply_opacity(a.clamp(0.0, 1.0));
            pill(ui, "recorte", q, 0.0, |ui| {
                let all = self.canvas.crop_all && self.doc.pages.len() > 1;
                if widgets::button(ui, ic::CHECK, if all { "Recortar todas" } else { "Recortar" }, Look::Primary).on_hover_text("Enter").clicked() { self.apply_crop() }
                if widgets::button(ui, "", "Cancelar", Look::Ghost).on_hover_text("Escape").clicked() { self.take(Tool::Select) }
            });
        });
    }

    /// Lo más usado, al lado de lo elegido.
    fn quick(&mut self, ui: &mut Ui, l: &Lay) {
        let on = !self.canvas.sel.is_empty() && !self.canvas.busy() && self.canvas.tool == Tool::Select;
        let a = spring(ui.ctx(), Id::unique("rapida"), on as u8 as f32, if on { 13.0 } else { 40.0 }, 0.2);
        let Some(i) = self.canvas.page_of(&self.doc).filter(|_| on && a > 0.03) else { return };
        let Some((tf, (r, ang))) = self.canvas.place(&self.doc.pages[i]).zip(self.canvas.frame(&self.doc.pages[i])) else { return };
        let b = super::blend::around(&tf.quad(super::draw::grow(r, 5.0 / tf.k), ang));
        if !b.intersects(l.view) { return }
        let color = self.color();
        let write = self.can(Cmd::Write);
        let w = 5.0 * 32.0 + if color.is_some() { 32.0 } else { 0.0 } + if write { 32.0 } else { 0.0 } + 14.0;
        // Arriba de la manija de girar o, si no hay lugar, abajo.
        let mut y = b.top() - 27.0 - 12.0 - 26.0;
        let top = l.view.top() + self.finder.cover();
        if y - 22.0 < top { y = b.bottom() + 32.0 }
        let y = y.clamp(top + 30.0, (l.view.bottom() - 78.0).max(top + 30.0));
        let x = b.center().x.clamp(l.view.left() + w / 2.0 + 6.0, (l.view.right() - w / 2.0 - 6.0).max(l.view.left() + w / 2.0 + 6.0));
        let r = Rect::from_center_size(pos2(x, y + (1.0 - a) * 10.0), vec2(w, 42.0));
        ui.float(egui::UiBuilder::new().max_rect(r).id_salt("rapida"), |ui| {
            ui.multiply_opacity(a.clamp(0.0, 1.0));
            pill(ui, "rapida", r, 13.0, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let ctx = ui.ctx().clone();
                let go = |ui: &mut Ui, ed: &mut Editor, c: Cmd| {
                    let (mut g, t, k) = c.look();
                    if c == Cmd::Lock && ed.is_locked() { g = ic::LOCK_OPEN }
                    if widgets::icon_sized(ui, g, &if k.is_empty() { t.into() } else { format!("{t} ({k})") }, false, 30.0).clicked() { ed.run(c, &ctx) }
                };
                if write { go(ui, self, Cmd::Write) }
                if let Some(mut c) = color {
                    let (q, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    let h = spring(ui.ctx(), resp.id, resp.hovered() as u8 as f32, 28.0, 0.4);
                    ui.painter().circle(q.center(), 9.0 + h * 1.5, widgets::rgb(c), Stroke::new(1.5, mix(pal().line, pal().ink, 0.3)));
                    let resp = resp.on_hover_text("Color").on_hover_cursor(egui::CursorIcon::PointingHand);
                    super::picker::popup(&resp).show(|ui| {
                        if super::picker::panel(ui, Id::unique(("color", "rapido")), &mut c) { self.paint(c) }
                    });
                }
                go(ui, self, Cmd::Duplicate);
                go(ui, self, Cmd::Up);
                go(ui, self, Cmd::Lock);
                go(ui, self, Cmd::Delete);
                let more = widgets::icon_sized(ui, ic::DOTS_THREE, "Más", false, 30.0);
                egui::Popup::menu(&more).show(|ui| self.menu(ui));
            });
        });
    }

    /// Menú contextual: también sale de las capas y del botón «Más».
    fn menu(&mut self, ui: &mut Ui) {
        widgets::menu_look(ui, 266.0);
        let ctx = ui.ctx().clone();
        let line = |ui: &mut Ui| { let r = ui.allocate_space(vec2(ui.available_width(), 9.0)).1; ui.painter().hline(r.x_range().shrink(6.0), r.center().y, Stroke::new(1.0, pal().line)); };
        if self.canvas.mode == Mode::Read {
            if widgets::item(ui, ic::PENCIL_SIMPLE, "Editar", "Ctrl+R", true) { self.read(false) }
            if widgets::item(ui, ic::MAGNIFYING_GLASS, "Buscar", "Ctrl+F", true) { self.seek() }
            line(ui);
            if widgets::item(ui, ic::CORNERS_OUT, if self.zen { "Mostrar las barras" } else { "Ver sólo la hoja" }, "F", true) { self.zen = !self.zen }
            return;
        }
        if self.canvas.mode == Mode::Organize {
            let (n, all) = (self.target_pages().len(), self.doc.pages.len());
            if widgets::item(ui, ic::ARROW_COUNTER_CLOCKWISE, "Girar a la izquierda", "", true) { self.turn_pages(-1) }
            if widgets::item(ui, ic::ARROW_CLOCKWISE, "Girar a la derecha", "", true) { self.turn_pages(1) }
            if widgets::item(ui, ic::COPY, "Duplicar", "Ctrl+D", true) { self.duplicate_pages() }
            if widgets::item(ui, ic::FILE_PLUS, "Hoja en blanco después", "", true) { let i = *self.target_pages().last().unwrap(); self.blank_after(i) }
            if widgets::item(ui, ic::SCISSORS, "Extraer a un PDF", "", true) { self.extract() }
            line(ui);
            if widgets::item(ui, ic::SELECTION_ALL, "Elegir todas", "Ctrl+A", true) { self.canvas.picked = self.doc.pages.iter().map(|p| p.id).collect() }
            if widgets::item(ui, ic::TRASH, if n == 1 { "Borrar la hoja" } else { "Borrar las hojas" }, "Supr", n < all) { self.delete_pages(); }
            return;
        }
        let show = |ui: &mut Ui, ed: &mut Editor, list: &[Cmd]| {
            let mut any = false;
            for c in list.iter().filter(|c| ed.can(**c)).copied().collect::<Vec<_>>() {
                let (mut g, mut t, k) = c.look();
                if c == Cmd::Lock { (g, t) = if ed.is_locked() { (ic::LOCK_OPEN, "Destrabar") } else { (ic::LOCK, "Trabar") } }
                if widgets::item(ui, g, t, k, true) { ed.run(c, &ctx) }
                any = true;
            }
            any
        };
        if self.canvas.sel.is_empty() {
            show(ui, self, &[Cmd::Paste, Cmd::All, Cmd::Shot]);
            line(ui);
            if widgets::item(ui, ic::MAGNIFYING_GLASS, "Buscar y reemplazar", "Ctrl+F", true) { self.seek() }
            let i = self.focus_page();
            if widgets::item(ui, ic::FILE_PLUS, "Hoja en blanco después", "", true) { self.blank_after(i) }
            if widgets::item(ui, ic::ARROW_CLOCKWISE, "Girar la hoja", "", true) { self.turn_pages(1) }
            line(ui);
            if widgets::item(ui, ic::CORNERS_OUT, if self.zen { "Mostrar las barras" } else { "Ver sólo la hoja" }, "F", true) { self.zen = !self.zen }
            return;
        }
        ui.add_space(2.0);
        self.actions(ui, &[Cmd::Cut, Cmd::Copy, Cmd::Paste, Cmd::Duplicate, Cmd::Delete]);
        line(ui);
        if show(ui, self, &[Cmd::Write, Cmd::Box, Cmd::Loosen]) { line(ui) }
        self.actions(ui, &[Cmd::Front, Cmd::Up, Cmd::Down, Cmd::Back]);
        {
            use super::canvas::Side::*;
            self.actions(ui, &[Cmd::Align(Left), Cmd::Align(Middle), Cmd::Align(Right), Cmd::Align(Top), Cmd::Align(Center), Cmd::Align(Bottom)]);
        }
        line(ui);
        show(ui, self, &[Cmd::Group, Cmd::Ungroup, Cmd::Rename, Cmd::Lock, Cmd::Hide]);
        line(ui);
        show(ui, self, &[Cmd::Shot, Cmd::SavePng, Cmd::Flatten, Cmd::Everywhere, Cmd::Reset]);
    }
    fn extract(&mut self) {
        let list = ranges(&self.target_pages());
        self.ask(move |app, _| app.dialog = Some(Dialog::Export(super::dialogs::ExportState::of(list))));
    }

    fn organize_bar(&mut self, _: &mut App, ui: &mut Ui, l: &Lay) {
        let n = self.canvas.picked.len();
        let up = spring(ui.ctx(), Id::unique("barra-org"), (n > 0) as u8 as f32, 18.0, 0.3);
        if up < 0.02 { return }
        let wide = l.view.width() > 520.0;
        let b = Rect::from_center_size(pos2(l.view.center().x, l.view.bottom() - 82.0 + (1.0 - up) * 90.0), vec2(if wide { 490.0 } else { 300.0 }, 52.0));
        ui.float(egui::UiBuilder::new().max_rect(b).id_salt("barra-org"), |ui| {
            ui.multiply_opacity(up.clamp(0.0, 1.0));
            pill(ui, "organizar", b, 0.0, |ui| {
                ui.spacing_mut().item_spacing.x = if wide { 8.0 } else { 3.0 };
                ui.label(egui::RichText::new(if n == 1 { "1 hoja".into() } else { format!("{n} hojas") }).font(theme::strong(14.0)));
                if widgets::icon(ui, ic::ARROW_COUNTER_CLOCKWISE, "Girar a la izquierda", false).clicked() { self.turn_pages(-1) }
                if widgets::icon(ui, ic::ARROW_CLOCKWISE, "Girar a la derecha", false).clicked() { self.turn_pages(1) }
                if widgets::icon(ui, ic::COPY, "Duplicar (Ctrl+D)", false).clicked() { self.duplicate_pages() }
                if (if wide { widgets::button(ui, ic::SCISSORS, "Extraer a un PDF", Look::Ghost) } else { widgets::icon(ui, ic::SCISSORS, "Extraer a un PDF", false) }).clicked() { self.extract() }
                ui.add_enabled_ui(n < self.doc.pages.len(), |ui| if (if wide { widgets::button(ui, ic::TRASH, "Borrar", Look::Danger) } else { widgets::icon(ui, ic::TRASH, "Borrar", false) }).clicked() { self.delete_pages(); });
            });
        });
    }

    /// Página actual y zoom.
    fn nav(&mut self, buddy: bool, ui: &mut Ui, l: &Lay) {
        let p = pal();
        let n = self.doc.pages.len();
        let y = l.view.bottom() - if l.room == Room::Small { 24.0 } else { 30.0 } + (1.0 - l.show) * 70.0;
        if l.show < 0.02 { return }
        let edit = self.canvas.mode != Mode::Organize;
        let read = self.canvas.mode == Mode::Read;
        let (wide, rest) = if edit { ((38.0 + n.to_string().len() as f32 * 16.0).max(66.0), if read { 244.0 } else { 210.0 }) } else { (82.0, 148.0) };
        // En una ventana angosta se corre un poco: a la derecha está sentado Cito, y con un panel abierto queda poco lugar.
        let half = (wide + rest) / 2.0;
        let small = l.room == Room::Small;
        let left = if !small && l.dock.bottom() > y - 24.0 { l.dock.right() } else { l.desk.left() };
        let x = l.view.center().x.min(l.desk.right() - if buddy && small { 84.0 } else { 12.0 } - half).max(left + 8.0 + half);
        let b = Rect::from_center_size(pos2(x, y), vec2(if read { 330.0 } else { 290.0 }, 38.0));
        self.shelf = pill(ui, "nav", b, 0.0, |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let i = self.canvas.current;
            if edit {
                ui.add_enabled_ui(i > 0, |ui| if widgets::icon_sized(ui, ic::CARET_UP, "Página anterior", false, 28.0).clicked() { self.canvas.focus(&self.doc, i - 1) });
                self.which(ui, &format!("{} de {n}", i + 1), wide);
                ui.add_enabled_ui(i + 1 < n, |ui| if widgets::icon_sized(ui, ic::CARET_DOWN, "Página siguiente", false, 28.0).clicked() { self.canvas.focus(&self.doc, i + 1) });
            } else {
                // Con todas a la vista no hay una «actual»: sólo cuántas son.
                self.which(ui, &if n == 1 { "1 hoja".into() } else { format!("{n} hojas") }, wide);
            }
            ui.add_space(8.0);
            if widgets::icon_sized(ui, ic::MINUS, "Alejar", false, 28.0).clicked() { self.canvas.zoom_by(1.0 / 1.25, None) }
            let (r, z) = ui.allocate_exact_size(vec2(48.0, 28.0), Sense::click());
            widgets::rolling(ui, Id::unique("nav-z"), r.center(), &format!("{:.0} %", self.canvas.zoom_to * 100.0), theme::strong(13.5), mix(p.ink, p.blue, z.hovered() as u8 as f32));
            if z.on_hover_text("Ajustar a la ventana (Ctrl+0)").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { self.canvas.fit() }
            if widgets::icon_sized(ui, ic::PLUS, "Acercar", false, 28.0).clicked() { self.canvas.zoom_by(1.25, None) }
            if let Some(page) = self.doc.pages.get(self.canvas.current).filter(|_| read) {
                let whole = self.canvas.is_whole(page);
                let (g, tip) = if whole { (ic::ARROWS_OUT_LINE_HORIZONTAL, "Ajustar al ancho (W)") } else { (ic::FRAME_CORNERS, "Ver la hoja entera (W)") };
                if widgets::icon_sized(ui, g, tip, false, 28.0).clicked() { self.fill(!whole) }
            }
        });
    }

    /// Por qué hoja se va. Con un clic se escribe a cuál ir.
    fn which(&mut self, ui: &mut Ui, text: &str, wide: f32) {
        let (p, n) = (pal(), self.doc.pages.len());
        let (r, z) = ui.allocate_exact_size(vec2(wide, 28.0), Sense::click());
        let Some((num, fresh)) = &mut self.jump else {
            let live = n > 1 && z.hovered();
            widgets::rolling(ui, Id::unique("nav-n"), r.center(), text, theme::strong(13.5), mix(p.ink, p.blue, live as u8 as f32));
            if n > 1 && z.on_hover_text("Escribir a qué hoja ir").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { self.jump = Some(((self.canvas.current + 1).to_string(), true)) }
            return;
        };
        let k = Id::unique("ir-a");
        let field = egui::TextEdit::singleline(num).id(k).char_limit(6).font(theme::strong(13.5)).align(Align2::CENTER_CENTER).margin(egui::Margin::symmetric(4, 3)).desired_width(wide - 8.0);
        let e = ui.put(r.shrink2(vec2(4.0, 1.0)), field);
        if std::mem::take(fresh) {
            e.request_focus();
            let mut s = egui::TextEdit::load_state(ui.ctx(), k).unwrap_or_default();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(num.chars().count()))));
            s.store(ui.ctx(), k);
        } else if e.lost_focus() || !e.has_focus() {
            let to = num.trim().parse::<usize>().ok().filter(|_| ui.input(|i| i.key_pressed(Key::Enter)));
            self.jump = None;
            let Some(i) = to.map(|t| t.clamp(1, n) - 1) else { return };
            self.canvas.focus(&self.doc, i);
            // Entre tantas miniaturas, que se note cuál es.
            if self.canvas.mode == Mode::Organize { self.canvas.picked = [self.doc.pages[i].id].into() }
        }
    }

    /// Propiedades, capas e historial: fijos, en un cajón o en una bandeja.
    fn panels(&mut self, app: &mut App, ui: &mut Ui, l: &Lay) {
        let p = pal();
        if l.show < 0.01 { return }
        const TABS: [(Tab, &str, &str); 3] = [(Tab::Props, ic::SLIDERS_HORIZONTAL, "Propiedades"), (Tab::Layers, ic::STACK, "Capas"), (Tab::Past, ic::CLOCK_COUNTER_CLOCKWISE, "Historial")];
        let back = |ui: &Ui, r: Rect| {
            ui.interact(r, Id::unique("panel-tapa"), Sense::click_and_drag());
            ui.painter().rect_filled(r, 0, p.surface);
        };
        if l.room == Room::Wide {
            let r = l.side;
            back(ui, r);
            ui.painter().vline(r.left(), r.y_range(), Stroke::new(1.0, p.line));
            let edge = ui.interact(Rect::from_x_y_ranges(r.left() - 4.0..=r.left() + 3.0, r.y_range()), Id::unique("panel-borde"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            let h = spring(ui.ctx(), Id::unique("panel-borde-h"), (edge.hovered() || edge.dragged()) as u8 as f32, 22.0, 0.0);
            if h > 0.0 { ui.painter().vline(r.left(), r.y_range(), Stroke::new(1.0 + 2.0 * h, p.blue.gamma_multiply(h))); }
            if let Some(m) = edge.interact_pointer_pos().filter(|_| edge.dragged()) { app.set.panel = (r.right() - m.x).clamp(256.0, 460.0) }
            if edge.double_clicked() { app.set.panel = 292.0 }
            if edge.drag_stopped() || edge.double_clicked() { app.save_settings() }
            if r.height() < 480.0 {
                // Sin altura para los dos, van de a uno.
                let head = Rect::from_min_size(r.min + vec2(12.0, 10.0), vec2(r.width() - 24.0, 34.0));
                ui.float(egui::UiBuilder::new().max_rect(head), |ui| widgets::tabs(ui, "panel-uno", &mut self.tab, &TABS.map(|t| (t.0, t.2))));
                return self.tab_body(app, ui, Rect::from_min_max(pos2(r.left(), head.bottom() + 4.0), r.max), self.tab);
            }
            let cut = r.top() + (r.height() * app.set.split).clamp(170.0, r.height() - 220.0);
            self.tab_body(app, ui, Rect::from_min_max(r.min, pos2(r.right(), cut)), Tab::Props);
            let bar = ui.interact(Rect::from_x_y_ranges(r.x_range(), cut - 5.0..=cut + 5.0), Id::unique("panel-corte"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
            let h = spring(ui.ctx(), Id::unique("panel-corte-h"), (bar.hovered() || bar.dragged()) as u8 as f32, 22.0, 0.0);
            ui.painter().hline(r.x_range(), cut, Stroke::new(1.0 + 2.0 * h, mix(p.line, p.blue, h)));
            ui.painter().rect_filled(Rect::from_center_size(pos2(r.center().x, cut), vec2(34.0 + 14.0 * h, 4.0 + h)), 2.5, mix(p.line, p.blue, h));
            if let Some(m) = bar.interact_pointer_pos().filter(|_| bar.dragged()) { app.set.split = ((m.y - r.top()) / r.height()).clamp(0.2, 0.8) }
            if bar.double_clicked() { app.set.split = 0.5 }
            if bar.drag_stopped() || bar.double_clicked() { app.save_settings() }
            let head = Rect::from_min_size(pos2(r.left() + 12.0, cut + 11.0), vec2(r.width() - 24.0, 34.0));
            ui.float(egui::UiBuilder::new().max_rect(head).id_salt("bajo"), |ui| widgets::tabs(ui, "panel-bajo", &mut self.low, &[(Tab::Layers, "Capas"), (Tab::Past, "Historial")]));
            return self.tab_body(app, ui, Rect::from_min_max(pos2(r.left(), head.bottom() + 6.0), r.max), self.low);
        }
        let flat = l.room == Room::Small;
        if l.open > 0.01 {
            // Que no se dibuje encima de la tira de botones mientras entra.
            let clip = if flat { Rect::from_min_max(l.strip.left_bottom(), ui.max_rect().max) } else { Rect::from_min_max(l.side.min, l.strip.left_bottom()) };
            ui.float(egui::UiBuilder::new().max_rect(l.side).id_salt("cajon"), |ui| {
                ui.set_clip_rect(clip);
                back(ui, l.side);
                if !flat { ui.painter().vline(l.side.left() + 0.5, l.side.y_range(), Stroke::new(1.0, p.line)); }
                // Las propiedades y las capas traen su encabezado; la lista de pasos, no.
                let gap = if self.tab == Tab::Past { 8.0 } else { 0.0 };
                self.tab_body(app, ui, Rect::from_min_max(l.side.min + vec2(0.0, gap), l.side.max), self.tab);
            });
        }
        let s = l.strip;
        ui.interact(s, Id::unique("tira-tapa"), Sense::click_and_drag());
        ui.painter().rect_filled(s, 0, p.surface);
        if flat { ui.painter().hline(s.x_range(), s.top(), Stroke::new(1.0, p.line)); } else { ui.painter().vline(s.left(), s.y_range(), Stroke::new(1.0, p.line)); }
        for (i, (t, g, name)) in TABS.into_iter().enumerate() {
            let c = if flat {
                let w = s.width() / 3.0;
                Rect::from_min_size(pos2(s.left() + i as f32 * w, s.top()), vec2(w, s.height())).shrink2(vec2(5.0, 5.0))
            } else {
                Rect::from_min_size(s.min + vec2(6.0, 10.0 + i as f32 * 44.0), Vec2::splat(38.0))
            };
            let resp = ui.interact(c, Id::unique(("solapa", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, self.open && self.tab == t, name));
            let on = spring(ui.ctx(), resp.id.with("a"), (self.open && self.tab == t) as u8 as f32, 22.0, 0.0);
            let h = spring(ui.ctx(), resp.id.with("h"), resp.hovered() as u8 as f32, 26.0, 0.0);
            ui.painter().rect_filled(c, 10, mix(p.hover.gamma_multiply(h), p.blue_soft, on));
            widgets::ripple(ui, &resp, c, p.ink, 10);
            let fg = mix(mix(p.muted, p.ink, h.max(0.35)), p.blue, on);
            let f = |s: f32| if on > 0.5 { theme::filled(s) } else { theme::body(s) };
            if flat {
                let w = ui.painter().layout_no_wrap(name.into(), theme::strong(13.0), fg).size().x;
                let x = c.center().x - (w + 24.0) / 2.0;
                ui.painter().text(pos2(x + 9.0, c.center().y), Align2::CENTER_CENTER, g, f(18.0), fg);
                ui.painter().text(pos2(x + 24.0, c.center().y), Align2::LEFT_CENTER, name, theme::strong(13.0), fg);
            } else {
                ui.painter().text(c.center(), Align2::CENTER_CENTER, g, f(21.0 + h), fg);
            }
            if !flat { widgets::hint(ui, &resp, name, "", vec2(-1.0, 0.0)) }
            if resp.clicked() {
                self.open = !(self.open && self.tab == t);
                self.tab = t;
            }
        }
    }
    fn tab_body(&mut self, app: &mut App, ui: &mut Ui, r: Rect, t: Tab) {
        let inner = r.shrink2(vec2(if t == Tab::Props { 16.0 } else { 10.0 }, 0.0));
        ui.float(egui::UiBuilder::new().max_rect(inner).id_salt(("solapa", t as u8)), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(r));
            match t {
                Tab::Props => self.props(app, ui),
                Tab::Layers => self.layers(app, ui),
                Tab::Past => self.history(ui),
            }
        });
    }
    pub fn typing(&self) -> Option<&Typing> {
        self.canvas.typing.as_ref()
    }
}

/// Cómo quedó repartida la ventana en este cuadro.
struct Lay {
    room: Room,
    top: Rect,
    /// Todo el lienzo.
    desk: Rect,
    /// La parte del lienzo que no tapa nada.
    view: Rect,
    side: Rect,
    /// Botones que abren el panel cuando no entra fijo.
    strip: Rect,
    /// Cuánto se abrió el cajón.
    open: f32,
    /// Cuánto se ven las barras.
    show: f32,
    dock: Rect,
    cell: f32,
}

/// Fondo de una barra flotante.
fn surface(ui: &Ui, r: Rect, radius: f32) {
    let p = pal();
    ui.painter().add(theme::shadow(24, 8, 0.14).as_shape(r, radius));
    ui.painter().rect_filled(r, radius, p.surface);
    ui.painter().rect_stroke(r, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
}
/// Barra flotante con botones centrados. `radius` 0 la hace pastilla.
fn pill(ui: &mut Ui, name: &str, r: Rect, radius: f32, add: impl FnOnce(&mut Ui)) -> Rect {
    let id = Id::unique(("pill", name));
    // Se ajusta a lo que tiene adentro, medido en el cuadro anterior.
    let w: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(r.width() - 24.0);
    let r = Rect::from_center_size(r.center(), vec2(w + 24.0, r.height()));
    ui.interact(r, id.with("tapa"), Sense::click_and_drag());
    surface(ui, r, if radius > 0.0 { radius } else { r.height() / 2.0 });
    let inner = Rect::from_center_size(r.center(), vec2(w, r.height()));
    let got = ui.float(egui::UiBuilder::new().max_rect(inner).id_salt(id).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        add(ui);
        ui.min_rect().width()
    });
    if got.is_finite() && (got - w).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, got));
        ui.ctx().request_repaint();
    }
    r
}

/// `[0,1,2,4]` → `1-3, 5`
pub fn ranges(v: &[usize]) -> String {
    let mut out: Vec<(usize, usize)> = vec![];
    for i in v.iter().map(|i| i + 1) {
        match out.last_mut() { Some(l) if l.1 + 1 == i => l.1 = i, _ => out.push((i, i)) }
    }
    out.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect::<Vec<_>>().join(", ")
}
/// `1-3, 5` → `[0,1,2,4]`. Vacío son todas.
pub fn parse_ranges(s: &str, n: usize) -> Result<Vec<usize>, String> {
    if s.trim().is_empty() { return Ok((0..n).collect()) }
    let mut out = vec![];
    for part in s.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let num = |t: &str, d: usize| if t.trim().is_empty() { Ok(d) } else { t.trim().parse::<usize>().map_err(|_| format!("No entiendo «{part}»")) };
        let (a, b) = (num(a, 1)?, num(b, n)?);
        if a == 0 || b == 0 || a > n || b > n { return Err(format!("Hay {n} hojas; «{part}» se pasa")) }
        if a <= b { out.extend(a - 1..b) } else { out.extend((b - 1..a).rev()) }
    }
    if out.is_empty() { Err("Falta indicar qué hojas".into()) } else { Ok(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_both_ways() {
        assert_eq!(ranges(&[0, 1, 2, 4]), "1-3, 5");
        assert_eq!(parse_ranges("1-3, 5", 6), Ok(vec![0, 1, 2, 4]));
        assert_eq!(parse_ranges("", 2), Ok(vec![0, 1]));
        assert_eq!(parse_ranges("3-1", 3), Ok(vec![2, 1, 0]));
        assert_eq!(parse_ranges("2-", 3), Ok(vec![1, 2]));
        for bad in ["0", "4", "1-9", "a", ","] {
            assert!(parse_ranges(bad, 3).is_err(), "{bad}");
        }
    }
    #[test]
    fn undo_and_redo() {
        let mut d = Doc::new("x");
        for _ in 0..3 { let p = d.blank(100.0, 100.0); d.pages.push(p) }
        let mut e = Editor::new(&egui::Context::default(), d, Some("o-1".into()));
        e.begin();
        e.canvas.current = 1;
        assert!(e.delete_pages());
        e.commit();
        assert_eq!((e.doc.pages.len(), e.replaces.as_deref()), (2, Some("o-1")));
        e.turn_pages(1);
        e.undo();
        assert_eq!(e.doc.pages[1].turns, 0);
        e.undo();
        assert_eq!(e.doc.pages.len(), 3);
        e.redo();
        assert_eq!(e.doc.pages.len(), 2);
        // El historial va y viene de un salto.
        e.jump(2);
        assert_eq!(e.doc.pages[1].turns, 1);
        assert_eq!(e.undo[1].1.text, "Girar la hoja");
        e.jump(0);
        assert_eq!((e.doc.pages.len(), e.redo.len()), (3, 2));
        e.jump(1);
        // Nunca se puede quedar sin hojas.
        e.canvas.current = 0;
        e.delete_pages();
        assert!(!e.delete_pages());
    }
}
