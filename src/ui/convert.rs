//! Taller de imágenes: lista, vista previa antes/después y conversión en tanda.
use super::dialogs::weight;
use super::jobs::color_image;
use super::mascot::{self, Mood};
use super::theme::{self, mix, pal};
use super::widgets::{self, Float, Look, appear, spring, step};
use crate::app::{App, Intent, Screen};
use crate::core::images::{self, Format, Resize, Tweaks};
use crate::core::model::*;
use crate::core::{Msg, Res, import, render, store};
use eframe::egui::{self, Align2, Color32, Id, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;
use image::{DynamicImage, GenericImageView};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, PartialEq)]
enum State {
    Loading,
    Ready,
    Working,
    Done(PathBuf, u64),
    Failed(String),
}

struct Item {
    id: u64,
    name: String,
    /// Carpeta de origen: ahí van los convertidos salvo que se elija otra.
    dir: PathBuf,
    ext: String,
    bytes: u64,
    size: (u32, u32),
    full: Option<Arc<DynamicImage>>,
    small: Option<Arc<DynamicImage>>,
    tex: Option<TextureHandle>,
    tweaks: Tweaks,
    state: State,
    y: (f32, f32),
}

pub struct Convert {
    items: Vec<Item>,
    next: u64,
    at: u64,
    format: Format,
    quality: f32,
    out: Option<PathBuf>,
    preview: Option<TextureHandle>,
    wanted: Option<(u64, Tweaks)>,
    working: bool,
    /// Tamaño real del archivo de salida, medido codificando de verdad.
    estimate: Option<(u64, Tweaks, Format, u8, Option<u64>)>,
    split: f32,
    cropping: bool,
    crop_from: Option<Pos2>,
}
impl Default for Convert {
    fn default() -> Self {
        Self {
            items: vec![], next: 1, at: 0, format: Format::Jpg, quality: 85.0, out: None, preview: None, wanted: None, working: false, estimate: None,
            split: 0.5, cropping: false, crop_from: None,
        }
    }
}

const SMALL: u32 = 1100;

impl Convert {
    pub fn add(&mut self, files: Vec<PathBuf>, jobs: &super::jobs::Jobs, _: &egui::Context) {
        for f in files {
            let ext = import::ext(&f);
            if ext != "pdf" && !import::is_image(&f) {
                jobs.run(move || Box::new(move |app: &mut App, _: &egui::Context| app.failed(format!("«{}» no es una imagen ni un PDF", file_stem(&f)))));
                continue;
            }
            self.next += 1;
            let id = self.next;
            let dir = f.parent().map(Into::into).unwrap_or_default();
            self.items.push(Item {
                id, name: file_stem(&f), dir, ext: ext.clone(), bytes: std::fs::metadata(&f).map_or(0, |m| m.len()), size: (0, 0), full: None, small: None, tex: None,
                tweaks: Tweaks::default(), state: State::Loading, y: (self.items.len() as f32 * 76.0 + 60.0, 0.0),
            });
            if self.at == 0 { self.at = id }
            jobs.run(move || {
                let r = (|| -> Res<Vec<(String, DynamicImage)>> {
                    let b = std::fs::read(&f).msg("No pude leer el archivo")?;
                    if ext != "pdf" { return Ok(vec![(file_stem(&f), images::decode(&b, &ext)?)]) }
                    // Un PDF entra como una imagen por hoja.
                    let s = import::pdf(file_stem(&f), b, None).map_err(|e| if e == "password" { "Tiene contraseña: abrilo primero en el editor".into() } else { e })?;
                    let n = s.view()?.pages().len();
                    (0..n).map(|i| Ok((format!("{} - {}", s.name, i + 1), images::opaque_to_rgb(render::pdf_page(&s, i, 200.0 / 72.0)?.into())))).collect()
                })();
                let r = r.map(|v| v.into_iter().map(|(n, i)| {
                    let s = if i.width().max(i.height()) > SMALL { i.thumbnail(SMALL, SMALL) } else { i.clone() };
                    let t = color_image(&s.thumbnail(120, 120).to_rgba8());
                    (n, Arc::new(i), Arc::new(s), t)
                }).collect::<Vec<_>>());
                Box::new(move |app: &mut App, ctx: &egui::Context| app.conv.loaded(ctx, id, r))
            });
        }
    }

