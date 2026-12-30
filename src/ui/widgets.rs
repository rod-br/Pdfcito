//! Botones, resortes y demás piezas propias.
use super::picker;
use super::theme::{self, body, mix, pal, strong};
use eframe::egui::{self, Align2, Color32, CornerRadius, Id, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

/// Resorte amortiguado: sigue a `target` con inercia. Devuelve el valor actual.
pub fn spring(ctx: &egui::Context, id: Id, target: f32, speed: f32, bounce: f32) -> f32 {
    if theme::calm() {
        return target;
    }
    let (mut x, mut v, last): (f32, f32, u64) = ctx.data(|d| d.get_temp(id)).unwrap_or((target, 0.0, 0));
    let frame = ctx.cumulative_pass_nr();
    if last == frame {
        return x;
    }
    step(&mut x, &mut v, target, dt(ctx), speed, bounce);
    if x != target {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, (x, v, frame)));
    x
}
pub fn dt(ctx: &egui::Context) -> f32 {
    ctx.input(|i| i.stable_dt).min(1.0 / 20.0)
}
/// Un paso de resorte. `bounce` 0 no rebota; 1 rebota mucho.
pub fn step(x: &mut f32, v: &mut f32, target: f32, dt: f32, speed: f32, bounce: f32) {
    if theme::calm() {
        (*x, *v) = (target, 0.0);
        return;
    }
    let damp = 2.0 * speed * (1.0 - bounce * 0.75);
    // Pasos cortos: estable aunque un cuadro tarde.
    let n = (dt / 0.004).ceil().max(1.0);
    for _ in 0..n as i32 {
        let h = dt / n;
        *v += ((target - *x) * speed * speed - *v * damp) * h;
        *x += *v * h;
    }
    let eps = target.abs().max(1.0) * 4e-4;
    if (*x - target).abs() < eps && v.abs() < eps * 20.0 {
        (*x, *v) = (target, 0.0);
    }
}
/// Avanza de 0 a 1 una sola vez desde que `id` aparece.
pub fn appear(ctx: &egui::Context, id: Id, delay: f32, time: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let born = ctx.data_mut(|d| *d.get_temp_mut_or(id, now));
    if theme::calm() {
        return 1.0;
    }
    let t = ((now - born) as f32 - delay) / time;
    if t < 1.0 {
        ctx.request_repaint();
    }
    ease(t.clamp(0.0, 1.0))
}
pub fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(4)
}

/// Cuánto lugar da la ventana: decide qué queda fijo, qué se pliega y qué va abajo.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Room {
    Small,
    Medium,
    Wide,
}
pub fn room(ctx: &egui::Context) -> Room {
    match ctx.content_rect().width() { 0.0..700.0 => Room::Small, 700.0..1080.0 => Room::Medium, _ => Room::Wide }
}

pub fn scaled(r: Rect, k: f32) -> Rect {
    Rect::from_center_size(r.center(), r.size() * k)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Primary,
    Soft,
    Ghost,
    Danger,
}

/// Onda que nace donde se hizo clic.
pub fn ripple(ui: &Ui, r: &Response, rect: Rect, color: Color32, radius: u8) {
    let id = r.id.with("onda");
    let now = ui.input(|i| i.time);
    if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed()) {
        if let Some(p) = r.interact_pointer_pos() {
            ui.data_mut(|d| d.insert_temp(id, (p, now)));
        }
    }
    let Some((p, t0)) = ui.data(|d| d.get_temp::<(Pos2, f64)>(id)) else { return };
    let t = ((now - t0) / 0.5) as f32;
    if !(0.0..1.0).contains(&t) || theme::calm() {
        return;
    }
    let max = rect.width().hypot(rect.height());
    let clip = ui.painter().with_clip_rect(rect.shrink(radius as f32 * 0.12).intersect(ui.clip_rect()));
    clip.circle_filled(p, max * ease(t), color.gamma_multiply(0.22 * (1.0 - t)));
    ui.ctx().request_repaint();
}

pub fn button(ui: &mut Ui, icon: &str, text: &str, look: Look) -> Response {
    button_sized(ui, icon, text, look, 0.0)
}

