//! Páginas a píxeles y a SVG.
use super::export;
use super::model::*;
use super::{Msg, Res};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::vello_cpu::color::palette::css::{TRANSPARENT, WHITE};
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::RgbaImage;

/// Lado máximo de un render: más que esto no suma nitidez en pantalla y sí memoria.
const MAX_SIDE: f32 = 12000.0;

/// Con papel sale opaca; sin papel, con alfa premultiplicado.
fn pixels(src: &Source, index: usize, scale: f32, paper: bool) -> Res<RgbaImage> {
    let pdf = src.view()?;
    let page = pdf.pages().get(index).ok_or("Página inexistente")?;
    let (w, h) = page.render_dimensions();
    let scale = scale.min(MAX_SIDE / w.max(h)).max(1.5 / w.min(h).max(0.1));
    // Medida exacta en píxeles: si no, queda un hilo blanco en el borde.
    let exact = |v: f32| (v * scale).round().max(1.0) / v.max(0.1);
    let s = PixmapSettings { x_scale: exact(w), y_scale: exact(h), bg_color: if paper { WHITE } else { TRANSPARENT } };
    let cache = RenderCache::new();
    let pm = hayro::render(page, &cache, &InterpreterSettings::default(), &RenderSettings::default(), &s);
    let (w, h) = (pm.width() as u32, pm.height() as u32);
    RgbaImage::from_raw(w, h, pm.data_as_u8_slice().to_vec()).ok_or_else(|| "Render vacío".into())
}

/// Una página sobre papel blanco.
pub fn pdf_page(src: &Source, index: usize, scale: f32) -> Res<RgbaImage> {
    pixels(src, index, scale, true)
}

/// Sólo el contenido original con sus cambios, sin papel (alfa premultiplicado): el resto lo pone la interfaz.
pub fn base(doc: &Doc, page: &Page, scale: f32) -> Res<RgbaImage> {
    if let PageKind::Pdf { src, index } = page.kind {
        if page.edits.iter().all(|e| e.is_noop()) && page.xf == Xf::default() && !doc.native_changed(src) {
            return pixels(doc.sources.get(&src).ok_or("Falta un PDF del proyecto")?, index, scale, false);
        }
    }
    let mut p = Page { elements: vec![], groups: vec![], bg: None, base: Base::default(), turns: 0, ..page.clone() };
    // Un objeto que se mezcla con el papel lo necesita, y acá no está. Salvo que tape capas de abajo.
    if p.needs_paper() && page.below() == 0 { p.bg = Some(page.bg.unwrap_or([255; 3])) }
    let one = Doc { pages: vec![p], ..doc.clone() };
    let opt = export::Options { layers: true, ..Default::default() };
    pixels(&Source::new("", export::build(&one, &[0], &opt)?), 0, scale, false)
}

/// Una capa sola, derecha y sin mezclar, con `pad` puntos libres alrededor (alfa premultiplicado).
pub fn layer(doc: &Doc, e: &Element, scale: f32, pad: f32) -> Res<RgbaImage> {
    let (w, h) = (e.rect[2].max(0.5), e.rect[3].max(0.5));
    let e = Element { rect: [pad, pad, w, h], angle: 0.0, opacity: 1.0, blend: Some(Blend::Normal), shadow: None, hidden: false, under: false, group: 0, ..e.clone() };
    let mut one = Doc { sources: doc.sources.clone(), assets: doc.assets.clone(), next: 1, ..Default::default() };
    let mut p = one.blank(w + 2.0 * pad, h + 2.0 * pad);
    p.elements.push(e);
    one.pages.push(p);
    pixels(&Source::new("", export::build(&one, &[0], &Default::default())?), 0, scale, false)
}

/// Varias capas juntas, con sus mezclas entre sí, recortadas a `r` y sin papel. Sale lista para guardar como PNG.
pub fn merged(doc: &Doc, els: &[Element], r: [f32; 4], scale: f32) -> Res<RgbaImage> {
    let mut one = Doc { sources: doc.sources.clone(), assets: doc.assets.clone(), next: 1, ..Default::default() };
    let mut p = one.blank(r[2].max(1.0), r[3].max(1.0));
    p.elements = els.iter().map(|e| Element { rect: [e.rect[0] - r[0], e.rect[1] - r[1], e.rect[2], e.rect[3]], hidden: false, under: false, group: 0, ..e.clone() }).collect();
    one.pages.push(p);
    let mut i = pixels(&Source::new("", export::build(&one, &[0], &Default::default())?), 0, scale, false)?;
    for p in i.pixels_mut().filter(|p| p.0[3] > 0) {
        let a = p.0[3] as u32;
        for k in 0..3 { p.0[k] = ((p.0[k] as u32 * 255 + a / 2) / a).min(255) as u8 }
    }
    Ok(i)
}

/// Silueta desenfocada de una capa y cuánto se sale de su rectángulo.
pub fn shadow(doc: &Doc, e: &Element, s: &Shadow, n: usize, total: usize) -> Res<(image::GrayImage, f32)> {
    let mut e = e.clone();
    if let Kind::Text { text, .. } = &mut e.kind { *text = expand(text, n, total) }
    let pad = s.blur * 2.2 + e.bleed();
    let side = e.rect[2].max(e.rect[3]) + 2.0 * pad;
    // Lo borroso no necesita muchos píxeles.
    let k = (12.0 / s.blur.max(1.0)).clamp(0.5, 3.0).min(1400.0 / side);
    let img = layer(doc, &e, k, pad)?;
    let mut g = image::GrayImage::new(img.width(), img.height());
    g.pixels_mut().zip(img.pixels()).for_each(|(a, b)| a.0[0] = b.0[3]);
    if s.blur > 0.1 { g = image::imageops::fast_blur(&g, s.blur * k) }
    Ok((g, pad))
}

/// Dibuja la página completa, tal como se exporta.
pub fn full(doc: &Doc, i: usize, scale: f32) -> Res<RgbaImage> {
    pdf_page(&Source::new("", single(doc, i)?), 0, scale)
}

fn single(doc: &Doc, i: usize) -> Res<Vec<u8>> {
    let mut one = Doc { pages: vec![doc.pages[i].clone()], ..doc.clone() };
    for e in &mut one.pages[0].elements {
        if let Kind::Text { text, .. } = &mut e.kind {
            *text = expand(text, i + 1, doc.pages.len());
        }
    }
    export::build(&one, &[0], &Default::default())
}

pub fn svg(doc: &Doc, i: usize) -> Res<String> {
    let pdf = hayro::hayro_syntax::Pdf::new(single(doc, i)?).map_err(|e| format!("{e:?}"))?;
    let page = pdf.pages().first().ok_or("Página inexistente")?;
    let cache = hayro_svg::RenderCache::new();
    let set = hayro_svg::SvgRenderSettings { bg_color: [255; 4] };
    Ok(hayro_svg::convert(page, &cache, &InterpreterSettings::default(), &set))
}

/// Texto de una página: el original con sus ediciones, más los cuadros agregados.
pub fn text(doc: &Doc, i: usize) -> Res<String> {
    let src = Source::new("", single(doc, i)?);
    let d = src.doc().msg("No pude leer la página")?;
    Ok(super::content::PageContent::load(&d, 0)?.text())
}
