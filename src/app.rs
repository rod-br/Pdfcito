//! Estado general: pantallas, trabajos, avisos y archivos que entran y salen.
use crate::core::Msg;
use crate::core::import::{self, Loaded};
use crate::core::model::*;
use crate::core::store::{self, Recent, Settings};
use crate::ui::cito::{Act, Cito, Place, Seat};
use crate::ui::canvas::Mode;
use crate::ui::convert::Convert;
use crate::ui::dialogs::Dialog;
use crate::ui::editor::Editor;
use crate::ui::jobs::Jobs;
use crate::ui::moves::{Flight, Reveal};
use crate::ui::stage::{End, Gift, Kind, Show};
use crate::ui::fx::{back, part};
use crate::ui::theme::{self, Fonts, mix, pal};
use crate::ui::widgets::{self, Float, Room, ease, spring};
use crate::ui::ask::{self, Ask};
use crate::ui::{dialogs, home, picker};
use eframe::egui::{self, Align2, Id, Key, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use egui_phosphor::regular as ic;
use std::path::PathBuf;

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
    /// Número de aviso: el momento en que nació se corre mientras alguien lo mira.
    n: u64,
    text: String,
    good: bool,
    born: f64,
    file: Option<PathBuf>,
    /// Lo que entregó Cito, que viene volando desde la escena.
    gift: Option<Gift>,
}

