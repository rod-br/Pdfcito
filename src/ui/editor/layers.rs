//! Panel de capas: lo agregado, el contenido original con sus propias capas y el papel, como una sola pila.
use super::past::glyph;
use super::props::object_glyph;
use super::*;
use crate::ui::canvas::obj_rect;
use crate::ui::draw::{Brush, checker, mesh_uv};
use eframe::egui::{Color32, Shape, WidgetInfo};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Row {
    El(u64),
    Group(u64),
    Base,
    /// Capa que ya venía en el PDF: posición en `Doc::native`.
    Native(usize),
    Obj(usize),
    Paper,
}
#[derive(Clone, Copy, Debug)]
struct Line {
    row: Row,
    depth: f32,
    h: f32,
}
/// Lo que se está llevando a otro lugar de la pila.
struct Haul {
    rows: Vec<Row>,
    ids: Vec<u64>,
    /// Dónde se agarró, respecto del primer renglón.
    grab: Vec2,
    folder: bool,
}
/// Dónde caería lo que se lleva.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Slot {
    /// Antes de qué renglón.
    row: usize,
    y: f32,
    /// Lugar en la pila, como lo cuenta `Page::restack`.
    at: usize,
    group: u64,
    /// Sobre una carpeta cerrada: entra en ella.
    into: bool,
}

#[derive(Default)]
pub struct List {
    page: u64,
    born: f64,
    at: HashMap<Row, (f32, f32)>,
    /// El contenido original se ve por dentro.
    open: bool,
    haul: Option<Haul>,
    /// Se arrastra sobre los ojos o los candados: les pone a todos lo mismo.
    sweep: Option<(bool, bool)>,
    rename: Option<(Row, String, bool)>,
    anchor: Option<Row>,
    /// Lo elegido que ya se mostró en la lista.
    shown: Vec<Sel>,
}

/// Lo que se ve de un renglón.
struct Face {
    name: String,
    sub: String,
    glyph: &'static str,
    on: bool,
    /// Se ve de verdad: ni ella ni lo que la contiene está oculto.
    lit: bool,
    eye: bool,
    lock: Option<bool>,
}

enum Do {
    Pick(Row, Modifiers),
    Eye(Row, bool),
    Lock(Row, bool),
    Open(Row),
    Rename(Row),
    Named(Row, String),
    Grab(Row, Vec2),
}

const TALL: f32 = 42.0;
const SHORT: f32 = 32.0;

/// Los renglones de una hoja, de arriba hacia abajo.
fn lines(doc: &Doc, p: &Page, objs: Option<&[usize]>) -> Vec<Line> {
    let mut v = vec![];
    let stack = |v: &mut Vec<Line>, els: &[Element]| {
        let mut g = 0;
        for e in els.iter().rev() {
            if e.group != g {
                g = e.group;
                if g != 0 { v.push(Line { row: Row::Group(g), depth: 0.0, h: TALL }) }
            }
            if g == 0 || p.group(g).is_none_or(|x| x.open) { v.push(Line { row: Row::El(e.id), depth: (g != 0) as u8 as f32, h: TALL }) }
        }
    };
    let (under, over) = p.elements.split_at(p.below());
    stack(&mut v, over);
    if p.kind != PageKind::Blank {
        v.push(Line { row: Row::Base, depth: 0.0, h: TALL });
        if let (Some(objs), &PageKind::Pdf { src, .. }) = (objs, &p.kind) {
            v.extend(doc.native.iter().enumerate().filter(|(_, n)| n.src == src).map(|(i, n)| Line { row: Row::Native(i), depth: 1.0 + n.depth as f32, h: SHORT }));
            v.extend(objs.iter().map(|o| Line { row: Row::Obj(*o), depth: 1.0, h: SHORT }));
        }
    }
    stack(&mut v, under);
    v.push(Line { row: Row::Paper, depth: 0.0, h: TALL });
    v
}

/// Lugares donde se puede soltar, entre los renglones que quedan (`rest`).
fn slots(p: &Page, rest: &[Line], held: &[u64], folder: bool, inside: bool) -> Vec<Slot> {
    let count = |g: u64| p.elements.iter().filter(|e| e.group == g && !held.contains(&e.id)).count();
    let low = p.elements.iter().filter(|e| e.under && !held.contains(&e.id)).count();
    let base = rest.iter().position(|l| l.row == Row::Base);
    let group = |l: Option<&Line>| match l.map(|l| l.row) { Some(Row::El(id)) => p.elements.iter().find(|e| e.id == id).map_or(0, |e| e.group), Some(Row::Group(g)) => g, _ => 0 };
    let closed = |l: &Line| matches!(l.row, Row::Group(g) if p.group(g).is_some_and(|x| !x.open));
    let mut out = vec![];
    let mut y = 0.0;
    for i in 0..rest.len() {
        // Cuántos lugares de la pila quedan por debajo.
        let n: usize = rest[i..].iter().map(|l| match l.row { Row::El(_) => 1, Row::Group(g) if closed(l) => count(g), _ => 0 }).sum();
        let at = n + base.map_or(n >= low, |b| b >= i) as usize;
        let (prev, next) = (i.checked_sub(1).map(|k| &rest[k]), &rest[i]);
        if !matches!(next.row, Row::Native(_) | Row::Obj(_)) {
            let above = match prev { Some(l) if closed(l) => 0, l => group(l) };
            let below = if matches!(next.row, Row::El(_)) { group(Some(next)) } else { 0 };
            let choice = if above == 0 || (above != below && !inside) { 0 } else { above };
            // Dentro de una carpeta no entra otra.
            if !(folder && above != 0 && above == below) {
                let g = if folder { 0 } else if above != 0 && above == below { above } else { choice };
                out.push(Slot { row: i, y, at, group: g, into: false });
            }
            if closed(next) && !folder {
                if let Row::Group(g) = next.row { out.push(Slot { row: i, y: y + next.h / 2.0, at, group: g, into: true }) }
            }
        }
        y += next.h;
    }
    out
}

