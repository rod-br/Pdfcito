//! Documentos de prueba y atajos para mirarlos por dentro.
#![allow(dead_code)]
use lopdf::{Dictionary, Document, Stream, dictionary};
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
/// Hoja de 400 × 400 con estas órdenes. `F1` y `F2` son Helvetica común y negrita, de anchos conocidos.
pub fn drawn(body: &str) -> Doc {
    let mut d = Document::with_version("1.7");
    let mut font = |n: &str| d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => n, "Encoding" => "WinAnsiEncoding" });
    let (f1, f2) = (font("Helvetica"), font("Helvetica-Bold"));
    let body = d.add_object(Stream::new(Dictionary::new(), body.as_bytes().to_vec()));
    let tree = d.new_object_id();
    let page = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => tree, "MediaBox" => vec![0.into(), 0.into(), 400.into(), 400.into()], "Contents" => body,
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => f1, "F2" => f2 } }
    });
    d.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into());
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    d.trailer.set("Root", root);
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    reopen(out)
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
