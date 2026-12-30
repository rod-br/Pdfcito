//! Editor: documento, historial, barra de herramientas y panel de propiedades.
use super::canvas::{Canvas, Mode, Sel, Tool, Typing};
use super::dialogs::Dialog;
use super::jobs::Renderer;
use super::theme::{self, mix, pal};
use super::widgets::{self, Float, Look, appear, spring};
use crate::app::{App, Intent, Screen};
use crate::core::content::ObjKind;
use crate::core::export;
use crate::core::fonts as docfonts;
use crate::core::model::*;
use crate::core::store;
use eframe::egui::{self, Align2, Id, Key, Modifiers, Rect, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as ic;
use std::path::PathBuf;
use std::sync::Arc;

type State = (Vec<Page>, Meta, String);

pub struct Editor {
    pub doc: Doc,
    pub canvas: Canvas,
    pub recent: String,
    pub path: Option<PathBuf>,
    render: Renderer,
    snap: Arc<Doc>,
    base: State,
    undo: Vec<State>,
    redo: Vec<State>,
    dirty: bool,
    unsaved: Option<std::time::Instant>,
    copied: Option<Element>,
    /// Entrada de recientes que esta reemplaza.
    pub replaces: Option<String>,
    font_filter: String,
}

fn fresh_id() -> String {
    format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()))
}
/// Un archivo abierto y sin tocar ocupa siempre el mismo lugar en recientes, por más veces que se abra.
pub fn opened_id(files: &[PathBuf]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    files.hash(&mut h);
    format!("o-{:x}", h.finish())
}

impl Editor {
    pub fn new(ctx: &egui::Context, doc: Doc, recent: Option<String>) -> Self {
        let recent = recent.unwrap_or_else(fresh_id);
        Self {
            snap: Arc::new(doc.clone()), base: (doc.pages.clone(), doc.meta.clone(), doc.name.clone()), doc, canvas: Canvas::default(), recent, path: None,
            render: Renderer::new(ctx), undo: vec![], redo: vec![], dirty: false, unsaved: None, copied: None, replaces: None, font_filter: String::new(),
        }
    }
    fn state(&self) -> State {
        (self.doc.pages.clone(), self.doc.meta.clone(), self.doc.name.clone())
    }
    /// El estado actual pasa a ser el punto de partida: no se puede deshacer más atrás.
    pub fn begin(&mut self) {
        self.base = self.state();
        self.snap = Arc::new(self.doc.clone());
        self.unsaved = Some(std::time::Instant::now());
    }
    /// Avisa que el documento cambió. El paso de historial se cierra cuando se suelta el mouse.
    pub fn touch(&mut self) {
        self.dirty = true;
        self.snap = Arc::new(self.doc.clone());
    }
    fn commit(&mut self) {
        self.dirty = false;
        let now = self.state();
        if now != self.base {
            self.undo.push(std::mem::replace(&mut self.base, now));
            if self.undo.len() > 200 { self.undo.remove(0); }
            self.redo.clear();
            if let Some(rest) = self.recent.strip_prefix("o-") {
                // Primera edición: deja de ser «el archivo abierto» y pasa a ser un trabajo propio.
                self.replaces = Some(format!("o-{rest}"));
                self.recent = fresh_id();
            }
            self.unsaved = Some(std::time::Instant::now());
        }
    }
    fn restore(&mut self, s: State) {
        (self.doc.pages, self.doc.meta, self.doc.name) = s.clone();
        self.base = s;
        self.canvas.typing = None;
        self.canvas.crop = None;
        self.dirty = false;
        self.snap = Arc::new(self.doc.clone());
        self.unsaved = Some(std::time::Instant::now());
    }
    pub fn undo(&mut self) {
        if self.dirty { self.commit() }
        if let Some(s) = self.undo.pop() {
            self.redo.push(self.state());
            self.restore(s);
        }
    }
    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(self.state());
            self.restore(s);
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

