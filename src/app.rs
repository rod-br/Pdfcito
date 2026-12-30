//! Estado general: pantallas, trabajos, avisos y archivos que entran y salen.
use crate::core::import::{self, Loaded};
use crate::core::model::*;
use crate::core::store::{self, Recent, Settings};
use crate::ui::convert::Convert;
use crate::ui::dialogs::Dialog;
use crate::ui::editor::Editor;
use crate::ui::jobs::Jobs;
use crate::ui::mascot::{self, Mood};
use crate::ui::theme::{self, Fonts, pal};
use crate::ui::widgets::{self, Float, ease, spring};
use crate::ui::{dialogs, home, picker};
use eframe::egui::{self, Align2, Id, Key, Rect, Sense, Stroke, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Home,
    Editor,
    Images,
}

/// Qué hacer con los archivos que se eligieron.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Intent {
    /// Según qué son y dónde se soltaron.
    Auto,
    /// Un documento nuevo con todo.
    Pdf,
    Convert,
    Sign,
    /// Agregar al documento abierto, en esa posición.
    Insert(usize),
    /// Imagen para ubicar sobre la hoja.
    Stamp,
}

pub struct Toast {
    text: String,
    good: bool,
    born: f64,
    file: Option<PathBuf>,
}

pub struct App {
    pub screen: Screen,
    pub ed: Option<Editor>,
    pub conv: Convert,
    pub set: Settings,
    pub jobs: Jobs,
    pub fonts: Fonts,
    pub dialog: Option<Dialog>,
    /// Texto de lo que se está haciendo, con el avance si se conoce.
    pub busy: Option<(String, Option<Arc<std::sync::atomic::AtomicU32>>)>,
    pub thumbs: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    toasts: Vec<Toast>,
    party: Option<f64>,
    pending: Vec<PathBuf>,
    settings_dirty: bool,
    shown: Screen,
    changed_at: f64,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, files: Vec<PathBuf>) -> Self {
        let set = Settings::load();
        let fonts = Fonts::install(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, set.dark, set.calm);
        // Buscar las fuentes del sistema tarda: se adelanta mientras se ve el inicio.
        std::thread::spawn(|| std::sync::LazyLock::force(&crate::core::fonts::SYSTEM_FAMILIES).len());
        Self {
            screen: Screen::Home, ed: None, conv: Convert::default(), set, jobs: Jobs::new(&cc.egui_ctx), fonts, dialog: None, busy: None,
            thumbs: Default::default(), toasts: vec![], party: None, pending: files, settings_dirty: false, shown: Screen::Home, changed_at: 0.0,
        }
    }

    pub fn failed(&mut self, text: String) {
        self.busy = None;
        self.toasts.push(Toast { text, good: false, born: -1.0, file: None });
    }
    pub fn say(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast { text: text.into(), good: true, born: -1.0, file: None });
    }
    /// Algo salió bien: aviso con acceso al archivo y papelitos.
    pub fn done(&mut self, ctx: &egui::Context, text: impl Into<String>, file: Option<PathBuf>) {
        self.busy = None;
        self.party = Some(ctx.input(|i| i.time));
        self.toasts.push(Toast { text: text.into(), good: true, born: -1.0, file });
    }
    pub fn save_settings(&mut self) {
        self.settings_dirty = true;
    }

    /// Elegir archivos sin frenar la interfaz.
    pub fn pick(&mut self, intent: Intent) {
        let dir = self.set.last_dir.clone();
        self.jobs.run(move || {
            let mut d = rfd::FileDialog::new();
            if let Some(p) = dir.filter(|d| d.is_dir()) { d = d.set_directory(p) }
            let imgs = crate::core::images::EXTS;
            let docs: Vec<&str> = ["pdf"].iter().chain(import::DOCS).copied().collect();
            let all: Vec<&str> = ["pdfcito"].iter().chain(&docs).chain(imgs).copied().collect();
            d = match intent {
                Intent::Stamp => d.add_filter("Imágenes", imgs),
                Intent::Convert => d.add_filter("Imágenes y PDF", &imgs.iter().chain(&["pdf"]).copied().collect::<Vec<_>>()),
                _ => d.add_filter("Todo lo que abre Pdfcito", &all).add_filter("PDF", &["pdf"]).add_filter("Imágenes", imgs).add_filter("Documentos", &docs),
            };
            let got = if intent == Intent::Stamp { d.pick_file().map(|f| vec![f]) } else { d.pick_files() };
            Box::new(move |app: &mut App, ctx: &egui::Context| if let Some(f) = got { app.open(ctx, f, intent) })
        });
    }
    /// Pide dónde guardar y sigue con `then`.
    pub fn pick_save(&mut self, name: &str, ext: &'static str, then: impl FnOnce(&mut App, &egui::Context, PathBuf) + Send + 'static) {
        let (dir, name) = (self.set.last_dir.clone(), name.to_string());
        self.jobs.run(move || {
            // Para pruebas automáticas, donde no hay quien conteste el diálogo.
            let p = match std::env::var_os("PDFCITO_GUARDAR_EN") {
                Some(d) => Some(free_path(d.as_ref(), &name, ext)),
                None => {
                    let mut d = rfd::FileDialog::new().set_file_name(format!("{name}.{ext}")).add_filter(ext, &[ext]);
                    if let Some(p) = dir.filter(|d| d.is_dir()) { d = d.set_directory(p) }
                    d.save_file().map(|p| if p.extension().is_none() { p.with_extension(ext) } else { p })
                }
            };
            Box::new(move |app: &mut App, ctx: &egui::Context| if let Some(p) = p {
                app.remember_dir(&p);
                then(app, ctx, p)
            })
        });
    }
    pub fn pick_folder(&mut self, then: impl FnOnce(&mut App, &egui::Context, PathBuf) + Send + 'static) {
        let dir = self.set.last_dir.clone();
        self.jobs.run(move || {
            let p = std::env::var_os("PDFCITO_GUARDAR_EN").map(PathBuf::from).or_else(|| {
                let mut d = rfd::FileDialog::new();
                if let Some(p) = dir.filter(|d| d.is_dir()) { d = d.set_directory(p) }
                d.pick_folder()
            });
            Box::new(move |app: &mut App, ctx: &egui::Context| if let Some(p) = p { then(app, ctx, p) })
        });
    }
    fn remember_dir(&mut self, p: &std::path::Path) {
        self.set.last_dir = p.parent().map(Into::into);
        self.save_settings();
    }

    /// Entrada única de archivos: soltados, elegidos o por línea de comandos.
    pub fn open(&mut self, ctx: &egui::Context, files: Vec<PathBuf>, intent: Intent) {
        let mut files: Vec<PathBuf> = files.into_iter().flat_map(|f| if f.is_dir() { folder(&f) } else { vec![f] }).collect();
        if let Some(f) = files.first() { self.remember_dir(&f.clone()) }
        if let Some(i) = files.iter().position(|f| import::ext(f) == "pdfcito") {
            let f = files.swap_remove(i);
            return self.open_project(f.clone(), None, Some(f));
        }
        let unknown: Vec<_> = files.iter().filter(|f| !import::is_supported(f)).cloned().collect();
        files.retain(|f| import::is_supported(f));
        for f in unknown.iter().take(3) {
            self.failed(format!("No sé abrir «{}»", f.file_name().unwrap_or_default().to_string_lossy()));
        }
        if files.is_empty() { return }
        let intent = match intent {
            Intent::Auto if self.screen == Screen::Images => Intent::Convert,
            Intent::Auto if self.screen == Screen::Editor && self.ed.is_some() => Intent::Insert(self.ed.as_ref().unwrap().doc.pages.len()),
            Intent::Auto if files.iter().all(|f| import::is_image(f)) => {
                self.dialog = Some(Dialog::Choice(files));
                return;
            }
            Intent::Auto => Intent::Pdf,
            i => i,
        };
        if intent == Intent::Convert {
            self.screen = Screen::Images;
            return self.conv.add(files, &self.jobs, ctx);
        }
        self.load(files, intent, None);
    }

    pub fn load(&mut self, files: Vec<PathBuf>, intent: Intent, password: Option<String>) {
        self.busy = Some((if files.len() == 1 { "Abriendo…".into() } else { format!("Abriendo {} archivos…", files.len()) }, None));
        self.jobs.run(move || {
            use rayon::prelude::*;
            let got: Vec<_> = files.into_par_iter().map(|f| { let r = import::load(&f, password.as_deref()); (f, r) }).collect();
            let wrong = password.is_some();
            Box::new(move |app: &mut App, ctx: &egui::Context| app.loaded(ctx, got, intent, wrong))
        });
    }

    fn loaded(&mut self, ctx: &egui::Context, got: Vec<(PathBuf, crate::core::Res<Loaded>)>, intent: Intent, wrong: bool) {
        self.busy = None;
        let mut ready = vec![];
        for (f, r) in got {
            match r {
                Ok(l) => ready.push((f, l)),
                Err(e) if e == "password" => self.dialog = Some(Dialog::Password { file: f, text: String::new(), intent, wrong }),
                Err(e) => self.failed(e),
            }
        }
        if ready.is_empty() { return }
        if intent == Intent::Stamp {
            if let (Some(ed), Some((_, Loaded::Image(a)))) = (&mut self.ed, ready.pop()) { ed.stamp_image(a) }
            return;
        }
        let new = !matches!(intent, Intent::Insert(_)) || self.ed.is_none();
        let mut at = match intent { Intent::Insert(i) if !new => i, _ => 0 };
        if new {
            self.close_editor();
            let files: Vec<PathBuf> = ready.iter().map(|r| r.0.clone()).collect();
            self.ed = Some(Editor::new(ctx, Doc::new(file_stem(&files[0])), Some(crate::ui::editor::opened_id(&files))));
        }
        let ed = self.ed.as_mut().unwrap();
        let (mut count, mut errors) = (0, vec![]);
        for (_, l) in ready {
            let r = match l {
                Loaded::Pdf(s) => ed.doc.add_pdf(s, at),
                Loaded::Image(a) => {
                    let id = ed.doc.add_asset(a);
                    let p = ed.doc.image_page(id);
                    let at = at.min(ed.doc.pages.len());
                    ed.doc.pages.insert(at, p);
                    Ok(1)
                }
            };
            match r { Ok(n) => { at += n; count += n } Err(e) => errors.push(e) }
        }
        if ed.doc.pages.is_empty() {
            self.ed = None;
        } else {
            if new { ed.begin() } else { ed.touch() }
            self.screen = Screen::Editor;
            if intent == Intent::Sign { self.dialog = Some(Dialog::Sign(Default::default())) }
            if !new { self.say(if count == 1 { "Se agregó 1 página".into() } else { format!("Se agregaron {count} páginas") }) }
        }
        errors.into_iter().for_each(|e| self.failed(e));
    }

    pub fn open_project(&mut self, file: PathBuf, recent: Option<String>, path: Option<PathBuf>) {
        self.busy = Some(("Abriendo proyecto…".into(), None));
        self.jobs.run(move || {
            let r = std::fs::read(&file).map_err(|e| format!("No pude abrir el proyecto: {e}")).and_then(|b| store::unpack(&b));
            Box::new(move |app: &mut App, ctx: &egui::Context| {
                app.busy = None;
                match r {
                    Ok(doc) if doc.pages.is_empty() => app.failed("El proyecto no tiene páginas".into()),
                    Ok(doc) => {
                        app.close_editor();
                        let mut ed = Editor::new(ctx, doc, recent);
                        ed.path = path;
                        ed.begin();
                        app.ed = Some(ed);
                        app.screen = Screen::Editor;
                    }
                    Err(e) => app.failed(e),
                }
            })
        });
    }
    pub fn open_doc(&mut self, ctx: &egui::Context, doc: Doc) {
        self.close_editor();
        let mut ed = Editor::new(ctx, doc, None);
        ed.begin();
        self.ed = Some(ed);
        self.screen = Screen::Editor;
    }
    /// Guarda una copia en recientes antes de soltar el documento.
    pub fn close_editor(&mut self) {
        self.autosave(true);
        self.ed = None;
    }

    /// Copia de trabajo en segundo plano. Así «recientes» siempre puede seguir donde se dejó.
    fn autosave(&mut self, now: bool) {
        let Some(ed) = &mut self.ed else { return };
        if !ed.needs_autosave(now) { return }
        let doc = ed.doc.clone();
        if let Some(old) = ed.replaces.take() {
            self.set.forget(&old);
            self.thumbs.remove(&old);
        }
        let r = Recent { id: ed.recent.clone(), name: doc.name.clone(), pages: doc.pages.len(), when: store::now(), path: ed.path.clone() };
        self.jobs.run(move || {
            // Uno por vez y en orden: una copia vieja nunca pisa a una nueva.
            static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
            let res = store::pack(&doc).and_then(|b| store::write_safe(&r.file(), &b));
            if let Ok(i) = crate::core::render::full(&doc, 0, 300.0 / doc.pages[0].size.0.max(doc.pages[0].size.1)) {
                let _ = i.save(r.thumb());
            }
            Box::new(move |app: &mut App, _: &egui::Context| match res {
                Ok(()) => {
                    app.thumbs.remove(&r.id);
                    app.set.touch(r);
                    app.save_settings();
                }
                Err(e) => app.failed(e),
            })
        });
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() { return }
        let hit = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
        let cmd = egui::Modifiers::COMMAND;
        if hit(cmd, Key::O) { self.pick(if self.screen == Screen::Images { Intent::Convert } else { Intent::Pdf }) }
        if self.screen == Screen::Editor && self.ed.is_some() {
            if hit(cmd | egui::Modifiers::SHIFT, Key::S) { self.save_project(true) }
            if hit(cmd, Key::S) { self.save_project(false) }
            if hit(cmd, Key::E) { self.dialog = Some(Dialog::Export(Default::default())) }
        }
    }

    pub fn save_project(&mut self, ask: bool) {
        let Some(ed) = &self.ed else { return };
        let (doc, path) = (ed.doc.clone(), ed.path.clone());
        let write = move |app: &mut App, _: &egui::Context, p: PathBuf| {
            if let Some(ed) = &mut app.ed {
                ed.path = Some(p.clone());
                ed.mark_for_autosave();
            }
            app.jobs.run(move || {
                let r = store::pack(&doc).and_then(|b| store::write_safe(&p, &b));
                Box::new(move |app: &mut App, _: &egui::Context| match r {
                    Ok(()) => app.toasts.push(Toast { text: "Proyecto guardado".into(), good: true, born: -1.0, file: Some(p) }),
                    Err(e) => app.failed(e),
                })
            });
        };
        match path.filter(|_| !ask) {
            Some(p) => { let ctx = egui::Context::default(); write(self, &ctx, p) }
            None => { let name = ed.doc.name.clone(); self.pick_save(&name, "pdfcito", write) }
        }
    }

    fn rail(&mut self, ui: &mut egui::Ui) {
        let p = pal();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, p.surface);
        ui.painter().vline(full.right(), full.y_range(), Stroke::new(1.0, p.line));
        let mut items = vec![(Screen::Home, ic::HOUSE, "Inicio")];
        if self.ed.is_some() { items.push((Screen::Editor, ic::FILE_PDF, "Documento")) }
        items.push((Screen::Images, ic::IMAGES, "Imágenes"));
        let mut y = full.top() + 14.0;
        let mut active = None;
        for (s, glyph, name) in items {
            let r = Rect::from_min_size(pos2(full.left() + 6.0, y), vec2(full.width() - 12.0, 58.0));
            if s == self.screen { active = Some(r) }
            y += 64.0;
            let resp = ui.interact(r, Id::unique(("rail", name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            let on = spring(ui.ctx(), resp.id, (s == self.screen) as u8 as f32, 22.0, 0.0);
            let h = spring(ui.ctx(), resp.id.with("h"), resp.hovered() as u8 as f32, 24.0, 0.4);
            if let Some(a) = active.filter(|_| s == self.screen) {
                let ay = spring(ui.ctx(), Id::unique("rail-y"), a.top() - full.top(), 20.0, 0.35) + full.top();
                ui.painter().rect_filled(Rect::from_min_size(pos2(a.left(), ay), a.size()), 13, p.red_soft);
            }
            let col = theme::mix(theme::mix(p.muted, p.ink, h), p.red, on);
            let f = if on > 0.5 { theme::filled(23.0 + h * 2.0) } else { theme::body(23.0 + h * 2.0) };
            ui.painter().text(r.center_top() + vec2(0.0, 22.0), Align2::CENTER_CENTER, glyph, f, col);
            ui.painter().text(r.center_top() + vec2(0.0, 45.0), Align2::CENTER_CENTER, name, theme::strong(11.0), col);
            if resp.clicked() { self.screen = s }
        }
        let foot = Rect::from_min_max(pos2(full.left(), full.bottom() - 92.0), full.max);
        ui.float(egui::UiBuilder::new().max_rect(foot), |ui| ui.vertical_centered(|ui| {
            if widgets::icon(ui, if self.set.dark { ic::SUN } else { ic::MOON }, if self.set.dark { "Tema claro" } else { "Tema oscuro" }, false).clicked() {
                self.set.dark = !self.set.dark;
                self.save_settings();
            }
            if widgets::icon(ui, ic::GEAR_SIX, "Ajustes y atajos", false).clicked() { self.dialog = Some(Dialog::Settings) }
        }));
    }

    fn drop_overlay(&mut self, ui: &egui::Ui) {
        let over = ui.input(|i| !i.raw.hovered_files.is_empty());
        let a = spring(ui.ctx(), Id::unique("caen"), over as u8 as f32, 20.0, 0.0);
        if a < 0.01 { return }
        let p = pal();
        let r = ui.ctx().content_rect();
        let l = egui::LayerId::new(egui::Order::Foreground, Id::unique("caen"));
        let mut u = egui::Ui::new(ui.ctx().clone(), Id::unique("caen-ui"), egui::UiBuilder::new().layer_id(l).max_rect(r));
        u.painter().rect_filled(r, 0, p.desk.gamma_multiply(0.94 * a));
        u.set_opacity(a);
        widgets::marching(&u, r.shrink(22.0 + 12.0 * (1.0 - a)), 26.0, Stroke::new(3.0, p.red), 46.0);
        mascot::draw(&u, r.center() - vec2(0.0, 50.0), 190.0 * (0.85 + 0.15 * a), Mood::Hungry);
        let t = match self.screen {
            Screen::Home => "Soltá, que me los como",
            Screen::Editor => "Soltá para agregar páginas al final",
            Screen::Images => "Soltá para sumar a la lista",
        };
        u.painter().text(r.center() + vec2(0.0, 92.0), Align2::CENTER_CENTER, t, theme::display(30.0), p.ink);
    }

    fn busy_overlay(&mut self, ui: &egui::Ui) {
        // Lo que tarda un parpadeo no merece un cartel.
        let a = ui.ctx().animate_bool_with_time(Id::unique("ocupado"), self.busy.is_some(), 0.25);
        let Some((text, prog)) = &self.busy else { return };
        ui.ctx().request_repaint();
        if a < 0.5 { return }
        let a = (a - 0.5) * 2.0;
        let p = pal();
        let r = ui.ctx().content_rect();
        let l = egui::LayerId::new(egui::Order::Foreground, Id::unique("ocupado"));
        let mut u = egui::Ui::new(ui.ctx().clone(), Id::unique("ocupado-ui"), egui::UiBuilder::new().layer_id(l).max_rect(r));
        u.interact(r, Id::unique("ocupado-tapa"), Sense::click_and_drag());
        u.set_opacity(a);
        u.painter().rect_filled(r, 0, p.desk.gamma_multiply(0.82));
        let c = Rect::from_center_size(r.center(), vec2(330.0, 270.0));
        u.painter().add(theme::shadow(40, 16, 0.2).as_shape(c, 24));
        u.painter().rect_filled(c, 24, p.surface);
        mascot::draw(&u, c.center() - vec2(0.0, 40.0), 128.0, Mood::Chewing);
        // Migas que entran por la boca.
        let t = u.input(|i| i.time) as f32;
        for i in 0..5 {
            let k = (t * 0.9 + i as f32 * 0.2).fract();
            let from = c.center() + vec2(-150.0 + 24.0 * (i as f32).sin(), -70.0 + i as f32 * 14.0);
            let to = c.center() + vec2(-8.0, -20.0);
            let q = from.lerp(to, k * k) - vec2(0.0, (k * 3.14).sin() * 26.0);
            u.painter().rect_filled(Rect::from_center_size(q, Vec2::splat(9.0 * (1.0 - k * 0.7))), 2, [p.blue, p.yellow, p.green][i % 3].gamma_multiply((k * 6.0).min(1.0)));
        }
        u.painter().text(c.center_bottom() - vec2(0.0, 52.0), Align2::CENTER_CENTER, text, theme::strong(15.0), p.ink);
        let bar = Rect::from_center_size(c.center_bottom() - vec2(0.0, 26.0), vec2(230.0, 6.0));
        u.painter().rect_filled(bar, 3, p.line);
        let (x0, x1) = match prog {
            Some(v) => (0.0, spring(u.ctx(), Id::unique("avance"), v.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0, 12.0, 0.0)),
            None => { let k = (t * 0.8).fract(); ((k * 1.4 - 0.4).max(0.0), (k * 1.4).min(1.0)) }
        };
        u.painter().rect_filled(Rect::from_x_y_ranges(egui::lerp(bar.x_range(), x0)..=egui::lerp(bar.x_range(), x1.clamp(0.0, 1.0)), bar.y_range()), 3, p.red);
    }

    fn toasts(&mut self, ui: &egui::Ui) {
        let now = ui.input(|i| i.time);
        let p = pal();
        let r = ui.ctx().content_rect();
        let mut y = r.top() + 74.0;
        let mut open = None;
        for t in &mut self.toasts { if t.born < 0.0 { t.born = now } }
        for (i, t) in self.toasts.iter_mut().enumerate().rev() {
            let life = if t.good { 4.5 } else { 8.0 };
            let age = (now - t.born) as f32;
            let a = if theme::calm() { 1.0 } else { ease((age / 0.3).min(1.0)).min(((life - age) / 0.25).clamp(0.0, 1.0)) };
            let id = Id::unique(("aviso", (t.born * 1000.0) as i64, i));
            let area = egui::Area::new(id).order(egui::Order::Tooltip).fixed_pos(pos2(r.center().x + 39.0, y - (1.0 - a) * 34.0)).pivot(Align2::CENTER_TOP).show(ui.ctx(), |ui| {
                ui.set_opacity(a);
                widgets::card().inner_margin(egui::Margin::symmetric(14, 10)).shadow(theme::shadow(26, 8, 0.2)).show(ui, |ui| {
                    ui.set_max_width(400.0);
                    ui.horizontal(|ui| {
                        let (g, c) = if t.good { (ic::CHECK_CIRCLE, p.green) } else { (ic::WARNING_CIRCLE, p.red) };
                        ui.label(egui::RichText::new(g).font(theme::filled(21.0)).color(c));
                        ui.add(egui::Label::new(egui::RichText::new(&t.text).font(theme::strong(14.0))).wrap());
                        if let Some(f) = &t.file {
                            if import::ext(f) != "pdfcito" && ui.add(egui::Label::new(egui::RichText::new("Abrir").font(theme::strong(14.0)).color(p.blue)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { open = Some(f.clone()) }
                            if ui.add(egui::Label::new(egui::RichText::new("Ver carpeta").font(theme::strong(14.0)).color(p.blue)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { open = f.parent().map(Into::into) }
                        }
                    });
                });
            });
            if area.response.contains_pointer() && a > 0.9 { t.born = now - 0.4 }
            y += area.response.rect.height() + 10.0;
        }
        if !self.toasts.is_empty() { ui.ctx().request_repaint_after_secs(1.0 / 30.0) }
        self.toasts.retain(|t| now - t.born < if t.good { 4.5 } else { 8.0 });
        if let Some(f) = open { if let Err(e) = reveal(&f) { self.failed(e) } }
        if let Some(t0) = self.party {
            let t = ((now - t0) / 1.7) as f32;
            if t >= 1.0 { self.party = None }
            let l = egui::LayerId::new(egui::Order::Tooltip, Id::unique("fiesta"));
            let u = egui::Ui::new(ui.ctx().clone(), Id::unique("fiesta-ui"), egui::UiBuilder::new().layer_id(l).max_rect(r));
            mascot::confetti(&u, r.center_bottom() - vec2(0.0, r.height() * 0.25), t, r.height() * 0.62);
        }
    }
    pub fn celebrating(&self) -> bool {
        self.party.is_some()
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::apply(&ctx, self.set.dark, self.set.calm);
        if !self.pending.is_empty() {
            let f = std::mem::take(&mut self.pending);
            self.open(&ctx, f, Intent::Auto);
        }
        for then in self.jobs.done() { then(self, &ctx) }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.dialog = None;
            self.open(&ctx, dropped, Intent::Auto);
        }
        self.keys(&ctx);
        if self.screen == Screen::Editor && self.ed.is_none() { self.screen = Screen::Home }

        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, pal().desk);
        let rail = Rect::from_min_size(full.min, vec2(78.0, full.height()));
        ui.float(egui::UiBuilder::new().max_rect(rail), |ui| self.rail(ui));

        // Cambio de pantalla: entra deslizando.
        let now = ctx.input(|i| i.time);
        if self.shown != self.screen {
            self.shown = self.screen;
            self.changed_at = now;
        }
        let t = if theme::calm() { 1.0 } else { ease(((now - self.changed_at) as f32 / 0.32).clamp(0.0, 1.0)) };
        if t < 1.0 { ctx.request_repaint() }
        let area = Rect::from_min_max(pos2(rail.right(), full.top()), full.max);
        let shifted = area.translate(vec2(0.0, (1.0 - t) * 22.0));
        ui.float(egui::UiBuilder::new().max_rect(shifted).id_salt(match self.screen { Screen::Home => "h", Screen::Editor => "e", Screen::Images => "i" }), |ui| {
            ui.set_clip_rect(area);
            ui.set_opacity(0.15 + 0.85 * t);
            match self.screen {
                Screen::Home => home::show(self, ui),
                Screen::Editor => Editor::show(self, ui),
                Screen::Images => Convert::show(self, ui),
            }
        });
        dialogs::show(self, ui);
        self.drop_overlay(ui);
        self.busy_overlay(ui);
        self.toasts(ui);
        picker::overlay(&ctx);
        self.autosave(false);
        if std::mem::take(&mut self.settings_dirty) {
            if let Err(e) = self.set.save() { self.failed(e) }
        }
        let title = match (&self.ed, self.screen) { (Some(e), Screen::Editor) => format!("{} — Pdfcito", e.doc.name), _ => "Pdfcito".into() };
        if ctx.data(|d| d.get_temp::<String>(Id::unique("titulo"))).as_ref() != Some(&title) {
            ctx.data_mut(|d| d.insert_temp(Id::unique("titulo"), title.clone()));
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        // Al salir no hay más cuadros: la última copia se escribe acá mismo.
        if let Some(ed) = self.ed.as_mut().and_then(|e| e.needs_autosave(true).then_some(e)) {
            let r = Recent { id: ed.recent.clone(), name: ed.doc.name.clone(), pages: ed.doc.pages.len(), when: store::now(), path: ed.path.clone() };
            if store::pack(&ed.doc).and_then(|b| store::write_safe(&r.file(), &b)).is_ok() { self.set.touch(r) }
        }
        let _ = self.set.save();
    }
}

fn folder(f: &std::path::Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(f).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && import::is_supported(p)).collect();
    v.sort();
    v
}

/// Abre un archivo o carpeta con el programa del sistema.
fn reveal(p: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    let mut c = std::process::Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut c = std::process::Command::new("open");
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut c = std::process::Command::new("xdg-open");
    c.arg(p).spawn().map(|_| ()).map_err(|e| format!("No pude abrirlo: {e}"))
}

