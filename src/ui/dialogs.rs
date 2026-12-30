//! Ventanas que piden algo: exportar, firmar, numerar, contraseñas y ajustes.
use super::cito::{Hold, Place, Seat};
use super::{ask, draw};
use super::stage::{Kind as Does, Show};
use super::editor::parse_ranges;
use super::theme::{self, mix, pal};
use super::widgets::{self, Float, Look, spring};
use crate::app::{App, Intent, Screen};
use crate::core::export::{self, Options};
use crate::core::fonts as docfonts;
use crate::core::images::{self, Format};
use crate::core::model::*;
use crate::core::store::{self, Signature};
use crate::core::{Msg, Res, import, render, sign};
use eframe::egui::{self, Align2, Color32, Id, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

pub enum Dialog {
    Choice(Vec<PathBuf>),
    Password { file: PathBuf, text: String, intent: Intent, wrong: bool },
    Export(ExportState),
    Sign(SignState),
    Repeat(RepeatState),
    Nup { cols: usize, rows: usize },
    Info,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Out {
    Pdf,
    Images,
    Svg,
    Text,
}
#[derive(Clone, Copy, PartialEq)]
enum Weight {
    Original,
    Light,
    Tiny,
}
pub struct ExportState {
    pub range: String,
    out: Out,
    weight: Weight,
    format: Format,
    dpi: f32,
    lock: bool,
    password: String,
    print: bool,
    copy: bool,
    cert: bool,
    p12: Option<PathBuf>,
    p12_pass: String,
    reason: String,
    new_cert: bool,
    who: String,
    mail: String,
    /// Si las capas siguen siendo capas. Sin tocar, según cómo vino el archivo.
    layers: Option<bool>,
}
impl Default for ExportState {
    fn default() -> Self {
        let own = store::dir().join("certificado.p12");
        Self {
            range: String::new(), out: Out::Pdf, weight: Weight::Original, format: Format::Png, dpi: 150.0, lock: false, password: String::new(), print: true, copy: true,
            cert: false, p12: own.exists().then_some(own), p12_pass: String::new(), reason: String::new(), new_cert: false, who: String::new(), mail: String::new(), layers: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum SignTab {
    #[default]
    Draw,
    Type,
    Photo,
}
impl ExportState {
    pub fn of(range: String) -> Self {
        Self { range, ..Default::default() }
    }
}
pub struct SignState {
    tab: SignTab,
    strokes: Vec<Vec<[f32; 2]>>,
    speed: Vec<Vec<f32>>,
    name: String,
    font: usize,
    color: Rgb,
}
impl Default for SignState {
    fn default() -> Self {
        Self { tab: SignTab::Draw, strokes: vec![], speed: vec![], name: String::new(), font: 0, color: [28, 52, 140] }
    }
}

pub struct RepeatState {
    number: bool,
    text: String,
    place: usize,
    size: f32,
    color: Rgb,
    opacity: f32,
    skip_first: bool,
}
impl RepeatState {
    pub fn numbers() -> Self {
        Self { number: true, text: "{n} de {total}".into(), place: 1, size: 10.0, color: [92, 103, 128], opacity: 1.0, skip_first: false }
    }
    pub fn watermark() -> Self {
        Self { number: false, text: "BORRADOR".into(), place: 0, size: 90.0, color: [220, 45, 32], opacity: 0.16, skip_first: false }
    }
}

enum Do {
    Stay,
    Close,
}

/// La tarjeta dice que no, de lado a lado.
pub fn refuse(ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(Id::unique("que-no"), now));
}
fn shake(ctx: &egui::Context) -> f32 {
    let Some(t0) = ctx.data(|d| d.get_temp::<f64>(Id::unique("que-no"))) else { return 0.0 };
    let t = (ctx.input(|i| i.time) - t0) as f32 / 0.55;
    if t >= 1.0 || theme::calm() { return 0.0 }
    ctx.request_repaint();
    (t * 21.0).sin() * 11.0 * (1.0 - t).powi(2)
}

pub fn show(app: &mut App, ui: &Ui) {
    let ctx = ui.ctx().clone();
    let a = spring(&ctx, Id::unique("modal"), app.dialog.is_some() as u8 as f32, 20.0, 0.0);
    let (top, open) = (Id::unique("modal-abre"), app.dialog.is_some());
    // Cada vez que se abre, arranca desde arriba.
    let fresh = ctx.data_mut(|d| !std::mem::replace(d.get_temp_mut_or_default::<bool>(top), open));
    let Some(mut d) = app.dialog.take() else { return };
    let r = ctx.content_rect();
    let p = pal();
    let shade = egui::Area::new(Id::unique("modal-fondo")).order(egui::Order::Middle).fixed_pos(r.min).show(&ctx, |ui| {
        let (rr, resp) = ui.allocate_exact_size(r.size(), Sense::click_and_drag());
        ui.painter().rect_filled(rr, 0, Color32::from_rgba_unmultiplied(12, 16, 30, (110.0 * a) as u8));
        resp
    });
    let width: f32 = match &d { Dialog::Choice(_) => 560.0, Dialog::Sign(_) => 600.0, Dialog::Export(_) => 470.0, Dialog::Settings => 620.0, _ => 420.0 };
    // En una ventana chica la tarjeta ocupa todo el ancho, con un borde.
    let edge = if r.width() < 560.0 { 16.0 } else { 24.0 };
    let width = width.min(r.width() - 20.0 - edge * 2.0);
    let holds = match &d { Dialog::Choice(_) => Hold::Photos, Dialog::Password { .. } => Hold::Lock, Dialog::Export(s) if s.out == Out::Pdf && s.lock => Hold::Lock, Dialog::Export(s) if s.out == Out::Pdf && s.cert => Hold::Stamp, Dialog::Export(_) | Dialog::Nup { .. } => Hold::Sheet, Dialog::Sign(_) => Hold::Sign, Dialog::Repeat(_) => Hold::Stamp, _ => Hold::Nothing };
    let mut act = Do::Stay;
    let card = egui::Area::new(Id::unique("modal")).order(egui::Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(shake(&ctx), (1.0 - a) * 34.0)).show(&ctx, |ui| {
        ui.set_opacity(a);
        egui::Frame::new().fill(p.surface).corner_radius(20).inner_margin(edge).shadow(theme::shadow(60, 24, 0.28)).show(ui, |ui| {
            ui.set_width(width);
            // El degradé de abajo lo dibuja el pie, que siempre queda a la vista.
            ui.spacing_mut().scroll.fade.strength = 0.0;
            let mut body = egui::ScrollArea::vertical().id_salt(std::mem::discriminant(&d)).max_height(r.height() - 110.0).min_scrolled_height(r.height() - 110.0);
            if fresh { body = body.vertical_scroll_offset(0.0) }
            let body = body.show(ui, |ui| {
                act = match &mut d {
                    Dialog::Choice(f) => choice(app, ui, f),
                    Dialog::Password { file, text, intent, wrong } => password(app, ui, file, text, *intent, *wrong),
                    Dialog::Export(s) => export_ui(app, ui, s),
                    Dialog::Sign(s) => sign_ui(app, ui, s),
                    Dialog::Repeat(s) => repeat_ui(app, ui, s),
                    Dialog::Nup { cols, rows } => nup_ui(app, ui, cols, rows),
                    Dialog::Info => info_ui(app, ui),
                    Dialog::Settings => settings_ui(app, ui),
                };
            });
            let up = body.state.clamped_offset().y;
            if up > 0.0 { dim(ui, body.inner_rect.with_max_y(body.inner_rect.top() + 22.0), egui::Direction::TopDown, up) }
        });
    }).response.rect;
    // Cito se sienta en el borde de la tarjeta, si arriba queda lugar.
    if card.top() > 90.0 { app.cito.sit(Seat { place: Place::Card(holds), feet: pos2(card.right() - 74.0, card.top() + 3.0), size: 84.0, walk: None, shelf: None, room: r }) } else { app.cito.leave() }
    let esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if !(matches!(act, Do::Close) || esc || shade.inner.clicked()) && app.dialog.is_none() {
        app.dialog = Some(d);
    }
}

fn header(ui: &mut Ui, title: &str, sub: &str) {
    ui.label(egui::RichText::new(title).font(theme::display(23.0)));
    if !sub.is_empty() { widgets::muted(ui, sub); }
    ui.add_space(8.0);
}
/// Enter hace lo mismo que el botón principal, salvo que haya otra cosa elegida.
fn enter(ui: &Ui) -> bool {
    !egui::Popup::is_any_open(ui.ctx()) && ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Enter))
}
/// Lo que sigue más allá del borde se pierde de a poco.
fn dim(ui: &Ui, r: Rect, way: egui::Direction, more: f32) {
    ui.painter().add(egui::Shape::gradient_rect(r, way, [pal().surface.gamma_multiply((more / 22.0).min(1.0)), Color32::TRANSPARENT]));
}
/// El pie de la tarjeta. Si no entra todo, los botones quedan a la vista abajo y lo demás pasa por detrás.
fn foot<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let low = ui.clip_rect().bottom();
    let up = (r.bottom() + 4.0 - low).max(0.0);
    let r = r.translate(vec2(0.0, -up));
    if up > 0.0 {
        let b = Rect::from_min_max(pos2(r.left() - 6.0, r.top() - 8.0), pos2(r.right() + 6.0, low));
        ui.interact(b, Id::unique("pie-tapa"), Sense::click_and_drag());
        ui.painter().rect_filled(b, 0, pal().surface);
        dim(ui, b.translate(vec2(0.0, -22.0)).with_max_y(b.top()), egui::Direction::BottomUp, up);
    }
    ui.float(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)).id_salt("pie"), add)
}
fn fine(ui: &mut Ui) -> Do {
    foot(ui, |ui| if widgets::button(ui, ic::CHECK, "Listo", Look::Primary).clicked() || enter(ui) { Do::Close } else { Do::Stay })
}
/// Botones del pie. Devuelve `(cancelar, aceptar)`.
fn footer(ui: &mut Ui, glyph: &str, ok: &str, on: bool) -> (bool, bool) {
    ui.add_space(12.0);
    foot(ui, |ui| {
        let ok = ui.add_enabled_ui(on, |ui| widgets::button(ui, glyph, ok, Look::Primary).clicked() || (on && enter(ui))).inner;
        let no = widgets::button(ui, "", "Cancelar", Look::Ghost).clicked();
        (no, ok)
    })
}

