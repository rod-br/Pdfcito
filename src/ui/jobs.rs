//! Trabajo en segundo plano: la interfaz nunca espera.
use crate::core::content::PageContent;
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

pub enum Want {
    Page(Key, Arc<Doc>, Box<Page>),
    Asset(u32, Arc<Asset>),
    Content(u32, usize, Arc<Source>),
}
impl Want {
    fn id(&self) -> (u8, u64, u64, u32) {
        match self {
            Want::Page(k, ..) => (0, k.page, k.hash, k.scale),
            Want::Asset(id, _) => (1, *id as u64, 0, 0),
            Want::Content(s, i, _) => (2, *s as u64, *i as u64, 0),
        }
    }
}
pub enum Got {
    Page(Key, Res<egui::ColorImage>),
    Asset(u32, Res<egui::ColorImage>),
    Content(u32, usize, Res<Arc<PageContent>>),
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

fn work(w: Want) -> Got {
    fn safe<T>(f: impl FnOnce() -> Res<T>) -> Res<T> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("No pude dibujar esto".into()))
    }
    match w {
        Want::Page(k, doc, page) => {
            let r = safe(|| render::base(&doc, &page, k.scale as f32 / 100.0).map(|i| color_image(&i)));
            Got::Page(k, r)
        }
        Want::Asset(id, a) => Got::Asset(id, safe(|| {
            let i = crate::core::images::decode(&a.bytes, "png")?;
            let i = if i.width().max(i.height()) > 2048 { i.thumbnail(2048, 2048) } else { i };
            Ok(color_image(&i.to_rgba8()))
        })),
        Want::Content(s, i, src) => Got::Content(s, i, safe(|| PageContent::load(&*src.doc()?, i).map(Arc::new))),
    }
}
