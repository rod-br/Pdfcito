//! Historial: qué se hizo en cada paso, dicho en criollo, y la lista para volver a cualquiera.
use super::*;
use std::collections::BTreeSet;

/// Lo que se puede deshacer.
#[derive(Clone, PartialEq)]
pub struct State {
    pub pages: Vec<Page>,
    pub meta: Meta,
    pub name: String,
    pub native: Vec<Native>,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Label {
    pub glyph: &'static str,
    pub text: String,
}
fn say(glyph: &'static str, text: impl Into<String>) -> Label {
    Label { glyph, text: text.into() }
}

pub fn glyph(k: &Kind) -> &'static str {
    match k {
        Kind::Text { .. } => ic::TEXT_T,
        Kind::Image { .. } => ic::IMAGE,
        Kind::Shape { shape, .. } => shape_glyph(*shape),
        Kind::Ink { .. } => ic::SCRIBBLE,
        Kind::Highlight { .. } => ic::HIGHLIGHTER,
        Kind::Redact => ic::EYE_SLASH,
        Kind::Object { .. } => ic::CUBE,
        Kind::Adjust { .. } => ic::CIRCLE_HALF,
    }
}
pub fn shape_glyph(s: ShapeKind) -> &'static str {
    match s {
        ShapeKind::Rect => ic::RECTANGLE,
        ShapeKind::Ellipse => ic::CIRCLE,
        ShapeKind::Line => ic::LINE_SEGMENT,
        ShapeKind::Arrow => ic::ARROW_UP_RIGHT,
        ShapeKind::Check => ic::CHECK,
        ShapeKind::Cross => ic::X,
    }
}
fn hojas(n: usize) -> String {
    if n == 1 { "hoja".into() } else { format!("{n} hojas") }
}
fn named(e: &Element) -> String {
    if e.name.is_empty() { e.label().to_lowercase() } else { format!("«{}»", e.name) }
}
/// Junta el nombre de lo que cambió: uno por su nombre, varios por cantidad.
fn which(v: &[&Element]) -> String {
    match v {
        [e] => named(e),
        [a, ..] if v.iter().all(|e| e.label() == a.label()) => format!("{} capas de {}", v.len(), a.label().to_lowercase()),
        _ => format!("{} capas", v.len()),
    }
}

pub(super) fn describe(a: &State, b: &State) -> Label {
    if a.pages != b.pages { return of_pages(&a.pages, &b.pages) }
    if a.native != b.native {
        let d: Vec<_> = a.native.iter().zip(&b.native).filter(|(x, y)| x.on != y.on).map(|(_, y)| y).collect();
        return match d[..] {
            [n] => say(if n.on { ic::EYE } else { ic::EYE_CLOSED }, format!("{} «{}»", if n.on { "Mostrar" } else { "Ocultar" }, n.name)),
            _ => say(ic::EYE, "Capas del PDF"),
        };
    }
    if a.meta != b.meta { return say(ic::INFO, "Título y autor") }
    say(ic::PENCIL_LINE, "Cambiar el nombre")
}

fn of_pages(a: &[Page], b: &[Page]) -> Label {
    let ids = |v: &[Page]| v.iter().map(|p| p.id).collect::<Vec<_>>();
    let (ia, ib) = (ids(a), ids(b));
    let (sa, sb): (BTreeSet<_>, BTreeSet<_>) = (ia.iter().collect(), ib.iter().collect());
    let (new, gone) = (sb.difference(&sa).count(), sa.difference(&sb).count());
    match (new, gone) {
        (0, 0) => {}
        (n, 0) => return say(ic::FILE_PLUS, format!("Agregar {}", hojas(n))),
        (0, n) => return say(ic::TRASH, format!("Borrar {}", hojas(n))),
        _ => return say(ic::FILES, "Cambiar las hojas"),
    }
    if ia != ib { return say(ic::ARROWS_DOWN_UP, "Reordenar las hojas") }
    let d: Vec<(&Page, &Page)> = a.iter().zip(b).filter(|(x, y)| x != y).collect();
    if let [(x, y)] = d[..] { return of_page(x, y) }
    let n = hojas(d.len());
    if d.iter().all(|(x, y)| x.turns != y.turns) { return say(ic::ARROW_CLOCKWISE, format!("Girar {n}")) }
    if d.iter().all(|(x, y)| x.size != y.size) { return say(ic::RESIZE, format!("Cambiar el tamaño de {n}")) }
    if d.iter().all(|(x, y)| x.elements.len() < y.elements.len()) {
        let e = d[0].1.elements.last().unwrap();
        return say(glyph(&e.kind), format!("Poner {} en {n}", named(e)));
    }
    say(ic::FILES, format!("Cambiar {n}"))
}