pub fn button_sized(ui: &mut Ui, icon: &str, text: &str, look: Look, width: f32) -> Response {
    let p = pal();
    let on = ui.is_enabled();
    let g = ui.painter().layout_no_wrap(text.into(), strong(14.0), Color32::PLACEHOLDER);
    let i = (!icon.is_empty()).then(|| ui.painter().layout_no_wrap(icon.into(), body(17.0), Color32::PLACEHOLDER));
    let gap = if i.is_some() && !text.is_empty() { 7.0 } else { 0.0 };
    let content = g.size().x + i.as_ref().map_or(0.0, |i| i.size().x) + gap;
    let (rect, r) = ui.allocate_exact_size(vec2((content + 28.0).max(width), 36.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, text));
    let hover = spring(ui.ctx(), r.id.with("h"), (r.hovered() && on) as u8 as f32, 26.0, 0.0);
    let press = spring(ui.ctx(), r.id.with("p"), (r.is_pointer_button_down_on() && on) as u8 as f32, 40.0, 0.45);
    let (bg, fg) = match look {
        Look::Primary => (mix(p.red, p.ink, hover * 0.14), Color32::WHITE),
        Look::Danger => (mix(p.red_soft, p.red, hover * 0.22), p.red),
        Look::Soft => (mix(p.sunken, p.hover, hover), p.ink),
        Look::Ghost => (p.hover.gamma_multiply(hover), p.ink),
    };
    // Apagado: gris y legible, sin importar el estilo.
    let (bg, fg) = if on { (bg, fg) } else { (if look == Look::Ghost { Color32::TRANSPARENT } else { p.hover }, p.ink) };
    let rect = scaled(rect, 1.0 - press * 0.035).translate(vec2(0.0, -hover * 1.0));
    let paint = ui.painter();
    if look == Look::Primary && on {
        paint.add(egui::Shadow { offset: [0, 3 + (hover * 3.0) as i8], blur: 12 + (hover * 6.0) as u8, spread: 0, color: p.red.gamma_multiply(0.28) }.as_shape(rect, 10));
    }
    paint.rect(rect, 10, bg, if look == Look::Soft { Stroke::new(1.0, p.line) } else { Stroke::NONE }, StrokeKind::Inside);
    ripple(ui, &r, rect, if look == Look::Primary { Color32::WHITE } else { p.ink }, 10);
    focus_ring(ui, &r, rect, 10.0);
    let paint = ui.painter();
    let mut x = rect.center().x - content / 2.0;
    if let Some(i) = i {
        paint.galley(pos2(x, rect.center().y - i.size().y / 2.0), i.clone(), fg);
        x += i.size().x + gap;
    }
    paint.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, fg);
    if on { r.on_hover_cursor(egui::CursorIcon::PointingHand) } else { r }
}

pub fn focus_ring(ui: &Ui, r: &Response, rect: Rect, radius: f32) {
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(3.0), radius + 3.0, Stroke::new(2.0, pal().blue), StrokeKind::Inside);
    }
}

/// Botón cuadrado de ícono. `active` lo deja marcado.
pub fn icon(ui: &mut Ui, glyph: &str, tip: &str, active: bool) -> Response {
    icon_sized(ui, glyph, tip, active, 34.0)
}
pub fn icon_sized(ui: &mut Ui, glyph: &str, tip: &str, active: bool, size: f32) -> Response {
    let p = pal();
    let on = ui.is_enabled();
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, tip));
    let h = spring(ui.ctx(), r.id.with("h"), (r.hovered() && on) as u8 as f32, 28.0, 0.0);
    let a = spring(ui.ctx(), r.id.with("a"), active as u8 as f32, 24.0, 0.0);
    let press = spring(ui.ctx(), r.id.with("p"), (r.is_pointer_button_down_on() && on) as u8 as f32, 40.0, 0.5);
    let bg = mix(p.hover.gamma_multiply(h), p.blue_soft, a);
    ui.painter().rect_filled(scaled(rect, 1.0 - press * 0.08), 9, bg);
    ripple(ui, &r, rect, p.ink, 9);
    focus_ring(ui, &r, rect, 9.0);
    let fg = mix(mix(p.muted, p.ink, h.max(0.35)), p.blue, a).gamma_multiply(if on { 1.0 } else { 0.35 });
    let k = 1.0 + h * 0.07 - press * 0.1;
    let font = if a > 0.5 { theme::filled(size * 0.56 * k) } else { body(size * 0.56 * k) };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, font, fg);
    let r = r.on_hover_text(tip);
    if on { r.on_hover_cursor(egui::CursorIcon::PointingHand) } else { r }
}