fn choice(app: &mut App, ui: &mut Ui, files: &mut Vec<PathBuf>) -> Do {
    let n = files.len();
    header(ui, &if n == 1 { "¿Qué hacemos con esta imagen?".into() } else { format!("¿Qué hacemos con estas {n} imágenes?") }, "");
    let mut act = Do::Stay;
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 14.0) / 2.0;
        ui.spacing_mut().item_spacing.x = 14.0;
        for (i, (g, t, s)) in [(ic::FILE_PDF, "Armar un PDF", "Acomodás las hojas y exportás"), (ic::SWAP, "Cambiar formato", "JPG, PNG, WebP, HEIC… y retoques")].into_iter().enumerate() {
            let p = pal();
            let col = [p.red, p.green][i];
            let (r, resp) = ui.allocate_exact_size(vec2(w, 176.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t));
            let h = spring(ui.ctx(), resp.id, resp.hovered() as u8 as f32, 18.0, 0.35);
            let r = r.translate(vec2(0.0, -4.0 * h));
            ui.painter().rect_filled(r, 16, mix(p.sunken, col, 0.05 + 0.08 * h));
            ui.painter().rect_stroke(r, 16, Stroke::new(1.0 + h, mix(p.line, col, h)), egui::StrokeKind::Inside);
            let c = pos2(r.center().x, r.top() + 54.0);
            ui.painter().circle_filled(c, 29.0 + 3.0 * h, mix(p.surface, col, 0.16 + 0.84 * h));
            ui.painter().text(c, Align2::CENTER_CENTER, g, theme::body(29.0), mix(col, p.surface, h));
            ui.painter().text(pos2(r.center().x, r.top() + 106.0), Align2::CENTER_CENTER, t, theme::strong(16.0), p.ink);
            let mut j = egui::text::LayoutJob::simple(s.into(), theme::body(13.0), p.muted, w - 28.0);
            j.halign = egui::Align::Center;
            ui.painter().galley(pos2(r.center().x, r.top() + 122.0), ui.painter().layout_job(j), p.muted);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                let ctx = ui.ctx().clone();
                app.open(&ctx, std::mem::take(files), if i == 0 { Intent::Pdf } else { Intent::Convert });
                act = Do::Close;
            }
        }
    });
    act
}