    #[allow(clippy::type_complexity)]
    fn loaded(&mut self, ctx: &egui::Context, id: u64, r: Res<Vec<(String, Arc<DynamicImage>, Arc<DynamicImage>, egui::ColorImage)>>) {
        let Some(k) = self.items.iter().position(|i| i.id == id) else { return };
        match r {
            Err(e) => self.items[k].state = State::Failed(e),
            Ok(v) => for (j, (name, full, small, t)) in v.into_iter().enumerate() {
                if j > 0 {
                    self.next += 1;
                    let (dir, ext, y) = (self.items[k].dir.clone(), self.items[k].ext.clone(), self.items[k].y);
                    self.items.insert(k + j, Item { id: self.next, name: String::new(), dir, ext, bytes: 0, size: (0, 0), full: None, small: None, tex: None, tweaks: Tweaks::default(), state: State::Loading, y });
                }
                let it = &mut self.items[k + j];
                it.name = name;
                it.size = full.dimensions();
                it.tex = Some(ctx.load_texture(format!("i{}", it.id), t, TextureOptions::LINEAR));
                (it.full, it.small, it.state) = (Some(full), Some(small), State::Ready);
            },
        }
    }

    fn current(&mut self) -> Option<&mut Item> {
        let at = self.at;
        self.items.iter_mut().find(|i| i.id == at)
    }

    pub fn show(app: &mut App, ui: &mut Ui) {
        if app.conv.items.is_empty() {
            return empty(app, ui);
        }
        let full = ui.max_rect();
        let list = Rect::from_min_size(full.min, vec2(262.0, full.height()));
        let side = Rect::from_min_max(pos2(full.right() - 312.0, full.top()), full.max);
        let mid = Rect::from_min_max(pos2(list.right(), full.top()), pos2(side.left(), full.bottom()));
        app.conv.refresh(ui.ctx(), &app.jobs);
        ui.float(egui::UiBuilder::new().max_rect(list), |ui| list_ui(app, ui));
        ui.float(egui::UiBuilder::new().max_rect(mid), |ui| app.conv.preview_ui(ui));
        ui.float(egui::UiBuilder::new().max_rect(side), |ui| side_ui(app, ui));
    }

    /// Pide la vista previa y el peso estimado, de a uno por vez.
    fn refresh(&mut self, ctx: &egui::Context, jobs: &super::jobs::Jobs) {
        let (format, q) = (self.format, self.quality as u8);
        let (last, est) = (self.wanted.clone(), self.estimate.clone());
        if self.working { return }
        let cropping = self.cropping;
        let Some(it) = self.current() else { return };
        let (Some(small), Some(full)) = (it.small.clone(), it.full.clone()) else { return };
        let id = it.id;
        // Mientras se recorta se ve la imagen completa.
        let tw = Tweaks { crop: if cropping { None } else { it.tweaks.crop }, ..it.tweaks.clone() };
        if last.as_ref() != Some(&(id, tw.clone())) {
            self.working = true;
            let k = small.width() as f32 / full.width() as f32;
            jobs.run(move || {
                let img = color_image(&tw.apply(&small, Some(k)).to_rgba8());
                Box::new(move |app: &mut App, ctx: &egui::Context| {
                    let c = &mut app.conv;
                    c.working = false;
                    c.wanted = Some((id, tw));
                    c.preview = Some(ctx.load_texture("previa", img, TextureOptions::LINEAR));
                })
            });
            return;
        }
        let tweaks = it.tweaks.clone();
        let same = est.as_ref().is_some_and(|e| e.0 == id && e.1 == tweaks && e.2 == format && e.3 == q);
        if !same && !ctx.input(|i| i.pointer.any_down()) {
            self.estimate = Some((id, tweaks.clone(), format, q, None));
            jobs.run(move || {
                // Con fotos enormes en AVIF o HEIC, medir de verdad costaría lo mismo que convertir.
                let heavy = matches!(format, Format::Avif | Format::Heic) && full.width() * full.height() > 3_000_000;
                let n = if heavy {
                    let k = small.width() as f64 / full.width() as f64;
                    images::encode(&Tweaks { resize: Resize::None, ..tweaks.clone() }.apply(&small, Some(k as f32)), format, q).map(|b| {
                        let (w, h) = tweaks.final_size(full.dimensions());
                        let (sw, sh) = Tweaks { resize: Resize::None, ..tweaks.clone() }.final_size(small.dimensions());
                        (b.len() as f64 * (w as f64 * h as f64 / (sw as f64 * sh as f64)).powf(0.85)) as u64
                    })
                } else {
                    images::encode(&tweaks.apply(&full, None), format, q).map(|b| b.len() as u64)
                };
                Box::new(move |app: &mut App, _: &egui::Context| if let Some(e) = &mut app.conv.estimate {
                    if e.0 == id && e.1 == tweaks && e.2 == format && e.3 == q { e.4 = n.ok() }
                })
            });
        }
    }