/// Selector de opciones con una pastilla que se desliza.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, &str)]) -> bool {
    segments(ui, id, value, options, 40.0)
}
/// Solapas: ocupan todo el ancho.
pub fn tabs<T: PartialEq + Copy>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, &str)]) -> bool {
    segments(ui, id, value, options, f32::MAX)
}
fn segments<T: PartialEq + Copy>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, &str)], most: f32) -> bool {
    let p = pal();
    let font = strong(13.0);
    let widths: Vec<f32> = options.iter().map(|(_, t)| ui.painter().layout_no_wrap(t.to_string(), font.clone(), p.ink).size().x + 22.0).collect();
    let natural: f32 = widths.iter().sum();
    let grow = ((ui.available_width() - 6.0 - natural) / options.len() as f32).clamp(0.0, most);
    let (rect, _) = ui.allocate_exact_size(vec2(natural + grow * options.len() as f32 + 6.0, 34.0), Sense::hover());
    ui.painter().rect_filled(rect, 10, p.sunken);
    let mut x = rect.left() + 3.0;
    let mut changed = false;
    let mut cells = vec![];
    for ((v, t), w) in options.iter().zip(&widths) {
        let cell = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(w + grow, 28.0));
        x += w + grow;
        let r = ui.interact(cell, ui.scope_id().with((id, *t)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, *value == *v, *t));
        if r.clicked() && *value != *v {
            *value = *v;
            changed = true;
        }
        cells.push((cell, *v, *t, r));
    }
    if let Some((c, ..)) = cells.iter().find(|c| c.1 == *value) {
        let id = ui.scope_id().with(id);
        let l = spring(ui.ctx(), id.with("x"), c.left() - rect.left(), 22.0, 0.25) + rect.left();
        let w = spring(ui.ctx(), id.with("w"), c.width(), 22.0, 0.25);
        let pill = Rect::from_min_size(pos2(l, c.top()), vec2(w, c.height()));
        ui.painter().add(theme::shadow(8, 2, 0.12).as_shape(pill, 8));
        ui.painter().rect_filled(pill, 8, mix(p.surface, p.hover, p.t));
    }
    for (c, v, t, r) in &cells {
        focus_ring(ui, r, *c, 8.0);
        let fg = if *v == *value { p.ink } else { mix(p.muted, p.ink, r.hovered() as u8 as f32 * 0.6) };
        ui.painter().text(c.center(), Align2::CENTER_CENTER, t, font.clone(), fg);
    }
    changed
}

pub fn toggle(ui: &mut Ui, value: &mut bool, text: &str) -> Response {
    let p = pal();
    let g = ui.painter().layout_no_wrap(text.into(), body(14.0), p.ink);
    let (rect, mut r) = ui.allocate_exact_size(vec2(ui.available_width().min(g.size().x + 60.0).max(50.0), 28.0), Sense::click());
    if r.clicked() {
        *value = !*value;
        r.mark_changed();
    }
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *value, text));
    let t = spring(ui.ctx(), r.id, *value as u8 as f32, 24.0, 0.25);
    let track = Rect::from_center_size(pos2(rect.left() + 19.0, rect.center().y), vec2(36.0, 21.0));
    ui.painter().rect_filled(track, 11, mix(mix(p.line, p.muted, 0.35), p.blue, t));
    let stretch = if r.is_pointer_button_down_on() { 3.0 } else { 0.0 };
    let x = egui::lerp(track.left() + 10.5..=track.right() - 10.5, t);
    ui.painter().rect_filled(Rect::from_center_size(pos2(x, track.center().y), vec2(15.0 + stretch, 15.0)), 8, Color32::WHITE);
    focus_ring(ui, &r, track, 11.0);
    ui.painter().galley(pos2(rect.left() + 47.0, rect.center().y - g.size().y / 2.0), g, p.ink);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Control deslizante con etiqueta arriba y valor a la derecha. Doble clic vuelve al valor inicial.