fn password(app: &mut App, ui: &mut Ui, file: &Path, text: &mut String, intent: Intent, wrong: bool) -> Do {
    header(ui, "Este PDF tiene contraseña", &file.file_name().unwrap_or_default().to_string_lossy());
    let r = ui.add(egui::TextEdit::singleline(text).password(true).hint_text("Contraseña").desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 8)));
    if text.is_empty() && !r.has_focus() { r.request_focus() }
    if wrong { ui.label(egui::RichText::new("Esa no es. Probá de nuevo.").color(pal().red)); }
    widgets::muted(ui, "Se abre una copia sin contraseña. Podés ponerle una al exportar.");
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let (no, ok) = footer(ui, ic::LOCK_OPEN, "Abrir", !text.is_empty());
    if ok || (enter && !text.is_empty()) {
        app.load(vec![file.to_path_buf()], intent, Some(std::mem::take(text)));
        return Do::Close;
    }
    if no { Do::Close } else { Do::Stay }
}

fn export_ui(app: &mut App, ui: &mut Ui, s: &mut ExportState) -> Do {
    let Some(ed) = &app.ed else { return Do::Close };
    let total = ed.doc.pages.len();
    header(ui, "Exportar", "");
    widgets::segmented(ui, "salida", &mut s.out, &[(Out::Pdf, "PDF"), (Out::Images, "Imágenes"), (Out::Svg, "SVG"), (Out::Text, "Texto")]);
    ui.add_space(4.0);
    let all = if total == 1 { "La única hoja".to_string() } else { format!("Todas, de 1 a {total}") };
    widgets::field(ui, "Hojas (por ejemplo: 1-3, 5)", &mut s.range, &all);
    let pages = parse_ranges(&s.range, total);
    if let Err(e) = &pages { ui.label(egui::RichText::new(e).color(pal().red).size(13.0)); }
    let mut ready = pages.is_ok();
    match s.out {
        Out::Pdf => {
            ui.add_space(4.0);
            widgets::muted(ui, "Peso del archivo");
            widgets::segmented(ui, "peso", &mut s.weight, &[(Weight::Original, "Original"), (Weight::Light, "Liviano"), (Weight::Tiny, "Mínimo")]);
            widgets::muted(ui, match s.weight { Weight::Original => "Las fotos quedan intactas.", Weight::Light => "Fotos a 1600 px: ideal para mandar por mail.", Weight::Tiny => "Fotos a 900 px: se nota si se amplía." });
            ui.add_space(4.0);
            let native = !ed.doc.native.is_empty();
            if native || ed.doc.pages.iter().any(|p| !p.elements.is_empty()) {
                let mut on = s.layers.unwrap_or(native);
                if widgets::toggle(ui, &mut on, "Conservar las capas").changed() { s.layers = Some(on) }
                let t = spring(ui.ctx(), Id::unique("exporta-capas"), on as u8 as f32, 20.0, 0.0);
                widgets::fold(ui, Id::unique("exporta-capas-cuerpo"), t, |ui| { widgets::muted(ui, "Se prenden y se apagan en cualquier lector. Las ocultas también van, apagadas."); });
            }
            ui.add_enabled_ui(!s.cert, |ui| { widgets::toggle(ui, &mut s.lock, "Proteger con contraseña"); });
            if s.lock {
                ui.add(egui::TextEdit::singleline(&mut s.password).password(true).hint_text("Contraseña para abrirlo").desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
                ui.horizontal(|ui| {
                    ui.scope(|ui| { ui.set_max_width(190.0); widgets::toggle(ui, &mut s.print, "Dejar imprimir") });
                    widgets::toggle(ui, &mut s.copy, "Dejar copiar");
                });
                widgets::muted(ui, "Cifrado AES de 256 bits. Si la perdés, no hay forma de abrirlo.");
                ready &= !s.password.is_empty();
            }
            ui.add_enabled_ui(!s.lock, |ui| { widgets::toggle(ui, &mut s.cert, "Firma digital con certificado"); });
            if s.cert { ready &= cert_ui(app, ui, s) }
        }
        Out::Images => {
            ui.add_space(4.0);
            widgets::segmented(ui, "formato", &mut s.format, &[(Format::Png, "PNG"), (Format::Jpg, "JPG"), (Format::Webp, "WebP"), (Format::Tiff, "TIFF")]);
            widgets::slider(ui, "Resolución", &mut s.dpi, 72.0..=600.0, 150.0, |v| format!("{v:.0} ppp"));
            widgets::muted(ui, "Una imagen por hoja, en la carpeta que elijas.");
        }
        Out::Svg => { widgets::muted(ui, "Un archivo vectorial por hoja, para Illustrator o Inkscape."); }
        Out::Text => { widgets::muted(ui, "El texto de las hojas, sin formato. Las hojas escaneadas no tienen texto."); }
    }
    let (no, ok) = footer(ui, ic::EXPORT, "Exportar", ready);
    if ok {
        run_export(app, s, pages.unwrap_or_default());
        return Do::Close;
    }
    if no { Do::Close } else { Do::Stay }
}

fn cert_ui(app: &mut App, ui: &mut Ui, s: &mut ExportState) -> bool {
    let mut ok = false;
    egui::Frame::new().fill(pal().sunken).corner_radius(12.0).inner_margin(14.0).show(ui, |ui| {
        if s.p12.is_none() || s.new_cert {
            widgets::field(ui, "Tu nombre", &mut s.who, "Como querés que figure");
            widgets::field(ui, "Mail (opcional)", &mut s.mail, "");
            widgets::muted(ui, "Contraseña para tu certificado");
            ui.add(egui::TextEdit::singleline(&mut s.p12_pass).password(true).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
            widgets::muted(ui, "Prueba que el archivo no se tocó después de firmarlo. Al ser un certificado propio, otros programas lo muestran como «emisor desconocido».");
            ui.horizontal(|ui| {
                let on = !s.who.trim().is_empty() && !s.p12_pass.is_empty();
                ui.add_enabled_ui(on, |ui| if widgets::button(ui, ic::SEAL_CHECK, "Crear certificado", Look::Soft).clicked() {
                    let path = if s.new_cert { free_path(&store::dir(), "certificado", "p12") } else { store::dir().join("certificado.p12") };
                    match sign::create_p12(&s.who, &s.mail, &s.p12_pass).and_then(|b| store::write_safe(&path, &b)) {
                        Ok(()) => { s.p12 = Some(path); s.new_cert = false; app.say("Certificado creado") }
                        Err(e) => app.failed(e),
                    }
                });
                if widgets::button(ui, "", "Ya tengo un .p12", Look::Ghost).clicked() {
                    app.jobs.run(|| {
                        let f = ask::file(None, |d| d.add_filter("Certificado", &["p12", "pfx"]).pick_file());
                        Box::new(move |app: &mut App, _: &egui::Context| match (f, &mut app.dialog) {
                            (Ok(Some(f)), Some(Dialog::Export(s))) => { s.p12 = Some(f); s.new_cert = false; s.p12_pass.clear() }
                            (Err(e), _) => app.warn(e),
                            _ => {}
                        })
                    });
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.set_min_height(36.0);
                ui.label(egui::RichText::new(ic::SEAL_CHECK).size(20.0).color(pal().green));
                ui.label(s.p12.as_ref().unwrap().file_name().unwrap_or_default().to_string_lossy());
                if widgets::button(ui, "", "Usar otro", Look::Ghost).clicked() { s.new_cert = true; s.p12_pass.clear() }
            });
            widgets::muted(ui, "Contraseña del certificado");
            ui.add(egui::TextEdit::singleline(&mut s.p12_pass).password(true).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
            widgets::field(ui, "Motivo (opcional)", &mut s.reason, "Conforme");
            ok = !s.p12_pass.is_empty();
        }
    });
    ok
}

fn run_export(app: &mut App, s: &ExportState, pages: Vec<usize>) {
    let Some(ed) = &app.ed else { return };
    let doc = ed.doc.clone();
    let name = doc.name.clone();
    let opt = Options {
        compress: match s.weight { Weight::Original => None, Weight::Light => Some((1600, 74)), Weight::Tiny => Some((900, 55)) },
        password: (s.lock && s.out == Out::Pdf).then(|| s.password.clone()),
        allow_print: s.print,
        allow_copy: s.copy,
        layers: s.out == Out::Pdf && s.layers.unwrap_or(!doc.native.is_empty()),
    };
    match s.out {
        Out::Pdf => {
            let cert = s.cert.then(|| (s.p12.clone(), s.p12_pass.clone(), s.reason.clone()));
            let heavy = s.weight != Weight::Original;
            app.pick_save(&name, "pdf", move |app, _, path| {
                let mut show = Show::new(if heavy { Does::Press } else { Does::Eat }, if heavy { "Haciéndolo más liviano…" } else { "Armando el PDF…" }, "PDF", pages.len()).pages(&app.jobs, &doc, &pages);
                (show.lock, show.seal) = (opt.password.is_some(), cert.is_some());
                // Cuánto bajó sólo se puede decir si va entero.
                if pages.len() == doc.pages.len() { show.before = doc.pruned().weight() }
                app.play(show);
                app.jobs.run(move || {
                    let r = (|| -> Res<()> {
                        let bytes = match cert {
                            Some((Some(p12), pw, why)) => {
                                let id = sign::open_p12(&std::fs::read(&p12).msg("No pude leer el certificado")?, &pw)?;
                                sign::sign(export::assemble(&doc, &pages, &opt)?, &id, &why)?
                            }
                            _ => export::build(&doc, &pages, &opt)?,
                        };
                        store::write_safe(&path, &bytes)
                    })();
                    Box::new(move |app: &mut App, ctx: &egui::Context| match r {
                        Ok(()) => { let kb = std::fs::metadata(&path).map_or(0, |m| m.len()); app.done(ctx, format!("PDF listo · {}", weight(kb)), Some(path)) }
                        Err(e) => app.failed(e),
                    })
                });
            });
        }
        Out::Text => app.pick_save(&name, "txt", move |app, _, path| {
            let show = Show::new(Does::Slurp, "Sacando el texto…", "TXT", pages.len());
            let words = show.words.clone();
            app.play(show);
            app.jobs.run(move || {
                let r = pages.iter().map(|i| render::text(&doc, *i)).collect::<Res<Vec<_>>>().and_then(|t| {
                    // Las letras de la sopa son las del documento.
                    if let Ok(mut w) = words.lock() { *w = t.iter().flat_map(|t| t.split_whitespace()).flat_map(|w| w.chars().chain([' '])).take(900).collect() }
                    let t = t.join("\n\n");
                    if t.trim().is_empty() { return Err("Estas hojas no tienen texto: son imágenes".into()) }
                    store::write_safe(&path, t.as_bytes())
                });
                Box::new(move |app: &mut App, ctx: &egui::Context| match r { Ok(()) => app.done(ctx, "Texto listo", Some(path)), Err(e) => app.failed(e) })
            });
        }),
        out => {
            let (format, dpi) = (s.format, s.dpi);
            app.pick_folder(move |app, _, dir| {
                let prog = Arc::new(AtomicU32::new(0));
                let (kind, text) = if out == Out::Svg { (Does::Trace, "Trazando…") } else { (Does::Shoot, "Sacándoles una foto…") };
                app.play(Show::new(kind, text, if out == Out::Svg { "SVG".into() } else { format.ext().to_uppercase() }, pages.len()).pages(&app.jobs, &doc, &pages).progress(prog.clone()));
                app.jobs.run(move || {
                    use rayon::prelude::*;
                    let (n, count) = (pages.len(), AtomicU32::new(0));
                    // Los nombres se reservan antes de repartir el trabajo, así dos hojas nunca eligen el mismo.
                    let ext = if out == Out::Svg { "svg" } else { format.ext() };
                    let digits = doc.pages.len().to_string().len();
                    let base = (1..).map(|k| if k == 1 { name.clone() } else { format!("{name} ({k})") })
                        .find(|b| pages.iter().all(|i| { let f = free_path(&dir, &format!("{b} - {:0digits$}", i + 1), ext); !f.file_stem().is_some_and(|s| s.to_string_lossy().ends_with(')')) })).unwrap();
                    let r: Res<Vec<PathBuf>> = pages.par_iter().enumerate().map(|(k, i)| {
                        let again = pages[..k].iter().filter(|x| *x == i).count();
                        let extra = if again > 0 { format!(" copia {again}") } else { String::new() };
                        let f = free_path(&dir, &format!("{base} - {:0digits$}{extra}", i + 1), ext);
                        let bytes = if out == Out::Svg { render::svg(&doc, *i)?.into_bytes() } else { images::encode(&images::opaque_to_rgb(render::full(&doc, *i, dpi / 72.0)?.into()), format, 90)? };
                        store::write_safe(&f, &bytes)?;
                        prog.store((count.fetch_add(1, Ordering::Relaxed) + 1) * 1000 / n as u32, Ordering::Relaxed);
                        Ok(f)
                    }).collect();
                    Box::new(move |app: &mut App, ctx: &egui::Context| match r {
                        Ok(f) => app.done(ctx, if f.len() == 1 { "Imagen lista".into() } else { format!("{} imágenes listas", f.len()) }, f.into_iter().next()),
                        Err(e) => app.failed(e),
                    })
                });
            })
        }
    }
}

pub fn weight(b: u64) -> String {
    match b { 0..1024 => format!("{b} B"), 1024..1_048_576 => format!("{} KB", b / 1024), _ => format!("{:.1} MB", b as f64 / 1_048_576.0) }
}

fn sign_ui(app: &mut App, ui: &mut Ui, s: &mut SignState) -> Do {
    header(ui, "Tu firma", "Después hacés clic en la hoja donde va.");
    let p = pal();
    let mut act = Do::Stay;
    if !app.set.signatures.is_empty() {
        let (mut stamp, mut forget) = (None, None);
        egui::ScrollArea::horizontal().show(ui, |ui| ui.horizontal(|ui| {
            for (i, sig) in app.set.signatures.clone().iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(150.0, 74.0), Sense::click());
                let h = spring(ui.ctx(), resp.id.with(i), resp.contains_pointer() as u8 as f32, 20.0, 0.3);
                ui.painter().rect_filled(r, 12, Color32::WHITE);
                ui.painter().rect_stroke(r, 12, Stroke::new(1.0 + h, mix(p.line, p.blue, h)), egui::StrokeKind::Inside);
                preview(ui, sig, r.shrink(10.0), i, app);
                let x = Rect::from_center_size(r.right_top() + vec2(-13.0, 13.0), Vec2::splat(22.0));
                let xr = ui.interact(x, resp.id.with("x"), Sense::click()).on_hover_text("Olvidar esta firma");
                if h > 0.1 { ui.painter().text(x.center(), Align2::CENTER_CENTER, ic::X, theme::body(13.0), Color32::from_gray(110).gamma_multiply(h)); }
                if xr.clicked() { forget = Some(i) } else if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { stamp = Some(sig.clone()) }
            }
        }));
        ui.add_space(10.0);
        if let Some(i) = forget {
            if let Signature::Image { file, .. } = app.set.signatures.remove(i) { let _ = std::fs::remove_file(store::dir().join(file)); }
            app.save_settings();
        }
        if let Some(sig) = stamp {
            place(app, &sig);
            return Do::Close;
        }
    }
    let turned = widgets::segmented(ui, "firma", &mut s.tab, &[(SignTab::Draw, "Dibujar"), (SignTab::Type, "Escribir"), (SignTab::Photo, "Desde una foto")]);
    ui.add_space(6.0);
    let mut made = None;
    match s.tab {
        SignTab::Draw => {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 210.0), Sense::drag());
            ui.painter().rect_filled(r, 14, Color32::WHITE);
            ui.painter().rect_stroke(r, 14, Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
            ui.painter().hline(r.x_range().shrink(36.0), r.bottom() - 52.0, Stroke::new(1.0, Color32::from_gray(205)));
            if s.strokes.is_empty() { ui.painter().text(pos2(r.center().x, r.bottom() - 28.0), Align2::CENTER_CENTER, "Firmá acá con el mouse o el lápiz", theme::body(13.0), Color32::from_gray(140)); }
            if resp.drag_started() { s.strokes.push(vec![]); s.speed.push(vec![]) }
            if let (true, Some(m)) = (resp.dragged(), resp.interact_pointer_pos()) {
                let m = m.clamp(r.min, r.max) - r.min;
                let last = s.strokes.last_mut().unwrap();
                let d = last.last().map_or(9.0, |l| (m - Vec2::from(*l)).length());
                if d > 1.5 {
                    last.push(m.into());
                    // Rápido sale fino y lento sale grueso, como una birome.
                    let v = s.speed.last_mut().unwrap();
                    let w = (1.45 - d * 0.045).clamp(0.55, 1.35);
                    v.push(v.last().map_or(w, |o| o * 0.7 + w * 0.3));
                }
            }
            for (st, sp) in s.strokes.iter().zip(&s.speed) {
                let pts = with_pressure(st, sp);
                draw::ink(ui.painter(), pts.iter().map(|q| (r.min + vec2(q[0], q[1]), 2.6 * q[2])), widgets::rgb(s.color));
            }
            ui.horizontal(|ui| {
                for c in [[28, 52, 140], [24, 26, 32], [190, 35, 30]] { ink_dot(ui, c, &mut s.color) }
                if !s.strokes.is_empty() && widgets::button(ui, ic::ERASER, "Borrar y empezar de nuevo", Look::Ghost).clicked() { s.strokes.clear(); s.speed.clear() }
            });
            if s.strokes.iter().any(|x| x.len() > 1) {
                let raw: Vec<Vec<[f32; 3]>> = s.strokes.iter().zip(&s.speed).map(|(a, b)| with_pressure(a, b)).filter(|x| !x.is_empty()).collect();
                let f = |i: usize, g: fn(f32, f32) -> f32, z| raw.iter().flatten().map(|q| q[i]).fold(z, g);
                let (x0, y0, x1, y1) = (f(0, f32::min, f32::MAX), f(1, f32::min, f32::MAX), f(0, f32::max, f32::MIN), f(1, f32::max, f32::MIN));
                let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
                let n = raw.iter().map(|s| s.iter().map(|q| [(q[0] - x0) / w, (q[1] - y0) / h, q[2]]).collect()).collect();
                made = Some(Signature::Ink { strokes: Arc::new(n), aspect: w / h, color: s.color });
            }
        }
        SignTab::Type => {
            let r = ui.add(egui::TextEdit::singleline(&mut s.name).hint_text("Tu nombre").font(theme::body(17.0)).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 9)));
            if turned { r.request_focus() }
            let shown = if s.name.trim().is_empty() { "Tu nombre" } else { s.name.trim() };
            for (i, f) in docfonts::SCRIPTS.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
                let on = spring(ui.ctx(), resp.id.with(i), (s.font == i) as u8 as f32, 22.0, 0.0);
                // Siempre sobre papel blanco: así se ve la tinta que va a quedar.
                ui.painter().rect_filled(r, 11, mix(mix(p.sunken, Color32::WHITE, p.t), Color32::from_rgb(230, 237, 255), on));
                if on > 0.02 { ui.painter().rect_stroke(r, 11, Stroke::new(1.8 * on, p.blue), egui::StrokeKind::Inside); }
                let ink = widgets::rgb(s.color);
                ui.painter().with_clip_rect(r).text(r.left_center() + vec2(18.0 + 5.0 * on, 0.0), Align2::LEFT_CENTER, shown, egui::FontId::new(if *f == "Homemade Apple" { 19.0 } else { 27.0 }, egui::FontFamily::Name((*f).into())), ink);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { s.font = i }
            }
            ui.horizontal(|ui| for c in [[28, 52, 140], [24, 26, 32], [190, 35, 30]] { ink_dot(ui, c, &mut s.color) });
            if !s.name.trim().is_empty() { made = Some(Signature::Typed { text: s.name.trim().into(), font: docfonts::SCRIPTS[s.font].into(), color: s.color }) }
        }
        SignTab::Photo => {
            widgets::muted(ui, "Firmá en un papel blanco, sacale una foto y elegila. El fondo se borra solo.");
            if widgets::button(ui, ic::CAMERA, "Elegir foto", Look::Soft).clicked() {
                app.jobs.run(|| {
                    let f = ask::file(None, |d| d.add_filter("Imágenes", images::EXTS).pick_file()).transpose();
                    let r = f.map(|f| -> Res<Signature> {
                        let f = f?;
                        let b = std::fs::read(&f).msg("No pude leer la foto")?;
                        let img = cut_out(&images::decode(&b, &import::ext(&f))?).ok_or("No encontré una firma en esa foto")?;
                        let name = free_path(&store::dir(), "firma", "png").file_name().unwrap().to_string_lossy().into_owned();
                        store::write_safe(&store::dir().join(&name), &images::encode(&img, Format::Png, 100)?)?;
                        Ok(Signature::Image { file: name, w: img.width(), h: img.height() })
                    });
                    Box::new(move |app: &mut App, _: &egui::Context| match r {
                        Some(Ok(s)) => { app.set.signatures.insert(0, s); app.save_settings() }
                        Some(Err(e)) => app.failed(e),
                        None => {}
                    })
                });
            }
        }
    }
    let (no, ok) = footer(ui, ic::CHECK, "Usar esta firma", made.is_some());
    if let (true, Some(sig)) = (ok, made) {
        app.set.signatures.retain(|x| *x != sig);
        app.set.signatures.insert(0, sig.clone());
        app.set.signatures.truncate(8);
        app.save_settings();
        place(app, &sig);
        act = Do::Close;
    }
    if no { Do::Close } else { act }
}

