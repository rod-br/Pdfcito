//! Inicio: Cito en su pila de carpetas, la zona de soltar, atajos y lo último que se hizo.
use super::cat::TALL;
use super::cito::{Place, Seat};
use super::fx::{cloth, smooth};
use super::ink::{Frame, INK, Pen};
use super::moves::{Flight, glare, tilted};
use super::props::{self, Sheet};
use super::theme::{self, mix, pal};
use super::widgets::{self, Float, Look, appear, spring};
use crate::app::{App, Intent, Screen};
use crate::core::model::*;
use crate::core::store::Recent;
use eframe::egui::{self, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

pub fn show(app: &mut App, ui: &mut Ui) {
    let view = ui.max_rect();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let avail = ui.available_width();
        let pad = if avail < 600.0 { 14.0 } else if avail < 900.0 { 26.0 } else { 40.0 };
        let w = (avail - pad * 2.0).min(1120.0);
        let gap = if avail < 600.0 { 12.0 } else { 18.0 };
        ui.add_space(pad.min(28.0));
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space((avail - w) / 2.0);
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                // Ancho: los atajos al costado. Medio: abajo, de a dos. Angosto: en fila india.
                if w >= 846.0 {
                    let side = 288.0;
                    let h = 360.0;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        hero(app, ui, vec2(w - side - gap, h), view);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 10.0;
                            for i in 0..4 { shortcut(app, ui, i, vec2(side, (h - 30.0) / 4.0)) }
                        });
                    });
                } else {
                    hero(app, ui, vec2(w, if w >= 540.0 { 348.0 } else if w >= 360.0 { 474.0 } else { 502.0 }), view);
                    let cols = if w >= 470.0 { 2 } else { 1 };
                    let cell = vec2((w - gap * (cols as f32 - 1.0)) / cols as f32, if cols == 1 { 64.0 } else { 76.0 });
                    for row in 0..4 / cols {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for k in 0..cols { shortcut(app, ui, row * cols + k, cell) }
                        });
                    }
                }
                ui.add_space(6.0);
                recents(app, ui, w);
                ui.add_space(40.0);
            });
        });
    });
}