pub fn slider(ui: &mut Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, initial: f32, show: impl Fn(f32) -> String) -> Response {
    let p = pal();
    let w = ui.available_width();
    let (rect, mut r) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    let track = Rect::from_min_max(pos2(rect.left() + 8.0, rect.bottom() - 13.0), pos2(rect.right() - 8.0, rect.bottom() - 8.0));
    if r.double_clicked() {
        *v = initial;
        r.mark_changed();
    } else if let Some(pt) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
        *v = lo + ((pt.x - track.left()) / track.width()).clamp(0.0, 1.0) * (hi - lo);
        r.mark_changed();
    }
    if r.has_focus() {
        let d = ui.input(|i| i.num_presses(egui::Key::ArrowRight) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32);
        if d != 0.0 {
            *v = (*v + d * (hi - lo) / 50.0).clamp(lo, hi);
            r.mark_changed();
        }
    }
    r.widget_info(|| egui::WidgetInfo::slider(true, *v as f64, label));
    let t = |v: f32| ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    let x = egui::lerp(track.left()..=track.right(), t(*v));
    let x0 = egui::lerp(track.left()..=track.right(), t(initial.min(hi).max(lo)));
    ui.painter().text(rect.left_top() + vec2(0.0, 2.0), Align2::LEFT_TOP, label, body(13.0), p.muted);
    ui.painter().text(rect.right_top() + vec2(0.0, 2.0), Align2::RIGHT_TOP, show(*v), strong(13.0), p.ink);
    ui.painter().rect_filled(track, 3, p.line);
    let from = if initial > lo { x0 } else { track.left() };
    ui.painter().rect_filled(Rect::from_min_max(pos2(from.min(x), track.top()), pos2(from.max(x), track.bottom())), 3, p.blue);
    let k = spring(ui.ctx(), r.id, if r.dragged() { 1.25 } else if r.hovered() { 1.1 } else { 1.0 }, 26.0, 0.4);
    let c = pos2(x, track.center().y);
    ui.painter().add(theme::shadow(6, 2, 0.25).as_shape(Rect::from_center_size(c, Vec2::splat(15.0 * k)), 9));
    ui.painter().circle(c, 7.5 * k, Color32::WHITE, Stroke::new(2.0, p.blue));
    focus_ring(ui, &r, rect, 8.0);
    r.on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
}

pub const SWATCHES: [[u8; 3]; 8] = [
    [24, 26, 32], [255, 255, 255], [220, 45, 32], [245, 140, 30], [255, 214, 64], [30, 150, 90], [42, 85, 229], [125, 60, 190],
];

/// Quién espera el color del cuentagotas, y lo que se eligió para él.
#[derive(Clone, Default)]
pub struct Dropper {
    pub wants: Option<Id>,
    pub got: Option<(Id, [u8; 3])>,
}
impl Dropper {
    pub fn with<R>(ctx: &egui::Context, f: impl FnOnce(&mut Dropper) -> R) -> R {
        ctx.data_mut(|d| f(d.get_temp_mut_or_default(Id::unique("cuentagotas"))))
    }
}