pub struct App {
    pub screen: Screen,
    pub ed: Option<Editor>,
    pub conv: Convert,
    pub set: Settings,
    pub jobs: Jobs,
    pub fonts: Fonts,
    pub cito: Cito,
    pub dialog: Option<Dialog>,
    /// Lo que se está haciendo, con su escena.
    pub busy: Option<Show>,
    shows: u32,
    pub thumbs: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// La hoja que está viajando entre el inicio y la mesa.
    pub flight: Option<Flight>,
    /// El tema viejo, mientras lo tapa el nuevo.
    reveal: Option<Reveal>,
    /// Desde cuándo se espera la foto para cambiar de tema.
    flipping: Option<f64>,
    /// Teclas que esperan al cuadro siguiente.
    late: Vec<egui::Event>,
    toasts: Vec<Toast>,
    party: Option<f64>,
    pending: Vec<PathBuf>,
    /// Los ajustes como estaban la última vez que se leyeron o se guardaron.
    base: Settings,
    settings_dirty: bool,
    /// Ya se vio si la ventana entra en la pantalla.
    placed: bool,
    /// El último tamaño de la ventana y desde cuándo lo tiene.
    sized: (Vec2, f64),
    shown: Screen,
    changed_at: f64,
    #[cfg(target_os = "linux")]
    pub way: Option<crate::ui::wayland::Wayland>,
    asker: Ask,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, set: Settings, files: Vec<PathBuf>) -> Self {
        let fonts = Fonts::install(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, set.dark, set.calm, true);
        // Buscar las fuentes del sistema tarda: se adelanta mientras se ve el inicio.
        std::thread::spawn(|| std::sync::LazyLock::force(&crate::core::fonts::SYSTEM_FAMILIES).len());
        Self {
            base: set.clone(), placed: false, sized: (Vec2::ZERO, 0.0),
            screen: Screen::Home, ed: None, conv: Convert::default(), set, jobs: Jobs::new(&cc.egui_ctx), fonts, cito: Cito::default(), dialog: None, busy: None, shows: 0,
            thumbs: Default::default(), flight: None, reveal: None, flipping: None, late: vec![], toasts: vec![], party: None, pending: files, settings_dirty: false, shown: Screen::Home, changed_at: 0.0,
            #[cfg(target_os = "linux")]
            way: None,
            asker: Ask::new(cc),
        }
    }

    /// Empieza algo que tarda. La primera escena va tranquila; después, más rápido.
    pub fn play(&mut self, s: Show) {
        self.busy = Some(s.pace(if self.shows == 0 { 1.1 } else { 1.35 }, self.shows < 3));
        self.shows += 1;
    }
    /// Lo que se estaba haciendo no salió. Si hay una escena en marcha, lo cuenta ella.
    pub fn failed(&mut self, text: String) {
        match self.busy.as_mut().filter(|s| !s.over()) {
            Some(s) => s.finish(End::Bad(text)),
            None => { self.cito.react(Act::Oops); self.warn(text) }
        }
    }
    /// Un aviso de algo que falló al costado, sin cortar lo que se esté haciendo.
    pub fn warn(&mut self, text: String) { self.toast(text, false, None, None) }
    pub fn say(&mut self, text: impl Into<String>) { self.toast(text.into(), true, None, None) }
    /// Algo salió bien: aviso con acceso al archivo y papelitos.
    pub fn done(&mut self, ctx: &egui::Context, text: impl Into<String>, file: Option<PathBuf>) {
        match self.busy.as_mut().filter(|s| !s.over()) {
            Some(s) => s.finish(End::Good { text: text.into(), file }),
            None => { self.celebrate(ctx); self.toast(text.into(), true, file, None) }
        }
    }
    /// Terminó y ya se ve en pantalla.
    pub fn quiet(&mut self) { if let Some(s) = &mut self.busy { s.finish(End::Quiet) } }
    pub fn celebrate(&mut self, ctx: &egui::Context) { self.party = Some(ctx.input(|i| i.time)) }
    pub fn toast(&mut self, text: String, good: bool, file: Option<PathBuf>, gift: Option<Gift>) {
        let n = self.toasts.last().map_or(0, |t| t.n + 1);
        // Lo mismo dos veces seguidas es un solo aviso.
        self.toasts.retain(|t| t.text != text || t.file.is_some());
        self.toasts.push(Toast { n, text, good, born: -1.0, file, gift });
    }
    pub fn save_settings(&mut self) {
        self.settings_dirty = true;
    }

    /// Pasa del tema claro al oscuro, o al revés. El nuevo se abre en círculo desde `from`.
    pub fn flip_theme(&mut self, ctx: &egui::Context, from: Pos2) {
        if self.flipping.is_some() { return }
        if theme::calm() { return self.flip(ctx) }
        self.flipping = Some(ctx.input(|i| i.time));
        let post = self.jobs.post();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
            post(Box::new(move |app: &mut App, ctx: &egui::Context| if app.flipping.is_some() {
                app.reveal = Some(Reveal::new(ctx, img, from));
                app.flip(ctx);
            }))
        })));
    }
    fn flip(&mut self, _: &egui::Context) {
        self.flipping = None;
        self.set.dark = !self.set.dark;
        self.save_settings();
        self.cito.react(Act::Light(!self.set.dark));
    }

    /// Si no entra cómoda en la pantalla, la ventana la ocupa toda. Después se recuerda cómo la dejan.
    fn window(&mut self, ctx: &egui::Context) {
        let (now, size, v) = ctx.input(|i| (i.time, i.content_rect().size(), i.viewport().clone()));
        if v.minimized == Some(true) || v.fullscreen == Some(true) { return }
        let max = v.maximized == Some(true);
        if let (false, Some(screen)) = (self.placed, v.monitor_size) {
            self.placed = true;
            // La primera vez se deja lugar para la barra de título y la de tareas. Un tamaño elegido a mano se respeta.
            let room = if self.set.window.is_some() { screen } else { screen - vec2(24.0, 96.0) };
            let big = size.x > room.x || size.y > room.y;
            if big && !max { ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size.min(screen * vec2(0.9, 0.8)))) }
            if (big || self.set.maximized) && !max { return ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true)) }
        }
        self.set.maximized = max;
        // Al agrandarla pasa por tamaños intermedios: vale el que se queda quieto.
        const STILL: f64 = 0.5;
        if self.sized.0 != size {
            self.sized = (size, now);
            ctx.request_repaint_after_secs(STILL as f32 + 0.05);
        } else if !max && now - self.sized.1 > STILL {
            self.set.window = Some(size.into());
        }
    }

    /// Elegir archivos sin frenar la interfaz.
    pub fn pick(&mut self, intent: Intent) {
        let title = match intent {
            Intent::Stamp => "Elegí una imagen",
            Intent::Convert => "Elegí las imágenes",
            Intent::Sign => "Elegí el PDF para firmar",
            Intent::Insert(_) => "Elegí qué agregar",
            Intent::Auto | Intent::Pdf => "Elegí los archivos",
        };
        self.ask(title, self.set.last_dir.clone(), move |d| {
            let imgs = crate::core::images::EXTS;
            let docs: Vec<&str> = ["pdf"].iter().chain(import::DOCS).copied().collect();
            let all: Vec<&str> = ["pdfcito"].iter().chain(&docs).chain(imgs).copied().collect();
            match intent {
                Intent::Stamp => d.add_filter("Imágenes", imgs).pick_file().map(|f| vec![f]),
                Intent::Convert => d.add_filter("Imágenes y PDF", &imgs.iter().chain(&["pdf"]).copied().collect::<Vec<_>>()).pick_files(),
                _ => d.add_filter("Todo lo que abre Pdfcito", &all).add_filter("PDF", &["pdf"]).add_filter("Imágenes", imgs).add_filter("Documentos", &docs).pick_files(),
            }
        }, move |app, ctx, f| app.open(ctx, f, intent));
    }
    /// Muestra un diálogo del sistema sin frenar la interfaz y sigue con lo elegido.
    pub fn ask<T: Send + 'static>(&mut self, title: &str, dir: Option<PathBuf>, show: impl FnOnce(rfd::FileDialog) -> Option<T> + Send + 'static, then: impl FnOnce(&mut App, &egui::Context, T) + Send + 'static) {
        self.ask_or(title, dir, show, move |app, ctx, got| match got { Ok(Some(t)) => then(app, ctx, t), Ok(None) => {} Err(e) => app.warn(e) });
    }
    fn ask_or<T: Send + 'static>(&mut self, title: &str, dir: Option<PathBuf>, show: impl FnOnce(rfd::FileDialog) -> Option<T> + Send + 'static, then: impl FnOnce(&mut App, &egui::Context, Result<Option<T>, String>) + Send + 'static) {
        match self.asker.file(title, dir, show) {
            Some(wait) => self.jobs.run(move || {
                let got = wait();
                Box::new(move |app: &mut App, ctx: &egui::Context| then(app, ctx, got))
            }),
            None => self.warn("Ya hay un cuadro abierto para elegir archivos".into()),
        }
    }
    /// Pide dónde guardar y sigue con `then`.
    pub fn pick_save(&mut self, name: &str, ext: &'static str, then: impl FnOnce(&mut App, &egui::Context, PathBuf) + Send + 'static) {
        let (n, name) = (name.to_string(), name.to_string());
        self.ask_or("Guardar como", self.set.last_dir.clone(), move |d| match robot() {
            Some(d) => Some(free_path(&d, &n, ext)),
            None => d.set_file_name(format!("{n}.{ext}")).add_filter(ask::kind(ext), &[ext]).save_file().map(|p| if p.extension().is_none() { p.with_extension(ext) } else { p }),
        }, move |app, ctx, got| {
            let Some(p) = app.or_documents(got, |d| free_path(d, &name, ext)) else { return };
            app.remember_dir(&p);
            then(app, ctx, p)
        });
    }
    /// Lo que se eligió. Si no había con qué elegir, va a Documentos, y se cuenta.
    fn or_documents(&mut self, got: Result<Option<PathBuf>, String>, name: impl FnOnce(&std::path::Path) -> PathBuf) -> Option<PathBuf> {
        match (got, ask::fallback()) {
            (Ok(p), _) => p,
            (Err(_), Some(d)) => {
                self.say(format!("Este sistema no tiene con qué elegir carpeta. Va a «{}»", ask::called(&d)));
                Some(name(&d))
            }
            (Err(e), None) => { self.warn(e); None }
        }
    }
    pub fn pick_folder(&mut self, then: impl FnOnce(&mut App, &egui::Context, PathBuf) + Send + 'static) {
        self.ask_or("Elegí dónde guardar", self.set.last_dir.clone(), |d| robot().or_else(|| d.pick_folder()), move |app, ctx, got| {
            if let Some(p) = app.or_documents(got, |d| d.into()) { then(app, ctx, p) }
        });
    }
    fn remember_dir(&mut self, p: &std::path::Path) {
        self.set.last_dir = p.parent().map(Into::into);
        self.save_settings();
    }

    /// Si las imágenes se copian por la conexión de la ventana, que las quiere en PNG.
    pub fn wants_png(&self) -> bool {
        #[cfg(target_os = "linux")]
        return self.way.is_some();
        #[cfg(not(target_os = "linux"))]
        return false;
    }
    /// Deja una imagen lista para pegar en otro programa.
    pub fn copy_image(&mut self, ctx: &egui::Context, i: egui::ColorImage, png: Option<Vec<u8>>) {
        #[cfg(target_os = "linux")]
        if let (Some(w), Some(p)) = (&mut self.way, png) && w.copy(p) { return }
        #[cfg(not(target_os = "linux"))]
        drop(png);
        ctx.copy_image(i);
    }
    /// Pide lo que haya copiado. Llega en un evento, igual que con Ctrl+V.
    pub fn paste(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "linux")]
        if self.paste_image() { return }
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        ctx.request_repaint();
    }
    #[cfg(target_os = "linux")]
    fn paste_image(&mut self) -> bool {
        let Some(read) = self.way.as_ref().and_then(|w| w.image()) else { return false };
        self.jobs.run(move || {
            let i = read();
            Box::new(move |app: &mut App, ctx: &egui::Context| if let Some(i) = i {
                app.late.push(egui::Event::PasteImage(i.into()));
                ctx.request_repaint();
            })
        });
        true
    }

    /// Lo que se pega desde otros programas: archivos copiados o, si no hay hoja donde ponerla, una imagen suelta.
    fn pasted(&mut self, ctx: &egui::Context) {
        if self.busy.is_some() || self.dialog.is_some() || ctx.egui_wants_keyboard_input() { return }
        let on_page = self.screen == Screen::Editor && self.ed.as_ref().is_some_and(|e| e.canvas.mode == Mode::Edit);
        let (mut files, mut image) = (vec![], None);
        ctx.input_mut(|i| i.events.retain(|e| match e {
            egui::Event::Paste(t) => match pasted_files(t) { Some(f) => { files = f; false } None => true },
            egui::Event::PasteImage(img) if !on_page => { image = Some(img.clone()); false }
            _ => true,
        }));
        if let Some(img) = image {
            self.jobs.run(move || {
                let r = keep(&img);
                Box::new(move |app: &mut App, ctx: &egui::Context| match r { Ok(p) => app.open(ctx, vec![p], Intent::Auto), Err(e) => app.failed(e) })
            });
        }
        if files.is_empty() { return }
        // Una foto sobre la hoja se ubica; lo demás entra como si se hubiera soltado.
        let one = on_page && files.len() == 1 && import::is_image(&files[0]);
        self.open(ctx, files, if one { Intent::Stamp } else { Intent::Auto });
    }

    /// Entrada única de archivos: soltados, elegidos, pegados o por línea de comandos.
    pub fn open(&mut self, ctx: &egui::Context, files: Vec<PathBuf>, intent: Intent) {
        let mut files: Vec<PathBuf> = files.into_iter().flat_map(|f| if f.is_dir() { folder(&f) } else { vec![f] }).collect();
        if let Some(f) = files.first().filter(|f| !f.starts_with(scratch())).cloned() { self.remember_dir(&f) }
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
            // Leyendo, lo que llega se abre para leerlo, no se mete adentro de lo que se está viendo.
            Intent::Auto if self.screen == Screen::Editor && self.ed.as_ref().is_some_and(|e| e.canvas.mode == Mode::Read) => Intent::Pdf,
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
        self.play(Show::new(Kind::Open, if files.len() == 1 { "Abriendo…".into() } else { format!("Abriendo {} archivos…", files.len()) }, "PDF", files.len()));
        self.jobs.run(move || {
            use rayon::prelude::*;
            let got: Vec<_> = files.into_par_iter().map(|f| { let r = import::load(&f, password.as_deref()); (f, r) }).collect();
            let wrong = password.is_some();
            Box::new(move |app: &mut App, ctx: &egui::Context| app.loaded(ctx, got, intent, wrong))
        });
    }

    fn loaded(&mut self, ctx: &egui::Context, got: Vec<(PathBuf, crate::core::Res<Loaded>)>, intent: Intent, wrong: bool) {
        let mut ready = vec![];
        let mut bad = vec![];
        for (f, r) in got {
            match r {
                Ok(l) => ready.push((f, l)),
                Err(e) if e == "password" => {
                    if wrong { dialogs::refuse(ctx); self.cito.react(Act::Nope) }
                    self.dialog = Some(Dialog::Password { file: f, text: String::new(), intent, wrong });
                }
                Err(e) => bad.push(e),
            }
        }
        if !ready.is_empty() || self.dialog.is_some() { self.quiet() }
        bad.into_iter().for_each(|e| self.failed(e));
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
            let mut ed = Editor::new(ctx, Doc::new(file_stem(&files[0])), Some(crate::ui::editor::opened_id(&files)));
            // Un solo archivo se abre para leerlo. Juntar varios o firmar es para trabajar.
            if self.set.read_first && files.len() == 1 && intent != Intent::Sign { ed.canvas.mode = Mode::Read }
            self.ed = Some(ed);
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
        self.play(Show::new(Kind::Open, "Abriendo proyecto…", "PDF", 1));
        self.jobs.run(move || {
            let r = std::fs::read(&file).msg("No pude abrir el proyecto").and_then(|b| store::unpack(&b));
            Box::new(move |app: &mut App, ctx: &egui::Context| {
                match r {
                    Ok(doc) if doc.pages.is_empty() => app.failed("El proyecto no tiene páginas".into()),
                    Ok(doc) => {
                        app.quiet();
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
                Err(e) => app.warn(e),
            })
        });
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || self.busy.is_some() { return }
        let hit = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
        let cmd = egui::Modifiers::COMMAND;
        if hit(cmd, Key::O) { self.pick(if self.screen == Screen::Images { Intent::Convert } else { Intent::Pdf }) }
        if self.screen == Screen::Editor && self.ed.is_some() {
            if hit(cmd | egui::Modifiers::SHIFT, Key::S) { self.save_project(true) }
            if hit(cmd, Key::S) { self.save_project(false) }
            if hit(cmd, Key::E) { self.dialog = Some(Dialog::Export(Default::default())) }
            if hit(cmd, Key::P) { self.print() }
        }
    }

    /// Abre el documento como está ahora en el lector del sistema, que es quien conoce las impresoras.
    pub fn print(&mut self) {
        let Some(ed) = &self.ed else { return };
        let doc = ed.doc.clone();
        self.say("Lo abro en tu lector de PDF, listo para imprimir");
        self.jobs.run(move || {
            let made = (|| -> crate::core::Res<PathBuf> {
                let bytes = crate::core::export::build(&doc, &(0..doc.pages.len()).collect::<Vec<_>>(), &Default::default())?;
                // Es de paso: va donde el sistema limpia solo.
                let dir = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir).join("Pdfcito");
                std::fs::create_dir_all(&dir).msg("No pude preparar la impresión")?;
                let f = free_path(&dir, &doc.name, "pdf");
                store::write_safe(&f, &bytes)?;
                Ok(f)
            })();
            Box::new(move |app: &mut App, _: &egui::Context| if let Err(e) = made.and_then(|f| reveal(&f)) { app.failed(e) })
        });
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
                    Ok(()) => { app.cito.react(Act::Stamp); app.toast("Proyecto guardado".into(), true, Some(p), None) }
                    Err(e) => { app.cito.react(Act::Oops); app.warn(e) }
                })
            });
        };
        match path.filter(|_| !ask) {
            Some(p) => { let ctx = egui::Context::default(); write(self, &ctx, p) }
            None => { let name = ed.doc.name.clone(); self.pick_save(&name, "pdfcito", write) }
        }
    }

    /// Pantallas y ajustes: una columna a la izquierda o, en ventanas angostas, una barra abajo.
    fn rail(&mut self, ui: &mut egui::Ui, flat: bool) {
        let p = pal();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, p.surface);
        if flat { ui.painter().hline(full.x_range(), full.top(), Stroke::new(1.0, p.line)) } else { ui.painter().vline(full.right(), full.y_range(), Stroke::new(1.0, p.line)) };
        let mut items = vec![(Screen::Home, ic::HOUSE, "Inicio")];
        if self.ed.is_some() { items.push((Screen::Editor, ic::FILE_PDF, "Documento")) }
        items.push((Screen::Images, ic::IMAGES, "Imágenes"));
        let along = if flat { vec2(1.0, 0.0) } else { vec2(0.0, 1.0) };
        let cell = if flat { vec2(((full.width() - 104.0) / items.len() as f32).min(110.0), full.height() - 8.0) } else { vec2(full.width() - 12.0, 58.0) };
        let start = full.min + if flat { vec2(10.0, 4.0) } else { vec2(6.0, 14.0) };
        for (i, (s, glyph, name)) in items.into_iter().enumerate() {
            let r = Rect::from_min_size(start + along * i as f32 * (cell.dot(along) + 6.0), cell);
            let resp = ui.interact(r, Id::unique(("rail", name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            let on = spring(ui.ctx(), resp.id, (s == self.screen) as u8 as f32, 22.0, 0.0);
            let h = spring(ui.ctx(), resp.id.with("h"), resp.hovered() as u8 as f32, 24.0, 0.4);
            if s == self.screen {
                // La marca se estira hacia el botón nuevo y después se junta.
                let to = (r.min - start).dot(along);
                let (x, y) = (spring(ui.ctx(), Id::unique(("rail-a", flat)), to, 26.0, 0.2), spring(ui.ctx(), Id::unique(("rail-b", flat)), to, 16.0, 0.25));
                ui.painter().rect_filled(Rect::from_min_size(start + along * x.min(y), cell + along * (x - y).abs()), 13, p.red_soft);
            }
            let col = theme::mix(theme::mix(p.muted, p.ink, h), p.red, on);
            let f = if on > 0.5 { theme::filled(23.0 + h * 2.0) } else { theme::body(23.0 + h * 2.0) };
            let c = r.center() - vec2(0.0, 9.0 + 2.0 * h * (1.0 - on));
            ui.painter().text(c, Align2::CENTER_CENTER, glyph, f, col);
            ui.painter().text(r.center() + vec2(0.0, 14.5), Align2::CENTER_CENTER, name, theme::strong(11.0), col);
            widgets::ripple(ui, &resp, r, p.red, 13);
            widgets::focus_ring(ui, &resp, r, 13.0);
            if resp.clicked() { self.screen = s }
        }
        let foot = if flat { Rect::from_min_max(pos2(full.right() - 88.0, full.top()), full.max) } else { Rect::from_min_max(pos2(full.left(), full.bottom() - 92.0), full.max) };
        let layout = if flat { egui::Layout::left_to_right(egui::Align::Center) } else { egui::Layout::top_down(egui::Align::Center) };
        ui.float(egui::UiBuilder::new().max_rect(foot).layout(layout), |ui| {
            let b = widgets::icon(ui, if self.set.dark { ic::SUN } else { ic::MOON }, if self.set.dark { "Tema claro" } else { "Tema oscuro" }, false);
            if b.clicked() { self.flip_theme(ui.ctx(), b.rect.center()) }
            if widgets::icon(ui, ic::GEAR_SIX, "Ajustes y atajos", false).clicked() { self.dialog = Some(Dialog::Settings) }
        });
    }

    /// La hoja que se despega de su tarjeta o que vuelve a ella. Sobre la mesa la baja el editor.
    fn fly(&mut self, ctx: &egui::Context, area: Rect) {
        let Some(mut f) = self.flight.take() else { return };
        let layer = egui::LayerId::new(egui::Order::Middle, Id::unique("hoja-que-vuela"));
        ctx.move_to_top(layer);
        let p = ctx.layer_painter(layer).with_clip_rect(area);
        let keep = match self.screen {
            Screen::Home if f.back => self.ed.as_ref().is_some_and(|ed| f.home(&p, |p, c, w, ang, a| ed.draw_first(p, c, w, ang, a, &mut self.fonts))),
            Screen::Home => {
                let wait = self.busy.as_ref().is_some_and(|b| !b.over() && !b.covers());
                if wait { f.lift(&p) }
                wait
            }
            Screen::Editor => !f.back,
            Screen::Images => false,
        };
        if keep { self.flight = Some(f) }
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
        if over { self.cito.sit(Seat { place: Place::Drop, feet: r.center() + vec2(0.0, 52.0), size: 200.0f32.min(r.height() * 0.4), walk: None, shelf: None, room: r }) }
        let t = match self.screen {
            Screen::Home => "Soltá, que me los como",
            Screen::Editor => "Soltá para agregar páginas al final",
            Screen::Images => "Soltá para sumar a la lista",
        };
        u.painter().text(r.center() + vec2(0.0, 92.0), Align2::CENTER_CENTER, t, theme::display(30.0), p.ink);
    }

    fn toasts(&mut self, ui: &egui::Ui) {
        let now = ui.input(|i| i.time);
        let p = pal();
        let r = ui.ctx().content_rect();
        let mid = r.center().x + if widgets::room(ui.ctx()) == Room::Small { 0.0 } else { 39.0 };
        let Pos2 { x: mid, mut y } = self.ed.as_ref().filter(|_| self.screen == Screen::Editor).and_then(Editor::below).unwrap_or(pos2(mid, r.top() + 74.0));
        let mut open = None;
        // Durante una escena esperan: ni le tapan la cara a Cito ni se vencen sin que nadie los lea.
        if !theme::calm() && self.set.scenes && self.busy.as_ref().is_some_and(Show::covers) {
            let gone = ui.input(|i| i.unstable_dt) as f64;
            return self.toasts.iter_mut().filter(|t| t.born >= 0.0).for_each(|t| t.born += gone);
        }
        for t in &mut self.toasts { if t.born < 0.0 { t.born = now } }
        for t in self.toasts.iter_mut().rev() {
            let life = if t.good { 5.0 } else { 8.0 };
            let age = (now - t.born) as f32;
            // Si trae un archivo volando, el aviso se abre justo para recibirlo.
            let wait = if t.gift.is_some() { 0.16 } else { 0.0 };
            let (a, k) = if theme::calm() { (1.0, 1.0) } else { let u = part(age, wait, wait + 0.34); (part(age, wait, wait + 0.16).min(1.0 - part(age, life - 0.22, life)), back(u)) };
            let id = Id::unique(("aviso", t.n));
            let mut slot = None;
            let area = egui::Area::new(id).order(egui::Order::Tooltip).sense(Sense::click()).fixed_pos(pos2(mid, y - (1.0 - k) * 40.0 - 26.0 * part(age, life - 0.22, life))).pivot(Align2::CENTER_TOP).show(ui.ctx(), |ui| {
                ui.set_opacity(a);
                widgets::card().inner_margin(egui::Margin::symmetric(14, 11)).shadow(theme::shadow(26, 8, 0.2)).show(ui, |ui| {
                    ui.set_max_width((r.width() - 60.0).min(430.0));
                    ui.spacing_mut().item_spacing = vec2(10.0, 3.0);
                    ui.horizontal(|ui| {
                        if let Some(g) = &t.gift {
                            slot = Some(ui.allocate_exact_size(g.slot(), Sense::hover()).0);
                            ui.add_space(2.0);
                        } else {
                            let (g, c) = if t.good { (ic::CHECK_CIRCLE, p.green) } else { (ic::WARNING_CIRCLE, p.red) };
                            let q = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover()).0;
                            let u = back(part(age, 0.08, 0.36));
                            // Lo que salió mal tiembla un poco para que se note.
                            let shake = if t.good || theme::calm() { 0.0 } else { (age * 46.0).sin() * 4.0 * (-age * 6.0).exp() };
                            ui.painter().text(q.center() + vec2(shake, 0.0), Align2::CENTER_CENTER, g, theme::filled(23.0 * if theme::calm() { 1.0 } else { u.max(0.05) }), c);
                        }
                        let title = egui::Label::new(egui::RichText::new(&t.text).font(theme::strong(14.0))).wrap();
                        let Some(f) = &t.file else { ui.add(title); return };
                        ui.vertical(|ui| {
                            ui.add(title);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                if t.gift.is_some() { ui.add(egui::Label::new(egui::RichText::new(brief(&f.file_name().unwrap_or_default().to_string_lossy(), 32)).font(theme::body(13.0)).color(p.muted))); }
                                let link = |ui: &mut egui::Ui, text: &str| ui.add(egui::Label::new(egui::RichText::new(text).font(theme::strong(13.0)).color(p.blue)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
                                if import::ext(f) != "pdfcito" && link(ui, "Abrir") { open = Some(f.clone()) }
                                if link(ui, "Ver carpeta") { open = f.parent().map(Into::into) }
                            });
                        });
                    });
                });
            });
            if let (Some(g), Some(slot)) = (&t.gift, slot) {
                let l = egui::LayerId::new(egui::Order::Tooltip, id.with("vuela"));
                ui.ctx().move_to_top(l);
                let mut q = ui.ctx().layer_painter(l);
                q.set_opacity(1.0 - part(age, life - 0.22, life));
                g.paint(&q, slot, age);
            }
            // Con el puntero encima se queda; un clic, o la cruz que asoma en la esquina, lo despide.
            let (leaving, card) = (age > life - 0.22, area.response.rect);
            let corner = card.right_top() + vec2(-4.0, 4.0);
            let near = |id: Id| ui.data(|d| d.get_temp::<bool>(id)) == Some(true) && ui.input(|i| i.pointer.hover_pos()).is_some_and(|m| m.distance(corner) < 13.0);
            let over = (area.response.contains_pointer() || near(id)) && !leaving;
            ui.data_mut(|d| d.insert_temp(id, over));
            let h = spring(ui.ctx(), id.with("cruz"), over as u8 as f32, 24.0, 0.2);
            let mut shut = area.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            if h > 0.05 {
                let x = egui::Area::new(id.with("x")).order(egui::Order::Tooltip).fixed_pos(corner).pivot(Align2::CENTER_CENTER).constrain(false).show(ui.ctx(), |ui| {
                    ui.set_opacity(a);
                    let r = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click()).1;
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Cerrar el aviso"));
                    ui.painter().circle(corner, 12.0 * h, mix(p.surface, p.hover, r.hovered() as u8 as f32), Stroke::new(1.0, p.line));
                    ui.painter().text(corner, Align2::CENTER_CENTER, ic::X, theme::strong(12.0 * h.min(1.0)), p.ink);
                    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                });
                ui.ctx().move_to_top(x.response.layer_id);
                shut |= x.inner;
            }
            if shut { t.born = now - (life - 0.22) as f64 } else if over && a > 0.9 { t.born = now - (wait + 0.6) as f64 }
            y += card.height() + 10.0;
        }
        if self.toasts.iter().any(|t| now - t.born < 1.4 || now - t.born > 4.6) { ui.ctx().request_repaint() } else if !self.toasts.is_empty() { ui.ctx().request_repaint_after_secs(0.1) }
        self.toasts.retain(|t| now - t.born < if t.good { 5.0 } else { 8.0 });
        if let Some(f) = open { if let Err(e) = reveal(&f) { self.warn(e) } }
        if let Some(t0) = self.party {
            let t = ((now - t0) / 1.7) as f32;
            if t >= 1.0 { self.party = None }
            let l = egui::LayerId::new(egui::Order::Tooltip, Id::unique("fiesta"));
            let u = egui::Ui::new(ui.ctx().clone(), Id::unique("fiesta-ui"), egui::UiBuilder::new().layer_id(l).max_rect(r));
            crate::ui::fx::confetti(u.painter(), r.center_bottom() - vec2(0.0, r.height() * 0.25), t, r.height() * 0.62, 110);
        }
    }
    pub fn celebrating(&self) -> bool {
        self.party.is_some()
    }
}