fn of_page(a: &Page, b: &Page) -> Label {
    if a.turns != b.turns { return say(ic::ARROW_CLOCKWISE, "Girar la hoja") }
    if a.size != b.size { return if a.xf.s == b.xf.s { say(ic::CROP, "Recortar la hoja") } else { say(ic::RESIZE, "Cambiar el tamaño de la hoja") } }
    if a.kind != b.kind { return say(ic::IMAGE, "Acomodar la foto") }
    let has = |p: &Page, id: u64| p.elements.iter().any(|e| e.id == id);
    let new: Vec<_> = b.elements.iter().filter(|e| !has(a, e.id)).collect();
    let gone: Vec<_> = a.elements.iter().filter(|e| !has(b, e.id)).collect();
    if !new.is_empty() {
        if gone.is_empty() && new.iter().all(|e| matches!(e.kind, Kind::Object { .. })) && a.edits != b.edits { return say(ic::STACK_PLUS, "Soltar del PDF como capa") }
        if !gone.is_empty() { return say(ic::STACK, "Combinar capas") }
        // Cuando la fuente del PDF no trae alguna letra, el renglón viejo se va y entra un cuadro igual.
        let swapped = b.edits.iter().any(|y| y.delete && !a.edit(y.obj).is_some_and(|x| x.delete));
        if swapped && new.iter().all(|e| matches!(e.kind, Kind::Text { .. })) { return say(ic::TEXT_T, "Cambiar un texto del PDF") }
        return say(glyph(&new[0].kind), format!("Agregar {}", which(&new)));
    }
    if !gone.is_empty() { return say(ic::TRASH, format!("Borrar {}", which(&gone))) }
    if a.groups.len() != b.groups.len() { return if b.groups.len() > a.groups.len() { say(ic::FOLDER_PLUS, "Agrupar") } else { say(ic::FOLDER_MINUS, "Desagrupar") } }
    if a.groups != b.groups {
        let (x, y) = a.groups.iter().zip(&b.groups).find(|(x, y)| x != y).unwrap();
        if x.hidden != y.hidden { return say(if y.hidden { ic::EYE_CLOSED } else { ic::EYE }, format!("{} «{}»", if y.hidden { "Ocultar" } else { "Mostrar" }, y.name)) }
        if x.locked != y.locked { return say(if y.locked { ic::LOCK } else { ic::LOCK_OPEN }, format!("{} «{}»", if y.locked { "Trabar" } else { "Destrabar" }, y.name)) }
        return say(ic::FOLDER, "Renombrar la carpeta");
    }
    let order = |p: &Page| p.elements.iter().map(|e| (e.id, e.under, e.group)).collect::<Vec<_>>();
    if order(a) != order(b) { return say(ic::STACK, "Reordenar las capas") }
    let d: Vec<(&Element, &Element)> = a.elements.iter().zip(&b.elements).filter(|(x, y)| x != y).collect();
    if let Some((x, y)) = d.first() {
        let l = of_element(x, y);
        let names: Vec<_> = d.iter().map(|(_, y)| *y).collect();
        return say(l.0, format!("{} {}", l.1, which(&names)));
    }
    if a.base != b.base {
        let (x, y) = (&a.base, &b.base);
        return if x.hidden != y.hidden { say(if y.hidden { ic::EYE_CLOSED } else { ic::EYE }, if y.hidden { "Ocultar el contenido original" } else { "Mostrar el contenido original" }) }
            else if x.locked != y.locked { say(ic::LOCK, if y.locked { "Trabar el contenido original" } else { "Destrabar el contenido original" }) }
            else if x.blend != y.blend { say(ic::CIRCLES_THREE, format!("Mezclar el original: {}", y.blend.name())) }
            else { say(ic::DROP_HALF, "Opacidad del contenido original") };
    }
    if a.bg != b.bg { return say(ic::PAINT_BUCKET, "Color del papel") }
    // Lo que queda son cambios en objetos del archivo.
    let none = |o: usize| ObjEdit::new(o);
    let mut d: Vec<(ObjEdit, ObjEdit)> = b.edits.iter().map(|y| (a.edit(y.obj).cloned().unwrap_or(none(y.obj)), y.clone())).collect();
    d.extend(a.edits.iter().filter(|x| b.edit(x.obj).is_none()).map(|x| (x.clone(), none(x.obj))));
    d.retain(|(x, y)| x != y);
    let n = if d.len() == 1 { "algo del PDF".to_string() } else { format!("{} cosas del PDF", d.len()) };
    let Some((x, y)) = d.first() else { return say(ic::PENCIL_SIMPLE, "Editar la hoja") };
    if x.delete != y.delete { return if y.delete { say(ic::TRASH, format!("Borrar {n}")) } else { say(ic::ARROW_COUNTER_CLOCKWISE, format!("Recuperar {n}")) } }
    if x.text != y.text { return say(ic::TEXT_T, "Cambiar un texto del PDF") }
    if x.hidden != y.hidden { return if y.hidden { say(ic::EYE_CLOSED, format!("Ocultar {n}")) } else { say(ic::EYE, format!("Mostrar {n}")) } }
    if x.angle != y.angle { return say(ic::ARROW_CLOCKWISE, format!("Girar {n}")) }
    if x.s != y.s { return say(ic::RESIZE, format!("Agrandar {n}")) }
    if x.d != y.d { return say(ic::ARROWS_OUT_CARDINAL, format!("Mover {n}")) }
    if x.color != y.color { return say(ic::PALETTE, format!("Pintar {n}")) }
    if x.opacity != y.opacity { return say(ic::DROP_HALF, format!("Opacidad de {n}")) }
    if x.blend != y.blend { return say(ic::CIRCLES_THREE, format!("Mezclar {n}: {}", y.blend.name())) }
    if x.locked != y.locked { return say(ic::LOCK, format!("{} {n}", if y.locked { "Trabar" } else { "Destrabar" })) }
    say(ic::PENCIL_LINE, format!("Renombrar {n}"))
}