/// El cartel grande: qué hacer, y Cito leyendo mientras tanto.
fn hero(app: &mut App, ui: &mut Ui, size: Vec2, view: Rect) {
    let p = pal();
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Elegir archivos"));
    let h = spring(ui.ctx(), resp.id, resp.hovered() as u8 as f32, 18.0, 0.0);
    let line = mix(INK, Color32::WHITE, p.t);
    ui.painter().add(theme::shadow(24, 7, 0.07 + 0.05 * h).as_shape(r, 24));
    ui.painter().rect_filled(r, 24, p.cream);
    widgets::marching(ui, r.shrink(13.0 - 3.0 * h), 15.0, Stroke::new(1.8, mix(line.gamma_multiply(0.2), p.red, h)), 10.0 + 30.0 * h);

    let stacked = size.x < 540.0;
    let clip = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    // Con poco ancho Cito va arriba y el texto abajo; si no, uno al lado del otro.
    let tall = if stacked { 150.0 } else { egui::lerp(138.0..=178.0, ((size.x - 540.0) / 200.0).clamp(0.0, 1.0)) };
    let k = tall / TALL;
    let feet = if stacked { pos2(r.center().x, r.top() + 216.0) } else { pos2(r.right() - size.x * 0.29, r.bottom() - 182.0 * k) };
    // Los papelitos se abren hasta donde hay lugar, sin pisar el borde ni el texto.
    let spread = tall.min(r.right() - feet.x - 34.0);
    let calm = theme::calm();
    let t = if calm { 0.0 } else { ui.input(|i| i.time) as f32 };

    // Formatos que flotan alrededor y se le acercan cuando estás por soltar algo.
    let near = |x: f32| x * (1.0 - 0.1 * h);
    let list: [(&str, Color32, f32, f32); 6] = [
        ("DOCX", super::cat::BLUE, -0.86, -0.83), ("HEIC", mix(super::cat::GREEN, INK, 0.25), 0.84, -0.9), ("JPG", super::cat::ORANGE, -1.0, -0.2), ("XLSX", mix(super::cat::GREEN, INK, 0.25), 1.0, -0.26),
        ("PNG", mix(super::cat::LILAC, INK, 0.2), -0.72, 0.34), ("MD", super::cat::RED, 0.86, 0.32),
    ];
    let mut pen = Pen::new(&clip, k);
    for (i, (tag, color, x, y)) in list.into_iter().enumerate() {
        if stacked && i > 3 { continue }
        let f = i as f32;
        let a = appear(ui.ctx(), Id::unique(("formato", i)), 0.15 + f * 0.07, 0.7);
        let bob = vec2((t * 0.7 + f * 1.7).cos() * 4.0, (t * 0.95 + f * 2.1).sin() * 6.0);
        let at = feet + vec2(near(x) * spread, near(y) * tall) * a - vec2(0.0, tall * 0.1) + bob;
        let turn = x.signum() * 0.13 + (t * 0.8 + f).sin() * 0.05 + (1.0 - a) * x.signum() * 1.2;
        props::sheet(&mut pen, &clip, &Frame::new(at, 0.47 * a.max(0.01)).turn(turn), &Sheet { tag, color, lines: 2, ..Default::default() });
    }
    // La pila sigue más allá del cartel.
    let at = Frame::new(feet, k).shift(-vec2(200.0, 0.0));
    let books = props::pile(if stacked { 2 } else { 5 });
    for (i, b) in books.iter().enumerate() {
        let a = appear(ui.ctx(), Id::unique(("carpeta", i)), 0.05 + 0.07 * i as f32, 0.5);
        if a > 0.0 { props::tome(&mut pen, &at.shift(vec2(0.0, -(1.0 - a) * 420.0)), b) }
    }
    pen.flush(&clip);
    app.cito.sit(if feet.y > view.top() + tall * 0.7 {
        Seat { place: Place::Pile, feet: feet + vec2(0.0, 40.0 * k), size: tall, walk: None, shelf: None, room: Rect::from_min_max(pos2(r.left() - 8.0, view.top()), r.max) }
    } else {
        // La pila quedó arriba, fuera de la vista: te sigue desde el borde.
        Seat { place: Place::Desk, feet: view.right_bottom(), size: 84.0, walk: Some(egui::Rangef::new(view.left() + 54.0, view.right() - 64.0)), shelf: None, room: view }
    });

    let a = appear(ui.ctx(), Id::unique("cartel-texto"), 0.1, 0.6);
    let up = (1.0 - a) * 14.0;
    let (x, wide) = if stacked { (r.center().x, size.x - 44.0) } else { (r.left() + 38.0, feet.x - spread - 34.0 - r.left() - 38.0) };
    let big = if stacked { 26.0 } else { (wide / 7.0).clamp(25.0, 46.0) };
    let job = |t: &str, f: egui::FontId, c: Color32, lh: f32| {
        let mut j = egui::text::LayoutJob::single_section(t.into(), egui::TextFormat { font_id: f, color: c.gamma_multiply(a), line_height: Some(lh), ..Default::default() });
        j.wrap.max_width = wide;
        if stacked { j.halign = egui::Align::Center }
        ui.painter().layout_job(j)
    };
    // Partido a mano para que no quede una palabra sola.
    let title = job(if stacked && wide > 310.0 { "Soltá tus archivos acá" } else { "Soltá tus\narchivos acá" }, theme::display(big), p.ink, big * 1.06);
    let sub = job("Los abro, los junto y los convierto.\nNada sale de tu compu.", theme::body(14.5), mix(p.muted, line, 0.15), 21.0);
    let total = title.size().y + sub.size().y + 12.0 + 22.0 + 36.0;
    let mut y = if stacked { r.bottom() - 26.0 - total } else { r.center().y - total / 2.0 };
    for (g, gap) in [(title, 12.0), (sub, 22.0)] {
        let size = g.size().y;
        ui.painter().galley(pos2(x, y + up), g, p.ink);
        y += size + gap;
    }
    let bw = 176.0;
    let b = Rect::from_min_size(pos2(if stacked { x - bw / 2.0 } else { x }, y + up), vec2(bw, 36.0));
    let press = ui.float(egui::UiBuilder::new().max_rect(b), |ui| {
        ui.set_opacity(a);
        widgets::button_sized(ui, ic::FOLDER_OPEN, "Elegir archivos", Look::Primary, bw)
    });
    if !stacked && wide > 300.0 { ui.painter().text(pos2(b.right() + 14.0, b.center().y), Align2::LEFT_CENTER, "o Ctrl+O", theme::body(13.0), p.muted.gamma_multiply(a)); }
    if press.clicked() || resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { app.pick(Intent::Auto) }
}

