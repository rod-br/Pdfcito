//! Trabajo en segundo plano: la interfaz nunca espera.
use crate::core::content::PageContent;
use crate::core::find::Words;
use crate::core::images::Tweaks;
use crate::core::model::*;
use crate::core::{Res, render};
use eframe::egui;
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

/// Lo que un trabajo le pide a la aplicación cuando termina.
pub type Then = Box<dyn FnOnce(&mut crate::app::App, &egui::Context) + Send>;

pub struct Jobs {
    tx: Sender<Then>,
    rx: Receiver<Then>,
    ctx: egui::Context,
}
impl Jobs {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        Self { tx, rx, ctx: ctx.clone() }
    }
    pub fn run(&self, f: impl FnOnce() -> Then + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            // Un archivo malicioso o roto no debe tirar la aplicación.
            let then = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| {
                Box::new(|app: &mut crate::app::App, _: &egui::Context| app.failed("Ese archivo tiene algo que no pude procesar".into()))
            });
            let _ = tx.send(then);
            ctx.request_repaint();
        });
    }
    /// Buzón para quien avisa por su cuenta, como la captura de la ventana.
    pub fn post(&self) -> impl Fn(Then) + Send + 'static {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        move |t| { let _ = tx.send(t); ctx.request_repaint() }
    }
    pub fn done(&self) -> Vec<Then> {
        self.rx.try_iter().collect()
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    pub page: u64,
    pub hash: u64,
    /// Escala en centésimos de píxel por punto.
    pub scale: u32,
}

/// Algo que se dibuja aparte de la hoja y se guarda como textura.
pub enum What {
    Image(Arc<Asset>, Option<Tweaks>),
    /// Una capa sola, derecha y sin mezclar.
    Piece(Box<Element>),
    /// La silueta desenfocada de una capa.
    Shadow(Box<Element>, Shadow, usize, usize),
}

pub enum Want {
    Page(Key, Arc<Doc>, Box<Page>),
    Tile { hash: u64, scale: u32, doc: Arc<Doc>, what: What },
    Content(u32, usize, Arc<Source>),
    /// Sólo lo que está escrito, para buscar.
    Words(u32, usize, Arc<Source>),
}
impl Want {
    fn id(&self) -> (u8, u64, u64, u32) {
        match self {
            Want::Page(k, ..) => (0, k.page, k.hash, k.scale),
            Want::Tile { hash, scale, .. } => (1, *hash, 0, *scale),
            Want::Content(s, i, _) => (2, *s as u64, *i as u64, 0),
            Want::Words(s, i, _) => (3, *s as u64, *i as u64, 0),
        }
    }
}
pub enum Got {
    Page(Key, Res<egui::ColorImage>),
    /// Con el aire que quedó alrededor, en puntos.
    Tile { hash: u64, scale: u32, img: Res<(egui::ColorImage, f32)> },
    Content(u32, usize, Res<Arc<PageContent>>),
    Words(u32, usize, Res<Words>),
}

type Queue = (Mutex<(Vec<Want>, HashSet<(u8, u64, u64, u32)>)>, Condvar);

/// Dibujantes de páginas. Cada cuadro se reemplaza la lista de pendientes: lo que salió de pantalla se olvida.
pub struct Renderer {
    q: Arc<Queue>,
    rx: Receiver<Got>,
}
impl Renderer {
    pub fn new(ctx: &egui::Context) -> Self {
        let q: Arc<Queue> = Default::default();
        let (tx, rx) = channel();
        let n = std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(1)).clamp(1, 4);
        for _ in 0..n {
            let (q, tx, ctx) = (q.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                loop {
                    let job = {
                        let mut g = q.0.lock().unwrap();
                        while g.0.is_empty() {
                            g = q.1.wait(g).unwrap();
                        }
                        let j = g.0.remove(0);
                        g.1.insert(j.id());
                        j
                    };
                    let id = job.id();
                    let got = work(job);
                    q.0.lock().unwrap().1.remove(&id);
                    if tx.send(got).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self { q, rx }
    }
    pub fn want(&self, mut list: Vec<Want>) {
        let mut g = self.q.0.lock().unwrap();
        list.retain(|w| !g.1.contains(&w.id()));
        g.0 = list;
        if !g.0.is_empty() {
            self.q.1.notify_all();
        }
    }
    pub fn got(&self) -> Vec<Got> {
        self.rx.try_iter().collect()
    }
}

pub fn color_image(i: &image::RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
}
/// Para lo que sale del dibujante de PDF, que ya viene premultiplicado.
fn soft_image(i: &image::RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_premultiplied([i.width() as usize, i.height() as usize], i.as_raw())
}
/// Aire alrededor de una capa sola, para que no se corte lo que sobresale.
pub fn air(e: &Element) -> f32 {
    e.bleed() + 1.0
}

fn work(w: Want) -> Got {
    fn safe<T>(f: impl FnOnce() -> Res<T>) -> Res<T> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("No pude dibujar esto".into()))
    }
    match w {
        Want::Page(k, doc, page) => {
            let r = safe(|| render::base(&doc, &page, k.scale as f32 / 100.0).map(|i| soft_image(&i)));
            Got::Page(k, r)
        }
        Want::Tile { hash, scale, doc, what } => Got::Tile { hash, scale, img: safe(|| match what {
            What::Image(a, t) => {
                let i = crate::core::images::decode(&a.bytes, "png")?;
                let k = (2048.0 / i.width().max(i.height()) as f32).min(1.0);
                let i = if k < 1.0 { i.thumbnail(2048, 2048) } else { i };
                let i = t.map_or_else(|| i.clone(), |t| t.apply(&i, Some(k)));
                Ok((color_image(&i.to_rgba8()), 0.0))
            }
            What::Piece(e) => {
                let pad = air(&e);
                Ok((soft_image(&render::layer(&doc, &e, scale as f32 / 100.0, pad)?), pad))
            }
            What::Shadow(e, s, n, total) => {
                let (g, pad) = render::shadow(&doc, &e, &s, n, total)?;
                let px = g.pixels().map(|p| egui::Color32::from_white_alpha(p.0[0])).collect();
                Ok((egui::ColorImage::new([g.width() as usize, g.height() as usize], px), pad))
            }
        }) },
        Want::Content(s, i, src) => Got::Content(s, i, safe(|| src.content(i))),
        Want::Words(s, i, src) => Got::Words(s, i, safe(|| src.words(i))),
    }
}
