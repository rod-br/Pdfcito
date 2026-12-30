//! Todo lo que sabe hacer Cito, a la vez. `ACTO=Ball,Mate` muestra cuadros sueltos de esas rutinas, en orden; con `COLS=4`, las mismas en vivo.
use eframe::egui::{self, Color32, Rect, pos2, vec2};
use pdfcito::ui::{cat::DIP, cito::acts::*, fx, theme};

const ALL: [Act; 38] = [
    Act::Idle, Act::Read, Act::Loaf, Act::Photo, Act::Carry(Hold::Sheet), Act::Carry(Hold::Lock), Act::Carry(Hold::Sign), Act::Carry(Hold::Stamp), Act::Carry(Hold::Photos), Act::Beg, Act::Nap, Act::Ball,
    Act::Butterfly, Act::Plane, Act::Groom, Act::Stretch, Act::Hunt, Act::Carton, Act::Mate, Act::Type, Act::Music, Act::Push, Act::Wave, Act::Tail, Act::Sketch, Act::Hat, Act::Sneeze, Act::Soap, Act::Mole,
    Act::Toss, Act::Twice, Act::Turn(1), Act::Rewind(-1), Act::Stamp, Act::Dye, Act::Oops, Act::Flash, Act::Lock,
];
const REST: [Act; 9] = [Act::Cover, Act::Nod, Act::Nope, Act::Light(true), Act::Light(false), Act::Lens, Act::Purr, Act::Poke, Act::Held];

fn main() -> eframe::Result {
    let num = |k: &str| std::env::var(k).ok().and_then(|n| n.parse::<f32>().ok());
    let full = vec2(num("ANCHO").unwrap_or(1280.0), num("ALTO").unwrap_or(820.0));
    let o = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size(full), ..Default::default() };
    let ask = std::env::var("ACTO").ok();
    let live = num("COLS").map(|n| n as usize);
    let mut fonts = false;
    let mut loops = vec![(0.0f64, 0u32); 64];
    eframe::run_ui_native("Cito", o, move |ui, _| {
        if !fonts { theme::Fonts::install(ui.ctx()); fonts = true; ui.ctx().request_repaint(); return }
        theme::apply(ui.ctx(), std::env::var("OSCURO").is_ok(), false, false);
        let (now, pal, p) = (ui.input(|i| i.time), theme::pal(), ui.painter().clone());
        p.rect_filled(ui.max_rect(), 0, pal.desk);
        let all: Vec<Act> = ALL.into_iter().chain(REST).collect();
        let bg = [0xfbf0dcu32, 0xfde3e0, 0xe4efd6, 0xdfe9fb, 0xebe3fa, 0xfdeec2].map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
        let tile = |r: Rect, i: usize, size: f32, a: Act, t: f32, time: f32, seed: u32, tag: &str| {
            p.rect_filled(r, 10, if pal.t > 0.5 { pal.surface } else { bg[i % 6] });
            let feet = pos2(r.center().x - 6.0, r.bottom() - size * 0.16);
            let clip = p.with_clip_rect(r);
            fx::ground(&clip, feet, vec2(size * 0.36, size * 0.03), 0.7);
            let mut play = Play::new(t, time, seed, Some(vec2(-40.0 + (time * 0.7).sin() * 60.0, 180.0)), pal.ink, DIP);
            play.run(a);
            play.paint(&clip, feet, size, false);
            p.text(r.left_top() + vec2(6.0, 3.0), egui::Align2::LEFT_TOP, tag, theme::strong(11.0), pal.muted);
            play.done
        };
        // Los nombres de las que llevan coma adentro se separan con punto y coma.
        let acts: Option<Vec<Act>> = ask.as_ref().map(|l| l.split(if l.contains(';') { ';' } else { ',' }).map(|n| *all.iter().find(|a| format!("{a:?}").replace(' ', "").eq_ignore_ascii_case(n)).unwrap_or_else(|| panic!("no conozco {n}: {all:?}"))).collect());
        if let (Some(acts), None) = (&acts, live) {
            // Una fila por rutina: diez momentos repartidos desde que empieza hasta que termina.
            let (cols, rows) = (num("N").unwrap_or(10.0) as usize, acts.len());
            let size = full / vec2(cols as f32, rows as f32);
            for (j, a) in acts.iter().copied().enumerate() {
                let mut end = 0.0;
                while end < 12.0 { let mut q = Play::new(end, end, 7, Some(vec2(-60.0, 200.0)), pal.ink, DIP); q.run(a); if q.done { break } end += 0.05 }
                let (from, to) = std::env::var("ENTRE").ok().and_then(|e| e.split_once('-').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))).unwrap_or((0.0, end));
                for i in 0..cols {
                    let t = from + (to - from) * (i as f32 + 0.5) / cols as f32;
                    let r = Rect::from_min_size(pos2(i as f32 * size.x, j as f32 * size.y), size).shrink(2.0);
                    tile(r, j, (size.y * 0.62).min(size.x * 0.72), a, t, t, 7, &format!("{a:?} {t:.2}"));
                }
            }
            return;
        }
        let list = acts.unwrap_or(all);
        let cols = live.unwrap_or(8);
        let size = full / vec2(cols as f32, list.len().div_ceil(cols) as f32);
        for (i, a) in list.into_iter().enumerate() {
            let r = Rect::from_min_size(pos2((i % cols) as f32 * size.x, (i / cols) as f32 * size.y), size).shrink(3.0);
            let l = &mut loops[i];
            if tile(r, i, (size.y * 0.62).min(size.x * 0.72), a, (now - l.0) as f32, now as f32, l.1 ^ i as u32, "") { *l = (now, l.1.wrapping_add(77)) }
        }
        ui.ctx().request_repaint();
    })
}