fn ink_dot(ui: &mut Ui, c: Rgb, v: &mut Rgb) {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let k = spring(ui.ctx(), resp.id, if *v == c { 1.0 } else { 0.7 }, 24.0, 0.5);
    ui.painter().circle_filled(r.center(), 10.0 * k, widgets::rgb(c));
    // La tinta negra se perdería en la tarjeta oscura.
    ui.painter().circle_stroke(r.center(), 10.0 * k, Stroke::new(1.0, Color32::from_white_alpha((60.0 * pal().t) as u8)));
    if *v == c { ui.painter().circle_stroke(r.center(), 13.0, Stroke::new(2.0, pal().blue)); }
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { *v = c }
}

fn with_pressure(s: &[[f32; 2]], v: &[f32]) -> Vec<[f32; 3]> {
    let pts = draw::smooth(s);
    let n = pts.len().max(2) - 1;
    pts.into_iter().enumerate().map(|(i, q)| {
        let t = i as f32 / n as f32 * (v.len().max(1) - 1) as f32;
        let (a, b) = (v.get(t as usize).copied().unwrap_or(1.0), v.get(t as usize + 1).or(v.last()).copied().unwrap_or(1.0));
        [q[0], q[1], a + (b - a) * t.fract()]
    }).collect()
}