    fn preview_ui(&mut self, ui: &mut Ui) {
        let p = pal();
        let r = ui.max_rect();
        let (at, cropping) = (self.at, self.cropping);
        let Some(it) = self.items.iter_mut().find(|i| i.id == at) else { return };
        let area = Rect::from_min_max(r.min + vec2(26.0, 26.0), r.max - vec2(26.0, 74.0));
        if let State::Failed(e) = &it.state {
            mascot::draw(ui, r.center() - vec2(0.0, 40.0), 110.0, Mood::Calm);
            ui.painter().text(r.center() + vec2(0.0, 46.0), Align2::CENTER_CENTER, e, theme::strong(15.0), p.red);
            return;
        }
        let Some(tex) = self.preview.clone().filter(|_| self.wanted.as_ref().is_some_and(|w| w.0 == at)) else {
            mascot::draw(ui, r.center(), 110.0, Mood::Chewing);
            return;
        };
        let s = tex.resolution_vec2();
        let k = (area.width() / s.x).min(area.height() / s.y);
        // El tamaño también se anima: al girar o recortar, la imagen se acomoda.
        let w = spring(ui.ctx(), Id::unique("prev-w"), s.x * k, 18.0, 0.25);
        let h = spring(ui.ctx(), Id::unique("prev-h"), s.y * k, 18.0, 0.25);
        let a = appear(ui.ctx(), Id::unique(("prev", at)), 0.0, 0.35);
        let b = widgets::scaled(Rect::from_center_size(area.center(), vec2(w, h)), 0.95 + 0.05 * a);
        ui.painter().add(theme::shadow(30, 10, 0.18).as_shape(b, 4));
        checker(ui, b);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(tex.id(), b, uv, Color32::WHITE.gamma_multiply(a));

        let resp = ui.interact(b, Id::unique("previa"), Sense::click_and_drag());
        if cropping {
            if resp.drag_started() { self.crop_from = ui.input(|i| i.pointer.press_origin()) }
            if let (Some(f), Some(m), true) = (self.crop_from, resp.interact_pointer_pos(), resp.dragged()) {
                let (f, m) = (f.clamp(b.min, b.max), m.clamp(b.min, b.max));
                let q = Rect::from_two_pos(f, m);
                if q.width() > 4.0 && q.height() > 4.0 { it.tweaks.crop = Some([(q.left() - b.left()) / w, (q.top() - b.top()) / h, q.width() / w, q.height() / h]) }
            }
            if let Some(c) = it.tweaks.crop {
                let q = Rect::from_min_size(b.min + vec2(c[0] * w, c[1] * h), vec2(c[2] * w, c[3] * h));
                let dark = Color32::from_black_alpha(130);
                for z in [Rect::from_min_max(b.min, pos2(b.right(), q.top())), Rect::from_min_max(pos2(b.left(), q.bottom()), b.max), Rect::from_min_max(pos2(b.left(), q.top()), q.left_bottom()), Rect::from_min_max(q.right_top(), pos2(b.right(), q.bottom()))] {
                    ui.painter().rect_filled(z, 0, dark);
                }
                ui.painter().rect_stroke(q, 0, Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Outside);
            } else {
                ui.painter().text(b.center(), Align2::CENTER_CENTER, "Arrastrá para marcar el recorte", theme::strong(15.0), Color32::WHITE);
            }
            resp.on_hover_cursor(egui::CursorIcon::Crosshair);
        } else {
            // Comparación: a la izquierda el original. Sólo si la geometría es la misma.
            let t = &it.tweaks;
            let color_only = t.turns == 0 && !t.flip_h && !t.flip_v && t.crop.is_none();
            let changed = Tweaks { resize: Resize::None, ..t.clone() } != Tweaks::default();
            if color_only && changed {
                let small = it.small.clone().unwrap();
                let oid = Id::unique(("antes", at));
                let before = ui.data(|d| d.get_temp::<TextureHandle>(oid)).unwrap_or_else(|| {
                    let h = ui.ctx().load_texture("antes", color_image(&small.to_rgba8()), TextureOptions::LINEAR);
                    ui.data_mut(|d| d.insert_temp(oid, h.clone()));
                    h
                });
                if resp.dragged() || resp.clicked() { if let Some(m) = resp.interact_pointer_pos() { self.split = ((m.x - b.left()) / w).clamp(0.0, 1.0) } }
                let x = spring(ui.ctx(), Id::unique("corte"), self.split, 26.0, 0.2) * w + b.left();
                let lr = Rect::from_min_max(b.min, pos2(x, b.bottom()));
                checker(ui, lr);
                ui.painter().image(before.id(), lr, Rect::from_min_max(pos2(0.0, 0.0), pos2((x - b.left()) / w, 1.0)), Color32::WHITE);
                ui.painter().vline(x, b.y_range(), Stroke::new(2.0, Color32::WHITE));
                ui.painter().circle(pos2(x, b.center().y), 15.0, Color32::WHITE, Stroke::NONE);
                ui.painter().text(pos2(x, b.center().y), Align2::CENTER_CENTER, ic::ARROWS_LEFT_RIGHT, theme::body(16.0), Color32::from_rgb(24, 33, 58));
                for (s, at, al) in [("Antes", b.left_bottom() + vec2(12.0, -12.0), Align2::LEFT_BOTTOM), ("Después", b.right_bottom() + vec2(-12.0, -12.0), Align2::RIGHT_BOTTOM)] {
                    let g = ui.painter().layout_no_wrap(s.into(), theme::strong(12.0), Color32::WHITE);
                    let q = al.anchor_size(at, g.size() + vec2(16.0, 8.0));
                    ui.painter().rect_filled(q, 7, Color32::from_black_alpha(140));
                    ui.painter().galley(q.min + vec2(8.0, 4.0), g, Color32::WHITE);
                }
                resp.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            }
        }
        let (fw, fh) = it.tweaks.final_size(it.size);
        let est = self.estimate.as_ref().and_then(|e| e.4);
        let line = format!("{fw} × {fh} px   ·   {} {}", if it.bytes > 0 { format!("{} →", weight(it.bytes)) } else { String::new() }, est.map_or("midiendo…".into(), weight));
        ui.painter().text(pos2(r.center().x, r.bottom() - 38.0), Align2::CENTER_CENTER, line, theme::strong(14.0), p.muted);
    }
}