fn of_element(x: &Element, y: &Element) -> (&'static str, String) {
    let s = |g: &'static str, t: &str| (g, t.to_string());
    if let (Kind::Text { text: a, style: p }, Kind::Text { text: b, style: q }) = (&x.kind, &y.kind) {
        if a != b { return s(ic::TEXT_T, "Escribir en") }
        if p.font != q.font { return s(ic::TEXT_AA, "Cambiar la letra de") }
        if p.color != q.color { return s(ic::PALETTE, "Pintar") }
        if p.size != q.size { return s(ic::TEXT_AA, "Tamaño de letra de") }
        if p != q { return s(ic::TEXT_AA, "Estilo de") }
    }
    if x.angle != y.angle { return s(ic::ARROW_CLOCKWISE, "Girar") }
    if (x.rect[2] - y.rect[2]).abs() > 0.01 || (x.rect[3] - y.rect[3]).abs() > 0.01 { return s(ic::RESIZE, "Cambiar el tamaño de") }
    if x.rect != y.rect { return s(ic::ARROWS_OUT_CARDINAL, "Mover") }
    if x.kind != y.kind { return s(ic::PALETTE, "Cambiar el estilo de") }
    if x.hidden != y.hidden { return if y.hidden { s(ic::EYE_CLOSED, "Ocultar") } else { s(ic::EYE, "Mostrar") } }
    if x.locked != y.locked { return if y.locked { s(ic::LOCK, "Trabar") } else { s(ic::LOCK_OPEN, "Destrabar") } }
    if x.opacity != y.opacity { return (ic::DROP_HALF, format!("Opacidad {:.0} % en", y.opacity * 100.0)) }
    if x.blend != y.blend { return (ic::CIRCLES_THREE, format!("{} en", y.mode().name())) }
    if x.shadow != y.shadow { return s(ic::DROP_SIMPLE, "Sombra de") }
    if x.round != y.round { return s(ic::CORNERS_OUT, "Esquinas de") }
    if x.border != y.border { return s(ic::FRAME_CORNERS, "Marco de") }
    if x.adjust != y.adjust { return s(ic::SLIDERS_HORIZONTAL, "Retocar") }
    s(ic::PENCIL_LINE, "Renombrar")
}

