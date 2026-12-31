//! Buscar en todo el documento y, si se quiere, cambiar lo encontrado.
use super::*;
use crate::core::Res;
use crate::core::find::{Hit, Part, Query, Spot};
use crate::core::lines::{self, Swap};
use crate::ui::draw::turn;
use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Text,
    With,
}
impl Field {
    fn id(self) -> Id { Id::unique(("buscar", self as u8)) }
}
/// Lo que se acaba de cambiar: hoja, número que tenía y dónde quedó lo nuevo.
type Past = (u64, usize, Vec<Part>);

#[derive(Default)]
pub(super) struct Finder {
    pub open: bool,
    text: String,
    with: String,
    /// Se ve el renglón para reemplazar.
    swap: bool,
    /// Cuentan las mayúsculas y las tildes.
    exact: bool,
    /// Le toca el teclado a este campo.
    focus: Option<Field>,
    query: Option<Query>,
    /// Lo que hay en cada hoja ya mirada, y el documento de ese momento.
    done: HashMap<u64, Vec<Hit>>,
    snap: Option<Arc<Doc>>,
    /// En cuál se está: hoja y número.
    at: Option<(u64, usize)>,
    /// Falta ir al primero.
    eager: bool,
    then: Option<Past>,
    /// Se está cambiando todo, aparte.
    busy: bool,
    /// Lo último fue un reemplazo: Ctrl+Z lo deshace aunque el teclado esté acá.
    swapped: bool,
    /// Cuántos cambió «Todas», cuándo y el documento que quedó.
    did: Option<(usize, f64, Arc<Doc>)>,
    typed: f64,
    /// Desde cuándo se sabe que no hay ninguno.
    none: Option<f64>,
    /// El último total que se mostró: mientras se vuelve a contar no parpadea.
    count: usize,
    /// No hay nada escrito en ninguna hoja.
    bare: bool,
    /// Dónde quedó dibujada.
    area: Option<Rect>,
}
const ROW: f32 = 50.0;
const MORE: f32 = 47.0;
const NOTE: f32 = 27.0;
const GAP: f32 = 10.0;
/// Lo que se busca por cuadro, para que nada se trabe.
const SLICE: Duration = Duration::from_millis(6);

impl Finder {
    /// Leyendo no se reemplaza nada.
    pub fn only_find(&mut self) { self.swap = false }
    /// Cuánto tapa de la mesa, desde arriba.
    pub fn cover(&self) -> f32 {
        if self.open { GAP + ROW + if self.swap { MORE } else { 0.0 } + if self.bare { NOTE } else { 0.0 } } else { 0.0 }
    }
    /// Dónde van los avisos para no taparla.
    pub fn below(&self) -> Option<Pos2> {
        self.area.filter(|_| self.open).map(|r| pos2(r.center().x, r.bottom() + 14.0))
    }
    pub fn focused(&self, ctx: &egui::Context) -> bool {
        let f = ctx.memory(|m| m.focused());
        f == Some(Field::Text.id()) || f == Some(Field::With.id())
    }
}
/// El primero después de `i`, dando la vuelta. `n` es cuántos hay en cada hoja.
fn after(len: usize, i: usize, n: impl Fn(usize) -> usize) -> Option<(usize, usize)> {
    (1..=len).map(|d| (i + d) % len).find(|j| n(*j) > 0).map(|j| (j, 0))
}
fn before(len: usize, i: usize, n: impl Fn(usize) -> usize) -> Option<(usize, usize)> {
    (1..=len).map(|d| (i + len - d) % len).find(|j| n(*j) > 0).map(|j| (j, n(j) - 1))
}

