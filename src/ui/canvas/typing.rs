//! Escribir sobre la hoja: cuadros nuevos y renglones que ya venían en el PDF.
use super::*;
use crate::core::content::{Obj, ObjKind};
use crate::core::{export, fonts};
use crate::ui::draw::turn;
use eframe::egui::text::LayoutJob;

pub enum Typing {
    /// Un cuadro de texto agregado.
    El { page: u64, id: u64 },
    /// Un renglón del PDF, en su lugar o ya suelto como capa.
    Original { page: u64, sel: Sel, text: String, before: String },
}

/// Un renglón del PDF listo para reescribir.
struct Line {
    pc: Arc<PageContent>,
    edit: ObjEdit,
    rect: [f32; 4],
    /// Giro que se le dio, aparte del que ya traía.
    angle: f32,
    /// Cuánto se agrandó respecto del archivo.
    k: (f32, f32),
}
impl Line {
    fn obj(&self) -> &Obj {
        &self.pc.objects[self.edit.obj]
    }
}

/// Alineación de un renglón según de qué lado se apoya.
fn align(side: f32) -> (egui::Align, Align) {
    if side == 0.0 { (egui::Align::LEFT, Align::Left) } else if side == 1.0 { (egui::Align::RIGHT, Align::Right) } else { (egui::Align::Center, Align::Center) }
}

impl Canvas {
    fn line(&self, p: &Page, s: Sel) -> Option<Line> {
        let line = match s {
            Sel::Obj(o) => {
                let pc = self.contents_of(p)?.clone();
                let edit = p.edit(o).cloned().unwrap_or(ObjEdit::new(o));
                Line { rect: obj_rect(p, &pc, o), angle: edit.angle, k: (p.xf.s * edit.s.0, p.xf.s * edit.s.1), pc, edit }
            }
            Sel::El(id) => {
                let e = p.elements.iter().find(|e| e.id == id)?;
                let Kind::Object { src, index, edit } = &e.kind else { return None };
                let pc = self.contents.get(&(*src, *index))?.as_ref().ok()?.clone();
                let n = pc.natural(edit);
                Line { rect: e.rect, angle: e.angle, k: (e.rect[2] / n[2].max(0.01), e.rect[3] / n[3].max(0.01)), pc, edit: (**edit).clone() }
            }
        };
        matches!(line.pc.objects.get(line.edit.obj)?.kind, ObjKind::Text { .. }).then_some(line)
    }
    /// El texto de una capa o de un renglón del PDF, con sus cambios.
    pub fn words(&self, p: &Page, s: Sel) -> Option<String> {
        if let Sel::El(id) = s && let Some(Kind::Text { text, .. }) = p.elements.iter().find(|e| e.id == id).map(|e| &e.kind) { return Some(text.clone()) }
        let l = self.line(p, s)?;
        let ObjKind::Text { text, .. } = &l.obj().kind else { return None };
        Some(l.edit.text.clone().unwrap_or_else(|| text.trim_end().into()))
    }
    /// ¿Es un renglón del PDF que se puede reescribir?
    pub fn is_line(&self, p: &Page, s: Sel) -> bool {
        self.line(p, s).is_some()
    }
    pub fn start_typing(&mut self, doc: &Doc, i: usize, s: Sel) {
        let p = &doc.pages[i];
        let own = matches!(s, Sel::El(id) if p.elements.iter().any(|e| e.id == id && matches!(e.kind, Kind::Text { .. })));
        self.typing = match s {
            Sel::El(id) if own => Some(Typing::El { page: p.id, id }),
            _ => self.words(p, s).map(|text| Typing::Original { page: p.id, sel: s, before: text.clone(), text }),
        };
        self.typing_focus = self.typing.is_some();
        self.select(p.id, vec![s]);
    }