impl Editor {
    /// Objetos originales de una hoja, del que está más arriba al que está más abajo.
    fn objs_by_depth(&self, p: &Page) -> Vec<usize> {
        let Some(pc) = self.canvas.contents_of(p) else { return vec![] };
        let mut v: Vec<usize> = (0..pc.objects.len()).filter(|i| pc.objects[*i].seen && !p.edit(*i).is_some_and(|e| e.delete)).collect();
        v.sort_by_key(|i| std::cmp::Reverse(pc.objects[*i].z()));
        v
    }
    /// La carpeta elegida entera, si lo elegido es justo eso.
    pub(super) fn whole_group(&self) -> Option<u64> {
        let p = &self.doc.pages[self.canvas.page_of(&self.doc)?];
        let ids = self.canvas.ids();
        let g = p.elements.iter().find(|e| ids.contains(&e.id))?.group;
        (g != 0 && ids.len() == self.canvas.sel.len() && p.elements.iter().all(|e| ids.contains(&e.id) == (e.group == g))).then_some(g)
    }
    pub(super) fn start_rename(&mut self) {
        let row = match (self.whole_group(), self.canvas.only()) {
            (Some(g), _) => Row::Group(g),
            (_, Some(Sel::El(id))) => Row::El(id),
            (_, Some(Sel::Obj(o))) => { self.list.open = true; Row::Obj(o) }
            _ => return,
        };
        let i = self.focus_page();
        let name = self.face(i, row).name;
        self.list.rename = Some((row, name, true));
        // Si las capas no están a la vista, se muestran.
        (self.low, self.tab, self.open, self.zen) = (Tab::Layers, Tab::Layers, true, false);
        self.list.page = self.doc.pages[i].id;
    }