    pub fn stamp_image(&mut self, a: Asset) {
        let k = (220.0 / a.w.max(a.h) as f32).min(1.0);
        let size = vec2(a.w as f32 * k, a.h as f32 * k);
        let id = self.doc.add_asset(a);
        self.snap = Arc::new(self.doc.clone());
        self.stamp(Kind::Image { asset: id }, size);
    }
    pub fn stamp(&mut self, kind: Kind, size: egui::Vec2) {
        self.canvas.set_mode(Mode::Edit, &self.doc);
        self.canvas.stamp = Some((kind, size));
        self.canvas.tool = Tool::Stamp;
        self.canvas.sel = None;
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
    fn delete_selection(&mut self) {
        let Some((pid, s)) = self.canvas.sel.take() else { return };
        let Some(p) = self.doc.pages.iter_mut().find(|p| p.id == pid) else { return };
        match s {
            Sel::El(id) => p.elements.retain(|e| e.id != id),
            Sel::Obj(o) => p.edit_mut(o).delete = true,
        }
        self.touch();
    }
    fn paste(&mut self, mut e: Element, shift: f32) {
        let i = self.canvas.current;
        e.id = self.doc.id();
        e.rect[0] += shift;
        e.rect[1] += shift;
        self.canvas.sel = Some((self.doc.pages[i].id, Sel::El(e.id)));
        self.doc.pages[i].elements.push(e);
        self.touch();
    }
    fn selected(&mut self) -> Option<&mut Element> {
        let Some((pid, Sel::El(id))) = self.canvas.sel else { return None };
        self.doc.pages.iter_mut().find(|p| p.id == pid)?.elements.iter_mut().find(|e| e.id == id)
    }
    fn apply_crop(&mut self) {
        let Some((pid, r)) = self.canvas.crop.take() else { return };
        if let Some(i) = self.doc.pages.iter().position(|p| p.id == pid) {
            // Una hoja que es foto pasa a hoja común con la foto encima: así se recorta sin deformar.
            if let PageKind::Image { asset, fit, margin } = self.doc.pages[i].kind {
                if let Some(a) = self.doc.assets.get(&asset).cloned() {
                    let rect = export::image_rect(&a, fit, margin, self.doc.pages[i].size);
                    let id = self.doc.id();
                    self.doc.pages[i].kind = PageKind::Blank;
                    self.doc.pages[i].elements.insert(0, Element::new(id, rect, Kind::Image { asset }));
                }
            }
            self.doc.pages[i].crop(r);
        }
        self.canvas.tool = Tool::Select;
        self.canvas.fit();
        self.touch();
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let writing = ctx.egui_wants_keyboard_input() || self.canvas.typing.is_some();
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let cmd = Modifiers::COMMAND;
        if writing { return }
        if hit(cmd | Modifiers::SHIFT, Key::Z) || hit(cmd, Key::Y) { self.redo() }
        if hit(cmd, Key::Z) { self.undo() }
        if hit(Modifiers::NONE, Key::Escape) {
            self.canvas.tool = Tool::Select;
            self.canvas.stamp = None;
            self.canvas.crop = None;
            self.canvas.sel = None;
            self.canvas.picked.clear();
        }
        if hit(Modifiers::NONE, Key::Enter) && self.canvas.crop.is_some() { self.apply_crop() }
        let organize = self.canvas.mode == Mode::Organize;
        if hit(Modifiers::NONE, Key::Delete) || hit(Modifiers::NONE, Key::Backspace) {
            if organize && !self.canvas.picked.is_empty() { self.delete_pages(); } else { self.delete_selection() }
        }
        if hit(cmd, Key::D) {
            if organize { self.duplicate_pages() } else if let Some(e) = self.selected().cloned() { self.paste(e, 14.0) }
        }
        if organize && hit(cmd, Key::A) { self.canvas.picked = self.doc.pages.iter().map(|p| p.id).collect() }
        if hit(cmd, Key::Num0) { self.canvas.fit() }
        if hit(cmd, Key::Plus) || hit(cmd, Key::Equals) { self.canvas.zoom_by(1.2, None) }
        if hit(cmd, Key::Minus) { self.canvas.zoom_by(1.0 / 1.2, None) }
        let (copy, paste) = ctx.input(|i| (i.events.iter().any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut)), i.events.iter().find_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None })));
        if copy { if let Some(e) = self.selected().cloned() { self.copied = Some(e); ctx.copy_text(String::new()) } }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Cut))) { self.delete_selection() }
        if let Some(t) = paste {
            if !t.trim().is_empty() && !organize {
                let style = self.canvas.style.text.clone();
                let i = self.canvas.current;
                let w = self.doc.pages[i].size.0 * 0.6;
                let h = export::text_height(&style, &t, w);
                self.paste(Element::new(0, [self.doc.pages[i].size.0 * 0.2, 90.0, w, h], Kind::Text { text: t, style }), 0.0);
            } else if let Some(e) = self.copied.clone() { self.paste(e, 14.0) }
        }
        for (k, d) in [(Key::PageDown, 1i32), (Key::PageUp, -1)] {
            if hit(Modifiers::NONE, k) {
                let i = (self.canvas.current as i32 + d).clamp(0, self.doc.pages.len() as i32 - 1) as usize;
                self.canvas.focus(&self.doc, i);
            }
        }
        let big = ctx.input(|i| i.modifiers.shift);
        for (k, d) in [(Key::ArrowLeft, (-1.0, 0.0)), (Key::ArrowRight, (1.0, 0.0)), (Key::ArrowUp, (0.0, -1.0)), (Key::ArrowDown, (0.0, 1.0))] {
            if self.canvas.sel.is_some() && (hit(Modifiers::NONE, k) || hit(Modifiers::SHIFT, k)) {
                let n = if big { 10.0 } else { 1.0 };
                self.nudge(d.0 * n, d.1 * n);
            }
        }
        if !organize && ctx.input(|i| i.modifiers.is_none()) {
            for (k, t) in [
                (Key::V, Tool::Select), (Key::H, Tool::Hand), (Key::T, Tool::Text), (Key::P, Tool::Pen), (Key::M, Tool::Marker), (Key::R, Tool::Shape(ShapeKind::Rect)),
                (Key::O, Tool::Shape(ShapeKind::Ellipse)), (Key::L, Tool::Shape(ShapeKind::Line)), (Key::A, Tool::Shape(ShapeKind::Arrow)), (Key::K, Tool::Crop), (Key::X, Tool::Redact),
            ] {
                if hit(Modifiers::NONE, k) { self.canvas.tool = t; self.canvas.sel = None }
            }
        }
    }
    fn nudge(&mut self, dx: f32, dy: f32) {
        if let Some(e) = self.selected() {
            e.rect[0] += dx;
            e.rect[1] += dy;
        } else if let Some((pid, Sel::Obj(o))) = self.canvas.sel {
            if let Some(p) = self.doc.pages.iter_mut().find(|p| p.id == pid) {
                let s = p.xf.s;
                let e = p.edit_mut(o);
                e.d = (e.d.0 + dx / s, e.d.1 + dy / s);
            }
        }
        self.touch();
    }

    pub fn show(app: &mut App, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let Some(mut ed) = app.ed.take() else { return };
        ed.canvas.receive(&ctx, &ed.render);
        if app.dialog.is_none() { ed.keys(&ctx) }
        let full = ui.max_rect();
        let top = Rect::from_min_size(full.min, vec2(full.width(), 58.0));
        let side = Rect::from_min_max(pos2(full.right() - 288.0, top.bottom()), full.max);
        let desk = Rect::from_min_max(pos2(full.left(), top.bottom()), pos2(side.left(), full.bottom()));

        let snap = ed.snap.clone();
        let changed = ui.float(egui::UiBuilder::new().max_rect(desk), |ui| {
            let Editor { canvas, doc, render, .. } = &mut ed;
            canvas.show(ui, doc, &snap, render, &mut app.fonts)
        });
        if changed { ed.touch() }
        ui.float(egui::UiBuilder::new().max_rect(top), |ui| ed.top_bar(app, ui));
        let mut keep = ed;
        {
            let ed = &mut keep;
            if ed.canvas.mode == Mode::Edit { ed.dock(app, ui, desk) } else { ed.organize_bar(app, ui, desk) }
            ed.nav(ui, desk);
            ui.float(egui::UiBuilder::new().max_rect(side), |ui| ed.side(app, ui));
            let down = ctx.input(|i| i.pointer.any_down());
            if ed.dirty && !down && !ed.canvas.busy() && !ctx.egui_wants_keyboard_input() { ed.commit() }
        }
        // El panel pudo abrir otro documento.
        if app.ed.is_none() && app.screen == Screen::Editor { app.ed = Some(keep) } else if app.ed.is_none() { app.ed = Some(keep) }
        ctx.request_repaint_after_secs(0.8);
    }

    fn top_bar(&mut self, app: &mut App, ui: &mut Ui) {
        let p = pal();
        let r = ui.max_rect();
        ui.painter().rect_filled(r, 0, p.surface);
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, p.line));
        ui.float(egui::UiBuilder::new().max_rect(r.shrink2(vec2(14.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            let name = egui::TextEdit::singleline(&mut self.doc.name).font(theme::display(17.0)).frame(egui::Frame::NONE).desired_width(250.0).min_size(vec2(0.0, 34.0)).align(Align2::LEFT_CENTER).clip_text(true);
            let resp = ui.add(name).on_hover_text("Cambiar el nombre");
            if resp.changed() { self.dirty = true }
            if resp.hovered() || resp.has_focus() {
                ui.painter().hline(resp.rect.x_range(), resp.rect.bottom() + 3.0, Stroke::new(1.5, if resp.has_focus() { p.blue } else { p.line }));
            }
            ui.add_space(6.0);
            ui.add_enabled_ui(!self.undo.is_empty() || self.dirty, |ui| if widgets::icon(ui, ic::ARROW_U_UP_LEFT, "Deshacer (Ctrl+Z)", false).clicked() { self.undo() });
            ui.add_enabled_ui(!self.redo.is_empty(), |ui| if widgets::icon(ui, ic::ARROW_U_UP_RIGHT, "Rehacer (Ctrl+Y)", false).clicked() { self.redo() });
        });
        let seg = Rect::from_center_size(r.center(), vec2(214.0, 34.0));
        ui.float(egui::UiBuilder::new().max_rect(seg), |ui| {
            let mut m = self.canvas.mode;
            if widgets::segmented(ui, "modo", &mut m, &[(Mode::Edit, "Editar"), (Mode::Organize, "Organizar")]) { self.canvas.set_mode(m, &self.doc) }
        });
        ui.float(egui::UiBuilder::new().max_rect(r.shrink2(vec2(14.0, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            if widgets::button(ui, ic::EXPORT, "Exportar", Look::Primary).on_hover_text("Ctrl+E").clicked() { app.dialog = Some(Dialog::Export(Default::default())) }
            if widgets::button(ui, ic::SIGNATURE, "Firmar", Look::Soft).clicked() { app.dialog = Some(Dialog::Sign(Default::default())) }
            if widgets::icon(ui, ic::FLOPPY_DISK, "Guardar proyecto (Ctrl+S)", false).clicked() {
                // El guardado mira el editor de la aplicación, que ahora está prestado.
                let ctx = ui.ctx().clone();
                let doc = self.doc.clone();
                match self.path.clone() {
                    Some(p) => app.jobs.run(move || {
                        let r = store::pack(&doc).and_then(|b| store::write_safe(&p, &b));
                        Box::new(move |app: &mut App, _: &egui::Context| match r { Ok(()) => app.say("Proyecto guardado"), Err(e) => app.failed(e) })
                    }),
                    None => app.jobs.run(|| Box::new(|app: &mut App, _: &egui::Context| app.save_project(false))),
                }
                ctx.request_repaint();
            }
        });
    }

    /// Barra flotante de herramientas.
    fn dock(&mut self, app: &mut App, ui: &mut Ui, desk: Rect) {
        let p = pal();
        let a = appear(ui.ctx(), Id::unique(("dock", &self.recent)), 0.1, 0.5);
        let items: [Option<(Tool, &str, &str)>; 14] = [
            Some((Tool::Select, ic::CURSOR, "Elegir y editar (V)")),
            Some((Tool::Hand, ic::HAND, "Mover la vista (H o espacio)")),
            None,
            Some((Tool::Text, ic::TEXT_T, "Texto (T)")),
            Some((Tool::Pen, ic::PEN_NIB, "Lápiz (P)")),
            Some((Tool::Marker, ic::HIGHLIGHTER, "Resaltador (M)")),
            Some((Tool::Shape(ShapeKind::Rect), ic::RECTANGLE, "Rectángulo (R)")),
            Some((Tool::Shape(ShapeKind::Ellipse), ic::CIRCLE, "Elipse (O)")),
            Some((Tool::Shape(ShapeKind::Arrow), ic::ARROW_UP_RIGHT, "Flecha (A)")),
            Some((Tool::Shape(ShapeKind::Line), ic::LINE_SEGMENT, "Línea (L)")),
            Some((Tool::Shape(ShapeKind::Check), ic::CHECK, "Tilde para formularios")),
            Some((Tool::Shape(ShapeKind::Cross), ic::X, "Cruz para formularios")),
            None,
            Some((Tool::Redact, ic::EYE_SLASH, "Censurar: borra de verdad (X)")),
        ];
        // Con poca altura entran igual: los botones se achican.
        let n = 15.0;
        let cell = ((desk.height() - 90.0) / n).clamp(24.0, 38.0);
        let h = 14.0 * (cell + 2.0) - 2.0 + 2.0 * 9.0 + 14.0;
        let r = Rect::from_min_size(pos2(desk.left() + 14.0 - (1.0 - a) * 60.0, desk.center().y - h / 2.0), vec2(cell + 14.0, h));
        ui.interact(r, Id::unique("dock-tapa"), egui::Sense::click_and_drag());
        ui.painter().add(theme::shadow(24, 8, 0.14).as_shape(r, 16));
        ui.painter().rect_filled(r, 16, p.surface);
        ui.painter().rect_stroke(r, 16, Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
        ui.float(egui::UiBuilder::new().max_rect(r.shrink(7.0)), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, it) in items.iter().enumerate() {
                match it {
                    None => { let (l, _) = ui.allocate_exact_size(vec2(cell, 7.0), egui::Sense::hover()); ui.painter().hline(l.x_range().shrink(6.0), l.center().y, Stroke::new(1.0, p.line)); }
                    Some((t, g, tip)) => if widgets::icon_sized(ui, g, tip, self.canvas.tool == *t, cell).clicked() {
                        self.canvas.tool = *t;
                        self.canvas.crop = None;
                        if *t != Tool::Select { self.canvas.sel = None }
                    },
                }
                if i == 11 {
                    if widgets::icon_sized(ui, ic::IMAGE, "Poner una imagen", self.canvas.tool == Tool::Stamp, cell).clicked() { app.pick(Intent::Stamp) }
                }
            }
            if widgets::icon_sized(ui, ic::CROP, "Recortar la hoja (K)", self.canvas.tool == Tool::Crop, cell).clicked() { self.canvas.tool = Tool::Crop; self.canvas.sel = None }
        });
        if self.canvas.crop.is_some() {
            let b = Rect::from_center_size(pos2(desk.center().x, desk.top() + 38.0), vec2(270.0, 52.0));
            pill(ui, b, |ui| {
                if widgets::button(ui, ic::CHECK, "Recortar", Look::Primary).clicked() { self.apply_crop() }
                if widgets::button(ui, "", "Cancelar", Look::Ghost).clicked() { self.canvas.crop = None; self.canvas.tool = Tool::Select }
            });
        }
    }

    fn organize_bar(&mut self, app: &mut App, ui: &mut Ui, desk: Rect) {
        let n = self.canvas.picked.len();
        let up = spring(ui.ctx(), Id::unique("barra-org"), (n > 0) as u8 as f32, 18.0, 0.3);
        if up < 0.02 { return }
        let b = Rect::from_center_size(pos2(desk.center().x, desk.bottom() - 78.0 + (1.0 - up) * 90.0), vec2(470.0, 52.0));
        ui.set_opacity(up.clamp(0.0, 1.0));
        pill(ui, b, |ui| {
            ui.label(egui::RichText::new(if n == 1 { "1 hoja".into() } else { format!("{n} hojas") }).font(theme::strong(14.0)));
            if widgets::icon(ui, ic::ARROW_COUNTER_CLOCKWISE, "Girar a la izquierda", false).clicked() { self.turn_pages(-1) }
            if widgets::icon(ui, ic::ARROW_CLOCKWISE, "Girar a la derecha", false).clicked() { self.turn_pages(1) }
            if widgets::icon(ui, ic::COPY, "Duplicar (Ctrl+D)", false).clicked() { self.duplicate_pages() }
            if widgets::button(ui, ic::SCISSORS, "Extraer a un PDF", Look::Ghost).clicked() {
                let t = self.target_pages();
                let list = ranges(&t);
                app.dialog = Some(Dialog::Export(super::dialogs::ExportState::of(list)));
            }
            ui.add_enabled_ui(n < self.doc.pages.len(), |ui| if widgets::button(ui, ic::TRASH, "Borrar", Look::Danger).clicked() { self.delete_pages(); });
        });
        ui.set_opacity(1.0);
    }

    /// Página actual y zoom.
    fn nav(&mut self, ui: &mut Ui, desk: Rect) {
        let p = pal();
        let n = self.doc.pages.len();
        let b = Rect::from_center_size(pos2(desk.center().x, desk.bottom() - 30.0), vec2(300.0, 40.0));
        pill(ui, b, |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let i = self.canvas.current;
            ui.add_enabled_ui(i > 0, |ui| if widgets::icon_sized(ui, ic::CARET_UP, "Página anterior", false, 28.0).clicked() { self.canvas.focus(&self.doc, i - 1) });
            let (r, _) = ui.allocate_exact_size(vec2(66.0, 28.0), egui::Sense::hover());
            ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{} de {n}", i + 1), theme::strong(13.5), p.ink);
            ui.add_enabled_ui(i + 1 < n, |ui| if widgets::icon_sized(ui, ic::CARET_DOWN, "Página siguiente", false, 28.0).clicked() { self.canvas.focus(&self.doc, i + 1) });
            ui.add_space(8.0);
            if widgets::icon_sized(ui, ic::MINUS, "Alejar", false, 28.0).clicked() { self.canvas.zoom_by(1.0 / 1.25, None) }
            let (r, z) = ui.allocate_exact_size(vec2(48.0, 28.0), egui::Sense::click());
            ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{:.0} %", self.canvas.zoom * 100.0), theme::strong(13.5), mix(p.ink, p.blue, z.hovered() as u8 as f32));
            if z.on_hover_text("Ajustar a la ventana (Ctrl+0)").clicked() { self.canvas.fit() }
            if widgets::icon_sized(ui, ic::PLUS, "Acercar", false, 28.0).clicked() { self.canvas.zoom_by(1.25, None) }
        });
    }

    fn side(&mut self, app: &mut App, ui: &mut Ui) {
        let p = pal();
        let r = ui.max_rect();
        ui.painter().rect_filled(r, 0, p.surface);
        ui.painter().vline(r.left(), r.y_range(), Stroke::new(1.0, p.line));
        ui.float(egui::UiBuilder::new().max_rect(r.shrink2(vec2(16.0, 0.0))), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.add_space(16.0);
                // Cada contexto entra con un fundido propio.
                let key = match (self.canvas.sel, self.canvas.tool) {
                    (Some((_, Sel::El(id))), _) => id,
                    (Some((_, Sel::Obj(i))), _) => 1_000_000 + i as u64,
                    (None, t) => { let mut h = std::hash::DefaultHasher::new(); std::hash::Hash::hash(&format!("{t:?}{:?}", self.canvas.mode), &mut h); std::hash::Hasher::finish(&h) }
                };
                let id = Id::unique("panel-de");
                let last = ui.data(|d| d.get_temp::<u64>(id));
                if last != Some(key) {
                    ui.data_mut(|d| { d.insert_temp(id, key); d.remove::<f64>(Id::unique("panel-t")) });
                }
                let a = appear(ui.ctx(), Id::unique("panel-t"), 0.0, 0.25);
                ui.set_opacity(a);
                ui.add_space((1.0 - a) * 10.0);
                match (self.canvas.mode, self.canvas.sel, self.canvas.tool) {
                    (Mode::Edit, Some((pid, Sel::El(eid))), _) => self.element_panel(app, ui, pid, eid),
                    (Mode::Edit, Some((pid, Sel::Obj(o))), _) => self.object_panel(ui, pid, o),
                    (Mode::Edit, None, t) if !matches!(t, Tool::Select | Tool::Hand | Tool::Stamp | Tool::Crop | Tool::Redact) => self.tool_panel(ui, t),
                    (Mode::Edit, None, t @ (Tool::Stamp | Tool::Crop | Tool::Redact)) => {
                        let (h, s) = match t {
                            Tool::Stamp => ("Elegí el lugar", "Hacé clic en la hoja para dejarlo ahí. Escape cancela."),
                            Tool::Crop => ("Recortar", "Arrastrá sobre la hoja lo que querés conservar. Se puede deshacer."),
                            _ => ("Censurar", "Tapá lo que no se tiene que ver. Al exportar, esa hoja se convierte en imagen: lo tapado no se puede recuperar, y el texto de la hoja deja de poder copiarse."),
                        };
                        widgets::title(ui, h);
                        widgets::muted(ui, s);
                    }
                    _ => self.page_panel(app, ui),
                }
                ui.add_space(24.0);
            });
        });
    }

    fn tool_panel(&mut self, ui: &mut Ui, t: Tool) {
        let s = &mut self.canvas.style;
        match t {
            Tool::Text => {
                widgets::title(ui, "Texto");
                widgets::muted(ui, "Hacé clic en la hoja y escribí.");
                ui.add_space(6.0);
                text_style(ui, &mut s.text, &mut self.font_filter);
            }
            Tool::Marker => {
                widgets::title(ui, "Resaltador");
                widgets::muted(ui, "Pasalo por encima del texto: se acomoda solo a los renglones.");
                widgets::colors(ui, "marcador", &mut s.marker);
            }
            _ => {
                widgets::title(ui, if t == Tool::Pen { "Lápiz" } else { "Forma" });
                widgets::muted(ui, "Color");
                widgets::colors(ui, "trazo", &mut s.color);
                widgets::slider(ui, "Grosor", &mut s.width, 0.5..=20.0, 2.5, |v| format!("{v:.1} pt"));
                if matches!(t, Tool::Shape(ShapeKind::Rect | ShapeKind::Ellipse)) { fill_row(ui, &mut s.fill); }
                if t != Tool::Pen { widgets::muted(ui, "Con Mayús sale derecha y proporcionada."); }
            }
        }
    }

    fn element_panel(&mut self, app: &mut App, ui: &mut Ui, pid: u64, eid: u64) {
        let Some(pi) = self.doc.pages.iter().position(|p| p.id == pid) else { return };
        let size = self.doc.pages[pi].size;
        let Some(e) = self.doc.pages[pi].elements.iter_mut().find(|e| e.id == eid) else { return };
        let mut ch = false;
        widgets::title(ui, e.label());
        match &mut e.kind {
            Kind::Object { .. } | Kind::Adjust { .. } => {}
            Kind::Text { text, style } => {
                ch |= ui.add(egui::TextEdit::multiline(text).desired_rows(3).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 8))).changed();
                ch |= text_style(ui, style, &mut self.font_filter);
                if ch { e.rect[3] = export::text_height(style, text, e.rect[2]) }
                self.canvas.style.text = style.clone();
            }
            Kind::Ink { color, width, .. } => {
                ch |= widgets::colors(ui, "tinta", color);
                ch |= widgets::slider(ui, "Grosor", width, 0.4..=20.0, 2.5, |v| format!("{v:.1} pt")).changed();
            }
            Kind::Highlight { color } => ch |= widgets::colors(ui, "resalte", color),
            Kind::Shape { stroke, width, fill, shape, .. } => {
                let closed = matches!(shape, ShapeKind::Rect | ShapeKind::Ellipse);
                let mut on = stroke.is_some();
                if closed && widgets::toggle(ui, &mut on, "Borde").changed() { *stroke = on.then_some([24, 26, 32]); ch = true }
                if let Some(c) = stroke {
                    ch |= widgets::colors(ui, "borde", c);
                    ch |= widgets::slider(ui, "Grosor", width, 0.5..=20.0, 2.5, |v| format!("{v:.1} pt")).changed();
                }
                if closed { ch |= fill_row(ui, fill) }
            }
            Kind::Image { .. } => { widgets::muted(ui, "Arrastrá las esquinas para agrandar. Con Mayús, sin mantener la proporción."); }
            Kind::Redact => { widgets::muted(ui, "Al exportar, esta hoja se convierte en imagen y lo tapado desaparece."); }
        }
        ui.add_space(4.0);
        if !matches!(e.kind, Kind::Redact) {
            let mut o = e.opacity * 100.0;
            if widgets::slider(ui, "Opacidad", &mut o, 5.0..=100.0, 100.0, |v| format!("{v:.0} %")).changed() { e.opacity = o / 100.0; ch = true }
        }
        let mut a = e.angle.rem_euclid(360.0);
        if a > 180.0 { a -= 360.0 }
        if widgets::slider(ui, "Giro", &mut a, -180.0..=180.0, 0.0, |v| format!("{:.0}°", v.round() + 0.0)).changed() { e.angle = a.round(); ch = true }
        ui.horizontal(|ui| {
            for (i, l) in ["X", "Y", "Ancho", "Alto"].iter().enumerate() {
                ui.vertical(|ui| {
                    ui.set_width(57.0);
                    widgets::muted(ui, *l);
                    ch |= ui.add(egui::DragValue::new(&mut e.rect[i]).speed(1.0).max_decimals(0).range(if i > 1 { 1.0..=5000.0 } else { -5000.0..=5000.0 })).changed();
                });
            }
        });
        let e2 = e.clone();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let p = &mut self.doc.pages[pi];
            let k = p.elements.iter().position(|x| x.id == eid).unwrap();
            if widgets::icon(ui, ic::ALIGN_CENTER_HORIZONTAL, "Centrar en la hoja", false).clicked() { p.elements[k].rect[0] = (size.0 - e2.rect[2]) / 2.0; ch = true }
            if widgets::icon(ui, ic::STACK_SIMPLE, "Traer al frente", false).clicked() { let x = p.elements.remove(k); p.elements.push(x); ch = true }
            if widgets::icon(ui, ic::STACK_MINUS, "Mandar al fondo", false).clicked() { let x = p.elements.remove(k); p.elements.insert(0, x); ch = true }
            if widgets::icon(ui, ic::COPY, "Duplicar (Ctrl+D)", false).clicked() { self.paste(e2.clone(), 14.0) }
            if widgets::icon(ui, ic::TRASH, "Borrar (Supr)", false).clicked() { self.delete_selection() }
        });
        if self.doc.pages.len() > 1 && !matches!(e2.kind, Kind::Highlight { .. }) && widgets::button(ui, ic::STACK, "Repetir en todas las hojas", Look::Soft).clicked() {
            for i in 0..self.doc.pages.len() {
                if i != pi {
                    let id = self.doc.id();
                    self.doc.pages[i].elements.push(Element { id, ..e2.clone() });
                }
            }
            app.say("Listo: está en todas las hojas");
            ch = true;
        }
        if ch { self.touch() }
    }

    /// Propiedades de algo que ya venía en el PDF.
    fn object_panel(&mut self, ui: &mut Ui, pid: u64, o: usize) {
        let Some(pi) = self.doc.pages.iter().position(|p| p.id == pid) else { return };
        let Some(obj) = self.canvas.contents_of(&self.doc.pages[pi]).and_then(|c| c.objects.get(o)).cloned() else { return };
        let edit = self.doc.pages[pi].edit(o).cloned().unwrap_or(ObjEdit::new(o));
        let mut ch = false;
        match &obj.kind {
            ObjKind::Text { text, font, size, .. } => {
                widgets::title(ui, "Texto original");
                widgets::muted(ui, format!("{} · {:.1} pt", if font.is_empty() { "Fuente propia" } else { font }, size * edit.s.1));
                let shown = edit.text.clone().unwrap_or_else(|| text.trim_end().to_string());
                egui::Frame::new().fill(pal().sunken).corner_radius(9.0).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(shown).wrap());
                });
                if widgets::button(ui, ic::PENCIL_SIMPLE, "Cambiar el texto", Look::Primary).clicked() { self.canvas.start_typing(&self.doc, pi, Sel::Obj(o)) }
                widgets::muted(ui, "También con doble clic. Si la fuente del PDF no trae alguna letra, uso la más parecida.");
                if widgets::button(ui, ic::TEXT_AA, "Pasar a cuadro editable", Look::Soft).on_hover_text("Permite cambiarle la fuente, partirlo en renglones y girarlo").clicked() {
                    let Editor { canvas, doc, .. } = self;
                    canvas.convert(doc, pi, o, None);
                    ch = true;
                }
            }
            ObjKind::Image => {
                widgets::title(ui, "Imagen original");
                widgets::muted(ui, "Movela o cambiale el tamaño desde las esquinas.");
            }
            ObjKind::Path => { widgets::title(ui, "Trazo original"); }
            ObjKind::Group | ObjKind::Shading => {}
        }
        if obj.kind != ObjKind::Image && !ch {
            ui.add_space(4.0);
            widgets::muted(ui, "Color");
            let mut c = edit.color.unwrap_or(obj.color);
            if widgets::colors(ui, "original", &mut c) { self.doc.pages[pi].edit_mut(o).color = Some(c); ch = true }
            let mut k = edit.s.1 * 100.0;
            if widgets::slider(ui, "Tamaño", &mut k, 20.0..=400.0, 100.0, |v| format!("{v:.0} %")).changed() { self.doc.pages[pi].edit_mut(o).s = (k / 100.0, k / 100.0); ch = true }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, ic::TRASH, "Borrar", Look::Danger).clicked() { self.delete_selection() }
            ui.add_enabled_ui(!edit.is_noop(), |ui| if widgets::button(ui, "", "Como estaba", Look::Ghost).clicked() { self.doc.pages[pi].edits.retain(|e| e.obj != o); ch = true });
        });
        if ch { self.touch() }
    }

    fn page_panel(&mut self, app: &mut App, ui: &mut Ui) {
        let t = self.target_pages();
        let Some(&i) = t.first() else { return };
        let many = t.len() > 1;
        widgets::title(ui, &if many { format!("{} hojas elegidas", t.len()) } else { format!("Hoja {}", i + 1) });
        ui.horizontal(|ui| {
            if widgets::icon(ui, ic::ARROW_COUNTER_CLOCKWISE, "Girar a la izquierda", false).clicked() { self.turn_pages(-1) }
            if widgets::icon(ui, ic::ARROW_CLOCKWISE, "Girar a la derecha", false).clicked() { self.turn_pages(1) }
            if widgets::icon(ui, ic::COPY, "Duplicar", false).clicked() { self.duplicate_pages() }
            ui.add_enabled_ui(t.len() < self.doc.pages.len(), |ui| if widgets::icon(ui, ic::TRASH, "Borrar hoja", false).clicked() { self.delete_pages(); });
        });
        if t.iter().any(|i| *i >= self.doc.pages.len()) { return }
        let mut ch = false;
        ui.add_space(4.0);
        widgets::muted(ui, "Tamaño");
        let (w, h) = self.doc.pages[i].size;
        let same = |a: f32, b: f32| (a - b).abs() < 1.5;
        let current = PAGE_SIZES.iter().find(|s| (same(s.1, w) && same(s.2, h)) || (same(s.1, h) && same(s.2, w))).map_or("A medida", |s| s.0);
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("tam").width(130.0).selected_text(current).show_ui(ui, |ui| {
                for (n, sw, sh) in PAGE_SIZES {
                    if ui.selectable_label(*n == current, *n).clicked() {
                        for k in &t {
                            let p = &mut self.doc.pages[*k];
                            let land = p.size.0 > p.size.1 && *n != "16:9";
                            if land { p.resize(*sh, *sw) } else { p.resize(*sw, *sh) }
                        }
                        ch = true;
                    }
                }
            });
            if widgets::button(ui, ic::DEVICE_ROTATE, "Acostar", Look::Ghost).on_hover_text("Pasa de vertical a horizontal y acomoda el contenido").clicked() {
                for k in &t { let p = &mut self.doc.pages[*k]; let (w, h) = p.size; p.resize(h, w) }
                ch = true;
            }
        });
        widgets::muted(ui, format!("{:.0} × {:.0} mm", w * 0.35278, h * 0.35278));
        if let PageKind::Image { asset, mut fit, mut margin } = self.doc.pages[i].kind {
            ui.add_space(4.0);
            widgets::muted(ui, "La foto en la hoja");
            let mut c = widgets::segmented(ui, "encaje", &mut fit, &[(Fit::Contain, "Entera"), (Fit::Cover, "Llenar"), (Fit::Stretch, "Estirar")]);
            c |= widgets::slider(ui, "Margen", &mut margin, 0.0..=120.0, 0.0, |v| format!("{:.0} mm", v * 0.35278)).changed();
            if c {
                let _ = asset;
                for k in &t { if let PageKind::Image { fit: f, margin: m, .. } = &mut self.doc.pages[*k].kind { (*f, *m) = (fit, margin) } }
                ch = true;
            }
        }
        if !matches!(self.doc.pages[i].kind, PageKind::Pdf { .. }) || self.doc.pages[i].bg.is_some() {
            let mut on = self.doc.pages[i].bg.is_some();
            if widgets::toggle(ui, &mut on, "Color de fondo").changed() { for k in &t { self.doc.pages[*k].bg = on.then_some([255, 249, 226]) } ch = true }
            if let Some(mut c) = self.doc.pages[i].bg {
                if widgets::colors(ui, "fondo", &mut c) { for k in &t { self.doc.pages[*k].bg = Some(c) } ch = true }
            }
        }
        ui.add_space(12.0);
        widgets::title(ui, "Agregar");
        let add = |ui: &mut Ui, g: &str, s: &str| widgets::button_sized(ui, g, s, Look::Soft, ui.available_width()).clicked();
        if add(ui, ic::FILE_PLUS, "Hoja en blanco") {
            let s = self.doc.pages[i].size;
            let p = self.doc.blank(s.0, s.1);
            self.doc.pages.insert(i + 1, p);
            self.canvas.focus(&self.doc, i + 1);
            ch = true;
        }
        if add(ui, ic::FILES, "Archivos acá") { app.pick(Intent::Insert(i + 1)) }
        ui.add_space(12.0);
        widgets::title(ui, "Documento");
        if add(ui, ic::HASH, "Números de página") { app.dialog = Some(Dialog::Repeat(super::dialogs::RepeatState::numbers())) }
        if add(ui, ic::DROP_HALF, "Marca de agua") { app.dialog = Some(Dialog::Repeat(super::dialogs::RepeatState::watermark())) }
        if add(ui, ic::SQUARES_FOUR, "Varias por hoja") { app.dialog = Some(Dialog::Nup { cols: 2, rows: 1 }) }
        if add(ui, ic::INFO, "Título y autor") { app.dialog = Some(Dialog::Info) }
        if self.doc.pages.len() > 1 && add(ui, ic::ARROWS_DOWN_UP, "Invertir el orden") { self.doc.pages.reverse(); ch = true }
        if self.canvas.mode == Mode::Edit && !self.doc.pages[i.min(self.doc.pages.len() - 1)].edits.is_empty() && add(ui, ic::ARROW_COUNTER_CLOCKWISE, "Volver la hoja al original") {
            self.doc.pages[i].edits.clear();
            ch = true;
        }
        if ch { self.touch() }
    }
    pub fn typing(&self) -> Option<&Typing> {
        self.canvas.typing.as_ref()
    }
}