fn checker(ui: &Ui, r: Rect) {
    ui.painter().rect_filled(r, 0, Color32::WHITE);
    let s = 12.0;
    let pt = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let mut m = egui::Mesh::default();
    for y in 0..(r.height() / s).ceil() as i32 {
        for x in (y % 2..(r.width() / s).ceil() as i32).step_by(2) {
            m.add_colored_rect(Rect::from_min_size(r.min + vec2(x as f32 * s, y as f32 * s), Vec2::splat(s)), Color32::from_gray(232));
        }
    }
    pt.add(m);
}

fn empty(app: &mut App, ui: &mut Ui) {
    let p = pal();
    let r = ui.max_rect().shrink(40.0);
    let resp = ui.interact(r, Id::unique("sin-imagenes"), Sense::click());
    let h = spring(ui.ctx(), resp.id, resp.hovered() as u8 as f32, 16.0, 0.0);
    ui.painter().rect_filled(r, 24, p.surface);
    widgets::marching(ui, r.shrink(16.0 - 3.0 * h), 16.0, Stroke::new(1.8, mix(p.line, p.green, 0.3 + 0.7 * h)), 10.0 + 30.0 * h);
    let c = r.center() - vec2(0.0, 80.0);
    mascot::draw(ui, c, 150.0, Mood::Calm);
    ui.painter().text(c + vec2(0.0, 118.0), Align2::CENTER_CENTER, "Traé tus imágenes", theme::display(28.0), p.ink);
    ui.painter().text(c + vec2(0.0, 150.0), Align2::CENTER_CENTER, "HEIC del iPhone, JPG, PNG, WebP, AVIF, JPEG XL, TIFF, SVG… o un PDF", theme::body(15.0), p.muted);
    let b = Rect::from_center_size(c + vec2(0.0, 194.0), vec2(180.0, 36.0));
    let go = ui.float(egui::UiBuilder::new().max_rect(b), |ui| widgets::button_sized(ui, ic::FOLDER_OPEN, "Elegir imágenes", Look::Primary, 180.0).clicked());
    if go || resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { app.pick(Intent::Convert) }
}

