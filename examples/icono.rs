//! Genera `assets/icon.png` e `icon.ico` a partir del SVG. El ícono de Windows lleva un dibujo por tamaño.
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::imageops::FilterType::Lanczos3;
use pdfcito::core::images::{Format, decode, encode};

fn main() {
    let big = decode(&std::fs::read("assets/icon.svg").unwrap(), "svg").unwrap();
    std::fs::write("assets/icon.png", encode(&big.resize_exact(256, 256, Lanczos3), Format::Png, 100).unwrap()).unwrap();
    let list: Vec<IcoFrame> = [16, 20, 24, 32, 40, 48, 64, 128, 256].map(|s| IcoFrame::as_png(&big.resize_exact(s, s, Lanczos3).to_rgba8(), s, s, image::ExtendedColorType::Rgba8).unwrap()).into();
    IcoEncoder::new(std::fs::File::create("assets/icon.ico").unwrap()).encode_images(&list).unwrap();
}