/// Fila de colores, un selector libre y el cuentagotas.
pub fn colors(ui: &mut Ui, id: &str, v: &mut [u8; 3]) -> bool {
    let p = pal();
    let mut changed = false;
    let me = Id::unique(("color", id));
    if let Some(c) = Dropper::with(ui.ctx(), |d| d.got.take_if(|g| g.0 == me)) {
        *v = c.1;
        changed = true;
    }
    let own = !SWATCHES.contains(v);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = ((ui.available_width() - 8.0 * 22.0 - 26.0 - 24.0) / 9.0).clamp(1.0, 5.0);
        for (i, s) in SWATCHES.iter().enumerate() {
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
            let on = s == v;
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Color {}", i + 1)));
            let k = spring(ui.ctx(), ui.scope_id().with((id, i)), if on { 1.0 } else if r.hovered() { 0.95 } else { 0.82 }, 28.0, 0.5);
            ui.painter().circle(rect.center(), 10.0 * k, rgb(*s), Stroke::new(1.0, mix(p.line, p.ink, 0.2)));
            if on {
                ui.painter().circle_stroke(rect.center(), 11.5, Stroke::new(2.0, p.blue));
            }
            focus_ring(ui, &r, rect, 11.0);
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *v = *s;
                changed = true;
            }
        }
        let w = picker::wheel(ui, *v, 26.0);
        if own { ui.painter().circle_stroke(w.rect.center(), 13.5, Stroke::new(2.0, p.blue)); }
        let key = me.with("abierto");
        let shown = picker::popup(&w).show(|ui| changed |= picker::panel(ui, me, v)).is_some();
        // Al cerrar, el color elegido queda entre los últimos.
        if ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) && !shown && own { picker::remember(ui.ctx(), *v) }
        ui.data_mut(|d| d.insert_temp(key, shown));
        if icon_sized(ui, egui_phosphor::regular::EYEDROPPER, "Tomar un color de la pantalla", false, 24.0).clicked() { Dropper::with(ui.ctx(), |d| d.wants = Some(me)) }
    });
    changed
}

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn title(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(display_small()));
}
fn display_small() -> egui::FontId {
    theme::display(17.0)
}
pub fn muted(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.label(egui::RichText::new(text).color(pal().muted).size(13.0))
}
pub fn field(ui: &mut Ui, label: &str, v: &mut String, hint: &str) -> Response {
    muted(ui, label);
    ui.add(egui::TextEdit::singleline(v).hint_text(hint).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)))
}

/// Parte de un panel que se pliega.
pub fn section(ui: &mut Ui, id: &str, name: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    let p = pal();
    let key = Id::unique(("seccion", id));
    let mut on = ui.data_mut(|d| *d.get_temp_mut_or(key, open));
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    if resp.clicked() {
        on = !on;
        ui.data_mut(|d| d.insert_temp(key, on));
    }
    let h = spring(ui.ctx(), key.with("h"), resp.hovered() as u8 as f32, 26.0, 0.0);
    let t = spring(ui.ctx(), key.with("t"), on as u8 as f32, 20.0, 0.0);
    ui.painter().rect_filled(r.expand2(vec2(8.0, 0.0)), 8, p.hover.gamma_multiply(h * 0.8));
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, strong(14.0), p.ink);
    caret(ui, pos2(r.right() - 9.0, r.center().y), t, p.muted);
    focus_ring(ui, &resp, r, 8.0);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    fold(ui, key, t, add);
}
/// Flechita que gira: a la derecha cerrada, hacia abajo abierta.
pub fn caret(ui: &Ui, at: Pos2, t: f32, c: Color32) {
    let d = Vec2::angled(t * std::f32::consts::FRAC_PI_2);
    let n = d.rot90();
    ui.painter().add(Shape::line(vec![at - d * 2.6 - n * 4.2, at + d * 2.6, at - d * 2.6 + n * 4.2], Stroke::new(1.8, c)));
}
/// Contenido que se abre como una persiana. `t` de 0 (cerrado) a 1.
pub fn fold(ui: &mut Ui, key: Id, t: f32, add: impl FnOnce(&mut Ui)) {
    if t <= 0.001 { return }
    let was: f32 = ui.data(|d| d.get_temp(key.with("alto"))).unwrap_or(0.0);
    let at = ui.cursor().min;
    let w = ui.available_width();
    let clip = ui.clip_rect().intersect(Rect::from_min_size(at - vec2(14.0, 4.0), vec2(w + 28.0, was * t.min(1.0) + 6.0)));
    let real = ui.float(egui::UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(w, 4000.0))).id_salt(key), |ui| {
        ui.set_clip_rect(clip);
        ui.multiply_opacity(t.clamp(0.0, 1.0));
        add(ui);
        ui.min_rect().bottom() - at.y
    });
    if (real - was).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(key.with("alto"), real));
        ui.ctx().request_repaint();
    }
    ui.allocate_space(vec2(w, (real * t).max(0.0)));
}

