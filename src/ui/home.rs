//! Inicio: la zona de soltar, atajos y lo último que se hizo.
use super::mascot::{self, Mood};
use super::theme::{self, mix, pal};
use super::widgets::{self, Float, Look, appear, spring};
use crate::app::{App, Intent, Screen};
use crate::core::model::*;
use crate::core::store::Recent;
use eframe::egui::{self, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;

pub fn show(app: &mut App, ui: &mut Ui) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let w = (ui.available_width() - 72.0).min(1080.0);
        let side = (ui.available_width() - w) / 2.0;
        ui.add_space(30.0);
        ui.horizontal_top(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(w);
                let actions = 290.0;
                let h = 326.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    drop_zone(app, ui, vec2(w - actions - 18.0, h));
                    ui.vertical(|ui| {
                        ui.set_width(actions);
                        ui.spacing_mut().item_spacing.y = 10.0;
                        let list: [(&str, &str, &str, Color32); 4] = [
                            (ic::STACK, "Unir archivos", "PDFs, fotos y documentos juntos", pal().blue),
                            (ic::SIGNATURE, "Firmar un PDF", "A mano, con letra o con foto", pal().red),
                            (ic::SWAP, "Convertir imágenes", "HEIC, JPG, PNG, WebP, AVIF…", pal().green),
                            (ic::FILE_PLUS, "Hoja en blanco", "Empezar de cero en A4", mix(pal().yellow, pal().ink, 0.42)),
                        ];
                        for (i, (g, t, s, c)) in list.into_iter().enumerate() {
                            if action(ui, i, g, t, s, c, vec2(actions, (h - 30.0) / 4.0)) {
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
                        }
                    });
                });
                ui.add_space(26.0);
                recents(app, ui, w);
                ui.add_space(40.0);
            });
        });
    });
}

fn drop_zone(app: &mut App, ui: &mut Ui, size: Vec2) {
    let p = pal();
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Elegir archivos"));
    let h = spring(ui.ctx(), resp.id, resp.hovered() as u8 as f32, 18.0, 0.0);
    ui.painter().add(theme::shadow(22, 6, 0.07 + 0.05 * h).as_shape(r, 22));
    ui.painter().rect_filled(r, 22, p.surface);
    widgets::marching(ui, r.shrink(13.0 - 3.0 * h), 14.0, Stroke::new(1.8, mix(p.line, p.red, 0.25 + 0.75 * h)), 10.0 + 30.0 * h);

    // Muestras de formatos que flotan hacia la mascota.
    let t = if theme::calm() { 0.0 } else { ui.input(|i| i.time) as f32 };
    let c = r.center() - vec2(0.0, 58.0);
    let col = |i: usize| [p.blue, p.green, p.red, mix(p.yellow, p.ink, 0.35)][i % 4];
    for (i, (name, dx, dy)) in [("DOCX", -0.36, -0.1), ("HEIC", 0.35, -0.14), ("JPG", -0.27, 0.28), ("XLSX", 0.28, 0.24), ("PNG", -0.4, 0.52), ("MD", 0.4, 0.55)].into_iter().enumerate() {
        let a = appear(ui.ctx(), Id::unique(("formato", i)), 0.12 + i as f32 * 0.05, 0.6);
        let bob = vec2((t * 0.9 + i as f32 * 1.7).cos() * 4.0, (t * 1.2 + i as f32 * 2.1).sin() * 6.0);
        let at = c + vec2(dx * r.width(), dy * 190.0) * a * (1.0 - h * 0.13) + bob;
        let k = 0.8 + 0.2 * a;
        let tag = Rect::from_center_size(at, vec2(54.0, 27.0) * k);
        ui.painter().rect(tag, 8, mix(p.surface, col(i), 0.12).gamma_multiply(a), Stroke::new(1.0, mix(p.surface, col(i), 0.35).gamma_multiply(a)), StrokeKind::Inside);
        ui.painter().text(at, Align2::CENTER_CENTER, name, theme::strong(12.0), col(i).gamma_multiply(a));
    }
    mascot::draw(ui, c, 128.0 + h * 6.0, if app.celebrating() { Mood::Happy } else { Mood::Calm });
    let y = r.bottom();
    ui.painter().text(pos2(r.center().x, y - 112.0), Align2::CENTER_CENTER, "Soltá tus archivos acá", theme::display(27.0), p.ink);
    ui.painter().text(pos2(r.center().x, y - 84.0), Align2::CENTER_CENTER, "Los abro, los junto y los convierto. Nada sale de tu compu.", theme::body(14.0), p.muted);
    let b = Rect::from_center_size(pos2(r.center().x, y - 42.0), vec2(176.0, 36.0));
    let press = ui.float(egui::UiBuilder::new().max_rect(b), |ui| widgets::button_sized(ui, ic::FOLDER_OPEN, "Elegir archivos", Look::Primary, 176.0));
    if press.clicked() || resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        app.pick(Intent::Auto);
    }
}