    pub(super) fn layers(&mut self, app: &mut App, ui: &mut Ui) {
        let i = self.focus_page();
        let Some(page) = self.doc.pages.get(i).map(|p| p.id) else { return };
        let now = ui.input(|i| i.time);
        if self.list.page != page { self.list = List { page, born: now, open: self.list.open, ..Default::default() } }
        ui.add_space(6.0);
        self.mix_bar(ui);
        ui.add_space(4.0);
        let area = ui.available_rect_before_wrap();
        let foot = Rect::from_min_max(pos2(area.left(), area.bottom() - 44.0), area.max);
        let body = Rect::from_min_max(area.min, pos2(area.right(), foot.top()));
        ui.float(egui::UiBuilder::new().max_rect(body).id_salt("lista"), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(body));
            self.list_ui(app, ui, i, now)
        });
        ui.painter().hline(area.x_range(), foot.top(), Stroke::new(1.0, pal().line));
        ui.float(egui::UiBuilder::new().max_rect(foot).id_salt("pie").layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| self.foot(ui, i));
    }

    /// Fusión y opacidad de lo elegido.
    fn mix_bar(&mut self, ui: &mut Ui) {
        let c = pal();
        if self.canvas.sel.is_empty() && self.special != Some(Special::Base) {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            ui.painter().text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, "Elegí una capa para mezclarla", theme::body(13.0), c.muted);
            return;
        }
        self.mix_ui(ui, false);
    }

    fn foot(&mut self, ui: &mut Ui, i: usize) {
        ui.spacing_mut().item_spacing.x = 3.0;
        let b = widgets::icon(ui, ic::CIRCLE_HALF, "Capa de ajuste: cambia todo lo de abajo", false);
        egui::Popup::menu(&b).show(|ui| {
            widgets::menu_look(ui, 210.0);
            widgets::muted(ui, "Efectos sobre toda la hoja");
            for (k, (name, mode, color, opacity)) in ADJUSTS.iter().enumerate() {
                let e = || Element { name: name.to_string(), blend: Some(*mode), opacity: *opacity, ..Element::new(0, [0.0, 0.0, self.doc.pages[i].size.0, self.doc.pages[i].size.1], Kind::Adjust { color: *color }) };
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, *name));
                let h = spring(ui.ctx(), Id::unique(("ajuste", k)), resp.hovered() as u8 as f32, 32.0, 0.0);
                ui.painter().rect_filled(r, 8, pal().blue_soft.gamma_multiply(h));
                let o = pos2(r.left() + 18.0, r.center().y);
                ui.painter().circle(o, 8.0 + h, widgets::rgb(*color), Stroke::new(1.2, pal().muted));
                ui.painter().text(o + vec2(18.0 + h * 2.0, 0.0), Align2::LEFT_CENTER, *name, theme::body(14.0), mix(pal().ink, pal().blue, h));
                // Con sólo pasar por encima ya se ve en la hoja.
                if resp.hovered() { self.canvas.extra = Some((self.doc.pages[i].id, e())) }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    let e = e();
                    self.canvas.extra = None;
                    self.canvas.current = i;
                    self.canvas.clear();
                    self.add(e);
                    ui.close();
                }
            }
        });
        self.actions(ui, &[Cmd::Group, Cmd::Duplicate, Cmd::Flatten, Cmd::Up, Cmd::Down, Cmd::Delete]);
    }

    fn face(&self, i: usize, row: Row) -> Face {
        let p = &self.doc.pages[i];
        let mixed = |b: Blend, usual: Blend, o: f32, more: &str| {
            let mut v: Vec<String> = vec![];
            if b != usual { v.push(b.name().into()) }
            if o < 0.995 { v.push(format!("{:.0} %", o * 100.0)) }
            if !more.is_empty() { v.push(more.into()) }
            v.join(" · ")
        };
        let blank = Face { name: String::new(), sub: String::new(), glyph: ic::STACK, on: true, lit: true, eye: true, lock: None };
        match row {
            Row::El(id) => p.elements.iter().find(|e| e.id == id).map_or(blank, |e| {
                let usual = Element { blend: None, ..e.clone() }.mode();
                let more = if let Kind::Adjust { .. } = e.kind { "ajuste" } else if e.shadow.is_some() { "sombra" } else { "" };
                Face { name: e.title(), sub: mixed(e.mode(), usual, e.opacity, more), glyph: glyph(&e.kind), on: !e.hidden, lit: p.shown(e), eye: e.kind != Kind::Redact, lock: Some(e.locked) }
            }),
            Row::Group(g) => {
                let n = p.elements.iter().filter(|e| e.group == g).count();
                p.group(g).map_or(Face { name: "Carpeta".into(), ..Face { sub: String::new(), glyph: ic::FOLDER, on: true, lit: true, eye: true, lock: None, name: String::new() } }, |x| Face {
                    name: x.name.clone(), sub: if n == 1 { "1 capa".into() } else { format!("{n} capas") }, glyph: if x.open { ic::FOLDER_OPEN } else { ic::FOLDER }, on: !x.hidden, lit: !x.hidden, eye: true, lock: Some(x.locked),
                })
            }
            Row::Base => {
                let n = self.canvas.contents_of(p).map_or(0, |c| c.objects.len());
                let more = match n { 0 => String::new(), 1 => "1 objeto".into(), n => format!("{n} objetos") };
                Face {
                    name: if matches!(p.kind, PageKind::Image { .. }) { "Foto de la hoja" } else { "Contenido original" }.into(), sub: mixed(p.base.blend, Blend::Normal, p.base.opacity, &more), glyph: ic::FILE_PDF,
                    on: !p.base.hidden, lit: !p.base.hidden, eye: true, lock: Some(p.base.locked),
                }
            }
            Row::Native(k) => self.doc.native.get(k).map_or(blank, |n| Face { name: n.name.clone(), sub: String::new(), glyph: if n.id == (0, 0) { ic::FOLDER } else { ic::STACK }, on: n.on, lit: n.on && !p.base.hidden, eye: n.id != (0, 0), lock: None }),
            Row::Obj(o) => {
                let (Some(obj), e) = (self.canvas.contents_of(p).and_then(|c| c.objects.get(o)), p.edit(o)) else { return blank };
                let kind = match &obj.kind { ObjKind::Text { text, .. } => short(e.and_then(|e| e.text.as_deref()).unwrap_or(text)).unwrap_or_else(|| "Texto".into()), ObjKind::Image => "Imagen".into(), ObjKind::Path => "Trazo".into(), ObjKind::Group => "Grupo".into(), ObjKind::Shading => "Degradado".into() };
                let name = e.map(|e| e.name.clone()).filter(|n| !n.is_empty()).unwrap_or(kind);
                let on = !e.is_some_and(|e| e.hidden);
                Face { name, sub: String::new(), glyph: object_glyph(&obj.kind), on, lit: on && !p.base.hidden, eye: true, lock: Some(e.is_some_and(|e| e.locked)) }
            }
            Row::Paper => Face { name: "Papel".into(), sub: p.bg.map_or("Blanco".into(), |c| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])), glyph: ic::NOTE_BLANK, eye: false, ..blank },
        }
    }
    fn is_picked(&self, i: usize, row: Row) -> bool {
        let p = &self.doc.pages[i];
        let here = p.id == self.canvas.on && !self.canvas.sel.is_empty();
        match row {
            Row::El(id) => here && self.canvas.sel.contains(&Sel::El(id)),
            Row::Obj(o) => here && self.canvas.sel.contains(&Sel::Obj(o)),
            Row::Group(g) => here && p.elements.iter().filter(|e| e.group == g).all(|e| self.canvas.sel.contains(&Sel::El(e.id))),
            Row::Base => self.special == Some(Special::Base),
            Row::Paper => self.special == Some(Special::Paper),
            Row::Native(_) => false,
        }
    }

    fn list_ui(&mut self, app: &mut App, ui: &mut Ui, i: usize, now: f64) {
        let c = pal();
        let objs = self.list.open.then(|| self.objs_by_depth(&self.doc.pages[i]));
        let all = lines(&self.doc, &self.doc.pages[i], objs.as_deref());
        let (m, down, esc) = ui.input(|i| (i.pointer.hover_pos(), i.pointer.primary_down(), i.key_pressed(Key::Escape)));
        if esc { self.list.haul = None }
        let held = self.list.haul.as_ref().map_or(vec![], |h| h.rows.clone());
        let (hand, rest): (Vec<Line>, Vec<Line>) = all.iter().partition(|l| held.contains(&l.row));
        let block: f32 = hand.iter().map(|l| l.h).sum::<f32>().min(TALL * 3.0);
        let few = self.doc.pages[i].elements.is_empty();
        let total: f32 = all.iter().map(|l| l.h).sum::<f32>() + if few { 74.0 } else { 14.0 };
        let mut acts = vec![];
        let mut target = None;
        // Lo que se eligió en la hoja se busca en la lista.
        let jump = (self.list.shown != self.canvas.sel).then(|| { self.list.shown = self.canvas.sel.clone(); self.canvas.sel.first().copied() }).flatten();
        egui::ScrollArea::vertical().id_salt(("capas", self.list.page)).auto_shrink(false).show(ui, |ui| {
            let w = ui.available_width();
            let (full, _) = ui.allocate_exact_size(vec2(w, total), Sense::hover());
            let (o, clip) = (full.min, ui.clip_rect());
            if let (Some(h), Some(m)) = (&self.list.haul, m) {
                let probe = m.y - o.y - h.grab.y + hand.first().map_or(TALL, |l| l.h) / 2.0;
                let inside = m.x > o.x + 62.0;
                let near = |s: &Slot| if s.into { (s.y - probe).abs() * 1.6 } else { (s.y - probe).abs() };
                target = slots(&self.doc.pages[i], &rest, &h.ids, h.folder, inside).into_iter().min_by(|a, b| near(a).total_cmp(&near(b)));
                // Cerca de los bordes la lista se corre sola.
                let push = (clip.top() + 28.0 - m.y).max(0.0) - (m.y - clip.bottom() + 28.0).max(0.0);
                if push != 0.0 { ui.scroll_with_delta(vec2(0.0, push * widgets::dt(ui.ctx()) * 14.0)); }
                ui.ctx().request_repaint();
            }
            let d = widgets::dt(ui.ctx());
            let mut y = 0.0;
            for (k, l) in rest.iter().enumerate() {
                if target.is_some_and(|t| t.row == k && !t.into) { y += block }
                let s = self.list.at.entry(l.row).or_insert((y, 0.0));
                let seen = clip.top() - 60.0 < o.y + y.min(s.0) && o.y + y.max(s.0) < clip.bottom() + 60.0;
                if seen { widgets::step(&mut s.0, &mut s.1, y, d, 24.0, 0.16) } else { *s = (y, 0.0) }
                if s.1 != 0.0 { ui.ctx().request_repaint() }
                let r = Rect::from_min_size(o + vec2(0.0, s.0), vec2(w, l.h));
                y += l.h;
                if let (Some(Sel::El(id)), Row::El(x)) = (jump, l.row) { if id == x { ui.scroll_to_rect(r, None) } }
                if let (Some(Sel::Obj(id)), Row::Obj(x)) = (jump, l.row) { if id == x { ui.scroll_to_rect(r, None) } }
                if !r.intersects(clip) { continue }
                // Al llegar a una hoja, los renglones entran de a uno.
                let t = if theme::calm() { 1.0 } else { widgets::ease(((now - self.list.born) as f32 * 4.0 - k as f32 * 0.09).clamp(0.0, 1.0)) };
                if t < 1.0 { ui.ctx().request_repaint() }
                let into = target.is_some_and(|t| t.into && t.row == k);
                self.row_ui(&mut app.fonts, ui, i, l, r.translate(vec2((1.0 - t) * 16.0, 0.0)), t, into, &mut acts);
            }
            if few {
                let at = o + vec2(6.0, total - 62.0);
                let inside = if all.iter().any(|l| l.row == Row::Base) { " Abrí el contenido original para ver cada texto e imagen del PDF." } else { "" };
                let g = ui.painter().layout(format!("Lo que agregues aparece acá, arriba de todo.{inside}"), theme::body(12.5), c.muted, w - 12.0);
                ui.painter().galley(at, g, c.muted);
            }
            // Raya que marca dónde va a caer.
            if let Some(t) = target.filter(|t| !t.into) {
                let x = o.x + if t.group != 0 { 44.0 } else { 28.0 };
                let x = spring(ui.ctx(), Id::unique("capa-raya-x"), x, 30.0, 0.0);
                let y = spring(ui.ctx(), Id::unique("capa-raya-y"), t.y + 1.0, 34.0, 0.1) + o.y;
                ui.painter().hline(x..=o.x + w, y, Stroke::new(2.0, c.blue));
                ui.painter().circle(pos2(x, y), 3.5, c.surface, Stroke::new(2.0, c.blue));
            }
        });
        // Lo que se lleva va en la mano, por encima de todo.
        if let (Some(h), Some(m)) = (&self.list.haul, m) {
            let at = m - h.grab;
            let w = ui.max_rect().width();
            let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("capas-mano"));
            let k = spring(ui.ctx(), Id::unique("capas-mano-k"), 1.0, 22.0, 0.4);
            let mut u = Ui::new(ui.ctx().clone(), Id::unique("capas-mano-ui"), egui::UiBuilder::new().layer_id(layer).max_rect(Rect::EVERYTHING));
            u.set_opacity(0.94);
            let show: Vec<&Line> = hand.iter().take(3).collect();
            let r = Rect::from_min_size(at, vec2(w, show.iter().map(|l| l.h).sum()));
            u.painter().add(theme::shadow(26, 10, 0.26 * k).as_shape(r, 10));
            u.painter().rect_filled(r, 10, c.surface);
            u.painter().rect_stroke(r, 10, Stroke::new(1.5, c.blue), StrokeKind::Inside);
            let mut y = at.y;
            for l in show {
                self.row_ui(&mut app.fonts, &mut u, i, l, Rect::from_min_size(pos2(at.x, y), vec2(w, l.h)), 1.0, false, &mut vec![]);
                self.list.at.insert(l.row, (y - ui.max_rect().top(), 0.0));
                y += l.h;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if !down {
                let h = self.list.haul.take().unwrap();
                if let Some(t) = target { self.settle(i, h, t) }
            }
        }
        if !down { self.list.sweep = None }
        for a in acts { self.act(i, a, &all) }
    }

    /// Lo que se llevaba queda en su lugar nuevo.
    fn settle(&mut self, i: usize, h: Haul, t: Slot) {
        let page = self.doc.pages[i].id;
        let mut ids = h.ids;
        if let [Row::Obj(_), ..] = h.rows[..] {
            // Un objeto del PDF se suelta de la hoja al sacarlo de su carpeta.
            let sel = h.rows.iter().filter_map(|r| if let Row::Obj(o) = r { Some(Sel::Obj(*o)) } else { None }).collect();
            self.canvas.select(page, sel);
            self.canvas.loosen(&mut self.doc);
            ids = self.canvas.ids();
        }
        let p = &mut self.doc.pages[i];
        let was: Vec<_> = p.elements.iter().map(|e| (e.id, e.group, e.under)).collect();
        p.restack(&ids, t.at, (!h.folder).then_some(t.group));
        if was != p.elements.iter().map(|e| (e.id, e.group, e.under)).collect::<Vec<_>>() || !matches!(h.rows[0], Row::El(_) | Row::Group(_)) { self.touch() }
    }

    fn act(&mut self, i: usize, a: Do, all: &[Line]) {
        let page = self.doc.pages[i].id;
        let sels = |ed: &Editor, row: Row| -> Vec<Sel> {
            match row {
                Row::El(id) => vec![Sel::El(id)],
                Row::Obj(o) => vec![Sel::Obj(o)],
                Row::Group(g) => ed.doc.pages[i].elements.iter().filter(|e| e.group == g).map(|e| Sel::El(e.id)).collect(),
                _ => vec![],
            }
        };
        match a {
            Do::Pick(row, m) => {
                self.canvas.tool = Tool::Select;
                self.canvas.typing = None;
                self.special = match row { Row::Base => Some(Special::Base), Row::Paper => Some(Special::Paper), _ => None };
                let mut list = sels(self, row);
                if list.is_empty() { self.canvas.clear(); return }
                let same = self.canvas.on == page && !self.canvas.sel.is_empty();
                if let (true, true, Some(a)) = (m.shift, same, self.list.anchor) {
                    let at = |r: Row| all.iter().position(|l| l.row == r);
                    if let (Some(a), Some(b)) = (at(a), at(row)) {
                        list = all[a.min(b)..=a.max(b)].iter().flat_map(|l| sels(self, l.row)).collect();
                        let mut once = std::collections::HashSet::new();
                        list.retain(|s| once.insert(*s));
                    }
                } else if m.command && same {
                    let on = list.iter().all(|s| self.canvas.sel.contains(s));
                    let mut now = self.canvas.sel.clone();
                    now.retain(|s| !list.contains(s));
                    if !on { now.extend(list) }
                    list = now;
                    self.list.anchor = Some(row);
                } else {
                    self.list.anchor = Some(row);
                }
                self.list.shown = list.clone();
                self.canvas.select(page, list);
                // Elegida desde acá, una capa de una carpeta se mueve sola.
                self.canvas.enter = if let Row::El(id) = row { self.doc.pages[i].elements.iter().find(|e| e.id == id).map_or(0, |e| e.group) } else { 0 };
                if self.canvas.current != i { self.canvas.focus(&self.doc, i) }
            }
            Do::Eye(row, on) => {
                let p = &mut self.doc.pages[i];
                match row {
                    Row::El(id) => p.elements.iter_mut().filter(|e| e.id == id && e.kind != Kind::Redact).for_each(|e| e.hidden = !on),
                    Row::Group(g) => p.groups.iter_mut().filter(|x| x.id == g).for_each(|x| x.hidden = !on),
                    Row::Base => p.base.hidden = !on,
                    Row::Obj(o) => p.edit_mut(o).hidden = !on,
                    // Las capas propias del PDF son de todo el documento.
                    Row::Native(k) => if let Some(n) = self.doc.native.get_mut(k).filter(|n| n.id != (0, 0)) { n.on = on },
                    Row::Paper => return,
                }
                self.touch();
            }
            Do::Lock(row, on) => {
                let p = &mut self.doc.pages[i];
                match row {
                    Row::El(id) => p.elements.iter_mut().filter(|e| e.id == id).for_each(|e| e.locked = on),
                    Row::Group(g) => p.groups.iter_mut().filter(|x| x.id == g).for_each(|x| x.locked = on),
                    Row::Base => p.base.locked = on,
                    Row::Obj(o) => p.edit_mut(o).locked = on,
                    _ => return,
                }
                self.touch();
            }
            Do::Open(Row::Base) => self.list.open = !self.list.open,
            Do::Open(Row::Group(g)) => {
                // Abrir una carpeta no es un cambio para deshacer.
                let at = self.base.pages.iter_mut().find(|p| p.id == page);
                for p in [Some(&mut self.doc.pages[i]), at].into_iter().flatten() {
                    if let Some(x) = p.groups.iter_mut().find(|x| x.id == g) { x.open = !x.open }
                }
                self.snap = Arc::new(self.doc.clone());
            }
            Do::Open(_) => {}
            Do::Rename(row) => { let name = self.face(i, row).name; self.list.rename = Some((row, name, true)) }
            Do::Named(row, text) => {
                let text = text.trim().to_string();
                if text.is_empty() || text == self.face(i, row).name { return }
                let p = &mut self.doc.pages[i];
                match row {
                    Row::El(id) => p.elements.iter_mut().filter(|e| e.id == id).for_each(|e| e.name = text.clone()),
                    Row::Group(g) => p.groups.iter_mut().filter(|x| x.id == g).for_each(|x| x.name = text.clone()),
                    Row::Obj(o) => p.edit_mut(o).name = text,
                    _ => return,
                }
                self.touch();
            }
            Do::Grab(row, grab) => {
                let mut rows = vec![row];
                let folder = matches!(row, Row::Group(_));
                if !folder && self.is_picked(i, row) {
                    // Si es parte de lo elegido, va todo junto.
                    rows = all.iter().map(|l| l.row).filter(|r| std::mem::discriminant(r) == std::mem::discriminant(&row) && self.is_picked(i, *r)).collect();
                }
                let ids: Vec<u64> = match row {
                    Row::Group(g) => self.doc.pages[i].elements.iter().filter(|e| e.group == g).map(|e| e.id).collect(),
                    _ => rows.iter().filter_map(|r| if let Row::El(id) = r { Some(*id) } else { None }).collect(),
                };
                if folder { rows.extend(ids.iter().map(|id| Row::El(*id))) }
                self.list.haul = Some(Haul { rows, ids, grab, folder });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row_ui(&mut self, fonts: &mut theme::Fonts, ui: &mut Ui, i: usize, l: &Line, r: Rect, show: f32, into: bool, acts: &mut Vec<Do>) {
        let c = pal();
        let f = self.face(i, l.row);
        let p = &self.doc.pages[i];
        let id = Id::unique(("capa", p.id, l.row));
        let row = l.row;
        let resp = ui.interact(r, id, Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, self.is_picked(i, row), &f.name));
        let picked = self.is_picked(i, row);
        let a = spring(ui.ctx(), id.with("a"), picked as u8 as f32, 26.0, 0.0);
        let h = spring(ui.ctx(), id.with("h"), resp.contains_pointer() as u8 as f32, 34.0, 0.0);
        let lit = spring(ui.ctx(), id.with("l"), f.lit as u8 as f32, 20.0, 0.0);
        let q = ui.painter().clone();
        let bg = r.shrink2(vec2(0.0, 1.5));
        q.rect_filled(bg, 9, mix(c.hover.gamma_multiply(h * 0.85), c.blue_soft, a).gamma_multiply(show));
        if into { q.rect_stroke(bg, 9, Stroke::new(2.0, c.blue), StrokeKind::Inside); }
        // Algo de adentro está elegido y la carpeta está cerrada.
        let inner = match row {
            Row::Base => !self.list.open && self.canvas.on == p.id && self.canvas.sel.iter().any(|s| matches!(s, Sel::Obj(_))),
            Row::Group(g) => !picked && p.elements.iter().any(|e| e.group == g && self.canvas.on == p.id && self.canvas.sel.contains(&Sel::El(e.id))),
            _ => false,
        };
        if inner && !into { q.rect_stroke(bg, 9, Stroke::new(1.2, c.blue.gamma_multiply(0.6)), StrokeKind::Inside); }
        let ink = mix(c.muted.gamma_multiply(0.7), c.ink, lit).gamma_multiply(show);
        let soft = c.muted.gamma_multiply(show * (0.5 + 0.5 * lit));
        let cy = r.center().y;

        // Ojo.
        let eye = Rect::from_center_size(pos2(r.left() + 15.0, cy), vec2(28.0, l.h));
        let mut on_side = false;
        if f.eye {
            let e = ui.interact(eye, id.with("ojo"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
            e.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, f.on, format!("Ver {}", f.name)));
            on_side |= e.contains_pointer();
            let t = spring(ui.ctx(), id.with("ojo-t"), f.on as u8 as f32, 24.0, 0.25);
            let hot = spring(ui.ctx(), id.with("ojo-h"), e.hovered() as u8 as f32, 28.0, 0.3);
            widgets::eye(&q, eye.center(), 15.0 + hot * 2.0, t, mix(mix(c.muted, c.ink, 0.3 + 0.7 * hot), c.muted, 1.0 - t).gamma_multiply(show * (0.6 + 0.4 * t)));
            if e.clicked() { acts.push(Do::Eye(row, !f.on)) }
            if e.drag_started_by(egui::PointerButton::Primary) { self.list.sweep = Some((true, !f.on)); acts.push(Do::Eye(row, !f.on)) }
            self.sweep_over(ui, r, (true, f.on), row, acts);
        }
        let p = &self.doc.pages[i];
        let mut x = r.left() + 30.0 + l.depth * 15.0;
        // Flechita de lo que se abre.
        if let Row::Group(_) | Row::Base = row {
            let open = if let Row::Group(g) = row { p.group(g).is_some_and(|x| x.open) } else { self.list.open };
            let has = !matches!(p.kind, PageKind::Image { .. }) || row != Row::Base;
            let k = Rect::from_center_size(pos2(x + 6.0, cy), vec2(20.0, l.h));
            if has {
                let e = ui.interact(k, id.with("abrir"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                e.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, open, format!("Abrir {}", f.name)));
                on_side |= e.contains_pointer();
                let t = spring(ui.ctx(), id.with("abrir-t"), open as u8 as f32, 22.0, 0.2);
                widgets::caret(ui, k.center(), t, mix(c.muted, c.ink, e.hovered() as u8 as f32).gamma_multiply(show));
                if e.clicked() { acts.push(Do::Open(row)) }
            }
            x += 16.0;
        } else if l.depth == 0.0 {
            x += 4.0;
        }
        // Muestra.
        let s = l.h - 12.0;
        let t = Rect::from_min_size(pos2(x, cy - s / 2.0), Vec2::splat(s));
        self.sample(fonts, ui, i, row, t, &f, show * (0.35 + 0.65 * lit));
        x += s + 9.0;

        // Candado: siempre a la vista si está puesto; si no, al pasar por encima.
        let mut end = r.right() - 8.0;
        if let Some(locked) = f.lock {
            let k = Rect::from_center_size(pos2(r.right() - 15.0, cy), vec2(26.0, l.h));
            let e = ui.interact(k, id.with("candado"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
            e.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, locked, format!("Trabar {}", f.name)));
            on_side |= e.contains_pointer();
            let t = spring(ui.ctx(), id.with("candado-t"), locked as u8 as f32, 26.0, 0.45);
            let v = t.clamp(0.0, 1.0).max(h * 0.55);
            if v > 0.01 {
                widgets::padlock(&q, k.center(), 14.0 + e.hovered() as u8 as f32 * 1.5, t, mix(c.muted, c.ink, t.max(e.hovered() as u8 as f32)).gamma_multiply(v * show));
                end = k.left();
            }
            if e.clicked() { acts.push(Do::Lock(row, !locked)) }
            if e.drag_started_by(egui::PointerButton::Primary) { self.list.sweep = Some((false, !locked)); acts.push(Do::Lock(row, !locked)) }
            self.sweep_over(ui, r, (false, locked), row, acts);
        }

        // Nombre, o el campo para cambiarlo.
        let name = Rect::from_min_max(pos2(x, r.top()), pos2(end.max(x + 10.0), r.bottom()));
        if self.list.rename.as_ref().is_some_and(|n| n.0 == row) {
            let (_, text, fresh) = self.list.rename.as_mut().unwrap();
            let k = id.with("nombre");
            let e = ui.put(name.shrink2(vec2(0.0, (l.h - 28.0) / 2.0)), egui::TextEdit::singleline(text).id(k).font(theme::body(14.0)).margin(egui::Margin::symmetric(5, 4)).desired_width(name.width()));
            if std::mem::take(fresh) {
                e.request_focus();
                let mut s = egui::TextEdit::load_state(ui.ctx(), k).unwrap_or_default();
                s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
                s.store(ui.ctx(), k);
            } else if e.lost_focus() || !e.has_focus() {
                let (_, text, _) = self.list.rename.take().unwrap();
                if !ui.input(|i| i.key_pressed(Key::Escape)) { acts.push(Do::Named(row, text)) }
            }
            return;
        }
        let one = f.sub.is_empty() || l.h < TALL;
        let line = |text: &str, font: egui::FontId, col: Color32| {
            let mut j = egui::text::LayoutJob::simple_singleline(text.into(), font, col);
            j.wrap = egui::text::TextWrapping::truncate_at_width(name.width());
            q.layout_job(j)
        };
        let big = matches!(row, Row::Group(_) | Row::Base | Row::Paper);
        let g = line(&f.name, if big { theme::strong(14.0) } else { theme::body(if l.h < TALL { 13.0 } else { 14.0 }) }, ink);
        let hy = g.size().y;
        q.galley(pos2(x, if one { cy - hy / 2.0 } else { cy - hy + 1.5 }), g, ink);
        if !one {
            let g = line(&f.sub, theme::body(11.5), soft);
            q.galley(pos2(x, cy + 1.5), g, soft);
        }

        // Los botones de los costados mandan sobre el renglón.
        if on_side { return }
        let resp = if matches!(row, Row::Native(_)) { resp } else { resp.on_hover_cursor(egui::CursorIcon::PointingHand) };
        if resp.contains_pointer() && self.list.haul.is_none() {
            let page = self.doc.pages[i].id;
            match row {
                Row::El(id) => self.canvas.point = Some((page, Sel::El(id))),
                Row::Obj(o) => self.canvas.point = Some((page, Sel::Obj(o))),
                _ => {}
            }
        }
        let canned = matches!(row, Row::Native(_) | Row::Base | Row::Paper);
        if resp.double_clicked() {
            match row {
                Row::Base => acts.push(Do::Open(row)),
                _ if canned => {}
                _ => acts.push(Do::Rename(row)),
            }
        } else if resp.clicked() {
            if let Row::Native(_) = row { if f.eye { acts.push(Do::Eye(row, !f.on)) } } else { acts.push(Do::Pick(row, ui.input(|i| i.modifiers))) }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) && !canned {
            if let Some(m) = ui.input(|i| i.pointer.press_origin()) { acts.push(Do::Grab(row, m - r.min)) }
        }
        if !canned {
            if resp.secondary_clicked() && !picked { acts.push(Do::Pick(row, Modifiers::NONE)) }
            resp.context_menu(|ui| self.menu(ui));
        }
    }
    /// Arrastrar por la columna de ojos o candados les pone a todos lo mismo.
    fn sweep_over(&self, ui: &Ui, r: Rect, (eye, now): (bool, bool), row: Row, acts: &mut Vec<Do>) {
        let Some((what, to)) = self.list.sweep.filter(|s| s.0 == eye && s.1 != now) else { return };
        if !ui.input(|i| i.pointer.primary_down() && i.pointer.hover_pos().is_some_and(|m| r.y_range().contains(m.y))) { return }
        acts.push(if what { Do::Eye(row, to) } else { Do::Lock(row, to) });
    }

    /// Miniatura de lo que hay en un renglón.
    #[allow(clippy::too_many_arguments)]
    fn sample(&self, fonts: &mut theme::Fonts, ui: &Ui, i: usize, row: Row, r: Rect, f: &Face, op: f32) {
        let c = pal();
        let p = &self.doc.pages[i];
        let q = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let mut q = q;
        q.multiply_opacity(op);
        let paper = widgets::rgb(p.bg.unwrap_or([255; 3]));
        let frame = |q: &egui::Painter| { q.rect_stroke(r, 6, Stroke::new(1.0, mix(c.line, c.muted, 0.25)), StrokeKind::Inside); };
        let icon = |q: &egui::Painter, col: Color32| { q.text(r.center(), Align2::CENTER_CENTER, f.glyph, theme::body(r.height() * 0.66), col); };
        match row {
            Row::El(id) => {
                let Some(e) = p.elements.iter().find(|e| e.id == id) else { return };
                match e.kind {
                    Kind::Image { .. } | Kind::Object { .. } => { q.rect_filled(r, 6, c.surface); checker(&q, r.shrink(1.0), 5.0) }
                    _ => { q.rect_filled(r, 6, c.sunken); }
                }
                Brush { art: &self.canvas.art, fonts, n: i + 1, total: self.doc.pages.len(), moving: false }.mini(&q, r, e);
                frame(&q);
            }
            Row::Obj(o) => {
                let pc = self.canvas.contents_of(p);
                let text = pc.and_then(|pc| pc.objects.get(o)).is_none_or(|o| matches!(o.kind, ObjKind::Text { .. }));
                let (Some(t), Some(pc), false) = (self.canvas.texture(p.id), pc, text) else { return icon(&q, mix(c.muted, c.ink, 0.4)) };
                q.rect_filled(r, 5, paper);
                crop(&q, r.shrink(1.5), obj_rect(p, pc, o), p.size, t.id());
                q.rect_stroke(r, 5, Stroke::new(1.0, c.line), StrokeKind::Inside);
            }
            Row::Base => {
                q.rect_filled(r, 6, c.sunken);
                match self.canvas.texture(p.id) {
                    Some(t) => {
                        let k = ((r.width() - 6.0) / p.size.0).min((r.height() - 4.0) / p.size.1);
                        let b = Rect::from_center_size(r.center(), vec2(p.size.0, p.size.1) * k);
                        q.rect_filled(b, 1, paper);
                        crop(&q, b, [0.0, 0.0, p.size.0, p.size.1], p.size, t.id());
                    }
                    None => icon(&q, c.red),
                }
                frame(&q);
            }
            Row::Paper => {
                q.rect_filled(r, 6, c.sunken);
                let b = Rect::from_center_size(r.center(), vec2(r.width() * 0.62, r.height() * 0.8));
                let fold = b.width() * 0.32;
                q.add(Shape::convex_polygon(vec![b.left_top(), b.right_top() - vec2(fold, 0.0), b.right_top() + vec2(0.0, fold), b.right_bottom(), b.left_bottom()], paper, Stroke::new(1.0, c.muted.gamma_multiply(0.5))));
                let k = b.right_top();
                q.add(Shape::convex_polygon(vec![k - vec2(fold, 0.0), k + vec2(0.0, fold), k + vec2(-fold, fold)], mix(paper, c.muted, 0.35), Stroke::NONE));
                frame(&q);
            }
            Row::Group(_) => icon(&q, mix(c.yellow, c.ink, 0.12)),
            Row::Native(_) => icon(&q, mix(c.muted, c.blue, 0.5 * f.on as u8 as f32)),
        }
    }
}

/// Un pedazo de la hoja ya dibujada, entero adentro de `r`.
fn crop(q: &egui::Painter, r: Rect, b: [f32; 4], size: (f32, f32), t: egui::TextureId) {
    let k = (r.width() / b[2].max(1.0)).min(r.height() / b[3].max(1.0));
    let o = Rect::from_center_size(r.center(), vec2(b[2], b[3]) * k);
    let uv = Rect::from_min_max(pos2(b[0] / size.0, b[1] / size.1), pos2((b[0] + b[2]) / size.0, (b[1] + b[3]) / size.1));
    q.add(mesh_uv(&[o.left_top(), o.right_top(), o.right_bottom(), o.left_bottom()], t, uv, Color32::WHITE));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(list: &[(u64, u64, bool)]) -> (Doc, Page) {
        let mut d = Doc::new("x");
        let mut p = d.make_page(PageKind::Pdf { src: 1, index: 0 }, (100.0, 100.0));
        for (id, group, under) in list {
            p.elements.push(Element { group: *group, under: *under, ..Element::new(*id, [0.0, 0.0, 9.0, 9.0], Kind::Highlight { color: [0; 3] }) });
            if *group != 0 && p.group(*group).is_none() { p.groups.push(Group { id: *group, name: "g".into(), open: true, hidden: false, locked: false }) }
        }
        (d, p)
    }
    fn show(p: &Page) -> String {
        let mut v: Vec<String> = p.elements.iter().map(|e| if e.group == 0 { e.id.to_string() } else { format!("{}g", e.id) }).collect();
        v.insert(p.below(), "·".into());
        v.join(" ")
    }

    #[test]
    fn rows_follow_the_stack() {
        let (d, mut p) = page(&[(1, 0, true), (2, 0, false), (3, 9, false), (4, 9, false), (5, 0, false)]);
        let rows = |p: &Page, o: Option<&[usize]>| lines(&d, p, o).iter().map(|l| l.row).collect::<Vec<_>>();
        assert_eq!(rows(&p, None), [Row::El(5), Row::Group(9), Row::El(4), Row::El(3), Row::El(2), Row::Base, Row::El(1), Row::Paper]);
        p.groups[0].open = false;
        assert_eq!(rows(&p, Some(&[7, 3])), [Row::El(5), Row::Group(9), Row::El(2), Row::Base, Row::Obj(7), Row::Obj(3), Row::El(1), Row::Paper]);
    }

    /// Lleva `ids` al lugar `n` de los que se ofrecen y cuenta cómo queda la pila.
    fn drop_at(p: &Page, d: &Doc, ids: &[u64], folder: bool, inside: bool, pick: impl Fn(&Slot, &[Line]) -> bool) -> String {
        let mut p = p.clone();
        let held = |r: &Row| match r { Row::El(id) => ids.contains(id), Row::Group(_) => folder, _ => false };
        let rest: Vec<Line> = lines(d, &p, None).into_iter().filter(|l| !held(&l.row)).collect();
        let s = slots(&p, &rest, ids, folder, inside).into_iter().find(|s| pick(s, &rest)).expect("ese lugar no se ofrece");
        p.restack(ids, s.at, (!folder).then_some(s.group));
        show(&p)
    }

    #[test]
    fn dropping_puts_layers_where_the_line_says() {
        let (d, mut p) = page(&[(1, 0, true), (2, 0, false), (3, 9, false), (4, 9, false), (5, 0, false)]);
        let before = |r: Row| move |s: &Slot, l: &[Line]| l[s.row].row == r && !s.into;
        assert_eq!(drop_at(&p, &d, &[2], false, false, before(Row::El(5))), "1 · 3g 4g 5 2", "arriba de todo");
        assert_eq!(drop_at(&p, &d, &[5], false, false, before(Row::Base)), "1 · 5 2 3g 4g", "justo sobre el original");
        assert_eq!(drop_at(&p, &d, &[5], false, false, before(Row::El(1))), "1 5 · 2 3g 4g", "por debajo del original");
        assert_eq!(drop_at(&p, &d, &[5], false, false, before(Row::Paper)), "5 1 · 2 3g 4g", "contra el papel");
        assert_eq!(drop_at(&p, &d, &[5], false, false, before(Row::El(3))), "1 · 2 3g 5g 4g", "adentro de la carpeta");
        assert_eq!(drop_at(&p, &d, &[5], false, true, before(Row::El(4))), "1 · 2 3g 4g 5g", "primera de la carpeta");
        // Al pie de la carpeta decide la sangría.
        assert_eq!(drop_at(&p, &d, &[5], false, true, before(Row::El(2))), "1 · 2 5g 3g 4g");
        assert_eq!(drop_at(&p, &d, &[5], false, false, before(Row::El(2))), "1 · 2 5 3g 4g");
        assert_eq!(drop_at(&p, &d, &[4], false, false, before(Row::El(5))), "1 · 2 3g 5 4", "sacarla de la carpeta");
        // La carpeta viaja entera.
        assert_eq!(drop_at(&p, &d, &[3, 4], true, false, before(Row::El(1))), "1 3g 4g · 2 5");
        p.groups[0].open = false;
        assert_eq!(drop_at(&p, &d, &[5], false, false, |s, _| s.into), "1 · 2 3g 4g 5g", "sobre la carpeta cerrada");
        assert_eq!(drop_at(&p, &d, &[2], false, false, before(Row::Group(9))), "1 · 3g 4g 2 5");
        assert_eq!(drop_at(&p, &d, &[5], false, true, before(Row::El(2))), "1 · 2 5 3g 4g", "debajo de una cerrada no entra");
    }
}
