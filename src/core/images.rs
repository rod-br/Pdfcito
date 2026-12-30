//! Imágenes: abrir cualquier formato común, retocar y guardar en otro.
use super::{Msg, Res};
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageFormat, ImageReader, RgbaImage, imageops};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Format {
    Jpg, Png, Webp, Heic, Avif, Gif, Bmp, Tiff, Ico, Tga, Qoi, Ppm, Pdf,
}

impl Format {
    pub const ALL: [Format; 13] = [
        Format::Jpg, Format::Png, Format::Webp, Format::Heic, Format::Avif, Format::Pdf, Format::Gif,
        Format::Tiff, Format::Bmp, Format::Ico, Format::Tga, Format::Qoi, Format::Ppm,
    ];
    pub fn ext(self) -> &'static str {
        match self {
            Format::Jpg => "jpg", Format::Png => "png", Format::Webp => "webp", Format::Heic => "heic",
            Format::Avif => "avif", Format::Gif => "gif", Format::Bmp => "bmp", Format::Tiff => "tiff",
            Format::Ico => "ico", Format::Tga => "tga", Format::Qoi => "qoi", Format::Ppm => "ppm", Format::Pdf => "pdf",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Format::Jpg => "Fotos livianas. Sin transparencia.",
            Format::Png => "Sin pérdida y con transparencia.",
            Format::Webp => "Más liviano que JPG y con transparencia.",
            Format::Heic => "El formato de las fotos del iPhone.",
            Format::Avif => "El más liviano. Tarda un poco más.",
            Format::Gif => "Hasta 256 colores.",
            Format::Bmp => "Sin comprimir, para programas viejos.",
            Format::Tiff => "Para imprenta y escáneres.",
            Format::Ico => "Íconos de Windows, hasta 256 px.",
            Format::Tga => "Texturas y videojuegos.",
            Format::Qoi => "Sin pérdida, rapidísimo.",
            Format::Ppm => "Píxeles crudos.",
            Format::Pdf => "Un PDF por imagen.",
        }
    }
    pub fn has_quality(self) -> bool {
        matches!(self, Format::Jpg | Format::Webp | Format::Heic | Format::Avif | Format::Pdf)
    }
}

/// Extensiones que se abren como imagen.
pub const EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "jfif", "webp", "heic", "heif", "hif", "avif", "jxl", "gif", "bmp", "tif", "tiff",
    "ico", "tga", "qoi", "ppm", "pgm", "pbm", "pnm", "dds", "exr", "hdr", "ff", "svg", "svgz",
];

fn brand(b: &[u8]) -> Option<&[u8]> {
    (b.len() > 12 && &b[4..8] == b"ftyp").then(|| &b[8..12])
}

/// Abre una imagen de cualquier formato soportado, ya enderezada según su EXIF.
pub fn decode(bytes: &[u8], ext: &str) -> Res<DynamicImage> {
    const WHAT: &str = "No pude leer el archivo";
    if let Some(b) = brand(bytes) {
        return if matches!(b, b"avif" | b"avis") { decode_avif(bytes) } else { decode_heic(bytes) };
    }
    if bytes.starts_with(&[0xFF, 0x0A]) || bytes.starts_with(b"\0\0\0\x0CJXL ") {
        let d = jxl_oxide::integration::JxlDecoder::new(Cursor::new(bytes)).unread(WHAT)?;
        return DynamicImage::from_decoder(d).unread(WHAT);
    }
    if matches!(ext, "svg" | "svgz") {
        return decode_svg(bytes);
    }
    let mut r = ImageReader::new(Cursor::new(bytes)).with_guessed_format().msg(WHAT)?;
    if r.format().is_none() {
        r.set_format(ImageFormat::from_extension(ext).ok_or(format!("{WHAT}: formato desconocido"))?);
    }
    // Un panorama o un escaneo grande pasa de largo el tope de fábrica.
    let mut room = image::Limits::default();
    room.max_alloc = Some(2 << 30);
    r.limits(room);
    let mut d = r.into_decoder().unread(WHAT)?;
    let o = d.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(d).unread(WHAT)?;
    img.apply_orientation(o);
    Ok(img)
}

fn decode_heic(bytes: &[u8]) -> Res<DynamicImage> {
    use heic_rs::{DecodeOptions, PixelLayout};
    let i = heic_rs::decode(bytes, &DecodeOptions::default().with_layout(PixelLayout::Rgba8)).unread("No pude leer el HEIC")?;
    let img = RgbaImage::from_raw(i.width, i.height, i.data).ok_or("HEIC con tamaño inválido")?;
    Ok(opaque_to_rgb(img.into()))
}

