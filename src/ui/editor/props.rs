//! Propiedades: cambia según lo que esté elegido o la herramienta en uso.
use super::past::glyph;
use super::*;
use crate::ui::canvas::{Side, Trial};
use crate::ui::fx;

const MM: f32 = 0.352_778;

impl Editor {
    pub(super) fn props(&mut self, app: &mut App, ui: &mut Ui) {
        egui::ScrollArea::vertical().id_salt("propiedades").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            ui.add_space(12.0);
            // Cada contexto entra con un fundido propio.
            let key = {
                use std::hash::{Hash, Hasher};
                let mut h = std::hash::DefaultHasher::new();
                (self.canvas.on, &self.canvas.sel, format!("{:?}{:?}{:?}", self.canvas.tool, self.canvas.mode, self.special)).hash(&mut h);
                h.finish()
            };
            let id = Id::unique("panel-de");
            if ui.data(|d| d.get_temp::<u64>(id)) != Some(key) {
                ui.data_mut(|d| { d.insert_temp(id, key); d.remove::<f64>(Id::unique("panel-t")) });
            }
            let a = appear(ui.ctx(), Id::unique("panel-t"), 0.0, 0.25);
            ui.multiply_opacity(a);
            ui.add_space((1.0 - a) * 10.0);
            let edit = self.canvas.mode == Mode::Edit;
            match (self.canvas.only(), self.canvas.tool) {
                (Some(Sel::El(id)), _) if edit => self.element_panel(&mut app.fonts, ui, id),
                (Some(Sel::Obj(o)), _) if edit => self.object_panel(ui, o),
                _ if edit && self.canvas.sel.len() > 1 => self.many_panel(ui),
                (_, t) if edit && !matches!(t, Tool::Select | Tool::Hand) => self.tool_panel(app, ui, t),
                _ if edit && self.special == Some(Special::Base) => self.base_panel(ui),
                _ if edit && self.special == Some(Special::Paper) => self.paper_panel(ui),
                _ => self.page_panel(app, ui),
            }
            ui.add_space(20.0);
        });
    }

    fn tool_panel(&mut self, app: &mut App, ui: &mut Ui, t: Tool) {
        let s = &mut self.canvas.style;
        match t {
            Tool::Text => {
                widgets::title(ui, "Texto");
                widgets::muted(ui, "Hacé clic en la hoja y escribí.");
                text_style(ui, &mut s.text, &mut self.font_filter, &mut app.fonts);
            }
            Tool::Marker => {
                widgets::title(ui, "Resaltador");
                widgets::muted(ui, "Pasalo por encima del texto: se acomoda solo a los renglones.");
                widgets::colors(ui, "marcador", &mut s.marker);
            }
            Tool::Eraser => {
                widgets::title(ui, "Goma");
                widgets::muted(ui, "Borra lo dibujado con el lápiz, sólo donde pasa.");
                widgets::slider(ui, "Tamaño", &mut s.eraser, 4.0..=80.0, 14.0, |v| format!("{:.0} mm", v * MM));
            }
            Tool::Stamp => {
                widgets::title(ui, "Elegí el lugar");
                widgets::muted(ui, "Hacé clic en la hoja para dejarlo ahí. Escape cancela.");
            }
            Tool::Crop => {
                widgets::title(ui, "Recortar");
                widgets::muted(ui, "Marcá lo que querés conservar o tirá de los bordes. Enter recorta, y se puede deshacer.");
                if widgets::button_sized(ui, ic::FRAME_CORNERS, "Ajustar al contenido", Look::Soft, ui.available_width()).on_hover_text("Saca los márgenes de más").clicked() { self.snug(app) }
                if self.doc.pages.len() > 1 { widgets::toggle(ui, &mut self.canvas.crop_all, "Igual en todas las hojas"); }
            }
            Tool::Redact => {
                widgets::title(ui, "Censurar");
                widgets::muted(ui, "Tapá lo que no se tiene que ver. Al exportar, esa hoja se convierte en imagen: lo tapado no se puede recuperar, y el texto de la hoja deja de poder copiarse.");
            }
            _ => {
                widgets::title(ui, if t == Tool::Pen { "Lápiz" } else { "Forma" });
                widgets::colors(ui, "trazo", &mut s.color);
                widgets::slider(ui, "Grosor", &mut s.width, 0.5..=20.0, 2.5, |v| format!("{} pt", widgets::short(v)));
                if matches!(t, Tool::Shape(ShapeKind::Rect | ShapeKind::Ellipse)) { fill_row(ui, &mut s.fill); }
                widgets::muted(ui, if t == Tool::Pen { "Los trazos seguidos van a la misma capa. Con E se borran por partes." } else { "Con Mayús sale derecha y proporcionada." });
            }
        }
    }

    /// Busca dónde termina el contenido, sin frenar nada aunque sean muchas hojas.
    fn snug(&mut self, app: &mut App) {
        let (doc, i, all) = (Arc::new(self.doc.clone()), self.canvas.current, self.canvas.crop_all);
        let Some(id) = doc.pages.get(i).map(|p| p.id) else { return };
        app.jobs.run(move || {
            let r = doc.snug(i, all);
            Box::new(move |app: &mut App, _: &egui::Context| match (r, app.ed.as_mut()) {
                (Some(r), Some(ed)) if ed.canvas.tool == Tool::Crop => ed.canvas.crop = Some((id, r)),
                (None, _) => app.toast("El contenido ya llega hasta los bordes".into(), true, None, None),
                _ => {}
            })
        });
    }

    fn element_panel(&mut self, fonts: &mut Fonts, ui: &mut Ui, eid: u64) {
        let Some(pi) = self.canvas.page_of(&self.doc) else { return };
        let Some(e) = self.doc.pages[pi].elements.iter_mut().find(|e| e.id == eid) else { return };
        let mut ch = false;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(glyph(&e.kind)).font(theme::body(20.0)).color(pal().blue));
            widgets::title(ui, e.label());
        });
        match &mut e.kind {
            Kind::Object { edit, .. } => {
                widgets::muted(ui, "Venía en el PDF y ahora es una capa suelta: se puede apilar, girar y copiar.");
                if edit.text.is_some() || self.is_text { widgets::muted(ui, "Doble clic para cambiar lo que dice."); }
                let mut on = edit.color.is_some();
                if widgets::toggle(ui, &mut on, "Pintar de un color").changed() { edit.color = on.then_some([24, 26, 32]); ch = true }
                if let Some(c) = &mut edit.color { ch |= widgets::colors(ui, "pieza", c) }
            }
            Kind::Adjust { color } => {
                widgets::muted(ui, "Cambia cómo se ve todo lo que tiene debajo, sin tocarlo.");
                ch |= widgets::colors(ui, "ajuste", color);
            }
            Kind::Text { text, style } => {
                ch |= ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 8))).changed();
                let (c, over) = text_style(ui, style, &mut self.font_filter, fonts);
                ch |= c;
                if let Some(f) = over { self.canvas.trial = Some((e.id, Trial::Font(f))) }
                if ch { e.rect[3] = export::text_height(style, text, e.rect[2]) }
                self.canvas.style.text = style.clone();
            }
            Kind::Ink { color, width, .. } => {
                ch |= widgets::colors(ui, "tinta", color);
                ch |= widgets::slider(ui, "Grosor", width, 0.4..=20.0, 2.5, |v| format!("{} pt", widgets::short(v))).changed();
            }
            Kind::Highlight { color } => ch |= widgets::colors(ui, "resalte", color),
            Kind::Shape { stroke, width, fill, shape, .. } => {
                let closed = matches!(shape, ShapeKind::Rect | ShapeKind::Ellipse);
                let mut on = stroke.is_some();
                if closed && widgets::toggle(ui, &mut on, "Borde").changed() { *stroke = on.then_some([24, 26, 32]); ch = true }
                if let Some(c) = stroke {
                    ch |= widgets::colors(ui, "borde", c);
                    ch |= widgets::slider(ui, "Grosor", width, 0.5..=20.0, 2.5, |v| format!("{} pt", widgets::short(v))).changed();
                }
                if closed { ch |= fill_row(ui, fill) }
            }
            Kind::Image { .. } => {}
            Kind::Redact => { widgets::muted(ui, "Al exportar, esta hoja se convierte en imagen y lo tapado desaparece."); }
        }
        let e = &mut *e;
        if let Kind::Image { .. } = e.kind {
            widgets::section(ui, "retoques", "Retoques", true, |ui| ch |= tweaks(ui, &mut e.adjust));
        }
        if e.kind != Kind::Redact {
            let whole = matches!(e.kind, Kind::Adjust { .. });
            widgets::section(ui, "apariencia", "Apariencia", true, |ui| {
                let mut o = e.opacity * 100.0;
                if widgets::slider(ui, if whole { "Fuerza" } else { "Opacidad" }, &mut o, 0.0..=100.0, 100.0, |v| format!("{v:.0} %")).changed() { e.opacity = o / 100.0; ch = true }
                let mut b = e.mode();
                let (picked, over) = blend_box(ui, "fusion", &mut b, ui.available_width());
                if picked { e.blend = Some(b); ch = true }
                if let Some(b) = over { self.canvas.trial = Some((e.id, Trial::Blend(b))) }
                if whole { return }
                let framed = matches!(e.kind, Kind::Image { .. });
                if framed || matches!(e.kind, Kind::Shape { shape: ShapeKind::Rect, .. }) {
                    let max = e.rect[2].min(e.rect[3]) / 2.0;
                    let mut r = e.round.min(max);
                    if widgets::slider(ui, "Esquinas redondeadas", &mut r, 0.0..=max.max(1.0), 0.0, |v| format!("{:.0} mm", v * MM)).changed() { e.round = r; ch = true }
                }
                if framed {
                    let mut on = e.border.is_some();
                    if widgets::toggle(ui, &mut on, "Marco").changed() { e.border = on.then_some(([255; 3], 6.0)); ch = true }
                    if let Some((c, w)) = &mut e.border {
                        ch |= widgets::colors(ui, "marco", c);
                        ch |= widgets::slider(ui, "Grosor del marco", w, 0.5..=30.0, 6.0, |v| format!("{} pt", widgets::short(v))).changed();
                    }
                }
                ch |= shadow_ui(ui, &mut e.shadow);
            });
        }
        if !matches!(e.kind, Kind::Adjust { .. }) {
            widgets::section(ui, "posicion", "Lugar y tamaño", false, |ui| {
                let (text, r) = (matches!(e.kind, Kind::Text { .. }), e.rect);
                if let Some((q, a)) = place(ui, r, e.angle) {
                    e.angle = a;
                    e.rect = q;
                    if let (true, Kind::Text { style, text }) = (text, &e.kind) { e.rect[3] = export::text_height(style, text, q[2]) }
                    ch = true;
                }
            });
        }
        if ch { self.touch() }
        self.actions(ui, &[Cmd::Front, Cmd::Up, Cmd::Down, Cmd::Back, Cmd::Duplicate, Cmd::Lock, Cmd::Hide, Cmd::Delete]);
        let more: &[Cmd] = if matches!(self.doc.pages[pi].elements.iter().find(|e| e.id == eid).map(|e| &e.kind), Some(Kind::Adjust { .. })) { &[Cmd::Everywhere] } else { &[Cmd::Everywhere, Cmd::SavePng] };
        self.wide(ui, more);
    }

    /// Propiedades de algo que ya venía en el PDF.
    fn object_panel(&mut self, ui: &mut Ui, o: usize) {
        let Some(pi) = self.canvas.page_of(&self.doc) else { return };
        let Some(obj) = self.canvas.contents_of(&self.doc.pages[pi]).and_then(|c| c.objects.get(o)).cloned() else { return };
        let mut edit = self.doc.pages[pi].edit(o).cloned().unwrap_or(ObjEdit::new(o));
        let was = edit.clone();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(object_glyph(&obj.kind)).font(theme::body(20.0)).color(pal().red));
            widgets::title(ui, match &obj.kind { ObjKind::Text { .. } => "Texto original", ObjKind::Image => "Imagen original", ObjKind::Path => "Trazo original", ObjKind::Group => "Grupo original", ObjKind::Shading => "Degradado original" });
        });
        if let ObjKind::Text { text, font, size, .. } = &obj.kind {
            widgets::muted(ui, format!("{} · {} pt", if font.is_empty() { "Fuente propia" } else { font }, widgets::short(size * edit.s.1)));
            let shown = edit.text.clone().unwrap_or_else(|| text.trim_end().to_string());
            egui::Frame::new().fill(pal().sunken).corner_radius(9.0).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(shown).wrap());
            });
            if widgets::button_sized(ui, ic::PENCIL_SIMPLE, "Cambiar el texto", Look::Primary, ui.available_width()).on_hover_text("También con doble clic. Si la fuente del PDF no trae alguna letra, uso la más parecida.").clicked() { self.canvas.start_typing(&self.doc, pi, Sel::Obj(o)) }
            if widgets::button_sized(ui, ic::TEXTBOX, "Pasar a cuadro editable", Look::Soft, ui.available_width()).on_hover_text("Permite cambiarle la fuente, partirlo en renglones y girarlo").clicked() {
                let Editor { canvas, doc, .. } = self;
                canvas.convert(doc, pi, Sel::Obj(o), None);
                return self.touch();
            }
        }
        if !matches!(obj.kind, ObjKind::Image | ObjKind::Group | ObjKind::Shading) {
            let mut c = edit.color.unwrap_or(obj.color);
            if widgets::colors(ui, "original", &mut c) { edit.color = Some(c) }
        }
        widgets::section(ui, "apariencia", "Apariencia", true, |ui| {
            let mut o = edit.opacity * 100.0;
            if widgets::slider(ui, "Opacidad", &mut o, 0.0..=100.0, 100.0, |v| format!("{v:.0} %")).changed() { edit.opacity = o / 100.0 }
            blend_box(ui, "fusion", &mut edit.blend, ui.available_width());
            let mut k = edit.s.1 * 100.0;
            if widgets::slider(ui, "Tamaño", &mut k, 20.0..=400.0, 100.0, |v| format!("{v:.0} %")).changed() { edit.s = (k / 100.0, k / 100.0) }
        });
        if let Some(pc) = self.canvas.contents_of(&self.doc.pages[pi]).cloned() {
            widgets::section(ui, "posicion", "Lugar y tamaño", false, |ui| {
                let (r, xf, n) = (crate::ui::canvas::obj_rect(&self.doc.pages[pi], &pc, o), self.doc.pages[pi].xf, pc.natural(&edit));
                if let Some((q, a)) = place(ui, r, edit.angle) {
                    edit.angle = a;
                    if (q[2], q[3]) != (r[2], r[3]) { edit.s = (q[2] / xf.s / n[2].max(0.01), q[3] / xf.s / n[3].max(0.01)) }
                    edit.d = ((q[0] - xf.dx) / xf.s - n[0], (q[1] - xf.dy) / xf.s - n[1]);
                }
            });
        }
        if edit != was {
            *self.doc.pages[pi].edit_mut(o) = edit;
            self.touch();
        }
        self.actions(ui, &[Cmd::Front, Cmd::Back, Cmd::Duplicate, Cmd::Lock, Cmd::Hide, Cmd::Delete]);
        self.wide(ui, &[Cmd::Loosen, Cmd::Reset, Cmd::SavePng]);
    }

    fn many_panel(&mut self, ui: &mut Ui) {
        let n = self.canvas.sel.len();
        ui.horizontal(|ui| {
            let folder = self.whole_group().and_then(|g| self.doc.pages[self.canvas.page_of(&self.doc)?].group(g)).map(|g| g.name.clone());
            ui.label(egui::RichText::new(if folder.is_some() { ic::FOLDER } else { ic::SELECTION_ALL }).font(theme::body(20.0)).color(pal().blue));
            widgets::title(ui, &folder.unwrap_or_else(|| format!("{n} elegidas")));
        });
        widgets::muted(ui, "Alinear");
        self.actions(ui, &[Cmd::Align(Side::Left), Cmd::Align(Side::Middle), Cmd::Align(Side::Right), Cmd::Align(Side::Top), Cmd::Align(Side::Center), Cmd::Align(Side::Bottom), Cmd::Spread(true), Cmd::Spread(false)]);
        ui.add_space(4.0);
        self.mix_ui(ui, true);
        self.actions(ui, &[Cmd::Front, Cmd::Up, Cmd::Down, Cmd::Back, Cmd::Duplicate, Cmd::Lock, Cmd::Hide, Cmd::Delete]);
        self.wide(ui, &[Cmd::Group, Cmd::Ungroup, Cmd::Loosen, Cmd::Flatten, Cmd::SavePng, Cmd::Everywhere]);
    }

    fn base_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(ic::FILE_PDF).font(theme::body(20.0)).color(pal().red));
            widgets::title(ui, "Contenido original");
        });
        widgets::muted(ui, "Todo lo que ya traía la hoja, como una sola capa. Se puede atenuar para calcar encima, mezclar o esconder.");
        self.mix_ui(ui, true);
        let i = self.focus_page();
        let p = &mut self.doc.pages[i];
        let mut shown = !p.base.hidden;
        let mut ch = widgets::toggle(ui, &mut shown, "Visible").changed();
        p.base.hidden = !shown;
        ch |= widgets::toggle(ui, &mut p.base.locked, "Trabado: no se elige al hacer clic").changed();
        let base = p.base.clone();
        if self.doc.pages.len() > 1 && widgets::button_sized(ui, ic::STACK, "Igual en todas las hojas", Look::Soft, ui.available_width()).clicked() {
            self.doc.pages.iter_mut().for_each(|p| p.base = base.clone());
            self.say("Listo: igual en todas las hojas");
            ch = true;
        }
        if ch { self.touch() }
    }
    fn paper_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(ic::NOTE_BLANK).font(theme::body(20.0)).color(pal().muted));
            widgets::title(ui, "Papel");
        });
        widgets::muted(ui, "El color de fondo de la hoja, debajo de todo.");
        let i = self.focus_page();
        let mut c = self.doc.pages[i].bg.unwrap_or([255; 3]);
        let mut ch = widgets::colors(ui, "papel", &mut c);
        if ch { self.doc.pages[i].bg = (c != [255; 3]).then_some(c) }
        let bg = self.doc.pages[i].bg;
        if self.doc.pages.len() > 1 && widgets::button_sized(ui, ic::STACK, "En todas las hojas", Look::Soft, ui.available_width()).clicked() {
            self.doc.pages.iter_mut().for_each(|p| p.bg = bg);
            ch = true;
        }
        if ch { self.touch() }
    }

    /// Opacidad y fusión de lo elegido, sea una cosa, varias o el contenido original.
    pub(super) fn mix_ui(&mut self, ui: &mut Ui, tall: bool) {
        let base = self.canvas.sel.is_empty() && self.special == Some(Special::Base);
        let i = if base { self.focus_page() } else { match self.canvas.page_of(&self.doc) { Some(i) if !self.canvas.sel.is_empty() => i, _ => return } };
        let p = &self.doc.pages[i];
        let ids = self.canvas.ids();
        let first = match self.canvas.sel.first() {
            Some(Sel::El(id)) => p.elements.iter().find(|e| e.id == *id).map(|e| (e.opacity, e.mode())),
            Some(Sel::Obj(o)) => Some(p.edit(*o).map_or((1.0, Blend::Normal), |e| (e.opacity, e.blend))),
            None => Some((p.base.opacity, p.base.blend)),
        };
        let Some((o0, b0)) = first else { return };
        let (mut o, mut b) = (o0 * 100.0, b0);
        let (mut co, mut cb) = (false, false);
        let mut over = None;
        if tall {
            co = widgets::slider(ui, "Opacidad", &mut o, 0.0..=100.0, 100.0, |v| format!("{v:.0} %")).changed();
            (cb, over) = blend_box(ui, "fusion", &mut b, ui.available_width());
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let w = ui.available_width();
                (cb, over) = blend_box(ui, "fusion-capas", &mut b, w - 98.0);
                co = widgets::number(ui, "", &mut o, 0.0..=100.0, " %", 92.0);
            });
        }
        if let (Some(b), [id]) = (over, &ids[..]) { self.canvas.trial = Some((*id, Trial::Blend(b))) }
        if !(co || cb) { return }
        let sel = self.canvas.sel.clone();
        let p = &mut self.doc.pages[i];
        if base {
            if co { p.base.opacity = o / 100.0 }
            if cb { p.base.blend = b }
        }
        for s in sel {
            match s {
                Sel::El(id) => if let Some(e) = p.elements.iter_mut().find(|e| e.id == id) {
                    if co { e.opacity = o / 100.0 }
                    if cb { e.blend = Some(b) }
                },
                Sel::Obj(k) => {
                    let e = p.edit_mut(k);
                    if co { e.opacity = o / 100.0 }
                    if cb { e.blend = b }
                }
            }
        }
        self.touch();
    }

    /// Fila de botones chicos. Los que no aplican quedan apagados.
    pub(super) fn actions(&mut self, ui: &mut Ui, list: &[Cmd]) {
        let mut hit = None;
        ui.horizontal(|ui| {
            let n = list.len() as f32;
            let size = ((ui.available_width() + 2.0) / n - 2.0).clamp(26.0, 34.0);
            ui.spacing_mut().item_spacing.x = ((ui.available_width() - n * size) / (n - 1.0).max(1.0)).clamp(1.0, 5.0);
            for c in list {
                let (mut g, t, k) = c.look();
                if *c == Cmd::Lock && self.is_locked() { g = ic::LOCK_OPEN }
                let tip = if k.is_empty() { t.to_string() } else { format!("{t} ({k})") };
                ui.add_enabled_ui(self.can(*c), |ui| if widgets::icon_sized(ui, g, &tip, false, size).clicked() { hit = Some(*c) });
            }
        });
        if let Some(c) = hit { self.run(c, &ui.ctx().clone()) }
    }
    /// Botones de ancho completo, sólo los que tienen sentido ahora.
    fn wide(&mut self, ui: &mut Ui, list: &[Cmd]) {
        ui.add_space(2.0);
        for c in list {
            if !self.can(*c) { continue }
            let (g, t, k) = c.look();
            let mut r = widgets::button_sized(ui, g, t, Look::Soft, ui.available_width());
            if !k.is_empty() { r = r.on_hover_text(k) }
            if r.clicked() { self.run(*c, &ui.ctx().clone()) }
        }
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
        let (w, h) = self.doc.pages[i].size;
        let same = |a: f32, b: f32| (a - b).abs() < 1.5;
        let current = PAGE_SIZES.iter().find(|s| (same(s.1, w) && same(s.2, h)) || (same(s.1, h) && same(s.2, w))).map_or("A medida", |s| s.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt("tam").width((ui.available_width() - 120.0).min(140.0)).selected_text(current).show_ui(ui, |ui| {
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
            }).response.on_hover_text(format!("{:.0} × {:.0} mm", w * MM, h * MM));
            if widgets::button(ui, ic::DEVICE_ROTATE, "Acostar", Look::Ghost).on_hover_text("Pasa de vertical a horizontal y acomoda el contenido").clicked() {
                for k in &t { let p = &mut self.doc.pages[*k]; let (w, h) = p.size; p.resize(h, w) }
                ch = true;
            }
        });
        if let PageKind::Image { mut fit, mut margin, .. } = self.doc.pages[i].kind {
            widgets::muted(ui, "La foto en la hoja");
            let mut c = widgets::segmented(ui, "encaje", &mut fit, &[(Fit::Contain, "Entera"), (Fit::Cover, "Llenar"), (Fit::Stretch, "Estirar")]);
            c |= widgets::slider(ui, "Margen", &mut margin, 0.0..=120.0, 0.0, |v| format!("{:.0} mm", v * MM)).changed();
            if c {
                for k in &t { if let PageKind::Image { fit: f, margin: m, .. } = &mut self.doc.pages[*k].kind { (*f, *m) = (fit, margin) } }
                ch = true;
            }
        }
        let mut on = self.doc.pages[i].bg.is_some();
        if widgets::toggle(ui, &mut on, "Papel de color").changed() { for k in &t { self.doc.pages[*k].bg = on.then_some([255, 249, 226]) } ch = true }
        if let Some(mut c) = self.doc.pages[i].bg {
            if widgets::colors(ui, "fondo", &mut c) { for k in &t { self.doc.pages[*k].bg = Some(c) } ch = true }
        }
        let add = |ui: &mut Ui, g: &str, s: &str| widgets::button_sized(ui, g, s, Look::Soft, ui.available_width()).clicked();
        widgets::section(ui, "agregar", "Agregar", true, |ui| {
            if add(ui, ic::FILE_PLUS, "Hoja en blanco") {
                let s = self.doc.pages[i].size;
                let p = self.doc.blank(s.0, s.1);
                self.doc.pages.insert(i + 1, p);
                self.canvas.focus(&self.doc, i + 1);
                ch = true;
            }
            if add(ui, ic::FILES, "Archivos acá") { app.pick(Intent::Insert(i + 1)) }
        });
        widgets::section(ui, "documento", "Documento", true, |ui| {
            if add(ui, ic::HASH, "Números de página") { app.dialog = Some(Dialog::Repeat(super::super::dialogs::RepeatState::numbers())) }
            if add(ui, ic::DROP_HALF, "Marca de agua") { app.dialog = Some(Dialog::Repeat(super::super::dialogs::RepeatState::watermark())) }
            if add(ui, ic::SQUARES_FOUR, "Varias por hoja") { app.dialog = Some(Dialog::Nup { cols: 2, rows: 1 }) }
            if add(ui, ic::INFO, "Título y autor") { app.dialog = Some(Dialog::Info) }
            if self.doc.pages.len() > 1 && add(ui, ic::ARROWS_DOWN_UP, "Invertir el orden") { self.doc.pages.reverse(); ch = true }
            if self.doc.pages.get(i).is_some_and(|p| p.edits.iter().any(|e| !e.is_noop())) && add(ui, ic::ARROW_COUNTER_CLOCKWISE, "Volver la hoja al original") {
                self.doc.pages[i].edits.clear();
                ch = true;
            }
        });
        if ch { self.touch() }
    }
}