fn action(ui: &mut Ui, i: usize, glyph: &str, title: &str, sub: &str, col: Color32, size: Vec2) -> bool {
    let p = pal();
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    let h = spring(ui.ctx(), resp.id, resp.hovered() as u8 as f32, 20.0, 0.25);
    let d = spring(ui.ctx(), resp.id.with("p"), resp.is_pointer_button_down_on() as u8 as f32, 34.0, 0.4);
    let a = appear(ui.ctx(), Id::unique(("accion", i)), 0.05 * i as f32, 0.45);
    ui.set_opacity(a);
    let r = widgets::scaled(r, 1.0 - 0.02 * d).translate(vec2((1.0 - a) * 26.0 + h * 3.0, 0.0));
    ui.painter().add(theme::shadow(14, 3, 0.05 + 0.05 * h).as_shape(r, 15));
    ui.painter().rect_filled(r, 15, p.surface);
    ui.painter().rect_stroke(r, 15, Stroke::new(1.0, mix(p.line, col, h * 0.8)), StrokeKind::Inside);
    let ib = Rect::from_center_size(pos2(r.left() + 34.0, r.center().y), Vec2::splat(42.0 + 3.0 * h));
    ui.painter().rect_filled(ib, 12, mix(p.surface, col, 0.13 + 0.87 * h));
    ui.painter().text(ib.center(), Align2::CENTER_CENTER, glyph, theme::body(22.0 + h), mix(col, p.surface, h));
    ui.painter().text(pos2(r.left() + 68.0, r.center().y - 9.0), Align2::LEFT_CENTER, title, theme::strong(15.0), p.ink);
    ui.painter().text(pos2(r.left() + 68.0, r.center().y + 10.0), Align2::LEFT_CENTER, sub, theme::body(12.5), p.muted);
    if resp.has_focus() { ui.painter().rect_stroke(r.expand(3.0), 18, Stroke::new(2.0, p.blue), StrokeKind::Inside); }
    ui.set_opacity(1.0);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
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
        Some(ui.ctx().load_texture(format!("r{}", r.id), super::jobs::color_image(&i), egui::TextureOptions::LINEAR))
    });
    let clip = ui.painter().with_clip_rect(art.intersect(ui.clip_rect()));
    // Las hojas de atrás se abren en abanico al pasar por encima.
    let (tw, th) = tex.as_ref().map_or((90.0, 127.0), |t| { let s = t.resolution_vec2(); let k = (104.0 / s.x).min(134.0 / s.y); (s.x * k, s.y * k) });
    let c = pos2(art.center().x, art.center().y + 8.0 - h * 3.0);
    for k in (0..r.pages.min(3)).rev() {
        let ang = k as f32 * (0.03 + 0.075 * h) * if k % 2 == 0 { 1.0 } else { -1.0 };
        let (sn, cs) = ang.sin_cos();
        let q = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
            let v = vec2(x * tw / 2.0, y * th / 2.0) - vec2(0.0, th / 2.0);
            c + vec2(v.x * cs - v.y * sn, v.x * sn + v.y * cs) + vec2(0.0, th / 2.0)
        });
        clip.add(egui::Shape::convex_polygon(q.to_vec(), if k == 0 { Color32::WHITE } else { mix(Color32::WHITE, p.line, 0.45) }, Stroke::new(1.0, mix(p.line, p.ink, 0.12))));
    }
    if let Some(t) = tex {
        clip.image(t.id(), Rect::from_center_size(c, vec2(tw, th)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(a));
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
    if x { *forget = Some(r.id.clone()) } else if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { *open = Some(r.clone()) }
}