fn decode_avif(bytes: &[u8]) -> Res<DynamicImage> {
    use avif_decode::Image as A;
    let i = avif_decode::Decoder::from_avif(bytes).and_then(|d| d.to_image()).unread("No pude leer el AVIF")?;
    let hi = |v: u16| (v >> 8) as u8;
    let (w, h, px): (usize, usize, Vec<u8>) = match i {
        A::Rgb8(i) => (i.width(), i.height(), i.pixels().flat_map(|p| [p.r, p.g, p.b, 255]).collect()),
        A::Rgba8(i) => (i.width(), i.height(), i.pixels().flat_map(|p| [p.r, p.g, p.b, p.a]).collect()),
        A::Rgb16(i) => (i.width(), i.height(), i.pixels().flat_map(|p| [hi(p.r), hi(p.g), hi(p.b), 255]).collect()),
        A::Rgba16(i) => (i.width(), i.height(), i.pixels().flat_map(|p| [hi(p.r), hi(p.g), hi(p.b), hi(p.a)]).collect()),
        A::Gray8(i) => (i.width(), i.height(), i.pixels().flat_map(|p| { let v = p.value(); [v, v, v, 255] }).collect()),
        A::Gray16(i) => (i.width(), i.height(), i.pixels().flat_map(|p| { let v = hi(p.value()); [v, v, v, 255] }).collect()),
    };
    let img = RgbaImage::from_raw(w as u32, h as u32, px).ok_or("AVIF con tamaño inválido")?;
    Ok(opaque_to_rgb(img.into()))
}

fn decode_svg(bytes: &[u8]) -> Res<DynamicImage> {
    use resvg::{tiny_skia, usvg};
    let fonts = usvg::FontdbResolver::new(|| super::fonts::SYSTEM.clone());
    let from = usvg::Resolvers { font: &fonts, ..Default::default() };
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default(), &from).unread("No pude leer el SVG")?;
    let s = tree.size();
    let k = (2400.0 / s.width().max(s.height())).max(1.0);
    let (w, h) = ((s.width() * k).ceil() as u32, (s.height() * k).ceil() as u32);
    let mut pm = tiny_skia::Pixmap::new(w, h).ok_or("SVG demasiado grande")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut pm.as_mut());
    let px = pm.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    Ok(RgbaImage::from_raw(w, h, px).ok_or("SVG con tamaño inválido")?.into())
}

/// Quita el canal alfa si no se usa: archivos más chicos.
pub fn opaque_to_rgb(img: DynamicImage) -> DynamicImage {
    match img {
        DynamicImage::ImageRgba8(i) if i.pixels().all(|p| p.0[3] == 255) => DynamicImage::ImageRgba8(i).to_rgb8().into(),
        i => i,
    }
}

/// Pone la imagen sobre blanco, para formatos sin transparencia.
pub fn flatten(img: &DynamicImage) -> image::RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let mut out = image::RgbImage::new(img.width(), img.height());
    for (o, p) in out.pixels_mut().zip(img.to_rgba8().pixels()) {
        let a = p.0[3] as u32;
        o.0 = [0, 1, 2].map(|i| ((p.0[i] as u32 * a + 255 * (255 - a)) / 255) as u8);
    }
    out
}

pub fn jpeg(img: &DynamicImage, quality: u8) -> Res<Vec<u8>> {
    let mut out = vec![];
    let e = JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100));
    if matches!(img, DynamicImage::ImageLuma8(_)) {
        img.write_with_encoder(e).msg("No pude crear el JPG")?;
    } else {
        flatten(img).write_with_encoder(e).msg("No pude crear el JPG")?;
    }
    Ok(out)
}

pub fn encode(img: &DynamicImage, f: Format, quality: u8) -> Res<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    let mut write = |img: &DynamicImage, f: ImageFormat| img.write_to(&mut out, f).msg("No pude guardar la imagen");
    let eight: DynamicImage = if img.color().has_alpha() { img.to_rgba8().into() } else { img.to_rgb8().into() };
    match f {
        Format::Jpg => return jpeg(img, quality),
        Format::Png => write(&eight, ImageFormat::Png)?,
        Format::Webp => return super::webp::encode(&eight, quality),
        Format::Gif => write(&DynamicImage::from(eight.to_rgba8()), ImageFormat::Gif)?,
        Format::Bmp => write(&eight, ImageFormat::Bmp)?,
        Format::Tiff => write(&eight, ImageFormat::Tiff)?,
        Format::Tga => write(&eight, ImageFormat::Tga)?,
        Format::Qoi => write(&eight, ImageFormat::Qoi)?,
        Format::Ppm => write(&flatten(&eight).into(), ImageFormat::Pnm)?,
        Format::Ico => write(&DynamicImage::from(if eight.width().max(eight.height()) > 256 { eight.thumbnail(256, 256) } else { eight }.to_rgba8()), ImageFormat::Ico)?,
        Format::Avif => {
            let e = image::codecs::avif::AvifEncoder::new_with_speed_quality(&mut out, 8, quality.clamp(1, 100));
            eight.write_with_encoder(e).msg("No pude crear el AVIF")?;
        }
        Format::Heic => {
            use heic_rs::{EncodeOptions, Image, PixelLayout};
            let (layout, data) = if eight.color().has_alpha() {
                (PixelLayout::Rgba8, eight.to_rgba8().into_raw())
            } else {
                (PixelLayout::Rgb8, eight.to_rgb8().into_raw())
            };
            let i = Image { data, width: eight.width(), height: eight.height(), layout };
            return heic_rs::encode(&i, &EncodeOptions::lossy(quality.min(100))).msg("No pude crear el HEIC");
        }
        Format::Pdf => {
            let mut d = super::model::Doc::new("");
            let bytes = if eight.color().has_alpha() { encode(&eight, Format::Png, 100)? } else { jpeg(&eight, quality)? };
            let a = d.add_asset(super::model::Asset { name: String::new(), w: img.width(), h: img.height(), bytes: bytes.into() });
            let p = d.image_page(a);
            d.pages.push(p);
            return super::export::build(&d, &[0], &Default::default());
        }
    }
    Ok(out.into_inner())
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Resize {
    None,
    Percent(u32),
    /// Lado más largo, en píxeles.
    Longest(u32),
    Exact(u32, u32),
}