pub(super) fn object_glyph(k: &ObjKind) -> &'static str {
    match k {
        ObjKind::Text { .. } => ic::TEXT_T,
        ObjKind::Image => ic::IMAGE,
        ObjKind::Path => ic::PATH,
        ObjKind::Group => ic::CUBE,
        ObjKind::Shading => ic::GRADIENT,
    }
}

/// Lugar y tamaño en milímetros. Devuelve la caja y el giro nuevos.
fn place(ui: &mut Ui, r: [f32; 4], angle: f32) -> Option<([f32; 4], f32)> {
    let mut v = r.map(|x| x * MM);
    let mut a = (angle + 180.0).rem_euclid(360.0) - 180.0;
    let mut ch = false;
    let w = (ui.available_width() - 6.0) / 2.0;
    for (k, names) in [["X", "Y"], ["Ancho", "Alto"]].iter().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, l) in names.iter().enumerate() {
                let range = if k == 1 { 0.5..=2000.0 } else { -1000.0..=2000.0 };
                ch |= widgets::number(ui, l, &mut v[k * 2 + i], range, " mm", w);
            }
        });
    }
    ch |= widgets::slider(ui, "Giro", &mut a, -180.0..=180.0, 0.0, |v| format!("{:.0}°", v.round() + 0.0)).changed();
    ch.then(|| (v.map(|x| x / MM), a.round()))
}

