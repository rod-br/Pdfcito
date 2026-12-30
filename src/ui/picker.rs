//! Selector de color propio y cuentagotas con lupa.
use super::blend;
use super::theme::{self, mix, pal};
use super::widgets::{self, Dropper, appear, rgb, spring};
use eframe::egui::{self, Color32, Id, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

/// Tono, saturación y brillo, los tres de 0 a 1.
pub fn to_hsv(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d == 0.0 { 0.0 } else if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h / 6.0, if hi > 0.0 { d / hi } else { 0.0 }, hi]
}
pub fn to_rgb([h, s, v]: [f32; 3]) -> [u8; 3] {
    let f = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    [f(5.0), f(3.0), f(1.0)]
}
pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}
pub fn from_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) { return None }
    let long: String = if s.len() == 3 { s.chars().flat_map(|c| [c, c]).collect() } else { s.into() };
    if long.len() != 6 { return None }
    let v = u32::from_str_radix(&long, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Botón redondo con el arco iris alrededor. El centro muestra el color en uso.
pub fn wheel(ui: &mut Ui, c: [u8; 3], size: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, "Otro color"));
    let h = spring(ui.ctx(), resp.id.with("rueda"), resp.hovered() as u8 as f32, 24.0, 0.45);
    let k = size * 0.44 * (1.0 + h * 0.08);
    let turn = h * 1.2;
    let mut m = Mesh::default();
    const N: u32 = 36;
    for i in 0..=N {
        let a = i as f32 / N as f32;
        let d = Vec2::angled(a * std::f32::consts::TAU + turn);
        let col = rgb(to_rgb([a, 0.82, 0.98]));
        m.colored_vertex(r.center() + d * k, col);
        m.colored_vertex(r.center() + d * k * 0.62, col);
        if i < N { for t in [[0, 1, 2], [1, 2, 3]] { m.add_triangle(i * 2 + t[0], i * 2 + t[1], i * 2 + t[2]) } }
    }
    let p = ui.painter();
    p.add(Shape::mesh(m));
    // Bordes suaves para la malla.
    p.circle_stroke(r.center(), k, Stroke::new(1.0, pal().surface.gamma_multiply(0.6)));
    p.circle(r.center(), k * 0.66, rgb(c), Stroke::new(1.5, pal().surface));
    widgets::focus_ring(ui, &resp, r, size / 2.0);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Otro color")
}

/// Tapa las esquinas de un degradado para que quede redondeado.
fn round_off(p: &egui::Painter, r: Rect, k: f32, bg: Color32) {
    for (c, a) in [(r.left_top(), 1.0f32), (r.right_top(), 1.5), (r.right_bottom(), 0.0), (r.left_bottom(), 0.5)] {
        let o = c + (r.center() - c).signum() * k;
        let mut m = Mesh::default();
        m.colored_vertex(c, bg);
        for i in 0..=8 { m.colored_vertex(o + Vec2::angled((a + i as f32 / 16.0) * std::f32::consts::PI) * k, bg) }
        for i in 0..8 { m.add_triangle(0, i + 1, i + 2) }
        p.add(Shape::mesh(m));
    }
}
trait Signum {
    fn signum(self) -> Vec2;
}
impl Signum for Vec2 {
    fn signum(self) -> Vec2 {
        vec2(self.x.signum(), self.y.signum())
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Hold {
    rgb: [u8; 3],
    hsv: [f32; 3],
}
fn recents(ctx: &egui::Context) -> Vec<[u8; 3]> {
    ctx.data(|d| d.get_temp(Id::unique("colores-recientes"))).unwrap_or_default()
}
/// Anota un color para tenerlo a mano en cualquier selector.
pub fn remember(ctx: &egui::Context, c: [u8; 3]) {
    let mut v = recents(ctx);
    v.retain(|x| *x != c);
    v.insert(0, c);
    v.truncate(9);
    ctx.data_mut(|d| d.insert_temp(Id::unique("colores-recientes"), v));
}

/// Ventanita que cuelga de un botón y queda abierta mientras se la usa.
pub fn popup(b: &Response) -> egui::Popup<'_> {
    egui::Popup::menu(b).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).frame(egui::Frame::popup(&b.ctx.global_style()).inner_margin(12)).gap(6.0)
}

