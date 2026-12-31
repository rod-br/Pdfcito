//! Elegir, mover, agrandar, girar, alinear, agrupar y dibujar capas.
use super::*;
use crate::core::content::{self, ObjKind};
use crate::core::export;
use crate::core::find::Spot;
use crate::core::lines::obj_rect;
use crate::ui::draw::{grow, normalize, smooth};
use crate::ui::widgets::spring;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sel {
    /// Una capa agregada.
    El(u64),
    /// Un objeto del PDF original.
    Obj(usize),
}
impl Sel {
    /// Cómo lo llama el núcleo.
    pub fn spot(self) -> Spot {
        match self { Sel::El(id) => Spot::El(id), Sel::Obj(o) => Spot::Obj(o) }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Left,
    Middle,
    Right,
    Top,
    Center,
    Bottom,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Act {
    Move,
    Size(i8, i8),
    /// Punta de una línea: -1 el comienzo, 1 el final.
    End(i8),
    Spin,
}
/// Cómo estaba algo elegido cuando empezó el gesto.
pub(super) struct Item {
    sel: Sel,
    rect: [f32; 4],
    angle: f32,
    was: Option<Element>,
    /// Caja en el archivo, si es un objeto original.
    from: [f32; 4],
}
/// Línea a la que se pega lo que se mueve, y el tramo de donde sale.
pub(super) struct Rail {
    at: f32,
    lo: f32,
    hi: f32,
}
const MM: f32 = 0.352_778;
/// Aire en pantalla entre lo elegido y su marco, para que las manijas no tapen.
const AIR: f32 = 5.0;

fn within(r: [f32; 4], angle: f32, p: Vec2, pad: f32) -> bool {
    let v = turn(p - middle(r), -angle.to_radians());
    v.x.abs() <= r[2] / 2.0 + pad && v.y.abs() <= r[3] / 2.0 + pad
}
fn norm(a: Vec2, b: Vec2) -> [f32; 4] {
    [a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs()]
}
fn is_line(e: &Element) -> bool {
    matches!(e.kind, Kind::Shape { shape: ShapeKind::Line | ShapeKind::Arrow, .. })
}
/// Lo que falta para pegarse a la línea más cercana, o cero.
fn nearest(rails: &[Rail], probes: &[f32], tol: f32) -> f32 {
    let mut best = (tol, 0.0);
    for (r, p) in rails.iter().flat_map(|r| probes.iter().map(move |p| (r, p))) {
        let d = r.at - p;
        if d.abs() < best.0 { best = (d.abs(), d) }
    }
    best.1
}

impl Canvas {
    pub fn clear(&mut self) {
        self.sel.clear();
        self.enter = 0;
    }
    pub fn select(&mut self, page: u64, list: Vec<Sel>) {
        if self.on != page { self.enter = 0 }
        (self.on, self.sel) = (page, list);
        self.ink = None;
    }
    /// Lo elegido, si es una sola cosa.
    pub fn only(&self) -> Option<Sel> {
        if let [s] = self.sel[..] { Some(s) } else { None }
    }
    pub fn page_of(&self, doc: &Doc) -> Option<usize> {
        doc.pages.iter().position(|p| p.id == self.on)
    }
    pub fn ids(&self) -> Vec<u64> {
        self.sel.iter().filter_map(|s| if let Sel::El(id) = s { Some(*id) } else { None }).collect()
    }
    /// Olvida lo elegido que ya no existe.
    pub(super) fn keep_valid(&mut self, doc: &Doc) {
        let Some(p) = doc.pages.iter().find(|p| p.id == self.on) else { return self.clear() };
        self.sel.retain(|s| match s {
            Sel::El(id) => p.elements.iter().any(|e| e.id == *id),
            Sel::Obj(o) => !p.edit(*o).is_some_and(|e| e.delete),
        });
        if p.group(self.enter).is_none() { self.enter = 0 }
    }

    /// Un objeto original como si fuera una capa suelta.
    pub fn piece(&self, p: &Page, o: usize) -> Option<Element> {
        let PageKind::Pdf { src, index } = p.kind else { return None };
        let pc = self.contents_of(p)?;
        pc.objects.get(o)?;
        let e = p.edit(o).cloned().unwrap_or(ObjEdit::new(o));
        let own = ObjEdit { color: e.color, text: e.text.clone(), ..ObjEdit::new(o) };
        let id = PIECE | (p.id << 24) | o as u64;
        let blend = (e.blend != Blend::Normal).then_some(e.blend);
        Some(Element { angle: e.angle, opacity: e.opacity, blend, name: e.name, hidden: e.hidden, locked: e.locked, ..Element::new(id, obj_rect(p, pc, o), Kind::Object { src, index, edit: Box::new(own) }) })
    }

    /// Caja y giro de una capa. Las de ajuste cubren la hoja y no tienen.
    pub fn sel_rect(&self, p: &Page, s: Sel) -> Option<([f32; 4], f32)> {
        match s {
            Sel::El(id) => p.elements.iter().find(|e| e.id == id && !matches!(e.kind, Kind::Adjust { .. })).map(|e| (e.rect, e.angle)),
            Sel::Obj(i) => { let pc = self.contents_of(p)?; pc.objects.get(i).map(|_| (obj_rect(p, pc, i), p.edit(i).map_or(0.0, |e| e.angle))) }
        }
    }
    /// Marco de lo elegido: el propio si es una sola cosa, o la caja que contiene a todas.
    pub fn frame(&self, p: &Page) -> Option<([f32; 4], f32)> {
        if p.id != self.on { return None }
        self.boxed(p, &self.sel)
    }
    fn boxed(&self, p: &Page, list: &[Sel]) -> Option<([f32; 4], f32)> {
        let v: Vec<_> = list.iter().filter_map(|s| self.sel_rect(p, *s)).collect();
        if let [one] = v[..] { return Some(one) }
        v.iter().map(|(r, a)| hull(*r, *a)).reduce(unite).map(|r| (r, 0.0))
    }

    /// Objetos originales que se pueden tocar: a la vista, sin candado y en una capa prendida.
    pub fn objects<'a>(&'a self, doc: &'a Doc, p: &'a Page) -> impl Iterator<Item = (usize, &'a content::Obj)> + 'a {
        let free = !p.base.hidden && !p.base.locked;
        let src = if let PageKind::Pdf { src, .. } = p.kind { src } else { 0 };
        let off: Vec<_> = doc.native.iter().filter(|n| n.src == src && !n.on).map(|n| n.id).collect();
        self.contents_of(p).into_iter().flat_map(|c| c.objects.iter().enumerate()).filter(move |(i, o)| {
            free && o.seen && !o.layer.is_some_and(|l| off.contains(&l)) && !p.edit(*i).is_some_and(|e| e.gone() || e.locked)
        })
    }
    /// Qué hay bajo el puntero: primero lo agregado, después lo original (lo más chico gana) y al final lo que va debajo.
    pub(super) fn hit(&self, doc: &Doc, p: &Page, b: Vec2, pad: f32) -> Option<Sel> {
        let (under, over) = p.elements.split_at(p.below());
        let on = |v: &[Element]| v.iter().rev().find(|e| p.shown(e) && !p.fixed(e) && !matches!(e.kind, Kind::Adjust { .. }) && within(e.rect, e.angle, b, pad)).map(|e| Sel::El(e.id));
        let page = p.size.0 * p.size.1;
        let inner = || {
            let pc = self.contents_of(p)?;
            self.objects(doc, p)
                .map(|(i, o)| (i, o, obj_rect(p, pc, i), p.edit(i).map_or(0.0, |e| e.angle)))
                .filter(|(_, _, r, a)| within(*r, *a, b, pad))
                .filter(|(_, o, r, _)| !matches!(o.kind, ObjKind::Path | ObjKind::Shading) || r[2] * r[3] < page * 0.9)
                .min_by(|a, b| (a.2[2] * a.2[3]).total_cmp(&(b.2[2] * b.2[3])))
                .map(|(i, ..)| Sel::Obj(i))
        };
        on(over).or_else(inner).or_else(|| on(under))
    }
    /// Tocar una capa de una carpeta elige la carpeta entera, salvo que se haya entrado en ella.
    pub(super) fn spread(&self, p: &Page, s: Sel) -> Vec<Sel> {
        let g = if let Sel::El(id) = s { p.elements.iter().find(|e| e.id == id).map_or(0, |e| e.group) } else { 0 };
        if g == 0 || g == self.enter { return vec![s] }
        p.elements.iter().filter(|e| e.group == g && p.shown(e)).map(|e| Sel::El(e.id)).collect()
    }

    /// Manijas de lo elegido, en pantalla.
    pub(super) fn grips(&self, p: &Page, tf: Tf) -> Vec<(Act, Pos2)> {
        let Some((r, a)) = self.frame(p) else { return vec![] };
        if self.items(p).is_empty() { return vec![] }
        let el = match self.only() { Some(Sel::El(id)) => p.elements.iter().find(|e| e.id == id), _ => None };
        let at = |r: [f32; 4], x: f32, y: f32| { let q = middle(r) + turn(vec2(r[2] / 2.0 * x, r[3] / 2.0 * y), a.to_radians()); tf.to(q.x, q.y) };
        if el.is_some_and(is_line) { return vec![(Act::End(-1), at(r, -1.0, 0.0)), (Act::End(1), at(r, 1.0, 0.0))] }
        let o = grow(r, AIR / tf.k);
        let mut v: Vec<_> = [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(x, y)| (Act::Size(x, y), at(o, x as f32, y as f32))).into();
        let text = el.is_some_and(|e| matches!(e.kind, Kind::Text { .. }));
        let plain = match self.only() {
            Some(Sel::El(_)) => true,
            Some(Sel::Obj(i)) => self.contents_of(p).and_then(|c| c.objects.get(i)).is_some_and(|o| !matches!(o.kind, ObjKind::Text { .. })),
            None => false,
        };
        // En algo muy chico las de los lados taparían todo.
        if plain && r[3] * tf.k > 34.0 { v.extend([(-1, 0), (1, 0)].map(|(x, y)| (Act::Size(x, y), at(o, x as f32, y as f32)))) }
        if plain && !text && r[2] * tf.k > 34.0 { v.extend([(0, -1), (0, 1)].map(|(x, y)| (Act::Size(x, y), at(o, x as f32, y as f32)))) }
        v.push((Act::Spin, at(o, 0.0, -1.0) + turn(vec2(0.0, -27.0), tf.ang + a.to_radians())));
        v
    }
    /// Lo que queda al recortar una hoja. Mientras no se marque nada, es entera.
    pub(super) fn kept(&self, p: &Page) -> [f32; 4] {
        self.crop.filter(|c| c.0 == p.id).map_or([0.0, 0.0, p.size.0, p.size.1], |c| c.1)
    }
    fn crop_grips(&self, p: &Page, tf: Tf) -> Vec<(Act, Pos2)> {
        let r = self.kept(p);
        let c = middle(r);
        [(-1, -1), (1, -1), (1, 1), (-1, 1), (-1, 0), (1, 0), (0, -1), (0, 1)].into_iter().filter(|(x, y)| (*x != 0 || r[2] * tf.k > 50.0) && (*y != 0 || r[3] * tf.k > 50.0))
            .map(|(x, y)| (Act::Size(x, y), tf.to(c.x + r[2] / 2.0 * x as f32, c.y + r[3] / 2.0 * y as f32))).collect()
    }
    pub(super) fn items(&self, p: &Page) -> Vec<Item> {
        self.sel.iter().filter_map(|s| {
            let (rect, angle) = self.sel_rect(p, *s)?;
            let (was, from, stuck) = match *s {
                Sel::El(id) => { let e = p.elements.iter().find(|e| e.id == id)?; (Some(e.clone()), [0.0; 4], p.fixed(e)) }
                Sel::Obj(o) => {
                    let e = p.edit(o).cloned().unwrap_or(ObjEdit::new(o));
                    (None, self.contents_of(p)?.natural(&e), e.locked || p.base.locked)
                }
            };
            (!stuck).then_some(Item { sel: *s, rect, angle, was, from })
        }).collect()
    }
    /// Líneas de la hoja y de las demás capas, para pegarse a ellas.
    fn rails(&self, doc: &Doc, p: &Page) -> [Vec<Rail>; 2] {
        let (w, h) = p.size;
        let mut out: [Vec<Rail>; 2] = [[0.5, 0.0, 1.0].map(|k| Rail { at: w * k, lo: 0.0, hi: h }).into(), [0.5, 0.0, 1.0].map(|k| Rail { at: h * k, lo: 0.0, hi: w }).into()];
        let mut add = |r: [f32; 4]| {
            for k in [0.0, 0.5, 1.0] {
                out[0].push(Rail { at: r[0] + r[2] * k, lo: r[1], hi: r[1] + r[3] });
                out[1].push(Rail { at: r[1] + r[3] * k, lo: r[0], hi: r[0] + r[2] });
            }
        };
        p.elements.iter().filter(|e| p.shown(e) && !matches!(e.kind, Kind::Adjust { .. }) && !self.sel.contains(&Sel::El(e.id))).for_each(|e| add(hull(e.rect, e.angle)));
        if let Some(pc) = self.contents_of(p) {
            self.objects(doc, p).filter(|(i, _)| !self.sel.contains(&Sel::Obj(*i))).take(500).for_each(|(i, _)| add(obj_rect(p, pc, i)));
        }
        out
    }
    /// Marca con qué quedó alineado lo que ocupa `r`.
    fn mark_guides(&mut self, r: [f32; 4], rails: &[Vec<Rail>; 2]) {
        self.guides.clear();
        for (axis, list) in rails.iter().enumerate() {
            let (from, size, lo, hi) = (r[axis], r[axis + 2], r[1 - axis], r[1 - axis] + r[3 - axis]);
            let mut seen: Vec<(f32, f32, f32)> = vec![];
            for l in list.iter().filter(|l| [0.0, 0.5, 1.0].iter().any(|k| (from + size * k - l.at).abs() < 0.03)) {
                match seen.iter_mut().find(|s| (s.0 - l.at).abs() < 0.05) {
                    Some(s) => (s.1, s.2) = (s.1.min(l.lo), s.2.max(l.hi)),
                    None => seen.push((l.at, lo.min(l.lo), hi.max(l.hi))),
                }
            }
            for (at, a, b) in seen.into_iter().take(3) {
                self.guides.push(if axis == 0 { (vec2(at, a), vec2(at, b)) } else { (vec2(a, at), vec2(b, at)) });
            }
        }
    }

    pub(super) fn interact(&mut self, ui: &Ui, resp: &egui::Response, doc: &mut Doc, tfs: &[Tf], visible: &[usize]) -> bool {
        let ctx = ui.ctx().clone();
        let mut changed = false;
        let (m, mods, space, now) = ctx.input(|i| (i.pointer.interact_pos(), i.modifiers, i.key_down(egui::Key::Space), i.time));
        let Some(m) = m else { return false };
        let find = |q: Pos2, doc: &Doc| visible.iter().copied().rev().find(|i| over(&doc.pages[*i], &tfs[*i], q));
        let under = find(m, doc);
        let hovering = resp.hovered() || resp.dragged();
        let read = self.mode == Mode::Read;
        let pan = read || self.tool == Tool::Hand || (space && self.typing.is_none());
        // Leyendo, con doble clic se acerca ahí y con otro se vuelve.
        if read && resp.double_clicked() {
            if self.auto { self.zoom_by(1.8, Some(m)) } else { self.fit() }
        }

        if resp.drag_started_by(egui::PointerButton::Middle) || (resp.drag_started() && pan) { self.drag = Some(Drag::Pan) }
        if let Some(Drag::Pan) = self.drag {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
            let d = resp.drag_delta() / self.zoom;
            self.to -= d;
            self.pos -= d;
            if resp.drag_stopped() {
                // Se suelta con envión.
                let v = ctx.input(|i| i.pointer.velocity());
                if !theme::calm() { self.to -= v * 0.09 / self.zoom }
                self.drag = None;
            }
            return false;
        }
        if pan && !read && hovering { ctx.set_cursor_icon(CursorIcon::Grab) }
        if pan { self.hover = None; return false }
        if self.mode == Mode::Organize { return self.organize(&ctx, resp, doc, tfs, under, m, mods) }

        // Manijas de lo elegido: mandan sobre lo que haya abajo.
        let start = ctx.input(|i| i.pointer.press_origin()).unwrap_or(m);
        let mut grip = None;
        if self.tool == Tool::Select && self.typing.is_none() && !self.sel.is_empty() && self.drag.is_none() {
            if let Some(i) = visible.iter().copied().find(|i| doc.pages[*i].id == self.on) {
                let q = if resp.drag_started() { start } else { m };
                let all = self.grips(&doc.pages[i], tfs[i]);
                grip = all.iter().filter(|g| g.1.distance(q) < 12.0).min_by(|a, b| a.1.distance_sq(q).total_cmp(&b.1.distance_sq(q))).map(|g| (i, g.0));
                // Por fuera de una esquina se gira, sin buscar la manija.
                if let (None, Some((r, a))) = (grip, self.frame(&doc.pages[i])) {
                    let out = !within(grow(r, AIR / tfs[i].k), a, tfs[i].back(q), 0.0);
                    if out && all.iter().any(|g| matches!(g.0, Act::Size(x, y) if x != 0 && y != 0) && g.1.distance(q) < 27.0) { grip = Some((i, Act::Spin)) }
                }
            }
        }
        if self.tool == Tool::Crop && self.drag.is_none() {
            let q = if resp.drag_started() { start } else { m };
            let list = visible.iter().copied().filter(|i| self.crop.map_or(*i == self.current, |c| c.0 == doc.pages[*i].id));
            grip = list.flat_map(|i| self.crop_grips(&doc.pages[i], tfs[i]).into_iter().map(move |g| (i, g.0, g.1.distance(q)))).filter(|g| g.2 < 14.0).min_by(|a, b| a.2.total_cmp(&b.2)).map(|g| (g.0, g.1));
            if let (None, Some((id, r))) = (grip, self.crop) {
                // Adentro de lo marcado se corre; afuera se marca de nuevo.
                grip = under.filter(|i| doc.pages[*i].id == id && within(r, 0.0, tfs[*i].back(q), 0.0)).map(|i| (i, Act::Move));
            }
        }
        let pad = |i: usize| 3.0 / tfs[i].k;
        let touch = under.filter(|_| resp.hovered() && self.drag.is_none()).and_then(|i| self.hit(doc, &doc.pages[i], tfs[i].back(m), pad(i)).map(|s| (doc.pages[i].id, s)));
        self.hover = match (touch, self.hover) {
            (Some((p, s)), Some(h)) if (h.0, h.1) == (p, s) => Some(h),
            (Some((p, s)), _) => Some((p, s, now)),
            _ => None,
        };
        if hovering && self.drag.is_none() {
            let cur = match (self.tool, grip) {
                (_, Some((_, Act::Spin | Act::End(_)))) => CursorIcon::Grab,
                (Tool::Crop, Some((_, Act::Move))) => CursorIcon::Move,
                (_, Some((i, Act::Size(x, y)))) => {
                    let a = if self.tool == Tool::Crop { 0.0 } else { self.frame(&doc.pages[i]).map_or(0.0, |f| f.1) };
                    let d = turn(vec2(x as f32, y as f32), tfs[i].ang + a.to_radians());
                    [CursorIcon::ResizeHorizontal, CursorIcon::ResizeNwSe, CursorIcon::ResizeVertical, CursorIcon::ResizeNeSw][((d.angle().to_degrees().rem_euclid(180.0) + 22.5) / 45.0) as usize % 4]
                }
                (Tool::Text, _) => CursorIcon::Text,
                (Tool::Select, _) => if touch.is_some() { CursorIcon::Move } else { CursorIcon::Default },
                (Tool::Stamp | Tool::Eraser, _) => CursorIcon::None,
                _ => CursorIcon::Crosshair,
            };
            if cur != CursorIcon::None || under.is_some() { ctx.set_cursor_icon(cur) }
        }

        if resp.drag_started_by(egui::PointerButton::Primary) { changed |= self.grab(doc, tfs, find(start, doc), start, grip, mods) }
        if resp.dragged() { changed |= self.drag_on(&ctx, doc, tfs, m, mods) }
        if resp.drag_stopped() { changed |= self.drop(doc) }

        if resp.secondary_clicked() && self.tool == Tool::Select {
            match touch.or_else(|| under.and_then(|i| self.hit(doc, &doc.pages[i], tfs[i].back(m), pad(i)).map(|s| (doc.pages[i].id, s)))) {
                Some((p, s)) if self.on == p && self.sel.contains(&s) => {}
                Some((p, s)) => { let l = self.spread(&doc.pages[under.unwrap()], s); self.select(p, l) }
                None => self.clear(),
            }
        }
        if resp.double_clicked() && self.tool == Tool::Select {
            if let Some((i, s)) = under.and_then(|i| self.hit(doc, &doc.pages[i], tfs[i].back(m), pad(i)).map(|s| (i, s))) {
                let g = if let Sel::El(id) = s { doc.pages[i].elements.iter().find(|e| e.id == id).map_or(0, |e| e.group) } else { 0 };
                let entered = g != 0 && g != self.enter;
                self.select(doc.pages[i].id, vec![s]);
                if entered { self.enter = g } else { self.start_typing(doc, i, s) }
            }
        } else if resp.clicked() {
            changed |= self.click(doc, tfs, under, m, mods);
        }
        changed
    }

    fn click(&mut self, doc: &mut Doc, tfs: &[Tf], under: Option<usize>, m: Pos2, mods: egui::Modifiers) -> bool {
        let was_typing = self.typing.is_some();
        match (self.tool, under) {
            (Tool::Text, Some(i)) if !was_typing => {
                let w = 220.0f32.min(doc.pages[i].shown_size().0 - 20.0);
                self.write(doc, i, tfs[i].back(m), w)
            }
            (Tool::Stamp, Some(i)) => {
                self.tool = Tool::Select;
                let Some(e) = self.stamp.take() else { return false };
                let (b, id, [_, _, w, h]) = (tfs[i].back(m), doc.id(), e.rect);
                let p = &mut doc.pages[i];
                p.elements.push(Element { id, angle: up(p), rect: [b.x - w / 2.0, b.y - h / 2.0, w, h], ..e });
                let page = p.id;
                self.select(page, vec![Sel::El(id)]);
                true
            }
            (Tool::Shape(s @ (ShapeKind::Check | ShapeKind::Cross)), Some(i)) => {
                let (b, id) = (tfs[i].back(m), doc.id());
                let mut e = self.shape(id, s, b - Vec2::splat(8.0), b + Vec2::splat(8.0));
                if let Kind::Shape { flip, .. } = &mut e.kind { *flip = false }
                doc.pages[i].elements.push(e);
                true
            }
            (Tool::Eraser, Some(i)) => { let b = tfs[i].back(m); self.erase(&mut doc.pages[i], b, b) }
            (Tool::Select, u) => {
                let more = mods.shift || mods.command;
                match u.and_then(|i| self.hit(doc, &doc.pages[i], tfs[i].back(m), 3.0 / tfs[i].k).map(|s| (i, s))) {
                    Some((i, s)) => {
                        let id = doc.pages[i].id;
                        // Con Ctrl se elige la capa sola aunque esté en una carpeta.
                        let list = if mods.command { vec![s] } else { self.spread(&doc.pages[i], s) };
                        if more && self.on == id && !self.sel.is_empty() {
                            if list.iter().all(|s| self.sel.contains(s)) { self.sel.retain(|s| !list.contains(s)) } else { self.sel.extend(list.into_iter().filter(|s| !self.sel.contains(s)).collect::<Vec<_>>()) }
                        } else {
                            self.select(id, list);
                        }
                    }
                    None if !more => self.clear(),
                    None => {}
                }
                false
            }
            _ => false,
        }
    }

    /// Un cuadro de texto nuevo, listo para escribir. `at` es el principio del primer renglón.
    fn write(&mut self, doc: &mut Doc, i: usize, at: Vec2, w: f32) -> bool {
        let id = doc.id();
        let mut style = self.style.text.clone();
        let h = style.size * style.line;
        let p = &mut doc.pages[i];
        let angle = up(p);
        // Una letra que no se vería sobre esta parte de la hoja nace en un color que sí.
        let under = [0.0, 25.0, 50.0].map(|d| self.under(p, at + turn(vec2(d, 0.0), angle.to_radians())));
        let reads = |c: Rgb| under.iter().map(|u| contrast(c, *u)).sum::<f32>() / 3.0;
        if style.bg.is_none() && reads(style.color) < 1.8 { style.color = if reads([255; 3]) > reads([24, 26, 32]) { [255; 3] } else { [24, 26, 32] } }
        let c = at + turn(vec2(w / 2.0, 0.0), angle.to_radians());
        let e = Element { angle, ..Element::new(id, [c.x - w / 2.0, c.y - h / 2.0, w, h], Kind::Text { text: String::new(), style }) };
        self.still(p.id, &e);
        p.elements.push(e);
        self.typing = Some(Typing::El { page: p.id, id });
        self.typing_focus = true;
        self.tool = Tool::Select;
        let page = p.id;
        self.select(page, vec![Sel::El(id)]);
        true
    }

    /// Empieza un gesto con el botón apretado.
    fn grab(&mut self, doc: &mut Doc, tfs: &[Tf], at: Option<usize>, start: Pos2, grip: Option<(usize, Act)>, mods: egui::Modifiers) -> bool {
        if let (Tool::Crop, Some(i)) = (self.tool, grip.map(|g| g.0).or(at)) {
            let p = &doc.pages[i];
            self.drag = Some(Drag::Crop { page: p.id, act: grip.map(|g| g.1), from: tfs[i].back(start), was: self.kept(p), rails: self.rails(doc, p) });
            return false;
        }
        if let Some((i, act)) = grip {
            let p = &doc.pages[i];
            let Some(frame) = self.frame(p) else { return false };
            self.drag = Some(Drag::Shift { act, from: tfs[i].back(start), frame, items: self.items(p), rails: self.rails(doc, p) });
            return false;
        }
        let Some(i) = at else {
            self.clear();
            self.drag = Some(Drag::Pan);
            return false;
        };
        let (page, b, pad) = (doc.pages[i].id, tfs[i].back(start), 3.0 / tfs[i].k);
        match self.tool {
            Tool::Select => {
                let p = &doc.pages[i];
                let hit = self.hit(doc, p, b, pad);
                // Si ya hay algo elegido bajo el puntero, se mueve eso.
                let keep = !mods.shift && self.frame(p).is_some_and(|(r, a)| within(r, a, b, pad));
                if !keep {
                    // Una foto que llena la hoja no se corre sin querer: arrastrar encima elige con recuadro.
                    let whole = |s: &Sel| self.sel_rect(p, *s).is_some_and(|(r, _)| r[2] * r[3] > p.size.0 * p.size.1 * 0.9);
                    match hit.filter(|s| !whole(s)) {
                        Some(s) => {
                            let list = self.spread(p, s);
                            if mods.shift && self.on == page { self.sel.extend(list.into_iter().filter(|s| !self.sel.contains(s)).collect::<Vec<_>>()) } else { self.select(page, list) }
                        }
                        None => {
                            let keep = if mods.shift && self.on == page { self.sel.clone() } else { vec![] };
                            self.select(page, keep.clone());
                            self.drag = Some(Drag::Marquee { from: b, to: b, keep });
                            return false;
                        }
                    }
                }
                let copied = mods.alt && self.duplicate(doc, 0.0);
                let p = &doc.pages[i];
                let items = self.items(p);
                let Some(frame) = self.frame(p).filter(|_| !items.is_empty()) else { return copied };
                self.drag = Some(Drag::Shift { act: Act::Move, from: b, frame, items, rails: self.rails(doc, p) });
                copied
            }
            Tool::Eraser => { self.drag = Some(Drag::Erase { page, last: b }); self.erase(&mut doc.pages[i], b, b) }
            Tool::Stamp | Tool::Hand => false,
            Tool::Text if self.typing.is_some() => false,
            _ => { self.drag = Some(Drag::Draw { page, pts: vec![b.into()] }); false }
        }
    }

    fn drag_on(&mut self, ctx: &egui::Context, doc: &mut Doc, tfs: &[Tf], m: Pos2, mods: egui::Modifiers) -> bool {
        let page = match &self.drag {
            Some(Drag::Shift { .. } | Drag::Marquee { .. }) => self.on,
            Some(Drag::Draw { page, .. } | Drag::Erase { page, .. } | Drag::Crop { page, .. }) => *page,
            _ => return false,
        };
        let Some(i) = doc.pages.iter().position(|p| p.id == page) else { return false };
        let b = tfs[i].back(m);
        ctx.request_repaint();
        let Some(mut drag) = self.drag.take() else { return false };
        let changed = match &mut drag {
            Drag::Shift { act, from, frame, items, rails } => { self.shift(ctx, &mut doc.pages[i], tfs[i], *act, *from, b, *frame, items, rails, mods); true }
            Drag::Marquee { from, to, keep } => {
                *to = b;
                let r = norm(*from, b);
                let p = &doc.pages[i];
                // Entra lo que el recuadro toca, menos lo que lo contiene entero: eso es fondo.
                let hits = |q: [f32; 4]| q[0] < r[0] + r[2] && q[1] < r[1] + r[3] && q[0] + q[2] > r[0] && q[1] + q[3] > r[1]
                    && !(q[0] < r[0] && q[1] < r[1] && q[0] + q[2] > r[0] + r[2] && q[1] + q[3] > r[1] + r[3]);
                let mut sel = keep.clone();
                if let Some(pc) = self.contents_of(p) { sel.extend(self.objects(doc, p).filter(|(k, _)| hits(obj_rect(p, pc, *k))).map(|(k, _)| Sel::Obj(k))) }
                for e in p.elements.iter().filter(|e| p.shown(e) && !p.fixed(e) && !matches!(e.kind, Kind::Adjust { .. }) && hits(hull(e.rect, e.angle))) { sel.extend(self.spread(p, Sel::El(e.id))) }
                let mut once = HashSet::new();
                sel.retain(|s| once.insert(*s));
                self.sel = sel;
                false
            }
            Drag::Erase { last, .. } => { let a = std::mem::replace(last, b); self.erase(&mut doc.pages[i], a, b) }
            Drag::Crop { act, from, was, rails, .. } => {
                let r = self.cropped(doc.pages[i].size, tfs[i], *act, *from, b, *was, rails, mods);
                self.crop = Some((page, r));
                let (w, h) = if doc.pages[i].turns.rem_euclid(2) == 1 { (r[3], r[2]) } else { (r[2], r[3]) };
                self.hint = Some(format!("{:.0} × {:.0} mm", w * MM, h * MM));
                false
            }
            Drag::Draw { pts, .. } => {
                let mut b = b;
                let first = Vec2::from(pts[0]);
                if mods.shift && self.tool != Tool::Pen {
                    let d = b - first;
                    let s = d.x.abs().max(d.y.abs());
                    b = first + if matches!(self.tool, Tool::Shape(ShapeKind::Line | ShapeKind::Arrow)) {
                        let a = (d.angle() / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
                        Vec2::angled(a) * d.length()
                    } else { vec2(s * d.x.signum(), s * d.y.signum()) };
                }
                if self.tool == Tool::Pen {
                    if (Vec2::from(*pts.last().unwrap()) - b).length_sq() > (1.2 / tfs[i].k).powi(2) { pts.push(b.into()) }
                } else {
                    pts.truncate(1);
                    pts.push(b.into());
                    let d = (b - first).abs() * MM;
                    self.hint = Some(if matches!(self.tool, Tool::Shape(ShapeKind::Line | ShapeKind::Arrow)) { format!("{:.0} mm", d.length()) } else { format!("{:.0} × {:.0} mm", d.x, d.y) });
                }
                false
            }
            _ => false,
        };
        self.drag = Some(drag);
        changed
    }

    /// El recorte que sale de llevar el puntero de `from` a `b`. Se pega a la hoja, a su centro y a lo que hay en ella.
    #[allow(clippy::too_many_arguments)]
    fn cropped(&mut self, (w, h): (f32, f32), tf: Tf, act: Option<Act>, from: Vec2, b: Vec2, was: [f32; 4], rails: &[Vec<Rail>; 2], mods: egui::Modifiers) -> [f32; 4] {
        const MIN: f32 = 12.0;
        let tol = if mods.command { 0.0 } else { 6.0 / tf.k };
        let d = b - from;
        let snap = |axis: usize, v: f32, max: f32| (v + nearest(&rails[axis], &[v], tol)).clamp(0.0, max);
        let (mut lo, mut hi) = (vec2(was[0], was[1]), vec2(was[0] + was[2], was[1] + was[3]));
        let (x, y) = match act { Some(Act::Size(x, y)) => (x, y), _ => (0, 0) };
        match act {
            Some(Act::Move) => {
                let mut d = d;
                if mods.shift { if d.x.abs() > d.y.abs() { d.y = 0.0 } else { d.x = 0.0 } }
                let at = |o: f32, s: f32| [o, o + s / 2.0, o + s];
                d.x += nearest(&rails[0], &at(lo.x + d.x, was[2]), tol);
                d.y += nearest(&rails[1], &at(lo.y + d.y, was[3]), tol);
                lo = vec2((lo.x + d.x).clamp(0.0, (w - was[2]).max(0.0)), (lo.y + d.y).clamp(0.0, (h - was[3]).max(0.0)));
                hi = lo + vec2(was[2], was[3]);
            }
            Some(_) => {
                if x < 0 { lo.x = snap(0, lo.x + d.x, w).min(hi.x - MIN) }
                if x > 0 { hi.x = snap(0, hi.x + d.x, w).max(lo.x + MIN) }
                if y < 0 { lo.y = snap(1, lo.y + d.y, h).min(hi.y - MIN) }
                if y > 0 { hi.y = snap(1, hi.y + d.y, h).max(lo.y + MIN) }
                if mods.shift && x != 0 && y != 0 {
                    // Con Mayús mantiene la proporción, sin salirse de la hoja.
                    let k = ((hi.x - lo.x) / was[2]).min((hi.y - lo.y) / was[3]);
                    let s = vec2(was[2], was[3]) * k;
                    if x < 0 { lo.x = hi.x - s.x } else { hi.x = lo.x + s.x }
                    if y < 0 { lo.y = hi.y - s.y } else { hi.y = lo.y + s.y }
                }
            }
            None => {
                let a = vec2(snap(0, from.x, w), snap(1, from.y, h));
                let mut b = vec2(snap(0, b.x, w), snap(1, b.y, h));
                if mods.shift {
                    let d = b - a;
                    let s = d.x.abs().max(d.y.abs()).min(if d.x > 0.0 { w - a.x } else { a.x }).min(if d.y > 0.0 { h - a.y } else { a.y });
                    b = a + vec2(s * d.x.signum(), s * d.y.signum());
                }
                (lo, hi) = (a.min(b), a.max(b));
            }
        }
        let r = [lo.x, lo.y, hi.x - lo.x, hi.y - lo.y];
        if mods.command { self.guides.clear() } else { self.mark_guides(r, rails) }
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn shift(&mut self, ctx: &egui::Context, p: &mut Page, tf: Tf, act: Act, from: Vec2, b: Vec2, frame: ([f32; 4], f32), items: &[Item], rails: &[Vec<Rail>; 2], mods: egui::Modifiers) {
        let tol = if mods.command { 0.0 } else { 6.0 / tf.k };
        let (f, fa) = frame;
        self.guides.clear();
        match act {
            Act::Move => {
                let mut d = b - from;
                if mods.shift { if d.x.abs() > d.y.abs() { d.y = 0.0 } else { d.x = 0.0 } }
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                let h = hull(f, fa);
                let at = |o: f32, s: f32| [o, o + s / 2.0, o + s];
                if !(mods.shift && d.x == 0.0) { d.x += nearest(&rails[0], &at(h[0] + d.x, h[2]), tol) }
                if !(mods.shift && d.y == 0.0) { d.y += nearest(&rails[1], &at(h[1] + d.y, h[3]), tol) }
                let now = [h[0] + d.x, h[1] + d.y, h[2], h[3]];
                if !mods.command { self.mark_guides(now, rails) }
                for it in items { put_item(p, it, [it.rect[0] + d.x, it.rect[1] + d.y, it.rect[2], it.rect[3]], it.angle, 1.0) }
                self.hint = Some(format!("{:.0} · {:.0} mm", now[0] * MM, now[1] * MM));
            }
            Act::Spin => {
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                let c = middle(f);
                let mut d = ((b - c).angle() - (from - c).angle()).to_degrees();
                // Se pega a los ángulos redondos, del total si es una sola cosa.
                let near = ((fa + d) / if mods.shift { 15.0 } else { 45.0 }).round() * if mods.shift { 15.0 } else { 45.0 };
                if mods.shift || (fa + d - near).abs() < 4.0 { d = near - fa }
                for it in items {
                    let q = c + turn(middle(it.rect) - c, d.to_radians());
                    put_item(p, it, [q.x - it.rect[2] / 2.0, q.y - it.rect[3] / 2.0, it.rect[2], it.rect[3]], (it.angle + d + 180.0).rem_euclid(360.0) - 180.0, 1.0);
                }
                self.hint = Some(format!("{:.0}°", (fa + d + 180.0).rem_euclid(360.0) - 180.0));
            }
            Act::End(s) => {
                let Some(it) = items.first() else { return };
                let c = middle(f);
                let arm = turn(vec2(f[2] / 2.0, 0.0), fa.to_radians()) * -(s as f32);
                let still = c + arm;
                let mut e = b;
                if mods.shift {
                    let d = e - still;
                    let a = (d.angle() / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
                    e = still + Vec2::angled(a) * d.length();
                } else {
                    e += vec2(nearest(&rails[0], &[e.x], tol), nearest(&rails[1], &[e.y], tol));
                    self.mark_guides([e.x, e.y, 0.0, 0.0], rails);
                }
                let d = (e - still) * s as f32;
                let (len, q) = (d.length().max(1.0), (e + still) / 2.0);
                put_item(p, it, [q.x - len / 2.0, q.y - f[3] / 2.0, len, f[3]], d.angle().to_degrees(), 1.0);
                self.hint = Some(format!("{:.0} mm", len * MM));
            }
            Act::Size(hx, hy) => {
                let (hx, hy) = (hx as f32, hy as f32);
                let el = items.first().filter(|_| items.len() == 1).and_then(|i| i.was.as_ref());
                let free = el.is_some_and(|e| matches!(e.kind, Kind::Shape { .. } | Kind::Highlight { .. } | Kind::Redact)) != mods.shift && items.len() == 1;
                let is_text = el.is_some_and(|e| matches!(e.kind, Kind::Text { .. })) || (el.is_none() && items.len() == 1 && self.grips(p, tf).len() == 5);
                let c = middle(f);
                let half = vec2(f[2], f[3]) / 2.0;
                let ang = fa.to_radians();
                // La esquina opuesta queda fija, aun con el elemento girado. Con Alt, el centro.
                let fixed = if mods.alt { Vec2::ZERO } else { vec2(-hx * half.x, -hy * half.y) };
                let mut v = turn(b - c, -ang) - vec2(hx, hy) * AIR / tf.k;
                if fa == 0.0 {
                    let q = c + v;
                    if hx != 0.0 { v.x += nearest(&rails[0], &[q.x], tol) }
                    if hy != 0.0 { v.y += nearest(&rails[1], &[q.y], tol) }
                }
                v -= fixed;
                let span = if mods.alt { 2.0 } else { 1.0 };
                let mut w = if hx != 0.0 { (v.x * hx * span).max(4.0) } else { f[2] };
                let mut h = if hy != 0.0 { (v.y * hy * span).max(if f[3] <= 1.0 { f[3] } else { 4.0 }) } else { f[3] };
                if hx != 0.0 && hy != 0.0 && (!free || is_text) {
                    let k = (w / f[2]).max(h / f[3]).max(0.03);
                    (w, h) = (f[2] * k, f[3] * k);
                }
                let mid = if mods.alt { Vec2::ZERO } else { fixed + vec2(hx * w / 2.0, hy * h / 2.0) };
                let nc = c + turn(mid, ang);
                let new = [nc.x - w / 2.0, nc.y - h / 2.0, w, h];
                if fa == 0.0 && !mods.command { self.mark_guides(new, rails) }
                if let [it] = items {
                    put_item(p, it, new, it.angle, if hx != 0.0 && hy != 0.0 { h / f[3] } else { 1.0 });
                } else {
                    let k = w / f[2];
                    for it in items {
                        let q = vec2(new[0], new[1]) + (middle(it.rect) - vec2(f[0], f[1])) * k;
                        let (iw, ih) = (it.rect[2] * k, it.rect[3] * k);
                        put_item(p, it, [q.x - iw / 2.0, q.y - ih / 2.0, iw, ih], it.angle, k);
                    }
                }
                self.hint = Some(format!("{:.0} × {:.0} mm", w * MM, h * MM));
            }
        }
    }

    fn drop(&mut self, doc: &mut Doc) -> bool {
        self.guides.clear();
        self.hint = None;
        let (page, pts) = match self.drag.take() {
            Some(Drag::Draw { page, pts }) => (page, pts),
            // Uno que quedó en nada es un clic: se vuelve a la hoja entera.
            Some(Drag::Crop { .. }) => { self.crop = self.crop.filter(|c| c.1[2] >= 8.0 && c.1[3] >= 8.0); return false }
            _ => return false,
        };
        let Some(i) = doc.pages.iter().position(|p| p.id == page) else { return false };
        let (a, b) = (Vec2::from(pts[0]), Vec2::from(*pts.last().unwrap()));
        let r = norm(a, b);
        if self.tool != Tool::Pen && r[2].hypot(r[3]) < 3.0 { return false }
        let id = doc.id();
        let e = match self.tool {
            Tool::Pen => return self.stroke(doc, i, id, pts),
            Tool::Text => {
                // El ancho es el que se marcó, mirando la hoja como se ve.
                let p = &doc.pages[i];
                let (w, h) = if p.turns.rem_euclid(2) == 1 { (r[3], r[2]) } else { (r[2], r[3]) };
                let row = self.style.text.size * self.style.text.line;
                let at = middle(r) + turn(vec2(-w / 2.0, (row - h) / 2.0), up(p).to_radians());
                return self.write(doc, i, at, w.max(self.style.text.size * 2.0));
            }
            Tool::Marker => {
                // Si hay renglones debajo, se resaltan ellos y no el rectángulo suelto.
                let color = self.style.marker;
                let p = &doc.pages[i];
                let mut rows: Vec<[f32; 4]> = self.contents_of(p).map(|pc| self.objects(doc, p).filter(|(_, o)| matches!(o.kind, ObjKind::Text { .. })).map(|(k, _)| obj_rect(p, pc, k)).collect()).unwrap_or_default();
                rows.retain(|t| { let m = t[1] + t[3] / 2.0; m > r[1] - t[3] * 0.35 && m < r[1] + r[3] + t[3] * 0.35 && t[0] < r[0] + r[2] && t[0] + t[2] > r[0] });
                if rows.is_empty() { rows.push(r) } else { rows.iter_mut().for_each(|t| { let (x0, x1) = (t[0].max(r[0]), (t[0] + t[2]).min(r[0] + r[2])); *t = [x0 - 1.0, t[1] - 0.5, x1 - x0 + 2.0, t[3] + 1.0] }) }
                for t in rows {
                    let e = Element::new(doc.id(), t, Kind::Highlight { color });
                    self.still(page, &e);
                    doc.pages[i].elements.push(e);
                }
                return true;
            }
            Tool::Redact => Element::new(id, r, Kind::Redact),
            Tool::Shape(s) => {
                self.select(page, vec![Sel::El(id)]);
                self.tool = Tool::Select;
                self.shape(id, s, a, b)
            }
            _ => return false,
        };
        self.still(page, &e);
        doc.pages[i].elements.push(e);
        true
    }

    /// Un trazo más. Los que se hacen seguidos con el mismo lápiz van a la misma capa.
    fn stroke(&mut self, doc: &mut Doc, i: usize, id: u64, pts: Vec<[f32; 2]>) -> bool {
        let (color, width) = (self.style.color, self.style.width);
        let page = doc.pages[i].id;
        let last = self.ink.filter(|l| l.0 == page).map(|l| l.1);
        let p = &mut doc.pages[i];
        if let Some(e) = p.elements.last_mut().filter(|e| Some(e.id) == last && e.angle == 0.0) {
            let [x, y, w, h] = e.rect;
            if let Kind::Ink { strokes, color: c, width: lw } = &mut e.kind {
                if (*c, *lw) == (color, width) {
                    let mut all: Vec<Vec<[f32; 3]>> = strokes.iter().map(|s| s.iter().map(|q| [q[0] * w + x, q[1] * h + y, q[2]]).collect()).collect();
                    all.push(smooth(&pts).into_iter().map(|q| [q[0], q[1], 1.0]).collect());
                    if let Some((s, r)) = pack(all) {
                        *strokes = s.into();
                        e.rect = r;
                        let e = e.clone();
                        self.still(page, &e);
                        return true;
                    }
                }
            }
        }
        let Some((strokes, rect)) = normalize(&[pts]) else { return false };
        let e = Element::new(id, rect, Kind::Ink { strokes: strokes.into(), color, width });
        self.still(page, &e);
        p.elements.push(e);
        self.ink = Some((page, id));
        true
    }

    /// Borra lo dibujado a mano que toca la goma entre `a` y `b`.
    fn erase(&mut self, p: &mut Page, a: Vec2, b: Vec2) -> bool {
        let r = self.style.eraser / 2.0;
        let mut changed = false;
        let free: Vec<u64> = p.elements.iter().filter(|e| p.shown(e) && !p.fixed(e) && within(e.rect, e.angle, a, r + (b - a).length() + e.bleed())).map(|e| e.id).collect();
        let page = p.id;
        for e in p.elements.iter_mut().filter(|e| free.contains(&e.id)) {
            if rub(e, a, b, r) {
                changed = true;
                self.still(page, e);
            }
        }
        p.elements.retain(|e| !matches!(&e.kind, Kind::Ink { strokes, .. } if strokes.is_empty()));
        changed
    }

    pub(super) fn shape(&self, id: u64, s: ShapeKind, a: Vec2, b: Vec2) -> Element {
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

    /// Pasa a capas sueltas los objetos originales elegidos: así se pueden apilar, agrupar o llevar a otra hoja.
    pub fn loosen(&mut self, doc: &mut Doc) -> bool {
        let Some(i) = self.page_of(doc) else { return false };
        let pc = self.contents_of(&doc.pages[i]).cloned();
        let mut objs: Vec<usize> = self.sel.iter().filter_map(|s| if let Sel::Obj(o) = s { Some(*o) } else { None }).collect();
        objs.sort_by_key(|o| pc.as_ref().and_then(|c| c.objects.get(*o)).map_or(0, |o| o.z()));
        let mut n = 0;
        for o in objs {
            let Some(mut e) = self.piece(&doc.pages[i], o) else { continue };
            e.id = doc.id();
            let p = &mut doc.pages[i];
            e.opacity *= p.base.opacity;
            p.edit_mut(o).delete = true;
            self.still(p.id, &e);
            self.sel.iter_mut().filter(|s| **s == Sel::Obj(o)).for_each(|s| *s = Sel::El(e.id));
            // Justo encima del contenido, en el mismo orden que tenían.
            let at = p.below() + n;
            p.elements.insert(at, e);
            n += 1;
        }
        n > 0
    }
    /// Copia lo elegido, corrido `by` puntos, y deja elegida la copia.
    pub fn duplicate(&mut self, doc: &mut Doc, by: f32) -> bool {
        let Some(i) = self.page_of(doc) else { return false };
        let (mut made, mut map) = (vec![], HashMap::new());
        for s in self.sel.clone() {
            let p = &doc.pages[i];
            let (Some(mut e), at) = (match s {
                Sel::El(id) => match p.elements.iter().position(|e| e.id == id) { Some(k) => (Some(p.elements[k].clone()), k + 1), None => (None, 0) },
                Sel::Obj(o) => (self.piece(p, o), p.below()),
            }) else { continue };
            let from = e.group;
            let whole = from != 0 && p.elements.iter().filter(|x| x.group == from).all(|x| self.sel.contains(&Sel::El(x.id)));
            e.id = doc.id();
            if whole { e.group = *map.entry(from).or_insert_with(|| doc.id()) }
            e.rect[0] += by;
            e.rect[1] += by;
            e.locked = false;
            made.push(Sel::El(e.id));
            doc.pages[i].elements.insert(at, e);
        }
        let p = &mut doc.pages[i];
        for (from, to) in map {
            if let Some(g) = p.group(from).cloned() { p.groups.push(Group { id: to, name: format!("{} copia", g.name), ..g }) }
        }
        p.tidy();
        let any = !made.is_empty();
        if any { self.sel = made }
        any
    }
    pub fn delete(&mut self, doc: &mut Doc) -> bool {
        let Some(i) = self.page_of(doc) else { return false };
        let p = &mut doc.pages[i];
        for s in std::mem::take(&mut self.sel) {
            match s {
                Sel::El(id) => p.elements.retain(|e| e.id != id),
                Sel::Obj(o) => p.edit_mut(o).delete = true,
            }
        }
        p.tidy();
        true
    }
    /// Mueve sin arrastrar.
    pub fn nudge(&mut self, doc: &mut Doc, d: Vec2) -> bool {
        self.each(doc, |it, _| [it.rect[0] + d.x, it.rect[1] + d.y])
    }
    /// Lleva cada cosa elegida a la esquina que diga `f`, que recibe la cosa y su caja derecha.
    fn each(&mut self, doc: &mut Doc, f: impl Fn(&Item, [f32; 4]) -> [f32; 2]) -> bool {
        let Some(i) = self.page_of(doc) else { return false };
        let items = self.items(&doc.pages[i]);
        for it in &items {
            let [x, y] = f(it, hull(it.rect, it.angle));
            put_item(&mut doc.pages[i], it, [x, y, it.rect[2], it.rect[3]], it.angle, 1.0);
        }
        !items.is_empty()
    }
    /// Alinea entre sí lo elegido, o con la hoja si es una sola cosa.
    pub fn align(&mut self, doc: &mut Doc, side: Side) -> bool {
        let Some(i) = self.page_of(doc) else { return false };
        let p = &doc.pages[i];
        let Some((f, _)) = self.frame(p) else { return false };
        let f = if self.sel.len() > 1 { f } else { [0.0, 0.0, p.size.0, p.size.1] };
        self.each(doc, |it, h| {
            let (x, y) = match side {
                Side::Left => (f[0] - h[0], 0.0),
                Side::Middle => (f[0] + f[2] / 2.0 - h[0] - h[2] / 2.0, 0.0),
                Side::Right => (f[0] + f[2] - h[0] - h[2], 0.0),
                Side::Top => (0.0, f[1] - h[1]),
                Side::Center => (0.0, f[1] + f[3] / 2.0 - h[1] - h[3] / 2.0),
                Side::Bottom => (0.0, f[1] + f[3] - h[1] - h[3]),
            };
            [it.rect[0] + x, it.rect[1] + y]
        })
    }
    /// Deja el mismo espacio entre las cosas elegidas; las de las puntas no se mueven.
    pub fn distribute(&mut self, doc: &mut Doc, across: bool) -> bool {
        let Some(i) = self.page_of(doc) else { return false };
        let k = !across as usize;
        let mut v: Vec<(Item, [f32; 4])> = self.items(&doc.pages[i]).into_iter().map(|it| { let h = hull(it.rect, it.angle); (it, h) }).collect();
        if v.len() < 3 { return false }
        v.sort_by(|a, b| (a.1[k] + a.1[k + 2] / 2.0).total_cmp(&(b.1[k] + b.1[k + 2] / 2.0)));
        let end = v.iter().map(|x| x.1[k] + x.1[k + 2]).fold(f32::MIN, f32::max);
        let gap = (end - v[0].1[k] - v.iter().map(|x| x.1[k + 2]).sum::<f32>()) / (v.len() - 1) as f32;
        let mut at = v[0].1[k];
        for (it, h) in &v {
            let mut r = it.rect;
            r[k] += at - h[k];
            put_item(&mut doc.pages[i], it, r, it.angle, 1.0);
            at += h[k + 2] + gap;
        }
        true
    }

    /// Todo lo que va encima de las hojas: marcos, manijas, guías y medidas.
    pub(super) fn overlay(&mut self, ui: &Ui, doc: &Doc, tfs: &[Tf], visible: &[usize], fonts: &mut Fonts, now: f64) {
        let c = pal();
        let paint = ui.painter();
        let ctx = ui.ctx();
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|m| self.rect.contains(*m) && ctx.layer_id_at(*m).is_none_or(|l| l == ui.layer_id()));
        let total = doc.pages.len();
        let line = |r: [f32; 4], tf: Tf, a: f32, s: Stroke| { paint.add(Shape::closed_line(tf.quad(r, a).to_vec(), s)); };

        // Aviso de qué se puede tocar: se desliza de una cosa a la otra.
        let idle = self.mode == Mode::Edit && self.drag.is_none() && self.typing.is_none();
        let want = self.point.or(self.hover.filter(|_| self.tool == Tool::Select).map(|h| (h.0, h.1))).filter(|(p, s)| idle && !(*p == self.on && self.sel.contains(s)));
        let want = want.and_then(|(id, s)| {
            let p = doc.pages.iter().find(|p| p.id == id)?;
            let list = if self.point.is_some() { vec![s] } else { self.spread(p, s) };
            self.boxed(p, &list).map(|(r, a)| (id, r, a))
        });
        let t = if theme::calm() { 1.0 } else { 1.0 - (-dt(ctx) * 30.0).exp() };
        match (want, &mut self.halo) {
            (Some((id, r, a)), Some(h)) if h.0 == id && h.3 > 0.25 => {
                (0..4).for_each(|i| h.1[i] = lerp(h.1[i], r[i], t));
                h.2 = lerp(h.2, a, t);
                h.3 = lerp(h.3, 1.0, t);
                if (0..4).any(|i| (h.1[i] - r[i]).abs() > 0.05) || h.3 < 0.99 { ctx.request_repaint() }
            }
            (Some((id, r, a)), h) => { *h = Some((id, r, a, 0.3)); ctx.request_repaint() }
            (None, h) => {
                if let Some(x) = h { x.3 -= dt(ctx) * 7.0; ctx.request_repaint() }
                if h.is_some_and(|x| x.3 <= 0.0) { *h = None }
            }
        }

        let mark = { let mut h = std::hash::DefaultHasher::new(); (self.on, &self.sel).hash(&mut h); h.finish() };
        if self.pop.0 != mark { self.pop = (mark, now) }
        let pop = if theme::calm() { 1.0 } else { back((now - self.pop.1) as f32 / 0.24) };
        if now - self.pop.1 < 0.24 { ctx.request_repaint() }
        if self.tool != Tool::Crop { self.cut = None }
        for i in visible.iter().copied().filter(|i| *i < doc.pages.len()) {
            let (p, tf) = (&doc.pages[i], tfs[i]);
            if let Some((_, r, a, k)) = self.halo.filter(|h| h.0 == p.id) { line(grow(r, 1.5 / tf.k), tf, a, Stroke::new(1.5, c.blue.gamma_multiply(0.75 * k))) }
            if let (Some((r, a)), None, Mode::Edit) = (self.frame(p), &self.typing, self.mode) {
                let busy = matches!(self.drag, Some(Drag::Shift { .. }));
                let r = grow(r, AIR / tf.k);
                if self.sel.len() > 1 {
                    for (q, b) in self.sel.iter().take(300).filter_map(|s| self.sel_rect(p, *s)) { line(q, tf, b, Stroke::new(1.0, c.blue.gamma_multiply(0.55))) }
                }
                let grips = if busy || matches!(self.drag, Some(Drag::Marquee { .. })) { vec![] } else { self.grips(p, tf) };
                if grips.len() != 2 || busy { line(r, tf, a, Stroke::new(1.6, c.blue.gamma_multiply(if busy { 0.55 } else { 1.0 }))) }
                for (act, at) in grips {
                    let near = pointer.is_some_and(|m| m.distance(at) < 12.0);
                    let k = pop * if near { 1.28 } else { 1.0 };
                    match act {
                        Act::Spin => {
                            let q = tf.quad(r, a);
                            paint.line_segment([q[0].lerp(q[1], 0.5), at], Stroke::new(1.3, c.blue));
                            paint.circle(at, 8.0 * k, c.blue, Stroke::new(1.5, Color32::WHITE));
                            paint.text(at, Align2::CENTER_CENTER, egui_phosphor::regular::ARROW_CLOCKWISE, theme::body(10.5 * k), Color32::WHITE);
                        }
                        Act::Size(x, y) if x == 0 || y == 0 => {
                            let s = if x == 0 { vec2(15.0, 6.0) } else { vec2(6.0, 15.0) } * k;
                            let b = Rect::from_center_size(at, s);
                            let g = tf.ang + a.to_radians();
                            paint.add(egui::epaint::RectShape::new(b, 3, Color32::WHITE, Stroke::new(1.6, c.blue), StrokeKind::Middle).with_angle(g));
                        }
                        _ => { paint.circle(at, 5.2 * k, Color32::WHITE, Stroke::new(1.8, c.blue)); }
                    }
                }
            }
            for (a, b) in self.guides.iter().filter(|_| p.id == self.on) {
                let (a, b) = (tf.to(a.x, a.y), tf.to(b.x, b.y));
                paint.line_segment([a, b], Stroke::new(1.2, c.red));
                for q in [a, b] { paint.circle_filled(q, 2.6, c.red); }
            }
            if self.tool == Tool::Crop && self.crop.map_or(i == self.current, |c| c.0 == p.id) {
                let (w, h) = p.size;
                // Lo marcado se acomoda solo: abre desde el borde, y sigue a la mano sin demora.
                let to = self.kept(p);
                let held = matches!(self.drag, Some(Drag::Crop { .. }));
                let (mut r, mut a) = self.cut.filter(|c| c.0 == p.id).map_or((grow([0.0, 0.0, w, h], 16.0 / tf.k), 0.0), |c| (c.1, c.2));
                let t = if held || theme::calm() { 1.0 } else { 1.0 - (-dt(ctx) * 16.0).exp() };
                (0..4).for_each(|i| r[i] = lerp(r[i], to[i], t));
                a = lerp(a, 1.0, if theme::calm() { 1.0 } else { 1.0 - (-dt(ctx) * 12.0).exp() });
                if (0..4).any(|i| (r[i] - to[i]).abs() > 0.05) || a < 0.99 { ctx.request_repaint() }
                self.cut = Some((p.id, r, a));
                let dark = Color32::from_black_alpha((125.0 * a) as u8);
                for q in [[0.0, 0.0, w, r[1]], [0.0, r[1] + r[3], w, h - r[1] - r[3]], [0.0, r[1], r[0], r[3]], [r[0] + r[2], r[1], w - r[0] - r[2], r[3]]] {
                    if q[2] > 0.0 && q[3] > 0.0 { paint.add(Shape::convex_polygon(tf.quad(q, 0.0).to_vec(), dark, Stroke::NONE)); }
                }
                line(r, tf, 0.0, Stroke::new(3.2, Color32::from_black_alpha((70.0 * a) as u8)));
                line(r, tf, 0.0, Stroke::new(1.8, Color32::WHITE.gamma_multiply(a)));
                // La cuadrícula aparece sólo mientras se acomoda.
                let g = spring(ctx, Id::unique("tercios"), held as u8 as f32, 18.0, 0.0);
                if g > 0.02 {
                    let s = |w: f32, c: Color32| Stroke::new(w, c.gamma_multiply(g * 0.55));
                    for t in [1.0 / 3.0, 2.0 / 3.0] {
                        for s in [s(2.4, Color32::from_black_alpha(110)), s(1.0, Color32::WHITE)] {
                            paint.line_segment([tf.to(r[0] + r[2] * t, r[1]), tf.to(r[0] + r[2] * t, r[1] + r[3])], s);
                            paint.line_segment([tf.to(r[0], r[1] + r[3] * t), tf.to(r[0] + r[2], r[1] + r[3] * t)], s);
                        }
                    }
                }
                // Escuadras gruesas en las esquinas y una barrita en cada lado.
                let (c, bar) = (middle(r), (22.0 / tf.k).min(r[2] / 3.0).min(r[3] / 3.0));
                for (act, home) in self.crop_grips(p, tf) {
                    let Act::Size(x, y) = act else { continue };
                    let near = pointer.is_some_and(|m| m.distance(home) < 14.0) && !held;
                    let (x, y, k) = (x as f32, y as f32, if near { 1.35 } else { 1.0 });
                    let q = vec2(c.x + r[2] / 2.0 * x, c.y + r[3] / 2.0 * y);
                    let pts: Vec<Pos2> = if x != 0.0 && y != 0.0 { vec![q - vec2(0.0, y * bar * k), q, q - vec2(x * bar * k, 0.0)] } else { let d = vec2(y.abs(), x.abs()) * bar * 0.6 * k; vec![q - d, q + d] }
                        .into_iter().map(|v| tf.to(v.x, v.y)).collect();
                    paint.add(Shape::line(pts.clone(), Stroke::new(7.0 * k, Color32::from_black_alpha((80.0 * a) as u8))));
                    paint.add(Shape::line(pts, Stroke::new(4.6 * k, Color32::WHITE.gamma_multiply(a))));
                }
            }
            if let Some(Drag::Marquee { from, to, .. }) = self.drag.as_ref().filter(|_| p.id == self.on) {
                let q = tf.quad(norm(*from, *to), 0.0);
                paint.add(Shape::convex_polygon(q.to_vec(), c.blue.gamma_multiply(0.1), Stroke::NONE));
                paint.add(Shape::closed_line(q.to_vec(), Stroke::new(1.3, c.blue)));
            }
            if let Some(Drag::Draw { page, pts }) = &self.drag {
                if *page == p.id && !pts.is_empty() {
                    let (a, b) = (Vec2::from(pts[0]), Vec2::from(*pts.last().unwrap()));
                    let r = norm(a, b);
                    let quad = tf.quad(r, 0.0).to_vec();
                    let mut brush = Brush { art: &self.art, fonts, n: i + 1, total, moving: false };
                    match self.tool {
                        Tool::Pen => ink(paint, pts.iter().map(|q| (tf.to(q[0], q[1]), self.style.width * tf.k)), rgb(self.style.color)),
                        Tool::Marker => brush.layer(paint, tf, &Element::new(0, r, Kind::Highlight { color: self.style.marker }), Blend::Multiply, 1.0),
                        Tool::Redact => { paint.add(Shape::convex_polygon(quad, Color32::from_black_alpha(210), Stroke::NONE)); }
                        Tool::Shape(s) => brush.figure(paint, tf, &self.shape(0, s, a, b), 1.0),
                        _ => { paint.add(Shape::closed_line(quad, Stroke::new(1.5, c.blue))); }
                    }
                }
            }
        }
        let Some(m) = pointer else { return };
        let here = visible.iter().copied().find(|i| doc.pages.get(*i).is_some_and(|p| over(p, &tfs[*i], m)));
        if let (Tool::Stamp, Some(e), Some(i)) = (self.tool, &self.stamp, here) {
            // Flota pegado al puntero, apenas inclinado hacia donde va.
            let v = ui.input(|i| i.pointer.velocity().x);
            let lean = crate::ui::widgets::spring(ctx, Id::unique("sello-vaiven"), (v * 0.00025).clamp(-0.25, 0.25), 14.0, 0.5);
            let tf = Tf { c: m, size: (e.rect[2], e.rect[3]), k: tfs[i].k * 1.03, ang: lean };
            Brush { art: &self.art, fonts, n: i + 1, total, moving: true }.layer(paint, tf, e, Blend::Normal, 0.85);
        }
        if let (Tool::Eraser | Tool::Pen, Some(i)) = (self.tool, here) {
            let r = (if self.tool == Tool::Eraser { self.style.eraser } else { self.style.width }) * tfs[i].k / 2.0;
            if self.tool == Tool::Eraser || r > 6.0 {
                paint.circle(m, r.max(3.0), Color32::from_white_alpha(70), Stroke::new(1.5, Color32::from_black_alpha(170)));
                paint.circle_stroke(m, r.max(3.0) + 1.2, Stroke::new(1.0, Color32::from_white_alpha(200)));
            }
        }
        // Medida que acompaña al puntero.
        if let Some(t) = &self.hint {
            let g = paint.layout_no_wrap(t.clone(), theme::strong(12.5), c.surface);
            let r = Rect::from_min_size(m + vec2(16.0, 20.0), g.size() + vec2(16.0, 9.0));
            let r = r.translate(vec2((self.rect.right() - 8.0 - r.right()).min(0.0), (self.rect.bottom() - 8.0 - r.bottom()).min(0.0)));
            paint.rect_filled(r, 8, c.ink.gamma_multiply(0.92));
            paint.galley(r.min + vec2(8.0, 4.5), g, c.surface);
        }
    }
}

/// Con la hoja girada, lo nuevo nace derecho para quien mira.
fn up(p: &Page) -> f32 { -(p.turns.rem_euclid(4) as f32) * 90.0 }
/// Deja una cosa en `rect` con ese giro. `k` es cuánto creció, para el tamaño de la letra.
fn put_item(p: &mut Page, it: &Item, rect: [f32; 4], angle: f32, k: f32) {
    let xf = p.xf;
    match it.sel {
        Sel::El(id) => {
            let Some(e) = p.elements.iter_mut().find(|e| e.id == id) else { return };
            (e.rect, e.angle) = (rect, angle);
            let (Kind::Text { style, text }, Some(Kind::Text { style: s0, .. })) = (&mut e.kind, it.was.as_ref().map(|w| &w.kind)) else { return };
            style.size = (s0.size * k).clamp(1.0, 1200.0);
            if (rect[2], rect[3]) != (it.rect[2], it.rect[3]) {
                // El alto lo mandan los renglones: el borde de arriba queda quieto.
                let h = export::text_height(style, text, rect[2]);
                let d = turn(vec2(0.0, (h - rect[3]) / 2.0), angle.to_radians());
                e.rect = [rect[0] + d.x, rect[1] + d.y - (h - rect[3]) / 2.0, rect[2], h];
            }
        }
        Sel::Obj(o) => {
            let r = it.from;
            let e = p.edit_mut(o);
            if (rect[2], rect[3]) != (it.rect[2], it.rect[3]) { e.s = (rect[2] / xf.s / r[2].max(0.01), rect[3] / xf.s / r[3].max(0.01)) }
            e.d = ((rect[0] - xf.dx) / xf.s - r[0], (rect[1] - xf.dy) / xf.s - r[1]);
            e.angle = angle;
        }
    }
}

/// Lleva trazos en coordenadas de la hoja a 0..1 dentro de su caja.
#[allow(clippy::type_complexity)]
fn pack(strokes: Vec<Vec<[f32; 3]>>) -> Option<(Vec<Vec<[f32; 3]>>, [f32; 4])> {
    let mut all = strokes.iter().flatten();
    let f = all.next()?;
    let b = all.fold([f[0], f[1], f[0], f[1]], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let (w, h) = ((b[2] - b[0]).max(1.0), (b[3] - b[1]).max(1.0));
    let out = strokes.into_iter().map(|s| s.into_iter().map(|p| [(p[0] - b[0]) / w, (p[1] - b[1]) / h, p[2]]).collect()).collect();
    Some((out, [b[0], b[1], w, h]))
}

/// Pasa la goma de `a` a `b` por un trazo a mano. Puede partirlo o dejarlo vacío.
fn rub(e: &mut Element, a: Vec2, b: Vec2, r: f32) -> bool {
    let (rect, angle) = (e.rect, e.angle.to_radians());
    let Kind::Ink { strokes, width, .. } = &mut e.kind else { return false };
    let (w, h) = (rect[2], rect[3]);
    let local = |p: Vec2| turn(p - middle(rect), -angle) + vec2(w, h) / 2.0;
    let (a, b) = (local(a), local(b));
    let reach = r + *width * 0.4;
    let near = |p: Vec2| {
        let d = b - a;
        let t = if d.length_sq() > 0.0 { ((p - a).dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
        (p - a - d * t).length() < reach
    };
    let mut out: Vec<Vec<[f32; 3]>> = vec![];
    let mut cut = false;
    for s in strokes.iter() {
        let mut run: Vec<[f32; 3]> = vec![];
        let mut last: Option<[f32; 3]> = None;
        for q in s {
            let p = [q[0] * w, q[1] * h, q[2]];
            // Un tramo largo se prueba también por el medio.
            let n = last.map_or(1, |l| (vec2(p[0] - l[0], p[1] - l[1]).length() / (r * 0.5).max(0.5)).ceil().clamp(1.0, 400.0) as i32);
            let hits = (1..=n).any(|i| { let t = i as f32 / n as f32; let l = last.unwrap_or(p); near(vec2(lerp(l[0], p[0], t), lerp(l[1], p[1], t))) });
            if hits {
                cut = true;
                // Los pedazos que se salvan del tramo se conservan.
                let mut i = 1;
                while i <= n {
                    let t = i as f32 / n as f32;
                    let l = last.unwrap_or(p);
                    let m = [lerp(l[0], p[0], t), lerp(l[1], p[1], t), lerp(l[2], p[2], t)];
                    if near(vec2(m[0], m[1])) { if run.len() > 1 { out.push(std::mem::take(&mut run)) } else { run.clear() } } else { run.push(m) }
                    i += 1;
                }
            } else {
                run.push(p);
            }
            last = Some(p);
        }
        // Un punto suelto se queda sólo si nació punto.
        if run.len() > 1 || (run.len() == 1 && s.len() == 1) { out.push(run) }
    }
    if !cut { return false }
    match pack(out) {
        Some((s, r)) => {
            *strokes = s.into();
            // La caja se achica; con giro, el centro nuevo también gira.
            let c = middle(rect) + turn(middle(r) - vec2(w, h) / 2.0, angle);
            e.rect = [c.x - r[2] / 2.0, c.y - r[3] / 2.0, r[2], r[3]];
        }
        None => *strokes = vec![].into(),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> (Doc, Canvas) {
        let mut d = Doc::new("x");
        let mut p = d.blank(400.0, 600.0);
        for r in [[10.0, 10.0, 40.0, 20.0], [100.0, 200.0, 60.0, 60.0], [300.0, 50.0, 20.0, 100.0]] {
            let id = d.id();
            p.elements.push(Element::new(id, r, Kind::Redact));
        }
        let mut c = Canvas::default();
        c.select(p.id, p.elements.iter().map(|e| Sel::El(e.id)).collect());
        d.pages.push(p);
        (d, c)
    }
    fn rects(d: &Doc) -> Vec<[f32; 4]> {
        d.pages[0].elements.iter().map(|e| e.rect).collect()
    }

    #[test]
    fn align_and_distribute() {
        let (mut d, mut c) = doc();
        assert!(c.align(&mut d, Side::Right));
        assert_eq!(rects(&d).iter().map(|r| r[0] + r[2]).collect::<Vec<_>>(), [320.0; 3]);
        assert!(c.distribute(&mut d, false));
        let mut r = rects(&d);
        r.sort_by(|a, b| a[1].total_cmp(&b[1]));
        assert_eq!((r[1][1] - r[0][1] - r[0][3], r[2][1] - r[1][1] - r[1][3]), (r[1][1] - r[0][1] - r[0][3], r[1][1] - r[0][1] - r[0][3]));
        // Una sola se alinea con la hoja.
        c.sel.truncate(1);
        c.align(&mut d, Side::Middle);
        assert_eq!(rects(&d)[0][0], 180.0);
        d.pages[0].elements[0].locked = true;
        assert!(!c.align(&mut d, Side::Left), "lo que tiene candado no se mueve");
    }
    #[test]
    fn resizing_a_group_keeps_the_opposite_corner() {
        let (mut d, mut c) = doc();
        let p = &mut d.pages[0];
        let (f, items) = (c.frame(p).unwrap(), c.items(p));
        assert_eq!(f.0, [10.0, 10.0, 310.0, 250.0]);
        let tf = Tf { c: pos2(0.0, 0.0), size: p.size, k: 1.0, ang: 0.0 };
        let ctx = egui::Context::default();
        // El puntero va a la esquina nueva más el aire del marco; con Ctrl no se pega a nada.
        c.shift(&ctx, p, tf, Act::Size(1, 1), vec2(320.0, 260.0), vec2(630.0 + AIR, 510.0 + AIR), f, &items, &[vec![], vec![]], egui::Modifiers::COMMAND);
        assert_eq!(c.frame(p).unwrap().0, [10.0, 10.0, 620.0, 500.0]);
        assert_eq!(p.elements[1].rect, [190.0, 390.0, 120.0, 120.0]);
        c.shift(&ctx, p, tf, Act::Spin, vec2(165.0, 0.0), vec2(400.0, 135.0), f, &items, &[vec![], vec![]], egui::Modifiers::COMMAND);
        assert_eq!(p.elements[0].angle, 90.0);
        let m = middle(p.elements[0].rect);
        assert!((m - vec2(280.0, 0.0)).length() < 0.01, "{m:?}");
    }
    #[test]
    fn eraser_splits_strokes() {
        let line = vec![[0.0, 0.5, 1.0], [1.0, 0.5, 1.0]];
        let mut e = Element::new(1, [100.0, 100.0, 200.0, 1.0], Kind::Ink { strokes: vec![line].into(), color: [0; 3], width: 2.0 });
        assert!(!rub(&mut e, vec2(150.0, 200.0), vec2(250.0, 200.0), 8.0), "pasó lejos");
        assert!(rub(&mut e, vec2(200.0, 50.0), vec2(200.0, 150.0), 8.0));
        let Kind::Ink { strokes, .. } = &e.kind else { panic!() };
        assert_eq!(strokes.len(), 2);
        let end = 100.0 + strokes[0].last().unwrap()[0] * e.rect[2];
        assert!((187.0..193.0).contains(&end), "el primer pedazo llega a {end}");
        assert!(rub(&mut e, vec2(90.0, 100.0), vec2(320.0, 100.0), 8.0));
        assert!(matches!(&e.kind, Kind::Ink { strokes, .. } if strokes.is_empty()));
    }
}