fn shortcut(app: &mut App, ui: &mut Ui, i: usize, size: Vec2) {
    let p = pal();
    let (glyph, title, sub, col) = [
        (ic::STACK, "Unir archivos", "PDFs, fotos y documentos juntos", p.blue),
        (ic::SIGNATURE, "Firmar un PDF", "A mano, con letra o con foto", p.red),
        (ic::SWAP, "Convertir imágenes", "HEIC, JPG, PNG, WebP, AVIF…", p.green),
        (ic::FILE_PLUS, "Hoja en blanco", "Empezar de cero en A4", mix(p.yellow, p.ink, 0.42)),
    ][i];
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    let h = spring(ui.ctx(), resp.id, resp.hovered() as u8 as f32, 20.0, 0.25);
    let d = spring(ui.ctx(), resp.id.with("p"), resp.is_pointer_button_down_on() as u8 as f32, 34.0, 0.4);
    let a = appear(ui.ctx(), Id::unique(("accion", i)), 0.06 * i as f32, 0.5);
    ui.set_opacity(a);
    let r = widgets::scaled(r, 1.0 - 0.02 * d).translate(vec2((1.0 - a) * 30.0, -2.0 * h));
    ui.painter().add(theme::shadow(14 + (8.0 * h) as u8, 3 + (4.0 * h) as i8, 0.05 + 0.05 * h).as_shape(r, 16));
    ui.painter().rect_filled(r, 16, p.surface);
    // El color sale del ícono y tiñe la tarjeta.
    let ib = Rect::from_center_size(pos2(r.left() + 36.0, r.center().y), Vec2::splat((size.y - 24.0).min(46.0)));
    let wash = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    if h > 0.01 { wash.circle_filled(ib.center(), r.width() * smooth(h) * 0.98, col.gamma_multiply(0.07)); }
    ui.painter().rect_stroke(r, 16, Stroke::new(1.0, mix(p.line, col, h * 0.8)), StrokeKind::Inside);
    ui.painter().rect_filled(widgets::scaled(ib, 1.0 + 0.06 * h), 13, mix(p.surface, col, 0.13 + 0.87 * h));
    let g = ui.painter().layout_no_wrap(glyph.into(), theme::body(ib.height() * 0.52), mix(col, p.surface, h));
    // Se sacude una vez al llegar el puntero.
    let shake = (h * std::f32::consts::PI * 2.0).sin() * 0.16 * (1.0 - h).max(0.0) * 4.0;
    ui.painter().add(egui::epaint::TextShape::new(ib.center() - g.size() / 2.0, g, col).with_angle_and_anchor(shake, Align2::CENTER_CENTER));
    let x = ib.right() + 13.0;
    ui.painter().text(pos2(x, r.center().y - 9.0), Align2::LEFT_CENTER, title, theme::strong(15.0), p.ink);
    let tail = 22.0 * h.clamp(0.0, 1.0);
    let mut j = egui::text::LayoutJob::simple_singleline(sub.into(), theme::body(12.5), p.muted);
    j.wrap = egui::text::TextWrapping::truncate_at_width(r.right() - x - 12.0 - tail);
    let g = ui.painter().layout_job(j);
    ui.painter().galley(pos2(x, r.center().y + 11.0 - g.size().y / 2.0), g, p.muted);
    ui.painter().text(pos2(r.right() - 17.0 - 7.0 * (1.0 - h), r.center().y), Align2::CENTER_CENTER, ic::ARROW_RIGHT, theme::body(16.0), col.gamma_multiply(h.clamp(0.0, 1.0)));
    widgets::ripple(ui, &resp, r, col, 16);
    widgets::focus_ring(ui, &resp, r, 16.0);
    ui.set_opacity(1.0);
    if !resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { return }
    match i {
        0 => app.pick(Intent::Pdf),
        1 => app.pick(Intent::Sign),
        2 => app.screen = Screen::Images,
        _ => {
            let mut d = Doc::new("Documento nuevo");
            let p = d.blank(A4.0, A4.1);
            d.pages.push(p);
            let ctx = ui.ctx().clone();
            app.open_doc(&ctx, d);
        }
    }
}