impl Editor {
    /// Vuelve (o avanza) hasta dejar `n` pasos hechos.
    pub fn jump(&mut self, n: usize) {
        while self.undo.len() > n { self.undo() }
        while self.undo.len() < n && !self.redo.is_empty() { self.redo() }
    }
    pub(super) fn history(&mut self, ui: &mut Ui) {
        let p = pal();
        let (done, total) = (self.undo.len(), self.undo.len() + self.redo.len() + 1);
        let row = 36.0;
        let mut go = None;
        egui::ScrollArea::vertical().id_salt("historial").auto_shrink(false).show_rows(ui, row, total, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = ui.available_width();
            let top = ui.cursor().top() - range.start as f32 * row;
            // La marca de «estás acá» resbala de un paso al otro.
            let a = spring(ui.ctx(), Id::unique("hist-a"), done as f32, 26.0, 0.2);
            let b = spring(ui.ctx(), Id::unique("hist-b"), done as f32, 17.0, 0.2);
            let pill = Rect::from_x_y_ranges(ui.cursor().left()..=ui.cursor().left() + w, top + a.min(b) * row + 2.0..=top + (a.max(b) + 1.0) * row - 2.0);
            ui.painter().rect_filled(pill, 10, p.blue_soft);
            for i in range {
                let (r, resp) = ui.allocate_exact_size(vec2(w, row), egui::Sense::click());
                let start = Label { glyph: ic::FLAG, text: if self.cut { "Lo más viejo que recuerdo".into() } else { "Como empezó".into() } };
                let l = match i { 0 => &start, i if i <= done => &self.undo[i - 1].1, i => &self.redo[total - 1 - i].1 };
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &l.text));
                let h = spring(ui.ctx(), Id::unique(("hist", i)), resp.hovered() as u8 as f32, 30.0, 0.0);
                if h > 0.01 && i != done { ui.painter().rect_filled(r.shrink2(vec2(0.0, 2.0)), 10, p.hover.gamma_multiply(h)); }
                let fg = if i == done { p.blue } else if i > done { p.muted.gamma_multiply(0.6) } else { p.ink };
                // Rayita que une los pasos.
                let x = r.left() + 18.0;
                if i > 0 { ui.painter().line_segment([pos2(x, r.top() - 5.0), pos2(x, r.top() + 5.0)], Stroke::new(1.5, if i > done { p.line } else { p.muted.gamma_multiply(0.5) })); }
                ui.painter().text(pos2(x, r.center().y), Align2::CENTER_CENTER, l.glyph, theme::body(16.0 + h), fg);
                let mut j = egui::text::LayoutJob::simple_singleline(l.text.clone(), if i == done { theme::strong(13.5) } else { theme::body(13.5) }, fg);
                j.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 44.0);
                let g = ui.painter().layout_job(j);
                ui.painter().galley(pos2(r.left() + 36.0 + h * 2.0, r.center().y - g.size().y / 2.0), g, fg);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { go = Some(i) }
            }
            if std::mem::replace(&mut self.seen_steps, total) != total { ui.scroll_to_rect(pill, None) }
        });
        if let Some(n) = go { self.jump(n) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steps_have_names() {
        let mut d = Doc::new("x");
        let mut p = d.blank(400.0, 400.0);
        for t in ["Hola", "Chau"] {
            let id = d.id();
            p.elements.push(Element::new(id, [10.0, 10.0, 80.0, 20.0], Kind::Text { text: t.into(), style: Default::default() }));
        }
        d.pages.push(p);
        let a = State { pages: d.pages.clone(), meta: d.meta.clone(), name: "x".into(), native: vec![] };
        let test = |f: &dyn Fn(&mut State), want: &str| {
            let mut b = a.clone();
            f(&mut b);
            assert_eq!(describe(&a, &b).text, want);
        };
        test(&|b| b.pages[0].elements[0].rect[0] += 5.0, "Mover texto");
        test(&|b| b.pages[0].elements.iter_mut().for_each(|e| e.rect[0] += 5.0), "Mover 2 capas de texto");
        test(&|b| b.pages[0].elements[1].opacity = 0.6, "Opacidad 60 % en texto");
        test(&|b| b.pages[0].elements[1].blend = Some(Blend::Multiply), "Multiplicar en texto");
        test(&|b| b.pages[0].elements.swap(0, 1), "Reordenar las capas");
        test(&|b| { b.pages[0].elements.pop(); }, "Borrar texto");
        test(&|b| b.pages[0].turns += 1, "Girar la hoja");
        test(&|b| b.pages[0].edit_mut(3).text = Some("a".into()), "Cambiar un texto del PDF");
        test(&|b| b.pages[0].edit_mut(3).delete = true, "Borrar algo del PDF");
        test(&|b| { b.pages.clear(); }, "Borrar hoja");
        test(&|b| b.name = "y".into(), "Cambiar el nombre");
    }
}
