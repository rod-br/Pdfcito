//! Recortar hojas: una sola o todas parejo, y encontrar solo dónde termina lo que hay.
use super::content::ObjKind;
use super::export::image_rect;
use super::model::*;

/// Aire que se deja alrededor del contenido, en puntos.
const AIR: f32 = 14.0;

/// Un recuadro en fracciones de la hoja, girado en cuartos de vuelta horarios.
fn spun([x, y, w, h]: [f32; 4], turns: i32) -> [f32; 4] {
    (0..turns.rem_euclid(4)).fold([x, y, w, h], |[x, y, w, h], _| [1.0 - y - h, x, h, w])
}
fn unite(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
    [x, y, (a[0] + a[2]).max(b[0] + b[2]) - x, (a[1] + a[3]).max(b[1] + b[3]) - y]
}

impl Page {
    /// De puntos de la hoja guardada a fracciones de la hoja como se ve.
    fn shown_part(&self, r: [f32; 4]) -> [f32; 4] {
        let (w, h) = self.size;
        spun([r[0] / w, r[1] / h, r[2] / w, r[3] / h], self.turns)
    }
    fn stored_part(&self, r: [f32; 4]) -> [f32; 4] {
        let (w, h) = self.size;
        let [x, y, rw, rh] = spun(r, -self.turns);
        [x * w, y * h, rw * w, rh * h]
    }
}

impl Doc {
    /// Deja sólo `r` de la hoja `i`. Con `all`, lo mismo en las demás, mirándolas como se ven.
    pub fn crop(&mut self, i: usize, r: [f32; 4], all: bool) {
        let Some(part) = self.pages.get(i).map(|p| p.shown_part(r)) else { return };
        for k in if all { 0..self.pages.len() } else { i..i + 1 } {
            // Una hoja que es foto pasa a hoja común con la foto encima: así se recorta sin deformar.
            if let PageKind::Image { asset, fit, margin } = self.pages[k].kind && let Some(a) = self.assets.get(&asset).cloned() {
                let rect = image_rect(&a, fit, margin, self.pages[k].size);
                let id = self.id();
                self.pages[k].kind = PageKind::Blank;
                self.pages[k].elements.insert(0, Element::new(id, rect, Kind::Image { asset }));
            }
            let p = &mut self.pages[k];
            p.crop(if k == i { r } else { p.stored_part(part) });
        }
    }

    /// Lo que ocupa el contenido de la hoja `i`, con un poco de aire. Con `all`, lo que hace falta para que entre el de todas.
    /// Nada si la hoja está vacía o si el contenido ya llega a los bordes.
    pub fn snug(&self, i: usize, all: bool) -> Option<[f32; 4]> {
        let p = self.pages.get(i)?;
        let list = if all { 0..self.pages.len() } else { i..i + 1 };
        let part = list.filter_map(|k| self.filled(k).map(|r| self.pages[k].shown_part(r))).reduce(unite)?;
        let ([x, y, w, h], (pw, ph)) = (p.stored_part(part), p.size);
        (x > 1.0 || y > 1.0 || x + w < pw - 1.0 || y + h < ph - 1.0).then_some([x, y, w, h])
    }

    fn filled(&self, i: usize) -> Option<[f32; 4]> {
        let p = self.pages.get(i)?;
        let (w, h) = p.size;
        let mut all: Vec<[f32; 4]> = vec![];
        match p.kind {
            PageKind::Image { asset, fit, margin } => all.extend(self.assets.get(&asset).map(|a| image_rect(a, fit, margin, p.size))),
            PageKind::Pdf { src, index } if !p.base.hidden => {
                let pc = self.sources.get(&src)?.content(index).ok()?;
                for (k, o) in pc.objects.iter().enumerate().filter(|(_, o)| o.seen) {
                    let r = match p.edit(k) { Some(e) if e.gone() => continue, Some(e) => e.apply(pc.natural(e)), None => o.rect };
                    let r = [r[0] * p.xf.s + p.xf.dx, r[1] * p.xf.s + p.xf.dy, r[2] * p.xf.s, r[3] * p.xf.s];
                    // Un color que cubre la hoja entera es papel, no contenido. Una foto sí cuenta.
                    let paper = matches!(o.kind, ObjKind::Path | ObjKind::Shading) && r[0] < 1.0 && r[1] < 1.0 && r[0] + r[2] > w - 1.0 && r[1] + r[3] > h - 1.0;
                    if !paper { all.push(r) }
                }
            }
            _ => {}
        }
        all.extend(p.elements.iter().filter(|e| p.shown(e) && !matches!(e.kind, Kind::Adjust { .. })).map(|e| {
            let ([x, y, ew, eh], (s, c)) = (e.rect, e.angle.to_radians().sin_cos());
            let (bw, bh) = ((ew * c).abs() + (eh * s).abs(), (ew * s).abs() + (eh * c).abs());
            [x + (ew - bw) / 2.0, y + (eh - bh) / 2.0, bw, bh]
        }));
        let r = all.into_iter().filter(|r| r[0] < w && r[1] < h && r[0] + r[2] > 0.0 && r[1] + r[3] > 0.0).reduce(unite)?;
        let (x, y) = ((r[0] - AIR).max(0.0), (r[1] - AIR).max(0.0));
        Some([x, y, (r[0] + r[2] + AIR).min(w) - x, (r[1] + r[3] + AIR).min(h) - y])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_page_loses_the_side_one_sees() {
        let mut d = Doc::new("x");
        for turns in 0..4 {
            let mut p = d.blank(200.0, 400.0);
            p.turns = turns;
            d.pages.push(p);
        }
        // Se saca el cuarto de arriba de la primera: a cada una le falta el cuarto que se ve arriba.
        d.crop(0, [0.0, 100.0, 200.0, 300.0], true);
        assert_eq!(d.pages[0].size, (200.0, 300.0));
        assert_eq!((d.pages[1].size, d.pages[1].xf.dx), ((150.0, 400.0), -50.0));
        assert_eq!((d.pages[2].size, d.pages[2].xf.dy), ((200.0, 300.0), 0.0));
        assert_eq!((d.pages[3].size, d.pages[3].xf.dx), ((150.0, 400.0), 0.0));
        assert_eq!(d.pages[0].xf.dy, -100.0);
    }

    #[test]
    fn snug_goes_around_what_is_there() {
        let mut d = Doc::new("x");
        let mut p = d.blank(300.0, 300.0);
        assert_eq!(d.snug(0, false), None);
        p.elements.push(Element::new(9, [100.0, 80.0, 50.0, 20.0], Kind::Highlight { color: [0; 3] }));
        d.pages.push(p);
        assert_eq!(d.snug(0, false), Some([86.0, 66.0, 78.0, 48.0]));
        // Con otra hoja más llena, el recuadro sirve para las dos.
        let mut p = d.blank(300.0, 300.0);
        p.elements.push(Element::new(10, [20.0, 200.0, 50.0, 20.0], Kind::Highlight { color: [0; 3] }));
        d.pages.push(p);
        let r = d.snug(0, true).unwrap();
        assert!(r.iter().zip([6.0, 66.0, 158.0, 168.0]).all(|(a, b)| (a - b).abs() < 0.01), "{r:?}");
        // Si ya llega a los bordes no hay nada que sacar.
        d.pages[0].elements[0].rect = [0.0, 0.0, 300.0, 300.0];
        assert_eq!(d.snug(0, false), None);
    }
}