/// Cuadro de saturación y brillo, tira de tonos, código y los últimos usados. `me` es quien recibe el cuentagotas.
pub fn panel(ui: &mut Ui, me: Id, v: &mut [u8; 3]) -> bool {
    let p = pal();
    let ctx = ui.ctx().clone();
    let id = me.with("selector");
    let was = *v;
    // El tono se recuerda aparte: en los grises se perdería.
    let mut now = ctx.data(|d| d.get_temp::<Hold>(id)).filter(|h| h.rgb == *v).unwrap_or(Hold { rgb: *v, hsv: to_hsv(*v) });
    let w = 236.0;
    ui.set_width(w);
    ui.spacing_mut().item_spacing.y = 10.0;

    let (r, resp) = ui.allocate_exact_size(vec2(w, 146.0), Sense::click_and_drag());
    if let Some(m) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on() || resp.dragged()) {
        now.hsv[1] = ((m.x - r.left()) / r.width()).clamp(0.0, 1.0);
        now.hsv[2] = 1.0 - ((m.y - r.top()) / r.height()).clamp(0.0, 1.0);
        now.rgb = to_rgb(now.hsv);
    }
    let mut m = Mesh::default();
    const NX: u32 = 14;
    const NY: u32 = 10;
    for j in 0..=NY {
        for i in 0..=NX {
            let (s, b) = (i as f32 / NX as f32, 1.0 - j as f32 / NY as f32);
            m.colored_vertex(pos2(egui::lerp(r.x_range(), s), egui::lerp(r.y_range(), 1.0 - b)), rgb(to_rgb([now.hsv[0], s, b])));
            if i < NX && j < NY {
                let k = j * (NX + 1) + i;
                m.add_triangle(k, k + 1, k + NX + 1);
                m.add_triangle(k + 1, k + NX + 1, k + NX + 2);
            }
        }
    }
    let q = ui.painter();
    q.add(Shape::mesh(m));
    round_off(q, r, 10.0, p.surface);
    q.rect_stroke(r, 10, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let at = pos2(egui::lerp(r.x_range(), now.hsv[1]), egui::lerp(r.y_range(), 1.0 - now.hsv[2]));
    let big = spring(&ctx, id.with("asa"), if resp.is_pointer_button_down_on() { 1.0 } else if resp.hovered() { 0.4 } else { 0.0 }, 30.0, 0.4);
    knob(q, at, 8.0 + 3.0 * big, rgb(now.rgb));

    let (r, resp) = ui.allocate_exact_size(vec2(w, 14.0), Sense::click_and_drag());
    if let Some(m) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on() || resp.dragged()) {
        now.hsv[0] = ((m.x - r.left()) / r.width()).clamp(0.0, 0.9999);
        now.rgb = to_rgb(now.hsv);
    }
    let mut m = Mesh::default();
    for i in 0..=36u32 {
        let t = i as f32 / 36.0;
        let c = rgb(to_rgb([t, 1.0, 1.0]));
        m.colored_vertex(pos2(egui::lerp(r.x_range(), t), r.top()), c);
        m.colored_vertex(pos2(egui::lerp(r.x_range(), t), r.bottom()), c);
        if i < 36 { m.add_triangle(i * 2, i * 2 + 1, i * 2 + 2); m.add_triangle(i * 2 + 1, i * 2 + 2, i * 2 + 3) }
    }
    let q = ui.painter();
    q.add(Shape::mesh(m));
    round_off(q, r, 7.0, p.surface);
    let big = spring(&ctx, id.with("asa-t"), if resp.is_pointer_button_down_on() { 1.0 } else if resp.hovered() { 0.4 } else { 0.0 }, 30.0, 0.4);
    knob(q, pos2(egui::lerp(r.x_range(), now.hsv[0]).clamp(r.left() + 6.0, r.right() - 6.0), r.center().y), 9.0 + 2.0 * big, rgb(to_rgb([now.hsv[0], 1.0, 1.0])));

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (r, _) = ui.allocate_exact_size(vec2(44.0, 32.0), Sense::hover());
        ui.painter().rect(r, 9, rgb(now.rgb), Stroke::new(1.0, p.line), StrokeKind::Inside);
        // Mientras se escribe el código no se le pisa lo escrito.
        let key = id.with("codigo");
        let field = id.with("campo");
        let writing = ctx.memory(|m| m.has_focus(field));
        let mut text = if writing { ctx.data(|d| d.get_temp::<String>(key)) } else { None }.unwrap_or_else(|| hex(now.rgb));
        let e = ui.add(egui::TextEdit::singleline(&mut text).id(field).font(theme::body(14.0)).desired_width(96.0).margin(egui::Margin::symmetric(9, 7)));
        if e.changed() { if let Some(c) = from_hex(&text) { now = Hold { rgb: c, hsv: to_hsv(c) } } }
        ctx.data_mut(|d| d.insert_temp(key, text));
        if widgets::icon_sized(ui, ic::EYEDROPPER, "Tomar un color de la pantalla", false, 32.0).clicked() { Dropper::with(&ctx, |d| d.wants = Some(me)) }
    });
    let old = recents(&ctx);
    if !old.is_empty() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for (i, c) in old.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(21.0), Sense::click());
                let h = spring(&ctx, id.with(("reciente", i)), resp.hovered() as u8 as f32, 28.0, 0.5);
                ui.painter().circle(r.center(), 8.5 + 1.5 * h, rgb(*c), Stroke::new(1.0, mix(p.line, p.ink, 0.2)));
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hex(*c)).clicked() { now = Hold { rgb: *c, hsv: to_hsv(*c) } }
            }
        });
    }
    ctx.data_mut(|d| d.insert_temp(id, now));
    *v = now.rgb;
    *v != was
}
fn knob(p: &egui::Painter, at: Pos2, r: f32, c: Color32) {
    p.add(theme::shadow(8, 2, 0.35).as_shape(Rect::from_center_size(at, Vec2::splat(r * 2.0)), r));
    p.circle(at, r, c, Stroke::new(2.5, Color32::WHITE));
}

