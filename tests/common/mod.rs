//! Documentos de prueba y atajos para mirarlos por dentro.
#![allow(dead_code)]
use pdfcito::core::content::{ObjKind, PageContent};
use pdfcito::core::flow;
use pdfcito::core::model::*;
use std::sync::Arc;

pub const MD: &str = "# Contrato de prueba\n\nEntre **Ana Pérez** y *Juan Gómez* se acuerda lo siguiente:\n\n- Primer punto\n- Segundo punto\n\n| Ítem | Precio |\n|---|---|\n| Café | 1200 |\n| Medialuna | 800 |\n";

pub fn sample() -> Doc {
    let mut d = Doc::new("prueba");
    let pdf = flow::to_pdf(MD.as_bytes(), "md").unwrap();
    d.add_pdf(Source::new("a", pdf), 0).unwrap();
    d
}
pub fn all(d: &Doc) -> Vec<usize> {
    (0..d.pages.len()).collect()
}
pub fn reopen(bytes: Vec<u8>) -> Doc {
    let mut d = Doc::new("x");
    d.add_pdf(Source::new("x", bytes), 0).unwrap();
    d
}
pub fn objects(d: &Doc, page: usize) -> Arc<PageContent> {
    let PageKind::Pdf { src, index } = d.pages[page].kind else { panic!() };
    d.sources[&src].content(index).unwrap()
}
pub fn find(pc: &PageContent, t: &str) -> usize {
    pc.objects.iter().position(|o| matches!(&o.kind, ObjKind::Text { text, .. } if text.contains(t))).unwrap_or_else(|| panic!("no está {t:?}"))
}
pub fn el(id: u64, rect: [f32; 4], kind: Kind) -> Element {
    Element::new(id, rect, kind)
}
pub fn photo(w: u32, h: u32) -> image::DynamicImage {
    image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 90])).into()
}