fn list_ui(app: &mut App, ui: &mut Ui) {
    let p = pal();
    let r = ui.max_rect();
    ui.painter().rect_filled(r, 0, p.surface);
    ui.painter().vline(r.right(), r.y_range(), Stroke::new(1.0, p.line));
    ui.float(egui::UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 14.0))), |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(match app.conv.items.len() { 1 => "1 imagen".into(), n => format!("{n} imágenes") }).font(theme::display(17.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon(ui, ic::PLUS, "Agregar más", false).clicked() { app.pick(Intent::Convert) }
                if widgets::icon(ui, ic::BROOM, "Vaciar la lista", false).clicked() { app.conv.items.clear(); app.conv.at = 0 }
            });
        });
        egui::ScrollArea::vertical().id_salt("lista").auto_shrink(false).show(ui, |ui| {
            let c = &mut app.conv;
            let row = 68.0;
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), c.items.len() as f32 * (row + 6.0)), Sense::hover());
            let (mut pick, mut del) = (None, None);
            let dt = widgets::dt(ui.ctx());
            for (i, it) in c.items.iter_mut().enumerate() {
                let to = i as f32 * (row + 6.0);
                step(&mut it.y.0, &mut it.y.1, to, dt, 18.0, 0.25);
                if it.y.0 != to { ui.ctx().request_repaint() }
                let q = Rect::from_min_size(area.min + vec2(0.0, it.y.0), vec2(area.width(), row));
                if !ui.is_rect_visible(q) { continue }
                let resp = ui.interact(q, Id::unique(("img", it.id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &it.name));
                let on = spring(ui.ctx(), resp.id.with("on"), (it.id == c.at) as u8 as f32, 22.0, 0.0);
                let h = spring(ui.ctx(), resp.id.with("h"), resp.contains_pointer() as u8 as f32, 22.0, 0.0);
                ui.painter().rect_filled(q, 12, mix(p.surface, mix(p.hover, p.blue_soft, on), on.max(h * 0.8)));
                let tr = Rect::from_min_size(q.min + vec2(8.0, 8.0), Vec2::splat(52.0));
                ui.painter().rect_filled(tr, 8, p.sunken);
                if let Some(t) = &it.tex {
                    let s = t.resolution_vec2();
                    let k = (52.0 / s.x).min(52.0 / s.y);
                    ui.painter().image(t.id(), Rect::from_center_size(tr.center(), s * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                let x = tr.right() + 10.0;
                let mut j = egui::text::LayoutJob::simple_singleline(it.name.clone(), theme::strong(13.5), p.ink);
                j.wrap = egui::text::TextWrapping::truncate_at_width(q.right() - x - 30.0);
                let g = ui.painter().layout_job(j);
                ui.painter().galley(pos2(x, q.top() + 14.0), g, p.ink);
                let (t, col) = match &it.state {
                    State::Loading => ("Abriendo…".into(), p.muted),
                    State::Ready => (format!("{} · {}×{}", it.ext.to_uppercase(), it.size.0, it.size.1), p.muted),
                    State::Working => ("Convirtiendo…".into(), p.blue),
                    State::Done(_, n) => (format!("Lista · {}", weight(*n)), p.green),
                    State::Failed(_) => ("No se pudo".into(), p.red),
                };
                ui.painter().text(pos2(x, q.top() + 44.0), Align2::LEFT_CENTER, t, theme::body(12.5), col);
                let end = pos2(q.right() - 18.0, q.center().y);
                match &it.state {
                    State::Working | State::Loading => {
                        let a = ui.input(|i| i.time) as f32 * 5.0;
                        let pts: Vec<Pos2> = (0..14).map(|k| end + Vec2::angled(a + k as f32 * 0.3) * 8.0).collect();
                        ui.painter().add(egui::Shape::line(pts, Stroke::new(2.4, p.blue)));
                        ui.ctx().request_repaint();
                    }
                    State::Done(..) if h < 0.5 => {
                        let a = appear(ui.ctx(), Id::unique(("ok", it.id)), 0.0, 0.4);
                        ui.painter().text(end, Align2::CENTER_CENTER, ic::CHECK_CIRCLE, theme::filled(21.0 * a.max(0.05)), p.green);
                    }
                    _ if h > 0.05 => {
                        let xr = ui.interact(Rect::from_center_size(end, Vec2::splat(26.0)), resp.id.with("x"), Sense::click()).on_hover_text("Quitar");
                        ui.painter().text(end, Align2::CENTER_CENTER, ic::X, theme::body(14.0), p.muted.gamma_multiply(h));
                        if xr.clicked() { del = Some(it.id) }
                    }
                    _ => {}
                }
                if resp.clicked() && del.is_none() { pick = Some(it.id) }
            }
            if let Some(id) = pick { c.at = id; c.cropping = false }
            if let Some(id) = del {
                c.items.retain(|i| i.id != id);
                if c.at == id { c.at = c.items.first().map_or(0, |i| i.id) }
            }
        });
    });
}