impl Editor {
    /// Abre la búsqueda o, si ya está, deja listo para escribir otra cosa.
    pub(super) fn seek(&mut self) {
        if !self.finder.open { self.mood = Some(Act::Seek) }
        (self.finder.open, self.finder.focus) = (true, Some(Field::Text));
    }
    /// Deja de buscar. El renglón en el que estaba queda elegido, listo para tocarlo.
    pub(super) fn found(&mut self) {
        let f = &mut self.finder;
        let hit = f.at.and_then(|(id, k)| Some((id, k, f.done.get(&id)?.get(k)?.clone())));
        *f = Finder { text: std::mem::take(&mut f.text), with: std::mem::take(&mut f.with), swap: f.swap, exact: f.exact, count: f.count, ..Default::default() };
        if let Some((id, k, hit)) = hit.filter(|h| !h.2.fixed && self.canvas.mode == Mode::Edit && !self.canvas.busy())
            && let Some(i) = self.doc.pages.iter().position(|p| p.id == id)
            && self.canvas.in_sight(&self.doc, i, k, 0.0)
            && let Some(s) = match hit.parts[0].spot { Spot::Obj(o) => Some(Sel::Obj(o)), Spot::El(e) => Some(Sel::El(e)), Spot::Ghost(_) => None }
        {
            self.take(Tool::Select);
            self.canvas.select(id, vec![s]);
        }
        self.canvas.unmark();
        self.canvas.found.on = false;
    }
    /// Las teclas de la búsqueda valen también mientras se escribe en ella.
    pub(super) fn seek_keys(&mut self, ctx: &egui::Context) {
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::COMMAND, Key::F) { self.seek() }
        for (m, d) in [(Modifiers::SHIFT, -1), (Modifiers::NONE, 1)] {
            if hit(m, Key::F3) { if self.finder.open { self.hop(d) } else { self.seek() } }
        }
        if !self.finder.open { return }
        if self.finder.swapped && self.finder.focused(ctx) {
            if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || hit(Modifiers::COMMAND, Key::Y) { self.redo() }
            if hit(Modifiers::COMMAND, Key::Z) { self.undo() }
        }
        if self.canvas.typing.is_none() && hit(Modifiers::NONE, Key::Escape) { self.found() }
    }

    /// Busca de a poco, de la hoja que se ve para afuera.
    pub(super) fn look(&mut self, ctx: &egui::Context) {
        let Editor { finder: f, canvas, doc, snap, mood, .. } = self;
        canvas.found.on = f.open;
        if !f.open { return }
        let (now, top, n) = (ctx.input(|i| i.time), f.cover(), doc.pages.len());
        let q = Query::new(&f.text, f.exact);
        if q != f.query {
            (f.query, f.at, f.then, f.none, f.eager, f.bare) = (q, None, None, None, true, false);
            f.done.clear();
            if f.query.is_none() { canvas.unmark(); f.count = 0 } else { canvas.nowhere() }
        }
        // Lo que cambió en el documento se vuelve a mirar.
        if f.snap.as_ref().is_none_or(|s| !Arc::ptr_eq(s, snap)) {
            if let Some(old) = f.snap.replace(snap.clone()) {
                let was: HashMap<u64, &Page> = old.pages.iter().map(|p| (p.id, p)).collect();
                let same: HashSet<u64> = if old.native != doc.native { HashSet::new() } else { doc.pages.iter().filter(|p| was.get(&p.id) == Some(p)).map(|p| p.id).collect() };
                f.done.retain(|id, _| same.contains(id));
            }
        }
        let Some(q) = &f.query else { return };

        let mut left: Vec<usize> = (0..n).filter(|i| !f.done.contains_key(&doc.pages[*i].id)).collect();
        let here = canvas.current;
        left.sort_by_key(|i| i.abs_diff(here));
        let (t0, mut late, mut waits) = (Instant::now(), false, false);
        for i in left {
            let p = &doc.pages[i];
            if !canvas.is_read(p) { waits = true; continue }
            if t0.elapsed() > SLICE { late = true; break }
            f.done.insert(p.id, canvas.search(doc, p, q));
        }
        if late { ctx.request_repaint() }

        let count = |i: usize| f.done.get(&doc.pages[i].id).map_or(0, Vec::len);
        let place = |id: u64| doc.pages.iter().position(|p| p.id == id);
        // Si lo que estaba marcado ya no está, no queda ninguno elegido.
        if f.then.is_none() && f.at.is_some_and(|(id, k)| f.done.get(&id).is_none_or(|h| k >= h.len())) {
            f.at = None;
            canvas.nowhere();
        }
        let mut to = None;
        if let Some((i, (id, k, new))) = f.then.as_ref().and_then(|t| Some((place(t.0).filter(|i| f.done.contains_key(&doc.pages[*i].id))?, t))) {
            // Sigue el que venía después de lo cambiado, aunque lo nuevo también tenga lo que se busca.
            let inside = |h: &Hit| new.iter().any(|x| x.spot == h.parts[0].spot && h.parts[0].from < x.to);
            to = f.done[id].iter().enumerate().skip(*k).find(|(_, h)| !inside(h)).map(|(j, _)| (i, j)).or_else(|| after(n, i, count));
            if to.is_none() { f.at = None; canvas.nowhere() }
            f.then = None;
        } else if f.eager && n > 0 {
            // El primero que se ve o el que venga después. Si falta mirar alguna hoja del medio, se espera.
            let s = canvas.top_page(doc, top);
            for d in 0..=n {
                let i = (s + d) % n;
                let Some(h) = f.done.get(&doc.pages[i].id) else { break };
                to = (0..h.len()).find(|k| d > 0 || canvas.ahead(doc, i, *k, top)).map(|k| (i, k));
                if to.is_some() || d == n { f.eager = false; break }
            }
        }
        if let Some((i, k)) = to {
            f.at = Some((doc.pages[i].id, k));
            canvas.go(doc, i, k, top);
        }
        // Recién cuando se dejó de escribir: a mitad de una palabra es normal que no aparezca.
        let total: usize = f.done.values().map(Vec::len).sum();
        if total > 0 || !(late || waits) { f.count = total }
        if total > 0 { (f.none, f.bare) = (None, false) } else if !(late || waits) && f.none.is_none() {
            let wait = 0.45 - (now - f.typed);
            if wait > 0.0 { ctx.request_repaint_after(Duration::from_secs_f64(wait + 0.02)) } else {
                f.none = Some(now);
                f.bare = !doc.pages.iter().any(|p| canvas.has_text(p));
                if !f.swapped { *mood = Some(Act::Nope) }
            }
        }
    }

    /// Pasa al siguiente o al anterior.
    fn hop(&mut self, d: i32) {
        let Editor { finder: f, canvas, doc, .. } = self;
        let count = |i: usize| f.done.get(&doc.pages[i].id).map_or(0, Vec::len);
        let Some((i, k)) = f.at.and_then(|(id, k)| Some((doc.pages.iter().position(|p| p.id == id)?, k))) else { f.eager = true; return };
        let to = match d {
            1 if k + 1 < count(i) => Some((i, k + 1)),
            1 => after(doc.pages.len(), i, count),
            _ if k > 0 => Some((i, k - 1)),
            _ => before(doc.pages.len(), i, count),
        };
        if let Some((i, k)) = to {
            f.at = Some((doc.pages[i].id, k));
            canvas.go(doc, i, k, f.cover());
        }
    }

    fn change_name(&self) -> Label {
        let f = &self.finder;
        let cut = |t: &str| short(t).unwrap_or_default();
        Label { glyph: ic::SWAP, text: if f.with.trim().is_empty() { format!("Quitar «{}»", cut(&f.text)) } else { format!("Reemplazar «{}» por «{}»", cut(&f.text), cut(&f.with)) } }
    }
    /// Pone las hojas cambiadas y cierra el paso en el historial.
    fn swap_in(&mut self, list: Vec<(usize, Swap)>) -> Vec<(usize, Vec<Part>)> {
        if self.dirty { self.commit() }
        self.canvas.clear();
        let new: Vec<_> = list.into_iter().map(|(i, s)| (i, s.put(&mut self.doc, i))).collect();
        self.touch();
        for (i, parts) in &new { self.canvas.flash(&self.doc, *i, parts) }
        self.commit_as(Some(self.change_name()));
        self.finder.swapped = true;
        self.mood = Some(Act::Nod);
        new
    }
    /// Lo encontrado corresponde al documento como está ahora.
    fn fresh(&self) -> bool {
        !self.finder.busy && !self.dirty && self.finder.snap.as_ref().is_some_and(|s| Arc::ptr_eq(s, &self.snap))
    }
    fn stuck(&mut self) {
        self.ask(|app, _| app.warn("Eso no se puede cambiar: tiene candado o es parte de una foto".into()));
        self.mood = Some(Act::Nope);
    }
    /// Cambia el actual y pasa al que sigue.
    fn swap_one(&mut self) {
        if !self.fresh() { return }
        let f = &self.finder;
        let Some((id, k)) = f.at else { return self.hop(1) };
        let Some(i) = self.doc.pages.iter().position(|p| p.id == id) else { return };
        let Some(hit) = f.done.get(&id).and_then(|h| h.get(k)) else { return };
        if hit.fixed { self.hop(1); return self.stuck() }
        match lines::swap(&self.doc, i, &[hit], &f.with, f.exact) {
            Ok(s) => {
                let new = self.swap_in(vec![(i, s)]);
                self.finder.then = new.into_iter().next().map(|(_, parts)| (id, k, parts));
            }
            Err(e) => self.fail(e),
        }
    }
    /// Cambia todos de una vez. Las hojas se arman aparte: en un libro son muchas.
    fn swap_all(&mut self, app: &App) {
        if !self.fresh() { return }
        let f = &mut self.finder;
        let all: usize = f.done.values().map(Vec::len).sum();
        let work: Vec<(usize, Vec<Hit>)> = self.doc.pages.iter().enumerate()
            .map(|(i, p)| (i, f.done.get(&p.id).into_iter().flatten().filter(|h| !h.fixed).cloned().collect::<Vec<_>>())).filter(|w| !w.1.is_empty()).collect();
        let n: usize = work.iter().map(|w| w.1.len()).sum();
        if n == 0 { return if all > 0 { self.stuck() } }
        f.busy = true;
        let (doc, with, exact, uid) = (self.snap.clone(), f.with.clone(), f.exact, self.uid.clone());
        app.jobs.run(move || {
            use rayon::prelude::*;
            let make = || work.par_iter().map(|(i, h)| Ok((*i, lines::swap(&doc, *i, &h.iter().collect::<Vec<_>>(), &with, exact)?))).collect::<Res<Vec<_>>>();
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(make)).unwrap_or_else(|_| Err("Ese archivo tiene algo que no pude cambiar".into()));
            Box::new(move |app: &mut App, ctx: &egui::Context| {
                let Some(ed) = app.ed.as_mut().filter(|e| e.uid == uid) else { return };
                ed.finder.busy = false;
                match made {
                    Ok(_) if ed.dirty || !Arc::ptr_eq(&doc, &ed.snap) => app.warn("El documento cambió mientras tanto. Probá de nuevo.".into()),
                    Ok(list) => {
                        ed.swap_in(list);
                        (ed.finder.at, ed.finder.did) = (None, Some((n, ctx.input(|i| i.time), ed.snap.clone())));
                        ed.canvas.nowhere();
                        ed.mood = Some(Act::Swap);
                        match all - n {
                            0 => {}
                            1 => app.warn("Uno quedó igual: tiene candado o es parte de una foto".into()),
                            left => app.warn(format!("{left} quedaron igual: tienen candado o son parte de una foto")),
                        }
                    }
                    Err(e) => app.failed(e),
                }
            })
        });
    }

    pub(super) fn find_bar(&mut self, app: &mut App, ui: &mut Ui, l: &Lay) {
        let ctx = ui.ctx().clone();
        let id = Id::unique("buscar");
        let a = spring(&ctx, id.with("a"), self.finder.open as u8 as f32, 17.0, 0.18);
        if a < 0.01 { return }
        let more = spring(&ctx, id.with("b"), self.finder.swap as u8 as f32, 19.0, 0.12).max(0.0);
        let note = spring(&ctx, id.with("c"), self.finder.bare as u8 as f32, 19.0, 0.12).max(0.0);
        let (p, now) = (pal(), ctx.input(|i| i.time));
        let (w, h) = ((l.desk.width() - 16.0).min(480.0), ROW + MORE * more + NOTE * note);
        let side = l.desk.left() + 8.0 + w / 2.0;
        // Dice que no con todo el cuerpo.
        let no = self.finder.none.filter(|_| !self.finder.swapped && !theme::calm()).map_or(0.0, |t| { let t = (now - t) as f32; if t < 0.7 { ctx.request_repaint(); (t * 44.0).sin() * 8.0 * (-t * 7.0).exp() } else { 0.0 } });
        let x = l.view.center().x.clamp(side, (l.desk.right() - 8.0 - w / 2.0).max(side)) + no;
        let r = Rect::from_min_size(pos2(x - w / 2.0, l.desk.top() + GAP - (1.0 - a) * (h + 30.0)), vec2(w, h));
        self.finder.area = Some(r);
        ui.float(egui::UiBuilder::new().max_rect(r).id_salt("buscar"), |ui| {
            ui.interact(r, id.with("tapa"), Sense::click_and_drag());
            surface(ui, r, 16.0);
            ui.set_clip_rect(ui.clip_rect().intersect(r.expand(1.0)));
            let row = Rect::from_min_size(r.min, vec2(w, ROW)).shrink2(vec2(9.0, 0.0));
            // Con un panel abierto en una ventana angosta queda poco lugar: lo primero es ver qué se escribe.
            let tight = w < 340.0;
            let start = row.left() + if tight { 6.0 } else { 35.0 };
            if !tight { self.lens(ui, pos2(row.left() + 15.0, row.center().y)) }
            let end = ui.float(egui::UiBuilder::new().max_rect(row).id_salt("botones").layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                if widgets::icon_sized(ui, ic::X, "Cerrar (Escape)", false, 30.0).clicked() { self.found() }
                if self.canvas.mode != Mode::Read && widgets::icon_sized(ui, ic::SWAP, "Reemplazar", self.finder.swap, 30.0).clicked() {
                    self.finder.swap = !self.finder.swap;
                    self.finder.focus = Some(if self.finder.swap && self.finder.count > 0 { Field::With } else { Field::Text });
                }
                if !tight {
                    if widgets::icon_sized(ui, ic::TEXT_AA, "Que coincidan mayúsculas y tildes", self.finder.exact, 30.0).clicked() {
                        self.finder.exact = !self.finder.exact;
                        self.finder.focus = Some(Field::Text);
                    }
                    let line = ui.allocate_space(vec2(9.0, 24.0)).1;
                    ui.painter().vline(line.center().x, line.y_range(), Stroke::new(1.0, p.line));
                }
                ui.add_enabled_ui(self.finder.count > 0, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if widgets::icon_sized(ui, ic::CARET_DOWN, "Siguiente (Enter)", false, 28.0).clicked() { self.hop(1) }
                    if widgets::icon_sized(ui, ic::CARET_UP, "Anterior (Mayús+Enter)", false, 28.0).clicked() { self.hop(-1) }
                });
                self.tally(ui);
                ui.min_rect().left()
            });
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let to = Rect::from_min_max(pos2(start, row.top()), pos2(end - 4.0, row.bottom()));
            if self.write(ui, to, Field::Text) && enter { self.hop(if ui.input(|i| i.modifiers.shift) { -1 } else { 1 }) }
            if note > 0.03 {
                let c = pos2(r.center().x, r.bottom() - NOTE * note.min(1.0) / 2.0 - 4.0);
                ui.painter().text(c, Align2::CENTER_CENTER, if tight { "Las hojas son fotos, sin texto." } else { "Las hojas son fotos: no tienen texto para buscar." }, theme::body(13.0), p.muted.gamma_multiply(note.min(1.0)));
            }
            if more < 0.03 { return }
            let low = Rect::from_min_size(pos2(row.left(), r.top() + ROW - 2.0), vec2(row.width(), MORE - 4.0));
            ui.multiply_opacity(more.min(1.0));
            if !tight { ui.painter().text(pos2(low.left() + 15.0, low.center().y), Align2::CENTER_CENTER, ic::ARROW_BEND_DOWN_RIGHT, theme::body(17.0), p.muted); }
            let on = self.finder.count > 0 && !self.finder.busy;
            let slim = w < 400.0;
            let wide = |t: &str| ui.painter().layout_no_wrap(t.into(), theme::strong(14.0), p.ink).size().x + 28.0;
            let (all, one) = (wide("Todas"), if slim { 34.0 } else { wide("Reemplazar") });
            let edge = low.right() - all - one - 6.0;
            if self.write(ui, Rect::from_min_max(pos2(start, low.top()), pos2(edge - 8.0, low.bottom())), Field::With) && enter && on { self.swap_one() }
            let keys = Rect::from_min_max(pos2(edge, low.top()), low.max);
            ui.float(egui::UiBuilder::new().max_rect(keys).id_salt("cambiar").layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| ui.add_enabled_ui(on, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if (if slim { widgets::icon(ui, ic::CHECK, "Reemplazar (Enter)", false) } else { widgets::button(ui, "", "Reemplazar", Look::Soft).on_hover_text("Cambia este y pasa al que sigue (Enter)") }).clicked() { self.swap_one() }
                if widgets::button(ui, "", "Todas", Look::Primary).on_hover_text("Cambia todos de una vez").clicked() { self.swap_all(app) }
            }));
        });
    }
    /// La lupa. Mientras se leen las hojas, el borde se va completando.
    fn lens(&self, ui: &Ui, c: Pos2) {
        let (ctx, p, f) = (ui.ctx(), pal(), &self.finder);
        let read = self.doc.pages.iter().filter(|p| self.canvas.is_read(p)).count() as f32 / self.doc.pages.len().max(1) as f32;
        let on = spring(ctx, Id::unique("buscar-lupa"), f.focused(ctx) as u8 as f32, 20.0, 0.0);
        ui.painter().text(c, Align2::CENTER_CENTER, ic::MAGNIFYING_GLASS, theme::body(19.0), mix(p.muted, p.blue, on));
        let a = spring(ctx, Id::unique("buscar-aro"), (read < 1.0 || f.busy) as u8 as f32, 12.0, 0.0);
        if a < 0.02 { return }
        ctx.request_repaint();
        let from = if f.busy { ui.input(|i| i.time) as f32 * 5.0 } else { -TAU / 4.0 };
        let long = if f.busy { 0.3 } else { read } * TAU;
        let arc = (0..=40).map(|i| c + turn(vec2(14.0, 0.0), from + long * i as f32 / 40.0)).collect();
        ui.painter().add(egui::Shape::line(arc, Stroke::new(2.2, p.blue.gamma_multiply(a))));
    }
    /// Cuántos hay y en cuál se está.
    fn tally(&mut self, ui: &mut Ui) {
        let (p, f) = (pal(), &self.finder);
        // En qué número se está, contando desde la primera hoja.
        let at = f.at.map(|(id, k)| self.doc.pages.iter().take_while(|p| p.id != id).filter_map(|p| f.done.get(&p.id)).map(Vec::len).sum::<usize>() + k + 1);
        let now = ui.input(|i| i.time);
        // Cuántos cambió se lee un rato; después, los que quedan.
        let did = f.did.as_ref().filter(|(_, t, s)| Arc::ptr_eq(s, &self.snap) && (now - t < 2.8 || f.none.is_some())).map(|d| (d.0, d.1));
        if let Some((_, t)) = did && now - t < 2.8 { ui.ctx().request_repaint_after(Duration::from_secs_f64((2.82 - now + t).max(0.02))) }
        let (text, tip, c) = match (&f.query, f.none) {
            (None, _) => (String::new(), "", p.muted),
            _ if let Some((n, _)) = did => (if n == 1 { "1 cambio".into() } else { format!("{n} cambios") }, "", p.green),
            (_, Some(_)) if f.swapped => ("Listo".into(), "No queda ninguno", p.green),
            (_, Some(_)) if f.bare => ("Sin texto".into(), "", p.red),
            (_, Some(_)) => ("Nada".into(), "No está en ninguna hoja", p.red),
            _ if f.count == 0 => ("…".into(), "", p.muted),
            _ => (at.map_or_else(|| f.count.to_string(), |k| format!("{k} de {}", f.count.max(k))), "", p.muted),
        };
        let want = if text.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(text.clone(), theme::strong(13.0), c).size().x + 12.0 };
        let w = spring(ui.ctx(), Id::unique("buscar-ancho"), want, 22.0, 0.0).max(want * 0.2);
        let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
        if !text.is_empty() { widgets::rolling(ui, Id::unique("buscar-n"), r.center(), &text, theme::strong(13.0), c) }
        if !tip.is_empty() { resp.on_hover_text(tip); }
    }
    /// Un campo de la barra. Devuelve si tiene el teclado.
    fn write(&mut self, ui: &mut Ui, r: Rect, which: Field) -> bool {
        let (p, f) = (pal(), &mut self.finder);
        let (text, hint) = match which { Field::Text => (&mut f.text, "Buscar en el documento"), Field::With => (&mut f.with, "Reemplazar por") };
        let bad = which == Field::Text && f.none.is_some() && !f.swapped;
        let hint = egui::RichText::new(hint).font(theme::body(15.0)).color(p.muted);
        let e = ui.put(r.shrink2(vec2(0.0, 7.0)), egui::TextEdit::singleline(text).id(which.id()).font(theme::strong(15.0)).text_color(if bad { p.red } else { p.ink }).hint_text(hint).return_key(None)
            .frame(egui::Frame::NONE).margin(egui::Margin::ZERO).desired_width(r.width()).align(Align2::LEFT_CENTER));
        if e.changed() { (f.typed, f.swapped) = (ui.input(|i| i.time), false); ui.ctx().request_repaint() }
        if f.focus == Some(which) {
            f.focus = None;
            e.request_focus();
            let mut s = egui::TextEdit::load_state(ui.ctx(), which.id()).unwrap_or_default();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
            s.store(ui.ctx(), which.id());
        }
        let on = spring(ui.ctx(), which.id().with("raya"), e.has_focus() as u8 as f32, 20.0, 0.0);
        let y = r.bottom() - 8.0;
        ui.painter().hline(r.x_range(), y, Stroke::new(1.0, p.line));
        ui.painter().hline(egui::Rangef::new(r.left(), egui::lerp(r.left()..=r.right(), on)), y, Stroke::new(2.0, if bad { p.red } else { p.blue }));
        e.has_focus()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn goes_around() {
        let n = [0, 2, 0, 3];
        let count = |i: usize| n[i];
        assert_eq!((after(4, 1, count), after(4, 3, count)), (Some((3, 0)), Some((1, 0))));
        assert_eq!((before(4, 1, count), before(4, 3, count)), (Some((3, 2)), Some((1, 1))));
        // Con uno solo, vuelve al mismo.
        assert_eq!((after(1, 0, |_| 1), before(1, 0, |_| 1), after(3, 0, |_| 0)), (Some((0, 0)), Some((0, 0)), None));
    }
}