    pub(super) fn type_over(&mut self, ui: &mut Ui, doc: &mut Doc, tfs: &[Tf], fonts: &mut Fonts) -> bool {
        let Some(mut typing) = self.typing.take() else { return false };
        let ctx = ui.ctx().clone();
        let (page, sel) = match &typing { Typing::El { page, id } => (*page, Sel::El(*id)), Typing::Original { page, sel, .. } => (*page, *sel) };
        let Some(i) = doc.pages.iter().position(|p| p.id == page) else { return false };
        let tf = tfs[i];
        let edit_id = Id::unique(("escribir", page, sel));
        let mut changed = false;
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let c = pal();
        let ring = |ui: &Ui, r: Rect| { ui.painter().rect_stroke(r.expand(4.0), 4, Stroke::new(1.8, c.blue), StrokeKind::Outside); };
        ui.visuals_mut().text_cursor.stroke = Stroke::new(2.0, c.blue);
        let r = match &mut typing {
            Typing::El { id, .. } => {
                let Some(e) = doc.pages[i].elements.iter_mut().find(|e| e.id == *id) else { return false };
                let center = e.center();
                let Kind::Text { text, style } = &mut e.kind else { return false };
                let fam = fonts.family(&ctx, &style.font);
                let size = style.size * tf.k;
                let rect = Rect::from_center_size(tf.to(center.0, center.1), vec2(e.rect[2], e.rect[3]) * tf.k);
                if let Some(b) = style.bg { ui.painter().rect_filled(rect, 0, rgb(b)); }
                ring(ui, rect);
                let lh = style.size * style.line * tf.k;
                let (col, al) = (rgb(style.color), match style.align { Align::Left => egui::Align::LEFT, Align::Center => egui::Align::Center, Align::Right => egui::Align::RIGHT });
                let mut layout = |ui: &Ui, s: &dyn egui::TextBuffer, w: f32| {
                    let mut j = LayoutJob { halign: al, ..Default::default() };
                    j.wrap.max_width = w;
                    j.append(s.as_str(), 0.0, egui::TextFormat { font_id: egui::FontId::new(size, fam.clone()), color: col, line_height: Some(lh), ..Default::default() });
                    ui.fonts_mut(|f| f.layout_job(j))
                };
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
            Typing::Original { sel, text, .. } => {
                let Some(l) = self.line(&doc.pages[i], *sel) else { return false };
                let o = l.obj();
                let ObjKind::Text { font, size, .. } = &o.kind else { return false };
                let key = fonts::similar(font);
                let fam = fonts.family(&ctx, &key);
                let (r, size) = (l.rect, (size * l.k.1 * tf.k).max(5.0));
                let font = egui::FontId::new(size, fam);
                // Mismo renglón base que el original, para que al empezar no salte nada.
                let g = ui.painter().layout_no_wrap("x".into(), font.clone(), c.ink);
                let asc = g.rows.first().and_then(|r| r.glyphs.first()).map_or(size * 0.8, |g| g.pos.y);
                let mid = tf.to(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
                let top = mid + vec2(-r[2] / 2.0, o.ascent * l.k.1 - r[3] / 2.0) * tf.k - vec2(0.0, asc);
                let w = (fonts::width(&fonts::face(&key), size, text) + size * 1.5).max(r[2] * tf.k + 8.0);
                // Crece para el lado libre: un precio de una columna sigue alineado con los demás.
                let side = l.pc.side(l.edit.obj);
                let rect = Rect::from_min_size(top + vec2(side * (r[2] * tf.k - w), 0.0), vec2(w, g.size().y));
                let al = align(side).0;
                // Mientras se prepara la hoja sin este renglón se sigue viendo el de verdad.
                let ready = matches!(sel, Sel::El(_)) || self.lift.as_ref().is_some_and(|l| l.show);
                if !ready && self.lift.as_ref().is_some_and(|l| self.bad.contains(&l.hash)) { ui.painter().rect_filled(rect.expand(3.0), 3, Color32::WHITE); }
                ring(ui, rect);
                let col = rgb(l.edit.color.unwrap_or(o.color));
                let same = !ready && l.edit.text.as_deref().unwrap_or_default() == text.as_str();
                ui.put(rect, egui::TextEdit::singleline(text).id(edit_id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).desired_width(rect.width()).align(Align2([al, egui::Align::TOP])).font(font).text_color(if same { Color32::TRANSPARENT } else { col }))
            }
        };
        if std::mem::take(&mut self.typing_focus) {
            r.request_focus();
            // Con el cursor al final, como al hacer clic en un renglón.
            let end = match &typing {
                Typing::Original { text, .. } => text.chars().count(),
                Typing::El { id, .. } => doc.pages[i].elements.iter().find(|e| e.id == *id).map_or(0, |e| if let Kind::Text { text, .. } = &e.kind { text.chars().count() } else { 0 }),
            };
            let mut s = egui::TextEdit::load_state(&ctx, edit_id).unwrap_or_default();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(end))));
            s.store(&ctx, edit_id);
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
            // Escape también guarda, como en los cuadros propios; sólo vacío se arrepiente.
            Typing::Original { sel, text, before, .. } if text != before && !(esc && text.trim().is_empty()) => {
                self.replace_text(doc, i, sel, &text);
                changed = true;
            }
            _ => {}
        }
        changed
    }

    /// Cambia el texto de un renglón del PDF, con su misma fuente si alcanza.
    pub fn replace_text(&mut self, doc: &mut Doc, i: usize, s: Sel, text: &str) {
        let Some(l) = self.line(&doc.pages[i], s) else { return };
        if text.trim().is_empty() {
            self.select(doc.pages[i].id, vec![s]);
            self.delete(doc);
        } else if !l.pc.can_encode(l.edit.obj, text) {
            self.convert(doc, i, s, Some(text));
        } else {
            let new = l.pc.reworded(&l.edit, text);
            let n = l.pc.natural(&new);
            match s {
                Sel::Obj(o) => *doc.pages[i].edit_mut(o) = new,
                Sel::El(id) => {
                    let Some(e) = doc.pages[i].elements.iter_mut().find(|e| e.id == id) else { return };
                    // El lado donde se apoya queda donde estaba, aunque esté girado.
                    let w = n[2] * l.k.0;
                    let d = turn(vec2((w - l.rect[2]) * (0.5 - l.pc.side(l.edit.obj)), 0.0), l.angle.to_radians());
                    e.rect = [l.rect[0] + d.x - (w - l.rect[2]) / 2.0, l.rect[1] + d.y, w, l.rect[3]];
                    e.kind = match &e.kind { Kind::Object { src, index, .. } => Kind::Object { src: *src, index: *index, edit: Box::new(new) }, k => k.clone() };
                }
            }
        }
    }
    /// Pasa un renglón del PDF a un cuadro de texto común.
    pub fn convert(&mut self, doc: &mut Doc, i: usize, s: Sel, new: Option<&str>) {
        let Some(l) = self.line(&doc.pages[i], s) else { return };
        let o = l.obj();
        let ObjKind::Text { text, font, size, angle } = &o.kind else { return };
        let text = new.map(str::to_string).or(l.edit.text.clone()).unwrap_or(text.trim_end().into());
        let side = l.pc.side(l.edit.obj);
        let style = TextStyle { font: fonts::similar(font), size: size * l.k.1, color: l.edit.color.unwrap_or(o.color), align: align(side).1, ..Default::default() };
        let face = fonts::face(&style.font);
        let (w, h) = (fonts::width(&face, style.size, &text) + 2.0, style.size * style.line);
        let from = middle(l.rect);
        // Se apoya en el mismo renglón base; si venía torcido, comparte el centro.
        let c = if angle.abs() < 0.5 {
            let base = (h - (face.ascent - face.descent) * style.size) / 2.0 + face.ascent * style.size;
            vec2(l.rect[0] + side * l.rect[2] + (0.5 - side) * w, l.rect[1] + o.ascent * l.k.1 - base + h / 2.0)
        } else {
            from
        };
        let c = from + turn(c - from, l.angle.to_radians());
        let (rect, angle, kind) = ([c.x - w / 2.0, c.y - h / 2.0, w, h], angle + l.angle, Kind::Text { text, style });
        match s {
            Sel::Obj(o) => {
                let id = doc.id();
                let p = &mut doc.pages[i];
                let blend = (l.edit.blend != Blend::Normal).then_some(l.edit.blend);
                p.edit_mut(o).delete = true;
                p.elements.insert(p.below(), Element { angle, blend, opacity: l.edit.opacity, name: l.edit.name.clone(), ..Element::new(id, rect, kind) });
                let page = p.id;
                self.select(page, vec![Sel::El(id)]);
            }
            Sel::El(id) => {
                if let Some(e) = doc.pages[i].elements.iter_mut().find(|e| e.id == id) { (e.rect, e.angle, e.kind) = (rect, angle, kind) }
            }
        }
        let p = &doc.pages[i];
        let made = self.ids().first().and_then(|id| p.elements.iter().find(|e| e.id == *id)).cloned();
        if let Some(e) = made { self.still(p.id, &e) }
    }
}