fn side_ui(app: &mut App, ui: &mut Ui) {
    let p = pal();
    let r = ui.max_rect();
    ui.painter().rect_filled(r, 0, p.surface);
    ui.painter().vline(r.left(), r.y_range(), Stroke::new(1.0, p.line));
    let foot = Rect::from_min_max(pos2(r.left() + 16.0, r.bottom() - 148.0), r.max - vec2(16.0, 14.0));
    let body = Rect::from_min_max(r.min + vec2(16.0, 0.0), pos2(r.right() - 16.0, foot.top() - 8.0));
    ui.float(egui::UiBuilder::new().max_rect(body), |ui| {
        egui::ScrollArea::vertical().id_salt("ajustes").auto_shrink(false).show(ui, |ui| {
            ui.add_space(16.0);
            let c = &mut app.conv;
            widgets::title(ui, "Convertir a");
            formats(ui, &mut c.format);
            widgets::muted(ui, c.format.hint());
            if c.format.has_quality() { widgets::slider(ui, "Calidad", &mut c.quality, 10.0..=100.0, 85.0, |v| format!("{v:.0}")); }
            let many = c.items.len() > 1;
            let Convert { items, at, cropping, .. } = c;
            let Some(it) = items.iter_mut().find(|i| i.id == *at) else { return };
            let (w, h) = it.size;
            let t = &mut it.tweaks;
            ui.add_space(10.0);
            widgets::title(ui, "Tamaño");
            #[derive(PartialEq, Clone, Copy)]
            enum M { Same, Pct, Side, Exact }
            let mut m = match t.resize { Resize::None => M::Same, Resize::Percent(_) => M::Pct, Resize::Longest(_) => M::Side, Resize::Exact(..) => M::Exact };
            if widgets::segmented(ui, "tamano", &mut m, &[(M::Same, "Igual"), (M::Pct, "%"), (M::Side, "Lado"), (M::Exact, "Exacto")]) {
                t.resize = match m { M::Same => Resize::None, M::Pct => Resize::Percent(50), M::Side => Resize::Longest(1920.min(w.max(h)).max(16)), M::Exact => Resize::Exact(w.max(1), h.max(1)) };
            }
            match &mut t.resize {
                Resize::None => {}
                Resize::Percent(v) => { let mut f = *v as f32; if widgets::slider(ui, "Escala", &mut f, 5.0..=200.0, 100.0, |v| format!("{v:.0} %")).changed() { *v = f as u32 } }
                Resize::Longest(v) => { ui.horizontal(|ui| { widgets::muted(ui, "Lado más largo"); ui.add(egui::DragValue::new(v).range(8..=16000).suffix(" px")); }); }
                Resize::Exact(a, b) => { ui.horizontal(|ui| { ui.add(egui::DragValue::new(a).range(1..=16000).suffix(" px")); ui.label("×"); ui.add(egui::DragValue::new(b).range(1..=16000).suffix(" px")); }); }
            }
            ui.add_space(10.0);
            widgets::title(ui, "Acomodar");
            ui.horizontal(|ui| {
                if widgets::icon(ui, ic::ARROW_COUNTER_CLOCKWISE, "Girar a la izquierda", false).clicked() { t.turns = (t.turns + 3) % 4; t.crop = None }
                if widgets::icon(ui, ic::ARROW_CLOCKWISE, "Girar a la derecha", false).clicked() { t.turns = (t.turns + 1) % 4; t.crop = None }
                if widgets::icon(ui, ic::FLIP_HORIZONTAL, "Espejar", t.flip_h).clicked() { t.flip_h = !t.flip_h }
                if widgets::icon(ui, ic::FLIP_VERTICAL, "Dar vuelta", t.flip_v).clicked() { t.flip_v = !t.flip_v }
                if widgets::icon(ui, ic::CROP, if *cropping { "Listo" } else { "Recortar" }, *cropping).clicked() { *cropping = !*cropping }
                if t.crop.is_some() && widgets::button(ui, "", "Sin recorte", Look::Ghost).clicked() { t.crop = None; *cropping = false }
            });
            ui.add_space(10.0);
            widgets::title(ui, "Retocar");
            let mut b = t.brightness as f32;
            if widgets::slider(ui, "Brillo", &mut b, -100.0..=100.0, 0.0, |v| format!("{v:+.0}")).changed() { t.brightness = b as i32 }
            widgets::slider(ui, "Contraste", &mut t.contrast, -60.0..=60.0, 0.0, |v| format!("{v:+.0}"));
            let mut s = t.saturation * 100.0;
            if widgets::slider(ui, "Saturación", &mut s, 0.0..=200.0, 100.0, |v| format!("{v:.0} %")).changed() { t.saturation = s / 100.0 }
            widgets::slider(ui, "Nitidez", &mut t.sharpen, 0.0..=12.0, 0.0, |v| format!("{v:.0}"));
            widgets::slider(ui, "Desenfoque", &mut t.blur, 0.0..=30.0, 0.0, |v| format!("{v:.0}"));
            widgets::toggle(ui, &mut t.gray, "Blanco y negro");
            widgets::toggle(ui, &mut t.invert, "Invertir colores");
            widgets::toggle(ui, &mut t.no_white, "Quitar fondo blanco");
            let tw = t.clone();
            let (mut reset, mut all) = (false, false);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                reset = tw != Tweaks::default() && widgets::button(ui, "", "Como estaba", Look::Ghost).clicked();
                all = many && widgets::button(ui, ic::STACK, "Aplicar a todas", Look::Soft).on_hover_text("Copia tamaño, giro y retoques. El recorte queda sólo en esta.").clicked();
            });
            if reset {
                it.tweaks = Tweaks::default();
                *cropping = false;
            }
            if all {
                for i in items.iter_mut().filter(|i| i.id != *at) {
                    i.tweaks = Tweaks { crop: i.tweaks.crop.filter(|_| i.tweaks.turns == tw.turns), ..tw.clone() };
                }
            }
            ui.add_space(20.0);
        });
    });
    ui.float(egui::UiBuilder::new().max_rect(foot), |ui| {
        ui.painter().hline(r.x_range(), foot.top() - 8.0, Stroke::new(1.0, p.line));
        let ready = app.conv.items.iter().filter(|i| i.full.is_some()).count();
        let busy = app.conv.items.iter().any(|i| i.state == State::Working);
        let w = ui.available_width();
        ui.horizontal(|ui| {
            widgets::muted(ui, match &app.conv.out { None => "Se guardan junto a los originales".into(), Some(d) => format!("En {}", d.file_name().unwrap_or(d.as_os_str()).to_string_lossy()) });
            if ui.add(egui::Label::new(egui::RichText::new("Cambiar").font(theme::strong(13.0)).color(p.blue)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                app.pick_folder(|app, _, d| app.conv.out = Some(d));
            }
        });
        ui.add_enabled_ui(ready > 0 && !busy, |ui| {
            let t = format!("Convertir {} a {}", if ready == 1 { "1 imagen".into() } else { format!("{ready} imágenes") }, app.conv.format.ext().to_uppercase());
            if widgets::button_sized(ui, ic::SWAP, &t, Look::Primary, w).clicked() { run(app) }
            if widgets::button_sized(ui, ic::FILE_PDF, "Armar un PDF con todas", Look::Soft, w).clicked() { to_pdf(app, ui.ctx()) }
        });
    });
}

