//! Modo lectura: la hoja grande, pocos botones y uno a mano para editar.
use super::*;

/// Nombre del tono de papel que sigue al de ahora, y su ícono.
const PAPERS: [(&str, &str); 3] = [(ic::SUN, "Papel blanco"), (ic::COFFEE, "Papel sepia"), (ic::MOON_STARS, "Papel suave")];

impl Editor {
    /// Entra a leer o vuelve a editar, sin perder la hoja en la que se estaba.
    pub(super) fn read(&mut self, on: bool) {
        let to = if on { Mode::Read } else { Mode::Edit };
        if self.canvas.mode == to { return }
        if on {
            self.found();
            self.finder.only_find();
            (self.open, self.special, self.jump) = (false, None, None);
            self.canvas.stamp = None;
        }
        self.canvas.set_mode(to, &self.doc);
    }
    /// Hoja entera o al ancho.
    pub(super) fn fill(&mut self, whole: bool) {
        self.canvas.whole = Some(whole);
        self.canvas.fit();
    }

    pub(super) fn read_keys(&mut self, ctx: &egui::Context) {
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let (cmd, shift, none) = (Modifiers::COMMAND, Modifiers::SHIFT, Modifiers::NONE);
        if hit(none, Key::Escape) { self.zen = false }
        if hit(cmd, Key::Num0) { self.canvas.fit() }
        if hit(cmd, Key::Plus) || hit(cmd, Key::Equals) || hit(none, Key::Plus) { self.canvas.zoom_by(1.2, None) }
        if hit(cmd, Key::Minus) || hit(none, Key::Minus) { self.canvas.zoom_by(1.0 / 1.2, None) }
        if hit(none, Key::F) { self.zen = !self.zen }
        if hit(none, Key::E) { return self.read(false) }
        if hit(none, Key::W) {
            if let Some(whole) = self.doc.pages.get(self.canvas.current).map(|p| self.canvas.is_whole(p)) { self.fill(!whole) }
        }
        let (here, last) = (self.canvas.current, self.doc.pages.len().saturating_sub(1));
        for (k, i) in [(Key::ArrowRight, here + 1), (Key::ArrowLeft, here.saturating_sub(1)), (Key::Home, 0), (Key::End, last)] {
            if hit(none, k) { self.canvas.focus(&self.doc, i) }
        }
        // Avanzar de a pantallas, como al pasar de renglón con los ojos.
        let page = (ctx.content_rect().height() - 140.0).max(120.0);
        for (m, k, d) in [(shift, Key::Space, -page), (none, Key::Space, page), (none, Key::PageUp, -page), (none, Key::PageDown, page), (none, Key::ArrowUp, -90.0), (none, Key::ArrowDown, 90.0)] {
            if hit(m, k) { self.canvas.pan(vec2(0.0, d)) }
        }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) { self.say("Para copiar, pasá a editar") }
    }

    pub(super) fn read_bar(&mut self, app: &mut App, ui: &mut Ui, l: &Lay) {
        let p = pal();
        let r = l.top;
        ui.painter().rect_filled(r, 0, p.surface);
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, p.line));
        ui.interact(r, Id::unique("lectura-tapa"), Sense::click());
        let (small, w) = (l.room == Room::Small, r.width());
        let inner = r.shrink2(vec2(if small { 8.0 } else { 14.0 }, 0.0));
        let right = ui.float(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = if small { 2.0 } else { 8.0 };
            if widgets::button(ui, ic::PENCIL_SIMPLE, "Editar", Look::Primary).on_hover_text("Ctrl+R").clicked() { self.read(false) }
            if w > 430.0 && widgets::icon(ui, ic::EXPORT, "Exportar (Ctrl+E)", false).clicked() { app.dialog = Some(Dialog::Export(Default::default())) }
            if w > 520.0 && widgets::icon(ui, ic::PRINTER, "Imprimir (Ctrl+P)", false).clicked() { self.ask(|app, _| app.print()) }
            if widgets::icon(ui, ic::CORNERS_OUT, "Ver sólo la hoja (F)", false).clicked() { self.zen = !self.zen }
            let tone = app.set.paper.min(2) as usize;
            if widgets::icon(ui, PAPERS[tone].0, &format!("{}. Clic para cambiar", PAPERS[tone].1), tone != 0).clicked() {
                app.set.paper = (tone as u8 + 1) % 3;
                app.save_settings();
            }
            if widgets::icon(ui, ic::MAGNIFYING_GLASS, "Buscar (Ctrl+F)", self.finder.open).clicked() { if self.finder.open { self.found() } else { self.seek() } }
            ui.min_rect().left()
        });
        let left = Rect::from_min_max(inner.min, pos2(right - 10.0, inner.bottom()));
        ui.float(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            if small && widgets::icon(ui, ic::HOUSE, "Inicio", false).clicked() { self.ask(|app, _| app.screen = Screen::Home) }
            ui.add(egui::Label::new(egui::RichText::new(&self.doc.name).font(theme::display(17.0))).truncate().selectable(false));
        });
    }
}