/// Si alguien pidió el cuentagotas, cubre la ventana con la lupa hasta que se elija un punto.
pub fn overlay(ctx: &egui::Context) {
    let id = Id::unique("lupa");
    let Some(who) = Dropper::with(ctx, |d| d.wants) else {
        ctx.data_mut(|d| d.remove::<f64>(id.with("t")));
        return;
    };
    let full = ctx.content_rect();
    let l = egui::LayerId::new(egui::Order::Debug, id);
    let ui = Ui::new(ctx.clone(), id.with("ui"), egui::UiBuilder::new().layer_id(l).max_rect(full));
    let resp = ui.interact(full, id.with("tapa"), Sense::click_and_drag());
    ctx.set_cursor_icon(egui::CursorIcon::None);
    let (esc, other) = ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::Escape), i.pointer.secondary_clicked()));
    if esc || other { return Dropper::with(ctx, |d| d.wants = None) }
    let Some(m) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let a = appear(ctx, id.with("t"), 0.0, 0.28);
    let r = 58.0 * a.max(0.05);
    // La lupa sigue al puntero por arriba, y se corre si no entra.
    let to = pos2(m.x.clamp(full.left() + 70.0, full.right() - 70.0), if m.y - 112.0 < full.top() + 64.0 { m.y + 112.0 } else { m.y - 112.0 });
    let at = pos2(spring(ctx, id.with("x"), to.x, 40.0, 0.1), spring(ctx, id.with("y"), to.y, 40.0, 0.1));
    let p = ui.painter();
    let c = blend::loupe(p, m, at, r, 9.0);
    p.circle_stroke(at, r - 0.5, Stroke::new(8.0, rgb(c)));
    p.circle_stroke(at, r - 0.5, Stroke::new(1.5, Color32::WHITE));
    p.circle_stroke(at, r + 7.0, Stroke::new(2.0, Color32::WHITE));
    p.rect_stroke(Rect::from_center_size(at, Vec2::splat(9.0)), 1, Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
    p.rect_stroke(Rect::from_center_size(at, Vec2::splat(12.0)), 1, Stroke::new(1.0, Color32::from_black_alpha(140)), StrokeKind::Outside);
    // Mira en el punto exacto.
    for d in [vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(-1.0, 0.0), vec2(0.0, -1.0)] {
        p.line_segment([m + d * 4.0, m + d * 11.0], Stroke::new(3.0, Color32::from_black_alpha(120)));
        p.line_segment([m + d * 4.0, m + d * 11.0], Stroke::new(1.5, Color32::WHITE));
    }
    let g = p.layout_no_wrap(hex(c), theme::strong(13.0), Color32::WHITE);
    let tag = Rect::from_center_size(at + vec2(0.0, r + 26.0), g.size() + vec2(20.0, 10.0));
    p.rect_filled(tag, 11, Color32::from_rgb(22, 28, 44));
    p.galley(tag.center() - g.size() / 2.0, g, Color32::WHITE);
    ctx.request_repaint();
    if resp.clicked() || resp.drag_stopped() {
        remember(ctx, c);
        Dropper::with(ctx, |d| (d.wants, d.got) = (None, Some((who, c))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colors_there_and_back() {
        for c in [[0, 0, 0], [255; 3], [232, 63, 46], [22, 84, 45], [1, 2, 250], [128, 128, 129], [250, 250, 0]] {
            assert_eq!(to_rgb(to_hsv(c)), c);
            assert_eq!(from_hex(&hex(c)), Some(c));
        }
        assert_eq!(from_hex(" f80 "), Some([255, 136, 0]));
        for bad in ["", "#12", "#12345g", "ñandú", "+12345"] { assert_eq!(from_hex(bad), None, "{bad}") }
    }
}