/// Deja sólo la tinta de una foto de una firma, recortada a su contorno.
fn cut_out(img: &image::DynamicImage) -> Option<image::DynamicImage> {
    let i = if img.width().max(img.height()) > 1400 { img.thumbnail(1400, 1400) } else { img.clone() };
    let gray = i.to_luma8();
    // El papel nunca es blanco parejo: se compara cada punto con su entorno.
    let around = image::imageops::fast_blur(&gray, (i.width().max(i.height()) as f32 / 28.0).max(4.0));
    let mut out = i.to_rgba8();
    for ((p, g), b) in out.pixels_mut().zip(gray.pixels()).zip(around.pixels()) {
        let d = b.0[0] as f32 - g.0[0] as f32;
        p.0[3] = (((d - 14.0) / 34.0).clamp(0.0, 1.0) * 255.0) as u8;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in out.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 120) {
        let _ = p;
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    (x1 > x0 + 8 && y1 > y0 + 4).then(|| image::imageops::crop_imm(&out, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image().into())
}

fn preview(ui: &Ui, s: &Signature, r: Rect, i: usize, app: &mut App) {
    match s {
        Signature::Ink { strokes, aspect, color } => {
            let (w, h) = if r.width() / r.height() > *aspect { (r.height() * aspect, r.height()) } else { (r.width(), r.width() / aspect) };
            let b = Rect::from_center_size(r.center(), vec2(w, h));
            for st in strokes.iter() { draw::ink(ui.painter(), st.iter().map(|q| (b.min + vec2(q[0] * w, q[1] * h), 1.6 * q[2])), widgets::rgb(*color)) }
        }
        Signature::Typed { text, font, color } => {
            let g = ui.painter().layout_no_wrap(text.clone(), egui::FontId::new(24.0, egui::FontFamily::Name(font.as_str().into())), widgets::rgb(*color));
            let k = (r.width() / g.size().x).min(1.0);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, text, egui::FontId::new(24.0 * k, egui::FontFamily::Name(font.as_str().into())), widgets::rgb(*color));
        }
        Signature::Image { file, w, h } => {
            let t = app.thumbs.entry(format!("firma-{file}-{i}")).or_insert_with(|| {
                let i = image::open(store::dir().join(file)).ok()?.thumbnail(300, 150).to_rgba8();
                Some(ui.ctx().load_texture(file, super::jobs::color_image(&i), egui::TextureOptions::LINEAR))
            });
            if let Some(t) = t {
                let k = (r.width() / *w as f32).min(r.height() / *h as f32);
                ui.painter().image(t.id(), Rect::from_center_size(r.center(), vec2(*w as f32 * k, *h as f32 * k)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
    }
}

fn place(app: &mut App, s: &Signature) {
    let Some(ed) = &mut app.ed else {
        app.say("Firma guardada. Abrí un PDF para usarla.");
        return;
    };
    match s {
        Signature::Ink { strokes, aspect, color } => {
            let (w, h) = if *aspect > 2.6 { (170.0, 170.0 / aspect) } else { (65.0 * aspect, 65.0) };
            ed.stamp("Firma".into(), Kind::Ink { strokes: strokes.clone(), color: *color, width: 1.7 }, vec2(w, h));
        }
        Signature::Typed { text, font, color } => {
            let style = TextStyle { font: font.clone(), size: 34.0, color: *color, line: 1.4, ..Default::default() };
            let w = docfonts::width(&docfonts::face(font), 34.0, text) + 8.0;
            ed.stamp("Firma".into(), Kind::Text { text: text.clone(), style }, vec2(w, 34.0 * 1.4));
        }
        Signature::Image { file, .. } => match std::fs::read(store::dir().join(file)).msg("No encontré esa firma").and_then(|b| import::asset("Firma".into(), b, "png")) {
            Ok(a) => ed.stamp_image(a),
            Err(e) => app.failed(e),
        },
    }
    app.screen = Screen::Editor;
}

fn repeat_ui(app: &mut App, ui: &mut Ui, s: &mut RepeatState) -> Do {
    let Some(ed) = &mut app.ed else { return Do::Close };
    let p = pal();
    header(ui, if s.number { "Números de página" } else { "Marca de agua" }, "");
    // Vista previa en vivo.
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 190.0), Sense::hover());
    ui.painter().rect_filled(r, 14, p.sunken);
    let (pw, ph) = ed.doc.pages[ed.canvas.current].size;
    let k = (r.height() - 24.0) / ph.max(pw * 0.6);
    let page = Rect::from_center_size(r.center(), vec2(pw, ph) * k);
    ui.painter().add(theme::shadow(14, 4, 0.14).as_shape(page, 2));
    ui.painter().rect_filled(page, 2, Color32::WHITE);
    for i in 0..9 { ui.painter().rect_filled(Rect::from_min_size(page.min + vec2(pw * 0.12, ph * (0.12 + i as f32 * 0.08)) * k, vec2(pw * [0.76, 0.7, 0.74, 0.4][i % 4], 6.0) * k), 1, Color32::from_gray(222)); }
    let shown = expand(&s.text, ed.canvas.current + 1, ed.doc.pages.len());
    let e = repeated(s, &shown, (pw, ph), 0);
    let c = page.min + vec2(e.center().0, e.center().1) * k;
    let g = ui.painter().layout_no_wrap(shown.clone(), egui::FontId::new((s.size * k).max(5.0), egui::FontFamily::Name("fuerte".into())), Color32::PLACEHOLDER);
    let col = widgets::rgb(s.color).gamma_multiply(s.opacity);
    let mut t = egui::epaint::TextShape::new(c - g.size() / 2.0, g, col).with_angle_and_anchor(e.angle.to_radians(), Align2::CENTER_CENTER);
    t.fallback_color = col;
    ui.painter().with_clip_rect(page.intersect(ui.clip_rect())).add(t);
    ui.add_space(6.0);

    widgets::field(ui, if s.number { "Texto — {n} es el número y {total} el total" } else { "Texto" }, &mut s.text, "");
    if s.number {
        widgets::segmented(ui, "lugar", &mut s.place, &[(0, "Izquierda"), (1, "Centro"), (2, "Derecha"), (3, "Arriba")]);
        widgets::slider(ui, "Tamaño", &mut s.size, 6.0..=28.0, 10.0, |v| format!("{v:.0} pt"));
        if ed.doc.pages.len() > 1 { widgets::toggle(ui, &mut s.skip_first, "Saltear la primera hoja"); }
    } else {
        widgets::slider(ui, "Tamaño", &mut s.size, 20.0..=200.0, 90.0, |v| format!("{v:.0} pt"));
        let mut o = s.opacity * 100.0;
        if widgets::slider(ui, "Opacidad", &mut o, 5.0..=100.0, 16.0, |v| format!("{v:.0} %")).changed() { s.opacity = o / 100.0 }
    }
    widgets::colors(ui, "repetir", &mut s.color);
    let (no, ok) = footer(ui, ic::CHECK, "Poner en todas", !s.text.trim().is_empty());
    if ok {
        let total = ed.doc.pages.len();
        for i in 0..total {
            if s.number && s.skip_first && i == 0 { continue }
            let id = ed.doc.id();
            let size = ed.doc.pages[i].shown_size();
            let turns = ed.doc.pages[i].turns.rem_euclid(4);
            let mut e = repeated(s, &s.text, size, id);
            if turns != 0 {
                // El lugar se elige sobre la hoja como se ve, y se lleva a la hoja sin girar.
                let (c, (w, h)) = (e.center(), size);
                let (x, y) = match turns { 1 => (c.1, w - c.0), 2 => (w - c.0, h - c.1), _ => (h - c.1, c.0) };
                e.rect[0] = x - e.rect[2] / 2.0;
                e.rect[1] = y - e.rect[3] / 2.0;
                e.angle -= turns as f32 * 90.0;
            }
            ed.doc.pages[i].elements.push(e);
        }
        ed.touch();
        return Do::Close;
    }
    if no { Do::Close } else { Do::Stay }
}

fn repeated(s: &RepeatState, text: &str, (w, h): (f32, f32), id: u64) -> Element {
    let bold = if s.number { "Liberation Sans" } else { "Poppins Bold" };
    let style = TextStyle { font: bold.into(), size: s.size, color: s.color, align: if s.number { [Align::Left, Align::Center, Align::Right, Align::Center][s.place] } else { Align::Center }, ..Default::default() };
    let lh = s.size * style.line;
    let (rect, angle) = if s.number {
        ([36.0, if s.place == 3 { 20.0 } else { h - 24.0 - lh }, w - 72.0, lh], 0.0)
    } else {
        let tw = docfonts::width(&docfonts::face(bold), s.size, text) + 10.0;
        ([(w - tw) / 2.0, (h - lh) / 2.0, tw, lh], -(h.atan2(w).to_degrees()))
    };
    Element { angle, opacity: s.opacity, name: if s.number { "Números de página" } else { "Marca de agua" }.into(), ..Element::new(id, rect, Kind::Text { text: text.into(), style }) }
}

fn nup_ui(app: &mut App, ui: &mut Ui, cols: &mut usize, rows: &mut usize) -> Do {
    let Some(ed) = &app.ed else { return Do::Close };
    let p = pal();
    let n = ed.doc.pages.len();
    header(ui, "Varias por hoja", "Para imprimir ahorrando papel. Arma un documento nuevo; este queda como está.");
    let mut v = (*cols, *rows);
    widgets::segmented(ui, "nup", &mut v, &[((2, 1), "2"), ((2, 2), "4"), ((2, 3), "6"), ((3, 3), "9")]);
    (*cols, *rows) = v;
    let land = *cols > *rows;
    let sheet = if land { (A4.1, A4.0) } else { A4 };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 190.0), Sense::hover());
    ui.painter().rect_filled(r, 14, p.sunken);
    let w = spring(ui.ctx(), Id::unique("nup-w"), sheet.0, 16.0, 0.3);
    let h = spring(ui.ctx(), Id::unique("nup-h"), sheet.1, 16.0, 0.3);
    let k = 160.0 / w.max(h);
    let page = Rect::from_center_size(r.center(), vec2(w, h) * k);
    ui.painter().add(theme::shadow(14, 4, 0.14).as_shape(page, 2));
    ui.painter().rect_filled(page, 2, Color32::WHITE);
    let cell = vec2(page.width() / *cols as f32, page.height() / *rows as f32);
    for i in 0..*cols * *rows {
        let c = Rect::from_min_size(page.min + vec2((i % *cols) as f32 * cell.x, (i / *cols) as f32 * cell.y), cell).shrink(3.0);
        let a = widgets::appear(ui.ctx(), Id::unique(("nup", *cols, *rows, i)), i as f32 * 0.03, 0.3);
        ui.painter().rect_filled(widgets::scaled(c, a), 2, mix(Color32::WHITE, p.blue, 0.14));
        ui.painter().text(c.center(), Align2::CENTER_CENTER, i + 1, theme::strong(12.0), p.blue.gamma_multiply(a));
    }
    let sheets = n.div_ceil(*cols * *rows);
    widgets::muted(ui, format!("{n} hojas entran en {sheets}"));
    let (no, ok) = footer(ui, ic::CHECK, "Armar", true);
    if ok {
        let (doc, c, r) = (ed.doc.clone(), *cols, *rows);
        app.play(Show::new(Does::Deal(c as u8, r as u8), "Acomodando…", "PDF", n).pages(&app.jobs, &doc, &(0..n).collect::<Vec<_>>()));
        app.jobs.run(move || {
            let name = format!("{} ({} por hoja)", doc.name, c * r);
            let res = export::build(&doc, &(0..n).collect::<Vec<_>>(), &Options::default()).and_then(|b| export::nup(&b, c, r, sheet)).and_then(|b| {
                let mut d = Doc::new(name.clone());
                d.add_pdf(Source::new(name, b), 0)?;
                Ok(d)
            });
            Box::new(move |app: &mut App, ctx: &egui::Context| match res { Ok(d) => { app.quiet(); app.open_doc(ctx, d) } Err(e) => app.failed(e) })
        });
        return Do::Close;
    }
    if no { Do::Close } else { Do::Stay }
}

fn info_ui(app: &mut App, ui: &mut Ui) -> Do {
    let Some(ed) = &mut app.ed else { return Do::Close };
    header(ui, "Título y autor", "Se guarda adentro del PDF y lo muestran los lectores.");
    let m = &mut ed.doc.meta;
    let mut ch = widgets::field(ui, "Título", &mut m.title, "").changed();
    ch |= widgets::field(ui, "Autor", &mut m.author, "").changed();
    ch |= widgets::field(ui, "Tema", &mut m.subject, "").changed();
    ch |= widgets::field(ui, "Palabras clave", &mut m.keywords, "").changed();
    if ch { ed.touch() }
    ui.add_space(12.0);
    fine(ui)
}

fn settings_ui(app: &mut App, ui: &mut Ui) -> Do {
    header(ui, "Ajustes", "");
    let mut ch = false;
    let full = ui.available_width();
    let wide = full > 520.0;
    // Dos columnas si entran; si no, una abajo de la otra.
    let half = if wide { (full - 24.0) / 2.0 } else { full };
    let look = |ui: &mut Ui, app: &mut App| {
        ui.set_width(half);
        widgets::title(ui, "Aspecto");
        let mut dark = app.set.dark;
        let b = widgets::toggle(ui, &mut dark, "Tema oscuro");
        if b.changed() { app.flip_theme(ui.ctx(), b.rect.left_center() + vec2(19.0, 0.0)) }
        widgets::toggle(ui, &mut app.set.calm, "Menos movimiento").changed()
    };
    let cito = |ui: &mut Ui, app: &mut App| {
        ui.set_width(half);
        widgets::title(ui, "Cito");
        let mut ch = widgets::toggle(ui, &mut app.set.buddy, "Que me acompañe").changed();
        let t = spring(ui.ctx(), Id::unique("cito-habla"), app.set.buddy as u8 as f32, 20.0, 0.0);
        widgets::fold(ui, Id::unique("cito-habla-cuerpo"), t, |ui| {
            widgets::muted(ui, "Consejos y comentarios");
            ch |= widgets::segmented(ui, "cito-comenta", &mut app.set.talk, &[(0, "Nunca"), (1, "Cada tanto"), (2, "Seguido")]);
        });
        ch | widgets::toggle(ui, &mut app.set.scenes, "Escenas al exportar").changed()
    };
    if wide {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            ch |= ui.vertical(|ui| look(ui, app)).inner;
            ch |= ui.vertical(|ui| cito(ui, app)).inner;
        });
    } else {
        ch |= look(ui, app);
        ui.add_space(8.0);
        ch |= cito(ui, app);
    }
    if ch { app.save_settings() }
    if app.set.buddy { widgets::muted(ui, "Un clic y te cuenta algo. Clic derecho y le das órdenes. Arrastralo y se queda donde lo dejes."); }
    ui.add_space(10.0);
    widgets::title(ui, "Atajos");
    egui::Grid::new("atajos").num_columns(if wide { 4 } else { 2 }).spacing([16.0, 5.0]).show(ui, |ui| {
        for (i, (k, t)) in [
            ("Ctrl + O", "Abrir"), ("Ctrl + S", "Guardar proyecto"), ("Ctrl + E", "Exportar"), ("Ctrl + Z / Y", "Deshacer y rehacer"), ("Ctrl + D", "Duplicar"), ("Ctrl + G", "Agrupar"),
            ("Ctrl + rueda", "Acercar y alejar"), ("Ctrl + 0", "Ajustar a la ventana"), ("Espacio", "Arrastrar la vista"), ("F", "Ver sólo la hoja"), ("V  T  P  M", "Elegir, texto, lápiz, marcador"),
            ("R  O  A  L", "Rectángulo, elipse, flecha, línea"), ("X  K  I", "Censurar, recortar, tomar color"), ("Flechas", "Mover; con Mayús, de a 10"),
        ].into_iter().enumerate() {
            ui.label(egui::RichText::new(k).font(theme::strong(13.0)));
            widgets::muted(ui, t);
            if !wide || i % 2 == 1 { ui.end_row() }
        }
    });
    ui.add_space(8.0);
    widgets::muted(ui, format!("Tus recientes y firmas están en {}", store::dir().display()));
    widgets::muted(ui, format!("Pdfcito {} · sin internet, sin cuentas, sin telemetría", env!("CARGO_PKG_VERSION")));
    fine(ui)
}