fn recents(app: &mut App, ui: &mut Ui, w: f32) {
    let p = pal();
    ui.label(egui::RichText::new("Seguir con…").font(theme::display(20.0)));
    ui.add_space(4.0);
    if app.set.recents.is_empty() {
        egui::Frame::new().stroke(Stroke::new(1.0, p.line)).corner_radius(14.0).inner_margin(22.0).show(ui, |ui| {
            ui.set_width(w - 46.0);
            widgets::muted(ui, "Acá van a aparecer tus últimos documentos. Se guardan solos mientras trabajás.");
        });
        return;
    }
    let gap = 16.0;
    let cols = ((w + gap) / (168.0 + gap)).floor().max(1.0);
    let cw = (w + gap) / cols - gap;
    let list = app.set.recents.clone();
    let (mut open, mut forget) = (None, None);
    for (ri, row) in list.chunks(cols as usize).enumerate() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (ci, r) in row.iter().enumerate() {
                card(app, ui, r, vec2(cw, 226.0), ri * cols as usize + ci, &mut open, &mut forget);
            }
        });
        ui.add_space(gap - 8.0);
    }
    if let Some(r) = open {
        // El que ya está sobre la mesa sigue como estaba, con su historial.
        if app.ed.as_ref().is_some_and(|e| e.recent == r.id) { app.screen = Screen::Editor; return }
        // Si el proyecto guardado es más nuevo que la copia, igual manda la copia: tiene lo último editado acá.
        app.open_project(r.file(), Some(r.id.clone()), r.path.clone());
    }
    if let Some(id) = forget {
        app.set.forget(&id);
        app.save_settings();
    }
}