/// egui atiende Escape y Tab antes que las letras que llegaron en el mismo cuadro, y lo último que se escribió se perdería.
/// Dice desde qué evento hay que esperar al cuadro siguiente.
fn hasty(events: &[egui::Event]) -> Option<usize> {
    use egui::{Event, Key};
    let leaves = |e: &Event| matches!(e, Event::Key { key: Key::Escape | Key::Tab, pressed: true, .. });
    let first = events.iter().position(|e| !leaves(e) && matches!(e, Event::Text(_) | Event::Ime(_) | Event::Paste(_) | Event::Cut | Event::Key { pressed: true, .. }))?;
    events[first..].iter().position(leaves).map(|k| first + k)
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        #[cfg(target_os = "linux")]
        if self.way.as_mut().is_some_and(|w| w.tell(ctx, raw)) { self.paste_image(); }
        if !self.late.is_empty() { raw.events.splice(0..0, std::mem::take(&mut self.late)); }
        if let Some(k) = hasty(&raw.events) {
            self.late = raw.events.split_off(k);
            ctx.request_repaint();
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::apply(&ctx, self.set.dark, self.set.calm, self.reveal.is_some());
        self.window(&ctx);
        for then in self.jobs.done() { then(self, &ctx) }
        // Si la foto no llega, se cambia igual.
        if self.flipping.is_some_and(|t| ctx.input(|i| i.time) - t > 0.5) { self.flip(&ctx) }
        if let Some(s) = &mut self.busy { s.keys(&ctx) }
        // Lo que se suelta en medio de una escena espera a que termine.
        if !self.pending.is_empty() && self.busy.is_none() {
            let f = std::mem::take(&mut self.pending);
            self.open(&ctx, f, Intent::Auto);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.dialog = None;
            self.pending.extend(dropped);
        }
        self.pasted(&ctx);
        self.keys(&ctx);
        if self.screen == Screen::Editor && self.ed.is_none() { self.screen = Screen::Home }

        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, pal().desk);
        // En una ventana angosta las pantallas van abajo, y mientras se edita todo el lugar es del documento.
        let flat = widgets::room(&ctx) == Room::Small;
        let side = if flat { 0.0 } else if widgets::room(&ctx) == Room::Medium { 70.0 } else { 78.0 };
        let low = if flat && self.screen != Screen::Editor { 58.0 } else { 0.0 };
        // Si se quiere ver sólo la hoja, la columna también se va.
        let away = side * self.ed.as_ref().filter(|_| self.screen == Screen::Editor).map_or(0.0, |e| e.bare(&ctx));
        let area = Rect::from_min_max(pos2(full.left() + side - away, full.top()), pos2(full.right(), full.bottom() - low));
        if side > away { ui.float(egui::UiBuilder::new().max_rect(Rect::from_min_size(full.min - vec2(away, 0.0), vec2(side, full.height()))), |ui| self.rail(ui, false)) }
        if low > 0.0 { ui.float(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(full.left(), area.bottom()), full.max)), |ui| self.rail(ui, true)) }

        // Cambio de pantalla: entra deslizando.
        let now = ctx.input(|i| i.time);
        if self.shown != self.screen {
            if self.shown == Screen::Editor {
                self.autosave(true);
                if self.screen == Screen::Home { self.flight = self.ed.as_ref().and_then(Editor::leave) }
            }
            self.shown = self.screen;
            self.changed_at = now;
        }
        let t = if theme::calm() { 1.0 } else { ease(((now - self.changed_at) as f32 / 0.32).clamp(0.0, 1.0)) };
        if t < 1.0 { ctx.request_repaint() }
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
        self.fly(&ctx, area);
        dialogs::show(self, ui);
        self.drop_overlay(ui);
        Show::run(self, &ctx);
        Cito::show(self, &ctx);
        self.toasts(ui);
        picker::overlay(&ctx);
        if self.reveal.as_mut().is_some_and(|r| !r.paint(&ctx)) { self.reveal = None }
        self.autosave(false);
        if std::mem::take(&mut self.settings_dirty) {
            if let Err(e) = self.set.save(&mut self.base) { self.warn(e) }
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
        let _ = self.set.save(&mut self.base);
        let _ = std::fs::remove_dir_all(scratch());
    }
}

