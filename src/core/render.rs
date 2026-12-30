//! Páginas a píxeles y a SVG.
use super::export;
use super::model::*;
use super::{Msg, Res};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::RgbaImage;

/// Lado máximo de un render: más que esto no suma nitidez en pantalla y sí memoria.
const MAX_SIDE: f32 = 12000.0;

pub fn pdf_page(src: &Source, index: usize, scale: f32) -> Res<RgbaImage> {
    let pdf = src.view()?;
    let page = pdf.pages().get(index).ok_or("Página inexistente")?;
    let (w, h) = page.render_dimensions();
    let scale = scale.min(MAX_SIDE / w.max(h)).max(1.5 / w.min(h).max(0.1));
    // Medida exacta en píxeles: si no, queda un hilo blanco en el borde.
    let exact = |v: f32| (v * scale).round().max(1.0) / v.max(0.1);
    let s = PixmapSettings { x_scale: exact(w), y_scale: exact(h), bg_color: WHITE };
    let cache = RenderCache::new();
    let pm = hayro::render(page, &cache, &InterpreterSettings::default(), &RenderSettings::default(), &s);
    let (w, h) = (pm.width() as u32, pm.height() as u32);
    // Fondo blanco opaco: premultiplicado y directo son lo mismo.
    RgbaImage::from_raw(w, h, pm.data_as_u8_slice().to_vec()).ok_or_else(|| "Render vacío".into())
}

/// Dibuja la hoja sin los elementos agregados ni la rotación elegida: eso lo pinta la interfaz.
pub fn base(doc: &Doc, page: &Page, scale: f32) -> Res<RgbaImage> {
    if let PageKind::Pdf { src, index } = page.kind {
        if page.edits.iter().all(|e| e.is_noop()) && page.xf == Xf::default() && page.bg.is_none() {
            return pdf_page(doc.sources.get(&src).ok_or("Falta un PDF del proyecto")?, index, scale);
        }
    }
    let p = Page { elements: vec![], turns: 0, ..page.clone() };
    let one = Doc { pages: vec![p], ..doc.clone() };
    pdf_page(&Source::new("", export::build(&one, &[0], &Default::default())?), 0, scale)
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