/// Renglón de un menú, con su ícono y su atajo.
pub fn item(ui: &mut Ui, glyph: &str, text: &str, keys: &str, on: bool) -> bool {
    let p = pal();
    let long = |t: &str, s: f32| ui.painter().layout_no_wrap(t.into(), body(s), p.ink).size().x;
    let w = ui.available_width().max(long(text, 14.0) + 42.0 + if keys.is_empty() { 0.0 } else { long(keys, 12.0) + 14.0 });
    let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), if on { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, text));
    let h = spring(ui.ctx(), resp.id.with("h"), (resp.hovered() && on) as u8 as f32, 34.0, 0.0);
    ui.painter().rect_filled(r, 8, p.blue_soft.gamma_multiply(h));
    let fg = mix(p.ink, p.blue, h).gamma_multiply(if on { 1.0 } else { 0.38 });
    ui.painter().text(pos2(r.left() + 17.0, r.center().y), Align2::CENTER_CENTER, glyph, body(16.0 + h), fg);
    ui.painter().text(pos2(r.left() + 33.0 + h * 2.0, r.center().y), Align2::LEFT_CENTER, text, body(14.0), fg);
    ui.painter().text(pos2(r.right() - 9.0, r.center().y), Align2::RIGHT_CENTER, keys, body(12.0), p.muted.gamma_multiply(if on { 0.9 } else { 0.4 }));
    focus_ring(ui, &resp, r, 8.0);
    let hit = resp.clicked();
    if hit { ui.close() }
    hit
}
/// Menú con aire de la casa.
pub fn menu_look(ui: &mut Ui, width: f32) {
    ui.set_width(width);
    ui.spacing_mut().item_spacing.y = 1.0;
}

/// Número que se arrastra, con su etiqueta adentro.
pub fn number(ui: &mut Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, unit: &str, width: f32) -> bool {
    let p = pal();
    let (r, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    ui.painter().rect(r, 9, p.sunken, Stroke::new(1.0, p.line), StrokeKind::Inside);
    ui.painter().text(pos2(r.left() + 9.0, r.center().y), Align2::LEFT_CENTER, label, body(12.5), p.muted);
    let g = ui.painter().layout_no_wrap(label.into(), body(12.5), p.muted).size().x;
    let inner = Rect::from_min_max(pos2(r.left() + 11.0 + g, r.top() + 1.0), pos2(r.right() - 1.0, r.bottom() - 1.0));
    ui.float(egui::UiBuilder::new().max_rect(inner).id_salt(("num", label)), |ui| {
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
        ui.spacing_mut().button_padding = vec2(2.0, 2.0);
        // Los porcentajes van enteros y se recorren en un gesto corto.
        let (speed, decimals) = if unit.contains('%') { (0.7, 0) } else { (((range.end() - range.start()) / 600.0).clamp(0.05, 1.0), 1) };
        ui.put(inner, egui::DragValue::new(v).speed(speed).max_decimals(decimals).custom_formatter(|v, _| short(v as f32)).suffix(unit).range(range)).changed()
    })
}

/// Cartelito al costado de un botón, con su tecla. `out` dice para qué lado sale.
pub fn hint(ui: &Ui, r: &Response, name: &str, key: &str, out: Vec2) {
    #[derive(Clone, Copy)]
    struct Shown {
        who: Id,
        since: f64,
        last: f64,
    }
    if !r.hovered() || ui.input(|i| i.pointer.any_down()) { return }
    let id = Id::unique("cartel");
    let now = ui.input(|i| i.time);
    let mut s = ui.data(|d| d.get_temp::<Shown>(id)).unwrap_or(Shown { who: Id::NULL, since: now, last: -9.0 });
    if s.who != r.id {
        // Si recién se estaba viendo otro, este sale sin espera.
        s = Shown { who: r.id, since: if now - s.last < 0.35 { now - 0.35 } else { now }, ..s };
    }
    let t = ((now - s.since - 0.35) / 0.16) as f32;
    ui.ctx().request_repaint();
    if t > 0.0 { s.last = now }
    ui.data_mut(|d| d.insert_temp(id, s));
    if t <= 0.0 { return }
    let t = if theme::calm() { 1.0 } else { ease(t.min(1.0)) };
    let p = pal();
    let mut q = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, id));
    q.set_opacity(t);
    let g = q.layout_no_wrap(name.into(), strong(13.0), p.surface);
    let k = (!key.is_empty()).then(|| q.layout_no_wrap(key.into(), strong(11.0), p.surface));
    let kw = k.as_ref().map_or(0.0, |k| k.size().x.max(9.0) + 20.0);
    let size = vec2(g.size().x + kw + 22.0, 30.0);
    let at = r.rect.center() + out * ((r.rect.size() + size) / 2.0 * out.abs() + Vec2::splat(12.0 - 8.0 * (1.0 - t))).dot(out.abs());
    let screen = ui.ctx().content_rect().shrink(6.0);
    let b = Rect::from_center_size(at, size);
    let b = b.translate(vec2((screen.left() - b.left()).max(0.0) - (b.right() - screen.right()).max(0.0), 0.0));
    q.add(theme::shadow(14, 4, 0.2).as_shape(b, 9));
    q.rect_filled(b, 9, p.ink);
    q.galley(pos2(b.left() + 11.0, b.center().y - g.size().y / 2.0), g.clone(), p.surface);
    if let Some(k) = k {
        let c = Rect::from_min_max(pos2(b.right() - kw - 1.0, b.top() + 6.0), pos2(b.right() - 6.0, b.bottom() - 6.0));
        q.rect_filled(c, 5, mix(p.ink, p.surface, 0.22));
        q.galley(c.center() - k.size() / 2.0, k, p.surface);
    }
}