/// Lista de modos de fusión. Devuelve si se eligió uno y cuál se está mirando.
pub(super) fn blend_box(ui: &mut Ui, id: &str, b: &mut Blend, width: f32) -> (bool, Option<Blend>) {
    let (mut picked, mut over) = (false, None);
    let p = pal();
    egui::ComboBox::from_id_salt(id).width(width - 4.0).height(560.0).selected_text(b.name()).show_ui(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for (k, (m, name)) in Blend::ALL.iter().enumerate() {
            // Las familias: normales, oscurecen, aclaran, contrastan, comparan y colorean.
            if [1, 4, 7, 10, 12].contains(&k) { ui.add_space(3.0); let r = ui.cursor(); ui.painter().hline(r.left() + 4.0..=r.left() + ui.available_width() - 4.0, r.top(), Stroke::new(1.0, p.line)); ui.add_space(4.0); }
            let r = ui.selectable_label(m == b, *name);
            if r.hovered() { over = Some(*m) }
            if r.clicked() { *b = *m; picked = true }
        }
    }).response.on_hover_text("Cómo se mezcla con lo de abajo. Pasá por la lista para ver cada modo en la hoja.");
    (picked, over.filter(|_| !picked))
}

fn shadow_ui(ui: &mut Ui, s: &mut Option<Shadow>) -> bool {
    let mut on = s.is_some();
    let mut ch = false;
    if widgets::toggle(ui, &mut on, "Sombra").changed() { *s = on.then(Shadow::default); ch = true }
    let Some(s) = s else { return ch };
    // Un puntito que se arrastra: dice para dónde cae y a qué distancia.
    ui.horizontal(|ui| {
        let p = pal();
        let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(76.0), egui::Sense::click_and_drag());
        ui.painter().rect(r, 12, p.sunken, Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
        let k = 34.0 / 30.0;
        if let Some(m) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
            let d = (m - r.center()) / k;
            (s.dx, s.dy) = ((d.x.clamp(-30.0, 30.0) * 2.0).round() / 2.0, (d.y.clamp(-30.0, 30.0) * 2.0).round() / 2.0);
            ch = true;
        }
        let at = r.center() + vec2(s.dx, s.dy) * k;
        ui.painter().line_segment([r.center(), at], Stroke::new(1.5, p.muted));
        let b = Rect::from_center_size(r.center(), egui::Vec2::splat(20.0));
        ui.painter().add(egui::Shadow { offset: [(s.dx * 0.5) as i8, (s.dy * 0.5) as i8], blur: (s.blur * 1.2) as u8, spread: 0, color: widgets::rgb(s.color).gamma_multiply(s.alpha) }.as_shape(b, 4));
        ui.painter().rect_filled(b, 4, p.surface);
        ui.painter().circle(at.clamp(r.min, r.max), 6.0 + 2.0 * fx::smooth(resp.hovered() as u8 as f32), egui::Color32::WHITE, Stroke::new(2.0, p.blue));
        resp.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Arrastrá para mover la sombra");
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ch |= widgets::slider(ui, "Difuminado", &mut s.blur, 0.0..=40.0, 9.0, |v| format!("{v:.0}")).changed();
            let mut a = s.alpha * 100.0;
            if widgets::slider(ui, "Fuerza", &mut a, 0.0..=100.0, 35.0, |v| format!("{v:.0} %")).changed() { s.alpha = a / 100.0; ch = true }
        });
    });
    ch | widgets::colors(ui, "sombra", &mut s.color)
}

