//! La barra del costado para recorrer documentos largos: aparece al moverse, se agarra y dice por qué hoja va.
//! Mientras se busca, muestra en qué partes hay algo.
use super::*;
use crate::ui::widgets::spring;

#[derive(Default)]
pub(super) struct Bar {
    /// De dónde se la agarró, contado desde su centro.
    grab: Option<f32>,
    /// La altura que se venía viendo, y cuándo cambió.
    was: f32,
    moved: f64,
}
/// Segundos que sigue a la vista después de moverse.
const LINGER: f64 = 1.1;

impl Canvas {
    /// Lo más arriba y lo más abajo que puede mirar la cámara.
    pub(super) fn span(&self, doc: &Doc) -> (f32, f32) {
        let bottom = self.targets(doc, None).iter().zip(&doc.pages).map(|((c, k), p)| c.y + p.shown_size().1 * k / 2.0).fold(0.0, f32::max);
        let half = self.view.height() / 2.0 / self.zoom_to;
        let lo = (half - 30.0 / self.zoom_to).min(bottom / 2.0);
        (lo, (bottom - half + 90.0 / self.zoom_to).max(lo))
    }

    pub(super) fn slide(&mut self, ui: &Ui, doc: &Doc, now: f64) {
        let ((lo, hi), v) = (self.span(doc), self.view);
        let run = hi - lo;
        // Termina antes de llegar a Cito.
        let track = Rect::from_min_max(pos2(v.right() - 16.0, v.top() + 10.0), pos2(v.right(), v.bottom() - 100.0));
        if run * self.zoom_to < 40.0 || track.height() < 120.0 { self.bar.grab = None; return }
        let see = v.height() / self.zoom_to;
        let len = (track.height() * see / (see + run)).max(40.0);
        let (top, free) = (track.top() + len / 2.0, track.height() - len);
        let place = |y: f32| top + (y.clamp(lo, hi) - lo) / run * free;

        let ctx = ui.ctx();
        let r = ui.interact(track, Id::unique("riel"), Sense::click_and_drag());
        match ctx.input(|i| i.pointer.interact_pos()).filter(|_| r.is_pointer_button_down_on() || r.clicked()) {
            Some(m) => {
                // Fuera de la barra, viene hasta el puntero.
                let off = m.y - place(self.to.y);
                let grab = *self.bar.grab.get_or_insert(if off.abs() < len / 2.0 { off } else { 0.0 });
                self.to.y = lo + ((m.y - grab - top) / free).clamp(0.0, 1.0) * run;
                ctx.request_repaint();
            }
            None => self.bar.grab = None,
        }
        if (self.to.y - self.bar.was).abs() * self.zoom_to > 0.5 { (self.bar.was, self.bar.moved) = (self.to.y, now) }

        let held = self.bar.grab.is_some();
        let near = held || r.hovered();
        let rest = LINGER - (now - self.bar.moved);
        if !near && rest > 0.0 { ctx.request_repaint_after(std::time::Duration::from_secs_f64(rest + 0.02)) }
        let a = spring(ctx, Id::unique("riel-a"), (near || rest > 0.0 || self.found.on) as u8 as f32, 14.0, 0.0);
        let wide = spring(ctx, Id::unique("riel-ancho"), near as u8 as f32, 20.0, 0.3);
        let tag = spring(ctx, Id::unique("riel-globo"), held as u8 as f32, 20.0, 0.3);
        if a < 0.01 { return }
        let (c, w) = (pal(), lerp(5.0, 10.0, wide));
        let paint = ui.painter().with_clip_rect(self.rect);
        let bar = Rect::from_center_size(pos2(v.right() - 4.0 - w / 2.0, place(if held { self.to.y } else { self.pos.y })), vec2(w, len));
        let lit = self.lit().clamp(0.0, 1.0);
        let all = if lit > 0.01 { self.ticks(doc) } else { vec![] };
        let at = |y: f32| (track.top() + ((y - lo + see / 2.0) / (run + see)).clamp(0.0, 1.0) * track.height()).round();
        let tick = |y: f32, w: f32, col: Color32| { paint.rect_filled(Rect::from_center_size(pos2(v.right() - 1.0 - w / 2.0, y), vec2(w * lit, 3.0)), 1.5, col.gamma_multiply(lit)); };
        // Uno por altura: en un libro caen muchos en el mismo lugar.
        let mut last = f32::MIN;
        for y in all.iter().map(|t| at(t.0)) {
            if y != last { tick(y, 13.0, c.yellow) }
            last = y;
        }
        paint.rect_filled(bar, w / 2.0, c.ink.gamma_multiply(a * lerp(lerp(0.28, 0.5, lit), 0.65, wide.min(1.0))));
        if let Some((y, _)) = all.iter().find(|t| t.1) { tick(at(*y), 17.0, marks::EDGE) }
        if tag > 0.02 {
            let page = if self.mode != Mode::Organize { self.current } else {
                // La primera de la fila que queda al medio.
                self.targets(doc, None).iter().enumerate().min_by(|(i, a), (j, b)| (a.0.y - self.to.y).abs().total_cmp(&(b.0.y - self.to.y).abs()).then(i.cmp(j))).map_or(0, |t| t.0)
            };
            let mut paint = paint;
            paint.multiply_opacity(tag.min(1.0));
            let g = paint.layout_no_wrap(format!("Hoja {}", page + 1), theme::strong(13.5), c.surface);
            let size = g.size() + vec2(20.0, 12.0);
            let r = Rect::from_center_size(pos2(bar.left() - 10.0 - size.x / 2.0 + (1.0 - tag) * 14.0, bar.center().y), size);
            paint.rect_filled(r, 9, c.ink.gamma_multiply(0.92));
            paint.galley(r.min + vec2(10.0, 6.0), g, c.surface);
        }
    }
}
