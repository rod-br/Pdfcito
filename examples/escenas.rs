//! Las escenas cuadro por cuadro, para retocarlas sin exportar nada. `ESCENA=Eat,Press` elige cuáles, `ENTRE=0-4` el tramo
//! y `FIN=2` cuándo terminó el trabajo. Con un PDF como argumento usa sus hojas.
use eframe::egui::{self, Rect, pos2, vec2};
use pdfcito::core::{model::Source, render};
use pdfcito::ui::{jobs, stage::{self, End, Kind, Show}, theme};

fn main() -> eframe::Result {
    let num = |k: &str, d: f32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let o = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([num("ANCHO", 1800.0), num("ALTO", 1200.0)]), ..Default::default() };
    let env = |k: &str| std::env::var(k).ok();
    let src = std::env::args().nth(1).map(|f| Source::new("", std::fs::read(f).unwrap()));
    let pics: Vec<_> = src.iter().flat_map(|s| (0..s.view().unwrap().pages().len()).map(|i| jobs::color_image(&render::pdf_page(s, i, 0.5).unwrap())).collect::<Vec<_>>()).collect();
    let (mut fonts, mut art, mut start) = (false, vec![], None);
    eframe::run_ui_native("Escenas", o, move |ui, _| {
        if !fonts { theme::Fonts::install(ui.ctx()); fonts = true; ui.ctx().request_repaint(); return }
        theme::apply(ui.ctx(), env("OSCURO").is_some(), false, false);
        if art.is_empty() { art = pics.iter().map(|p| Some(ui.ctx().load_texture("h", p.clone(), Default::default()))).collect() }
        let p = ui.painter().clone();
        p.rect_filled(ui.max_rect(), 0, theme::pal().desk);
        let list: Vec<String> = env("ESCENA").unwrap_or("Eat,Press,Shoot,Trace,Slurp,Deal,Open,Bad".into()).split(',').map(Into::into).collect();
        let total = num("HOJAS", 4.0) as usize;
        let end = num("FIN", 2.0);
        let make = |n: &str| {
            let (kind, text, tag) = match n {
                "Press" => (Kind::Press, "Haciéndolo más liviano…", "PDF"),
                "Shoot" | "Convert" => (Kind::Shoot, "Sacando las fotos…", "PNG"),
                "Trace" => (Kind::Trace, "Trazando…", "SVG"),
                "Slurp" => (Kind::Slurp, "Sacando el texto…", "TXT"),
                "Deal" => (Kind::Deal(2, 2), "Acomodando…", "PDF"),
                "Open" => (Kind::Open, "Abriendo…", "PDF"),
                _ => (Kind::Eat, "Armando el PDF…", "PDF"),
            };
            let mut s = Show::new(kind, text, tag, total);
            (s.lock, s.seal) = (n == "Lock", n == "Seal");
            stage::dress(&mut s, art.clone(), 2_400_000, num("SEMILLA", 3.0) as u32);
            if matches!(n, "Convert" | "Album") { s = s.photos(art.clone(), if n == "Album" { vec![] } else { vec!["HEIC".into(), "TIFF".into(), "BMP".into(), "WEBP".into()] }) }
            s
        };
        let how = |n: &str| match n { "Bad" => End::Bad("El disco está lleno: no pude escribir el archivo".into()), "Deal" | "Album" | "Open" => End::Quiet, _ => End::Good { text: "PDF listo · 310 KB".into(), file: Some("/tmp/Propuesta Huerta El Ceibo.pdf".into()) } };
        if env("VIVO").is_some() {
            // Una sola, en vivo y a tamaño real.
            let now = ui.input(|i| i.time);
            let t0 = *start.get_or_insert(now);
            let mut s = make(&list[0]);
            stage::seek(&mut s, (((now - t0) as f32) * 1.1) % num("DURA", 5.0), end, || how(&list[0]), 310_000);
            s.paint(&p, ui.max_rect(), now as f32, true, true);
            ui.ctx().request_repaint();
            return;
        }
        let (n, cols) = (num("N", 16.0) as usize, num("COLS", 4.0) as usize);
        let rows = (n * list.len()).div_ceil(cols);
        let size = ui.max_rect().size() / vec2(cols as f32, rows as f32);
        let (from, to) = env("ENTRE").and_then(|e| e.split_once('-').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))).unwrap_or((0.0, 5.0));
        for i in 0..n * list.len() {
            let name = &list[i / n];
            let t: f32 = from + (to - from) * ((i % n) as f32 + 0.5) / n as f32;
            let r = Rect::from_min_size(pos2((i % cols) as f32 * size.x, (i / cols) as f32 * size.y), size).shrink(2.0);
            let mut s = make(name);
            stage::seek(&mut s, t, end, || how(name), 310_000);
            s.paint(&p.with_clip_rect(r), r, t, true, true);
            p.text(r.left_top() + vec2(5.0, 3.0), egui::Align2::LEFT_TOP, format!("{name} {t:.2}"), theme::strong(12.0), theme::pal().muted);
        }
    })
}
