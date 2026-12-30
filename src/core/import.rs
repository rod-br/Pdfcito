//! Entrada: cualquier archivo soportado se convierte en páginas.
use super::images;
use super::model::*;
use super::{Msg, Res, flow};
use std::path::Path;

pub const DOCS: &[&str] = &[
    "txt", "md", "markdown", "docx", "odt", "html", "htm", "csv", "tsv", "xlsx", "xls", "xlsb", "ods", "rtf",
    "json", "xml", "toml", "yaml", "yml", "ini", "log", "rs", "py", "js", "ts", "c", "h", "cpp", "java", "go", "sh", "css", "sql",
];

pub enum Loaded {
    Pdf(Source),
    Image(Asset),
}

pub fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
pub fn is_image(p: &Path) -> bool {
    images::EXTS.contains(&ext(p).as_str())
}
pub fn is_supported(p: &Path) -> bool {
    let e = ext(p);
    e == "pdf" || is_image(p) || DOCS.contains(&e.as_str())
}

/// `Err("password")` avisa que el PDF pide contraseña.
pub fn load(path: &Path, password: Option<&str>) -> Res<Loaded> {
    let name = file_stem(path);
    let bytes = std::fs::read(path).msg(&format!("No pude leer «{}»", path.display()))?;
    let e = ext(path);
    if e == "pdf" || bytes.starts_with(b"%PDF-") {
        return pdf(name, bytes, password).map(Loaded::Pdf);
    }
    if is_image(path) {
        return asset(name, bytes, &e).map(Loaded::Image);
    }
    if DOCS.contains(&e.as_str()) {
        return Ok(Loaded::Pdf(Source::new(name, flow::to_pdf(&bytes, &e)?)));
    }
    Err(format!("Todavía no sé abrir archivos .{e}"))
}

pub fn pdf(name: String, bytes: Vec<u8>, password: Option<&str>) -> Res<Source> {
    match lopdf::Document::load_mem(&bytes) {
        Ok(d) if !d.is_encrypted() && !d.was_encrypted() => Ok(Source::new(name, bytes)),
        Ok(mut d) if !d.is_encrypted() => {
            // Cifrado sin contraseña de apertura: se guarda ya descifrado.
            let mut out = vec![];
            d.save_to(&mut out).msg("No pude descifrar el PDF")?;
            Ok(Source::new(name, out))
        }
        Err(e) if !bytes_mention_encrypt(&bytes) => Err(format!("El PDF está dañado: {e}")),
        _ => {
            let pw = password.ok_or("password")?;
            let mut d = lopdf::Document::load_mem_with_options(&bytes, lopdf::LoadOptions::with_password(pw)).map_err(|_| "password")?;
            if d.is_encrypted() {
                d.decrypt(pw).map_err(|_| "password")?;
            }
            let mut out = vec![];
            d.save_to(&mut out).msg("No pude descifrar el PDF")?;
            Ok(Source::new(name, out))
        }
    }
}

fn bytes_mention_encrypt(b: &[u8]) -> bool {
    b.windows(8).any(|w| w == b"/Encrypt")
}

/// Deja la imagen lista para embeber: JPEG y PNG comunes pasan tal cual, el resto se recodifica.
pub fn asset(name: String, bytes: Vec<u8>, ext: &str) -> Res<Asset> {
    use image::ImageDecoder;
    let passthrough = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()
        .filter(|r| matches!(r.format(), Some(image::ImageFormat::Jpeg | image::ImageFormat::Png)))
        .and_then(|r| r.into_decoder().ok())
        .and_then(|mut d| {
            let straight = d.orientation().ok()? == image::metadata::Orientation::NoTransforms;
            // Los JPEG CMYK se recodifican: muchos visores los muestran invertidos.
            let simple = matches!(
                d.original_color_type(),
                image::ExtendedColorType::Rgb8 | image::ExtendedColorType::L8 | image::ExtendedColorType::Rgba8 | image::ExtendedColorType::La8
            );
            (straight && simple).then(|| d.dimensions())
        });
    if let Some((w, h)) = passthrough {
        // Decodificar una vez detecta archivos truncados antes de aceptarlos.
        images::decode(&bytes, ext)?;
        return Ok(Asset { name, w, h, bytes: bytes.into() });
    }
    from_image(name, &images::opaque_to_rgb(images::decode(&bytes, ext)?), 92)
}

pub fn from_image(name: String, img: &image::DynamicImage, quality: u8) -> Res<Asset> {
    let bytes = if img.color().has_alpha() {
        images::encode(img, images::Format::Png, 100)?
    } else {
        images::jpeg(img, quality)?
    };
    Ok(Asset { name, w: img.width(), h: img.height(), bytes: bytes.into() })
}
