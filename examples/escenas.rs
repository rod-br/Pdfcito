//! Las escenas cuadro por cuadro, para retocarlas sin exportar nada. `ESCENA=Eat,Press` elige cuáles, `ENTRE=0-4` el tramo
//! y `FIN=2` cuándo terminó el trabajo. Con `VIVO=1` corren todas a la vez. Con un PDF como argumento usa sus hojas.
use eframe::egui::{self, Rect, pos2, vec2};
use pdfcito::core::{model::Source, render};
use pdfcito::ui::{jobs, stage::{self, End, Kind, Show}, theme};

fn main() -> eframe::Result {
    let num = |k: &str, d: f32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let o = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([num("ANCHO", 1800.0), num("ALTO", 1200.0)]), ..Default::default() };
    let env = |k: &str| std::env::var(k).ok();
    let src = std::env::args().nth(1).map(|f| Source::new("", std::fs::read(f).unwrap()));
    let pics: Vec<_> = src.iter().flat_map(|s| (0..s.view().unwrap().pages().len()).map(|i| jobs::color_image(&render::pdf_page(s, i, 0.5).unwrap())).collect::<Vec<_>>()).collect();
    let (mut fonts, mut art, mut start, mut lens) = (false, vec![], None, vec![]);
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
        let how = |n: &str| {
            let (text, ext) = match n {
                "Bad" => return End::Bad("El disco está lleno: no pude escribir el archivo".into()),
                "Deal" | "Album" | "Open" => return End::Quiet,
                "Shoot" | "Convert" => (format!("{total} imágenes listas"), "png"),
                "Trace" => ("SVG listo".into(), "svg"),
                "Slurp" => ("Texto listo".into(), "txt"),
                _ => ("PDF listo · 310 KB".into(), "pdf"),
            };
            End::Good { text, file: Some(format!("/tmp/Cuaderno de viaje.{ext}").into()) }
        };
        if env("VIVO").is_some() {
            // En vivo: una sola ocupa la ventana y varias se la reparten.
            let now = ui.input(|i| i.time);
            // Cada una vuelve a empezar cuando termina, salvo que se pida otra duración.
            if lens.is_empty() {
                lens = list.iter().map(|n| (1..90).map(|k| end + k as f32 * 0.1).find(|t| { let mut s = make(n); stage::seek(&mut s, *t, end, || how(n), 310_000); s.closing() }).map_or(9.0, |t| t + 0.35)).collect();
            }
            let t = (now - *start.get_or_insert(now)) as f32 * 1.1;
            let cols = (num("COLS", 4.0) as usize).min(list.len());
            let size = ui.max_rect().size() / vec2(cols as f32, list.len().div_ceil(cols) as f32);
            for (i, n) in list.iter().enumerate() {
                let r = Rect::from_min_size(ui.max_rect().min + vec2((i % cols) as f32, (i / cols) as f32) * size, size);
                let mut s = make(n);
                stage::seek(&mut s, t % num("DURA", lens[i]), end, || how(n), 310_000);
                s.paint(&p.with_clip_rect(r), r, now as f32, true, true);
            }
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