fn formats(ui: &mut Ui, f: &mut Format) {
    let p = pal();
    let gap = 6.0;
    let w = (ui.available_width() - gap * 3.0) / 4.0;
    let rows = Format::ALL.len().div_ceil(4);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * 36.0 - gap), Sense::hover());
    for (i, x) in Format::ALL.into_iter().enumerate() {
        let r = Rect::from_min_size(area.min + vec2((i % 4) as f32 * (w + gap), (i / 4) as f32 * 36.0), vec2(w, 30.0));
        let resp = ui.interact(r, Id::unique(("fmt", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let name = x.ext().to_uppercase();
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, *f == x, &name));
        let on = spring(ui.ctx(), resp.id, (*f == x) as u8 as f32, 24.0, 0.35);
        let h = spring(ui.ctx(), resp.id.with("h"), resp.hovered() as u8 as f32, 24.0, 0.0);
        let r = widgets::scaled(r, 1.0 + 0.04 * on);
        ui.painter().rect_filled(r, 9, mix(mix(p.sunken, p.hover, h), p.ink, on.clamp(0.0, 1.0)));
        ui.painter().text(r.center(), Align2::CENTER_CENTER, name, theme::strong(12.5), mix(p.ink, p.surface, on));
        if resp.clicked() { *f = x }
    }
}

