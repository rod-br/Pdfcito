//! Genera `assets/icon.png` e `icon.ico` a partir del SVG.
use pdfcito::core::images::{Format, decode, encode};
fn main() {
    let i = decode(&std::fs::read("assets/icon.svg").unwrap(), "svg").unwrap().resize_exact(256, 256, image::imageops::FilterType::Lanczos3);
    std::fs::write("assets/icon.png", encode(&i, Format::Png, 100).unwrap()).unwrap();
    std::fs::write("assets/icon.ico", encode(&i, Format::Ico, 100).unwrap()).unwrap();
}