/// Barra flotante redondeada.
fn pill(ui: &mut Ui, r: Rect, add: impl FnOnce(&mut Ui)) {
    let p = pal();
    ui.interact(r, Id::unique(("pill", r.top() as i32 / 60)), egui::Sense::click_and_drag());
    ui.painter().add(theme::shadow(22, 8, 0.14).as_shape(r, r.height() / 2.0));
    ui.painter().rect_filled(r, r.height() / 2.0, p.surface);
    ui.painter().rect_stroke(r, r.height() / 2.0, Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    let id = ui.scope_id().with(("pill-w", r.top() as i32 / 60));
    let w: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(r.width() - 24.0);
    // Centrado con el ancho medido en el cuadro anterior.
    let inner = Rect::from_center_size(r.center(), vec2(w, r.height()));
    let got = ui.float(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        add(ui);
        ui.min_rect().width()
    });
    ui.data_mut(|d| d.insert_temp(id, got));
}

fn fill_row(ui: &mut Ui, fill: &mut Option<Rgb>) -> bool {
    let mut on = fill.is_some();
    let mut ch = false;
    if widgets::toggle(ui, &mut on, "Relleno").changed() { *fill = on.then_some([255, 214, 64]); ch = true }
    if let Some(c) = fill { ch |= widgets::colors(ui, "relleno", c) }
    ch
}