fn run(app: &mut App) {
    let (format, q, out) = (app.conv.format, app.conv.quality as u8, app.conv.out.clone());
    let mut work = vec![];
    for it in app.conv.items.iter_mut() {
        if let Some(f) = &it.full {
            work.push((it.id, it.name.clone(), it.dir.clone(), f.clone(), it.tweaks.clone()));
            it.state = State::Working;
        }
    }
    let total = work.len();
    let left = Arc::new(AtomicU32::new(total as u32));
    let bad = Arc::new(AtomicU32::new(0));
    // Pocas a la vez: cada imagen grande ocupa bastante memoria.
    let work = Arc::new(std::sync::Mutex::new(work.into_iter()));
    for _ in 0..rayon::current_num_threads().min(4).min(total) {
        let (work, out, left, bad) = (work.clone(), out.clone(), left.clone(), bad.clone());
        next(&app.jobs, work, format, q, out, left, bad, total);
    }
}

type Work = Arc<std::sync::Mutex<std::vec::IntoIter<(u64, String, PathBuf, Arc<DynamicImage>, Tweaks)>>>;
#[allow(clippy::too_many_arguments)]
fn next(jobs: &super::jobs::Jobs, work: Work, format: Format, q: u8, out: Option<PathBuf>, left: Arc<AtomicU32>, bad: Arc<AtomicU32>, total: usize) {
    let Some((id, name, dir, img, tw)) = work.lock().unwrap().next() else { return };
    jobs.run(move || {
        let dest = out.clone().unwrap_or(dir);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| images::encode(&tw.apply(&img, None), format, q))).unwrap_or_else(|_| Err("Falló la conversión".into())).and_then(|b| {
            // Elegir nombre y escribir van juntos: dos fotos con el mismo nombre no se pisan.
            static NAMES: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _g = NAMES.lock().unwrap_or_else(|e| e.into_inner());
            let p = free_path(&dest, &name, format.ext());
            store::write_safe(&p, &b).map(|_| (p, b.len() as u64))
        });
        Box::new(move |app: &mut App, ctx: &egui::Context| {
            let mut last = None;
            let st = match r {
                Ok((p, n)) => { last = Some(p.clone()); State::Done(p, n) }
                Err(e) => { bad.fetch_add(1, Ordering::Relaxed); app.failed(format!("{name}: {e}")); State::Ready }
            };
            if let Some(it) = app.conv.items.iter_mut().find(|i| i.id == id) { it.state = st }
            if left.fetch_sub(1, Ordering::Relaxed) == 1 {
                let good = total as u32 - bad.load(Ordering::Relaxed);
                if good > 0 { app.done(ctx, if good == 1 { "Imagen convertida".into() } else { format!("{good} imágenes convertidas") }, last) }
            }
            next(&app.jobs, work, format, q, out, left, bad, total);
        })
    });
}

fn to_pdf(app: &mut App, _: &egui::Context) {
    let q = app.conv.quality as u8;
    let list: Vec<_> = app.conv.items.iter().filter_map(|i| Some((i.name.clone(), i.full.clone()?, i.tweaks.clone()))).collect();
    app.busy = Some(("Armando el PDF…".into(), None));
    app.jobs.run(move || {
        use rayon::prelude::*;
        let name = list[0].0.clone();
        let r: Res<Vec<Asset>> = list.into_par_iter().map(|(n, i, t)| import::from_image(n, &t.apply(&i, None), q.max(60))).collect();
        Box::new(move |app: &mut App, ctx: &egui::Context| {
            app.busy = None;
            match r {
                Ok(a) => {
                    let mut d = Doc::new(name);
                    for x in a { let id = d.add_asset(x); let p = d.image_page(id); d.pages.push(p) }
                    app.open_doc(ctx, d);
                    app.screen = Screen::Editor;
                }
                Err(e) => app.failed(e),
            }
        })
    });
}