fn tweaks(ui: &mut Ui, t: &mut Option<images::Tweaks>) -> bool {
    let mut v = t.clone().unwrap_or_default();
    let mut ch = false;
    let mut b = v.brightness as f32;
    if widgets::slider(ui, "Brillo", &mut b, -100.0..=100.0, 0.0, |v| format!("{v:+.0}")).changed() { v.brightness = b as i32; ch = true }
    ch |= widgets::slider(ui, "Contraste", &mut v.contrast, -100.0..=100.0, 0.0, |v| format!("{v:+.0}")).changed();
    let mut s = v.saturation * 100.0;
    if widgets::slider(ui, "Color", &mut s, 0.0..=200.0, 100.0, |v| format!("{v:.0} %")).changed() { v.saturation = s / 100.0; ch = true }
    ch |= widgets::slider(ui, "Enfocar", &mut v.sharpen, 0.0..=10.0, 0.0, |v| format!("{v:.1}")).changed();
    ch |= widgets::slider(ui, "Desenfocar", &mut v.blur, 0.0..=20.0, 0.0, |v| format!("{v:.1}")).changed();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (on, g, tip) in [(&mut v.flip_h, ic::FLIP_HORIZONTAL, "Espejar"), (&mut v.flip_v, ic::FLIP_VERTICAL, "Dar vuelta"), (&mut v.gray, ic::CIRCLE_HALF, "Blanco y negro"), (&mut v.invert, ic::EXCLUDE, "Negativo"), (&mut v.no_white, ic::MAGIC_WAND, "Sacar el fondo blanco")] {
            if widgets::icon(ui, g, tip, *on).clicked() { *on = !*on; ch = true }
        }
        let same = v == images::Tweaks::default();
        ui.add_enabled_ui(!same, |ui| if widgets::icon(ui, ic::ARROW_COUNTER_CLOCKWISE, "Como vino", false).clicked() { v = Default::default(); ch = true });
    });
    if ch { *t = (v != images::Tweaks::default()).then_some(v) }
    ch
}