fn text_style(ui: &mut Ui, s: &mut TextStyle, filter: &mut String) -> bool {
    let mut ch = false;
    let (fam, mut bold, mut italic) = { let (f, b, i) = docfonts::split(&s.font); (f.to_string(), b, i) };
    let mut pick = None;
    egui::ComboBox::from_id_salt("fuente").width(ui.available_width()).height(320.0).selected_text(&fam).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
        ui.add(egui::TextEdit::singleline(filter).hint_text("Buscar fuente"));
        let f = filter.to_lowercase();
        let mut list = |ui: &mut Ui, title: &str, names: &mut dyn Iterator<Item = &str>| {
            let names: Vec<&str> = names.filter(|n| f.is_empty() || n.to_lowercase().contains(&f)).collect();
            if names.is_empty() { return }
            widgets::muted(ui, title);
            for n in names {
                let mut t = egui::RichText::new(n);
                // Las manuscritas se muestran con su propia letra.
                if docfonts::SCRIPTS.contains(&n) { t = t.font(egui::FontId::new(18.0, egui::FontFamily::Name(n.into()))) }
                if ui.selectable_label(n == fam, t).clicked() { pick = Some(n.to_string()) }
            }
        };
        list(ui, "Incluidas", &mut docfonts::FAMILIES.iter().copied());
        list(ui, "De tu computadora", &mut docfonts::SYSTEM_FAMILIES.iter().map(|s| s.as_str()));
    });
    if let Some(n) = pick { s.font = docfonts::join(&n, bold, italic); ch = true }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let mut c = false;
        if widgets::icon_sized(ui, ic::TEXT_B, "Negrita", bold, 32.0).clicked() { bold = !bold; c = true }
        if widgets::icon_sized(ui, ic::TEXT_ITALIC, "Itálica", italic, 32.0).clicked() { italic = !italic; c = true }
        if c { let f = docfonts::split(&s.font).0.to_string(); s.font = docfonts::join(&f, bold, italic); ch = true }
        if widgets::icon_sized(ui, ic::TEXT_UNDERLINE, "Subrayado", s.underline, 32.0).clicked() { s.underline = !s.underline; ch = true }
        ui.add_space(5.0);
        for (a, g, t) in [(Align::Left, ic::TEXT_ALIGN_LEFT, "A la izquierda"), (Align::Center, ic::TEXT_ALIGN_CENTER, "Al centro"), (Align::Right, ic::TEXT_ALIGN_RIGHT, "A la derecha")] {
            if widgets::icon_sized(ui, g, t, s.align == a, 32.0).clicked() { s.align = a; ch = true }
        }
    });
    ch |= widgets::slider(ui, "Tamaño", &mut s.size, 4.0..=120.0, 14.0, |v| format!("{v:.0} pt")).changed();
    ch |= widgets::slider(ui, "Interlineado", &mut s.line, 0.9..=2.5, 1.25, |v| format!("{v:.2}")).changed();
    widgets::muted(ui, "Color");
    ch |= widgets::colors(ui, "letra", &mut s.color);
    let mut on = s.bg.is_some();
    if widgets::toggle(ui, &mut on, "Fondo detrás del texto").changed() { s.bg = on.then_some([255, 255, 255]); ch = true }
    if let Some(c) = &mut s.bg { ch |= widgets::colors(ui, "fondo-letra", c) }
    ch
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
        // Nunca se puede quedar sin hojas.
        e.canvas.current = 0;
        e.delete_pages();
        assert!(!e.delete_pages());
    }
}