fn card(app: &mut App, ui: &mut Ui, r: &Recent, size: Vec2, i: usize, open: &mut Option<Recent>, forget: &mut Option<String>) {
    let p = pal();
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &r.name));
    if !ui.is_rect_visible(rect) { return }
    let a = appear(ui.ctx(), Id::unique(("reciente", &r.id)), 0.03 * i.min(12) as f32, 0.45);
    let h = spring(ui.ctx(), resp.id, resp.contains_pointer() as u8 as f32, 17.0, 0.3);
    let rect = rect.translate(vec2(0.0, (1.0 - a) * 24.0 - h * 4.0));
    ui.painter().add(theme::shadow(16 + (10.0 * h) as u8, 4 + (6.0 * h) as i8, (0.06 + 0.08 * h) * a).as_shape(rect, 15));
    ui.painter().rect_filled(rect, 15, p.surface.gamma_multiply(a));
    let art = Rect::from_min_max(rect.min + vec2(6.0, 6.0), pos2(rect.right() - 6.0, rect.bottom() - 60.0));
    ui.painter().rect_filled(art, 10, p.sunken);
    let tex = app.thumbs.entry(r.id.clone()).or_insert_with(|| {
        let i = image::open(r.thumb()).ok()?.to_rgba8();
        let smooth = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        Some(ui.ctx().load_texture(format!("r{}", r.id), super::jobs::color_image(&i), smooth))
    }).clone();
    let clip = ui.painter().with_clip_rect(art.intersect(ui.clip_rect()));
    // Las hojas de atrás se abren en abanico al pasar por encima.
    let (tw, th) = tex.as_ref().map_or((90.0, 127.0), |t| { let s = t.resolution_vec2(); let k = (104.0 / s.x).min(134.0 / s.y); (s.x * k, s.y * k) });
    let c = pos2(art.center().x, art.center().y + 8.0 - h * 3.0);
    // La pila se inclina hacia el puntero, como una figurita en la mano, y la luz le corre por arriba.
    let m = ui.input(|i| i.pointer.hover_pos()).filter(|_| resp.contains_pointer()).map_or(Vec2::ZERO, |m| (m - art.center()) / (art.size() * 0.5)).clamp(-Vec2::splat(1.0), Vec2::splat(1.0));
    let turn = vec2(spring(ui.ctx(), resp.id.with("tx"), m.x, 13.0, 0.35), spring(ui.ctx(), resp.id.with("ty"), m.y, 13.0, 0.35));
    let put = tilted(c, vec2(tw, th), turn);
    let quad = [put(0.0, 0.0), put(1.0, 0.0), put(1.0, 1.0), put(0.0, 1.0)];
    // Si la primera hoja anda de viaje, acá quedan las otras.
    let away = app.flight.as_ref().is_some_and(|f| f.away(&r.id));
    if let Some(f) = app.flight.as_mut().filter(|f| f.back && f.id == r.id) { f.to = Some(quad) }
    for k in (away as usize..r.pages.min(3)).rev() {
        let (sn, cs) = (k as f32 * (0.03 + 0.075 * h) * if k % 2 == 0 { 1.0 } else { -1.0 }).sin_cos();
        let q = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
            let v = vec2(x * tw / 2.0, y * th / 2.0 - th / 2.0);
            put(0.5 + (v.x * cs - v.y * sn) / tw, 1.0 + (v.x * sn + v.y * cs) / th)
        });
        clip.add(egui::Shape::convex_polygon(q.to_vec(), if k == 0 { Color32::WHITE } else { mix(Color32::WHITE, p.line, 0.45) }, Stroke::new(1.0, mix(p.line, p.ink, 0.12))));
    }
    if let Some(t) = tex.as_ref().filter(|_| !away) {
        clip.add(cloth(Some(t.id()), (8, 10), |u, v| (put(u, v), Color32::WHITE.gamma_multiply(a))));
        if h > 0.02 { clip.add(glare(&put, turn, 0.5 * h.min(1.0))); }
    }
    let text = ui.painter().with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.right() - 10.0, rect.bottom())).intersect(ui.clip_rect()));
    let mut job = egui::text::LayoutJob::simple_singleline(r.name.clone(), theme::strong(14.0), p.ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 26.0);
    let g = text.layout_job(job);
    text.galley(pos2(rect.left() + 14.0, rect.bottom() - 50.0), g, p.ink);
    let n = if r.pages == 1 { "1 página".into() } else { format!("{} páginas", r.pages) };
    text.text(pos2(rect.left() + 14.0, rect.bottom() - 21.0), Align2::LEFT_CENTER, format!("{} · {n}", r.ago()), theme::body(12.5), p.muted);
    if resp.has_focus() { ui.painter().rect_stroke(rect.expand(3.0), 18, Stroke::new(2.0, p.blue), StrokeKind::Inside); }
    let mut x = false;
    if h > 0.05 {
        let b = Rect::from_center_size(pos2(rect.right() - 24.0, rect.top() + 24.0), Vec2::splat(28.0));
        ui.float(egui::UiBuilder::new().max_rect(b).id_salt(("x", &r.id)), |ui| {
            ui.set_opacity(h);
            ui.painter().circle_filled(b.center(), 14.0, p.surface);
            x = widgets::icon_sized(ui, ic::X, "Quitar de recientes", false, 28.0).clicked();
        });
    }
    if x { *forget = Some(r.id.clone()) } else if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        // El que ya está abierto en otra página no tiene dónde aterrizar.
        let fits = app.ed.as_ref().is_none_or(|e| e.recent != r.id || e.canvas.current == 0);
        if let Some(t) = tex.filter(|_| fits && !theme::calm()) { app.flight = Some(Flight::new(r.id.clone(), Some(t), quad, false)) }
        *open = Some(r.clone())
    }
}