fn fill_row(ui: &mut Ui, fill: &mut Option<Rgb>) -> bool {
    let mut on = fill.is_some();
    let mut ch = false;
    if widgets::toggle(ui, &mut on, "Relleno").changed() { *fill = on.then_some([255, 214, 64]); ch = true }
    if let Some(c) = fill { ch |= widgets::colors(ui, "relleno", c) }
    ch
}

/// Letra, tamaño y color. También dice qué fuente se está mirando en la lista, para probarla en la hoja.
fn text_style(ui: &mut Ui, s: &mut TextStyle, filter: &mut String, fonts: &mut Fonts) -> (bool, Option<String>) {
    let mut ch = false;
    let (fam, mut bold, mut italic) = { let (f, b, i) = docfonts::split(&s.font); (f.to_string(), b, i) };
    let (mut pick, mut over) = (None, None);
    let (ctx, looked) = (ui.ctx().clone(), Id::unique("fuente-mirada"));
    let now = ctx.input(|i| i.time);
    egui::ComboBox::from_id_salt("fuente").width(ui.available_width() - 4.0).height(320.0).selected_text(&fam).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
        let r = ui.add(egui::TextEdit::singleline(filter).hint_text("Buscar fuente"));
        // Se abre lista para escribir, y Enter se queda con la primera.
        if !ui.data(|d| d.get_temp(looked.with("abierta"))).unwrap_or(false) { ui.data_mut(|d| d.insert_temp(looked.with("abierta"), true)); r.request_focus() }
        let first = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let f = filter.to_lowercase();
        let mut list = |ui: &mut Ui, title: &str, names: &mut dyn Iterator<Item = &str>| {
            let names: Vec<&str> = names.filter(|n| f.is_empty() || n.to_lowercase().contains(&f)).collect();
            if names.is_empty() { return }
            widgets::muted(ui, title);
            for n in names {
                let mut t = egui::RichText::new(n);
                // Las que trae Pdfcito se muestran con su propia letra.
                let ours = docfonts::FAMILIES.contains(&n);
                if ours { t = t.font(egui::FontId::new(if docfonts::SCRIPTS.contains(&n) { 18.0 } else { 14.5 }, fonts.family(ui.ctx(), n))) }
                let r = ui.selectable_label(n == fam, t);
                if r.clicked() || (first && pick.is_none()) { pick = Some(n.to_string()); ui.close() }
                if r.hovered() {
                    // Leer una de la computadora lleva un instante: sólo si el puntero se queda.
                    let since = ui.data_mut(|d| { let v = d.get_temp_mut_or(looked, (String::new(), now)); if v.0 != n { *v = (n.to_string(), now) } v.1 });
                    if ours || now - since > 0.12 { over = Some(docfonts::join(n, bold, italic)) } else { ui.ctx().request_repaint() }
                }
            }
        };
        list(ui, "Incluidas", &mut docfonts::FAMILIES.iter().copied());
        list(ui, "De tu computadora", &mut docfonts::SYSTEM_FAMILIES.iter().map(|s| s.as_str()));
    });
    if !egui::Popup::is_any_open(&ctx) && ctx.data(|d| d.get_temp(looked.with("abierta"))).unwrap_or(false) { ctx.data_mut(|d| d.insert_temp(looked.with("abierta"), false)); filter.clear() }
    if let Some(n) = pick { s.font = docfonts::join(&n, bold, italic); ch = true; over = None }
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
    ch |= widgets::colors(ui, "letra", &mut s.color);
    ch |= widgets::slider(ui, "Tamaño", &mut s.size, 4.0..=120.0, 14.0, |v| format!("{v:.0} pt")).changed();
    ch |= widgets::slider(ui, "Interlineado", &mut s.line, 0.9..=2.5, 1.25, |v| format!("{v:.2}")).changed();
    let mut on = s.bg.is_some();
    if widgets::toggle(ui, &mut on, "Fondo detrás del texto").changed() { s.bg = on.then_some([255, 255, 255]); ch = true }
    if let Some(c) = &mut s.bg { ch |= widgets::colors(ui, "fondo-letra", c) }
    (ch, over)
}