/// Un número con un decimal, si hace falta.
pub fn short(v: f32) -> String {
    if (v - v.round()).abs() < 0.05 { format!("{:.0}", v.round() + 0.0) } else { format!("{v:.1}") }
}

/// Texto en el que las cifras que cambian ruedan, como un cuentakilómetros.
pub fn rolling(ui: &Ui, id: Id, at: Pos2, text: &str, font: egui::FontId, c: Color32) {
    #[derive(Clone, Default)]
    struct Roll {
        now: String,
        old: String,
        born: f64,
        up: bool,
    }
    let now = ui.input(|i| i.time);
    let mut r: Roll = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if r.now != text {
        let num = |s: &str| s.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().unwrap_or(0);
        r = Roll { up: num(text) > num(&r.now), old: std::mem::replace(&mut r.now, text.into()), born: if r.now.is_empty() || theme::calm() { -9.0 } else { now }, ..r };
        r.now = text.into();
        ui.data_mut(|d| d.insert_temp(id, r.clone()));
    }
    let t = ease((((now - r.born) / 0.3) as f32).clamp(0.0, 1.0));
    let full = ui.painter().layout_no_wrap(text.into(), font.clone(), c);
    let size = full.size();
    let o = at - size / 2.0;
    if t >= 1.0 { ui.painter().galley(o, full, c); return }
    ui.ctx().request_repaint();
    let clip = ui.painter().with_clip_rect(Rect::from_min_size(o, size).expand2(vec2(4.0, 0.0)).intersect(ui.clip_rect()));
    // Las cifras se comparan desde la derecha, que es donde cambian.
    let old: Vec<char> = r.old.chars().rev().collect();
    let n = text.chars().count();
    let dir = if r.up { 1.0 } else { -1.0 };
    let mut x = o.x;
    for (i, ch) in text.chars().enumerate() {
        let g = clip.layout_no_wrap(ch.into(), font.clone(), c);
        let w = g.size().x;
        let was = old.get(n - 1 - i).copied();
        if was == Some(ch) {
            clip.galley(pos2(x, o.y), g, c);
        } else {
            let h = size.y;
            clip.galley(pos2(x, o.y + dir * h * (1.0 - t)), g, c.gamma_multiply(t));
            if let Some(w) = was { clip.text(pos2(x, o.y - dir * h * t), Align2::LEFT_TOP, w, font.clone(), c.gamma_multiply(1.0 - t)); }
        }
        x += w;
    }
}