/// Retoques, en el orden en que se aplican.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Tweaks {
    pub turns: u8,
    pub flip_h: bool,
    pub flip_v: bool,
    /// Fracciones 0..1 `[x, y, ancho, alto]` sobre la imagen ya girada.
    pub crop: Option<[f32; 4]>,
    pub resize: Resize,
    pub brightness: i32,
    pub contrast: f32,
    pub saturation: f32,
    pub blur: f32,
    pub sharpen: f32,
    pub gray: bool,
    pub invert: bool,
    pub no_white: bool,
}
impl Default for Tweaks {
    fn default() -> Self {
        Self {
            turns: 0, flip_h: false, flip_v: false, crop: None, resize: Resize::None, brightness: 0, contrast: 0.0,
            saturation: 1.0, blur: 0.0, sharpen: 0.0, gray: false, invert: false, no_white: false,
        }
    }
}

impl Tweaks {
    pub fn final_size(&self, (w, h): (u32, u32)) -> (u32, u32) {
        let (mut w, mut h) = if self.turns % 2 == 1 { (h, w) } else { (w, h) };
        if let Some(c) = self.crop {
            (w, h) = (((w as f32 * c[2]) as u32).max(1), ((h as f32 * c[3]) as u32).max(1));
        }
        let k = |k: f32| (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
        match self.resize {
            Resize::None => (w, h),
            Resize::Percent(p) => k(p as f32 / 100.0),
            Resize::Longest(l) => k(l as f32 / w.max(h) as f32),
            Resize::Exact(a, b) => (a.max(1), b.max(1)),
        }
    }
    /// `preview` es la escala de la copia reducida: el tamaño no se cambia y el desenfoque se adapta.
    pub fn apply(&self, img: &DynamicImage, preview: Option<f32>) -> DynamicImage {
        let target = self.final_size(img.dimensions());
        let mut i = match self.turns % 4 {
            1 => img.rotate90(),
            2 => img.rotate180(),
            3 => img.rotate270(),
            _ => img.clone(),
        };
        if self.flip_h { i = i.fliph() }
        if self.flip_v { i = i.flipv() }
        if let Some(c) = self.crop {
            let (w, h) = (i.width() as f32, i.height() as f32);
            i = i.crop_imm((c[0] * w) as u32, (c[1] * h) as u32, ((c[2] * w) as u32).max(1), ((c[3] * h) as u32).max(1));
        }
        if preview.is_none() && self.resize != Resize::None {
            i = i.resize_exact(target.0, target.1, imageops::FilterType::Lanczos3);
        }
        let k = preview.unwrap_or(1.0);
        if self.brightness != 0 || self.contrast != 0.0 || self.saturation != 1.0 || self.invert || self.gray || self.no_white {
            let mut px = i.to_rgba8();
            let c = ((self.contrast + 100.0) / 100.0).powi(2);
            for p in px.pixels_mut() {
                let mut v = [0, 1, 2].map(|j| ((p.0[j] as f32 / 255.0 - 0.5) * c + 0.5) * 255.0 + self.brightness as f32);
                let l = 0.299 * v[0] + 0.587 * v[1] + 0.114 * v[2];
                let s = if self.gray { 0.0 } else { self.saturation };
                v = v.map(|x| (l + (x - l) * s).clamp(0.0, 255.0));
                if self.no_white {
                    let m = v[0].min(v[1]).min(v[2]);
                    p.0[3] = (p.0[3] as f32 * ((245.0 - m) / 45.0).clamp(0.0, 1.0)) as u8;
                }
                if self.invert { v = v.map(|x| 255.0 - x) }
                for j in 0..3 { p.0[j] = v[j].round() as u8 }
            }
            i = opaque_to_rgb(px.into());
        }
        if self.blur > 0.05 { i = i.fast_blur((self.blur * k).max(0.1)) }
        if self.sharpen > 0.05 { i = i.unsharpen((1.5 * k).max(0.4), (12.0 - self.sharpen).max(0.0) as i32) }
        i
    }
}