/// Carpeta de paso para lo que se pega. Se borra al salir.
fn scratch() -> PathBuf { std::env::temp_dir().join(format!("pdfcito-{}", std::process::id())) }
/// Una imagen pegada, como si fuera un archivo más.
fn keep(img: &egui::ColorImage) -> Result<PathBuf, String> {
    let mut px = image::RgbaImage::new(img.width() as u32, img.height() as u32);
    px.pixels_mut().zip(img.pixels()).for_each(|(a, b)| a.0 = b.to_srgba_unmultiplied());
    let b = crate::core::images::encode(&px.into(), crate::core::images::Format::Png, 100)?;
    std::fs::create_dir_all(scratch()).msg("No pude guardar lo que pegaste")?;
    let p = free_path(&scratch(), "Imagen pegada", "png");
    std::fs::write(&p, b).msg("No pude guardar lo que pegaste")?;
    Ok(p)
}
/// Los archivos copiados en el explorador llegan como texto: una ruta por renglón, a veces entre comillas o como `file://`.
pub(crate) fn pasted_files(t: &str) -> Option<Vec<PathBuf>> {
    let path = |l: &str| -> Option<PathBuf> {
        let l = l.trim().trim_matches('"');
        let Some(url) = l.strip_prefix("file://") else { return Some(l.into()) };
        let mut out = vec![];
        let mut b = url.bytes();
        while let Some(c) = b.next() {
            out.push(if c == b'%' { u8::from_str_radix(std::str::from_utf8(&[b.next()?, b.next()?]).ok()?, 16).ok()? } else { c });
        }
        let s = String::from_utf8(out).ok()?;
        // En Windows, `file:///C:/…`.
        Some(if s.as_bytes().get(2) == Some(&b':') { s[1..].into() } else { s.into() })
    };
    if t.len() > 200_000 { return None }
    let v: Vec<PathBuf> = t.lines().filter(|l| !l.trim().is_empty()).map(path).collect::<Option<_>>()?;
    (!v.is_empty() && v.iter().all(|p| p.is_absolute() && p.exists())).then_some(v)
}