/// Ojo que parpadea. `t` 1 es abierto y 0 cerrado.
pub fn eye(p: &egui::Painter, c: Pos2, s: f32, t: f32, col: Color32) {
    let (w, h) = (s * 0.5, s * 0.33);
    let st = Stroke::new((s * 0.09).max(1.3), col);
    let lid = |k: f32| -> Vec<Pos2> { (0..=14).map(|i| { let u = i as f32 / 7.0 - 1.0; c + vec2(u * w, k * h * (1.0 - u * u)) }).collect() };
    let t = t.clamp(0.0, 1.0);
    p.add(Shape::line(lid(0.7 + 0.3 * t), st));
    p.add(Shape::line(lid(0.7 - 1.7 * t), st));
    if t > 0.2 { p.circle_filled(c + vec2(0.0, (1.0 - t) * h * 0.5), s * 0.145 * (t * 1.3).min(1.0), col); }
    let lash = 1.0 - t * 2.0;
    if lash > 0.0 {
        for u in [-0.55f32, 0.0, 0.55] {
            let q = c + vec2(u * w, 0.7 * h * (1.0 - u * u));
            p.line_segment([q, q + vec2(u * 0.5, 0.9) * s * 0.17 * lash], st);
        }
    }
}
/// Candado al que se le levanta el arco. `t` 1 es cerrado.
pub fn padlock(p: &egui::Painter, c: Pos2, s: f32, t: f32, col: Color32) {
    let body = Rect::from_center_size(c + vec2(0.0, s * 0.15), vec2(s * 0.64, s * 0.46));
    let (r, up) = (s * 0.19, (1.0 - t) * s * 0.13);
    let o = pos2(c.x, body.top() - s * 0.1 - up);
    let mut v = vec![pos2(o.x - r, body.top() + 1.0)];
    v.extend((0..=10).map(|i| o + Vec2::angled(std::f32::consts::PI * (1.0 + i as f32 / 10.0)) * r));
    v.push(pos2(o.x + r, o.y + (s * 0.1 + 1.0) * t + s * 0.05 * (1.0 - t)));
    p.add(Shape::line(v, Stroke::new((s * 0.1).max(1.3), col)));
    p.rect_filled(body, s * 0.11, col);
}

/// Superficie elevada.
pub fn card() -> egui::Frame {
    let p = pal();
    egui::Frame::new().fill(p.surface).corner_radius(CornerRadius::same(14)).stroke(Stroke::new(1.0, p.line)).inner_margin(14.0).shadow(theme::shadow(16, 4, 0.07))
}

/// Contorno punteado que camina.
pub fn marching(ui: &Ui, rect: Rect, radius: f32, stroke: Stroke, speed: f32) {
    let mut pts = vec![];
    for (c, a0) in [
        (rect.right_top() + vec2(-radius, radius), -90.0f32),
        (rect.right_bottom() + vec2(-radius, -radius), 0.0),
        (rect.left_bottom() + vec2(radius, -radius), 90.0),
        (rect.left_top() + vec2(radius, radius), 180.0),
    ] {
        for i in 0..=8 {
            pts.push(c + Vec2::angled((a0 + 90.0 * i as f32 / 8.0).to_radians()) * radius);
        }
    }
    pts.push(pts[0]);
    let off = if theme::calm() { 0.0 } else { (ui.input(|i| i.time) as f32 * speed).rem_euclid(18.0) };
    ui.painter().extend(Shape::dashed_line_with_offset(&pts, stroke, &[10.0], &[8.0], off));
}

/// Poner algo en un rectángulo fijo sin correr lo que viene después.
pub trait Float {
    fn float<R>(&mut self, b: egui::UiBuilder, add: impl FnOnce(&mut Ui) -> R) -> R;
}
impl Float for Ui {
    fn float<R>(&mut self, b: egui::UiBuilder, add: impl FnOnce(&mut Ui) -> R) -> R {
        add(&mut self.new_child(b))
    }
}