/// Nombre de archivo que entra en `n` letras: se corta en el medio y se conserva el final, con su extensión.
fn brief(t: &str, n: usize) -> String {
    let c: Vec<char> = t.chars().collect();
    if c.len() <= n { return t.into() }
    format!("{}…{}", c[..n - 11].iter().collect::<String>().trim_end(), c[c.len() - 10..].iter().collect::<String>())
}

fn folder(f: &std::path::Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(f).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && import::is_supported(p)).collect();
    v.sort();
    v
}

/// La carpeta que contesta los diálogos en las pruebas automáticas, donde no hay nadie que elija.
fn robot() -> Option<PathBuf> { std::env::var_os("PDFCITO_GUARDAR_EN").map(Into::into) }

/// Abre un archivo o carpeta con el programa del sistema.
fn reveal(p: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    let mut c = std::process::Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut c = std::process::Command::new("open");
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut c = std::process::Command::new("xdg-open");
    c.arg(p).spawn().map(|_| ()).msg("No pude abrirlo")
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_letter_goes_before_escape() {
        use egui::{Event, Key};
        let key = |key, pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
        let o = || Event::Text("o".into());
        assert_eq!(hasty(&[key(Key::O, true), o(), key(Key::O, false), key(Key::Escape, true), key(Key::Escape, false)]), Some(3));
        assert_eq!(hasty(&[key(Key::Escape, true), o(), key(Key::Tab, true)]), Some(2));
        assert_eq!(hasty(&[key(Key::Escape, true), key(Key::Escape, false)]), None);
        assert_eq!(hasty(&[key(Key::A, true), o()]), None);
    }

    #[test]
    fn copied_files_come_as_text() {
        let dir = std::env::temp_dir().join(format!("pdfcito-prueba-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("dos hojas.pdf"), dir.join("montaña.png"));
        for f in [&a, &b] { std::fs::write(f, "x").unwrap() }
        let (sa, sb) = (a.display().to_string(), b.display().to_string());
        assert_eq!(pasted_files(&format!("{sa}\n{sb}\n")), Some(vec![a.clone(), b.clone()]));
        assert_eq!(pasted_files(&format!("\"{sa}\"")), Some(vec![a.clone()]), "Windows copia la ruta entre comillas");
        let url = |s: &str| format!("file://{}{}", if s.starts_with('/') { "" } else { "/" }, s.replace('\\', "/").replace(' ', "%20").replace('ñ', "%C3%B1"));
        assert_eq!(pasted_files(&format!("{}\n{}", url(&sa), url(&sb))), Some(vec![a, b]));
        for t in ["", "hola", "Entradas en la puerta\ndesde las 19 h", "file:///no/existe.pdf", "file://%", "relativa.pdf"] { assert_eq!(pasted_files(t), None, "{t}") }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
