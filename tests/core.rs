mod common;
use common::*;
use image::GenericImageView;
use pdfcito::core::images::{self, Format, Resize, Tweaks};
use pdfcito::core::model::*;
use pdfcito::core::{export, flow, import, render, sign, store};

#[test]
fn text_roundtrip() {
    let d = sample();
    let t = render::text(&d, 0).unwrap();
    for s in ["Contrato de prueba", "Ana Pérez", "Juan Gómez", "Segundo punto", "Medialuna 800"] {
        assert!(t.contains(s), "falta {s:?} en:\n{t}");
    }
}

#[test]
fn edit_move_recolor_delete_replace() {
    let mut d = sample();
    let pc = objects(&d, 0);
    let (title, first, second, ana) = (find(&pc, "Contrato"), find(&pc, "Primer"), find(&pc, "Segundo"), find(&pc, "Ana"));
    let before = pc.objects[title].rect;
    let e = d.pages[0].edit_mut(title);
    e.d = (40.0, 25.0);
    e.s = (1.5, 1.5);
    e.color = Some([200, 10, 10]);
    d.pages[0].edit_mut(first).delete = true;
    // Todas estas letras ya están dibujadas con la misma fuente.
    assert!(pc.can_encode(second, "Primer punto"));
    assert!(!pc.can_encode(ana, "Ω"));
    d.pages[0].edit_mut(second).text = Some("Primer punto".into());

    let out = reopen(export::build(&d, &[0], &Default::default()).unwrap());
    let pc = objects(&out, 0);
    let o = &pc.objects[find(&pc, "Contrato")];
    assert!((o.rect[0] - before[0] - 40.0).abs() < 0.5 && (o.rect[1] - before[1] - 25.0).abs() < 0.5, "{:?} {:?}", o.rect, before);
    assert!((o.rect[2] - before[2] * 1.5).abs() < 1.0);
    assert_eq!(o.color, [200, 10, 10]);
    let t = render::text(&out, 0).unwrap();
    assert!(!t.contains("Segundo") && t.contains("Primer punto") && t.contains("Ana Pérez"), "{t}");
}

#[test]
fn elements_and_fonts() {
    let mut d = Doc::new("e");
    let mut p = d.blank(A4.0, A4.1);
    let style = |f: &str| TextStyle { font: f.into(), size: 20.0, ..Default::default() };
    p.elements.push(el(1, [50.0, 60.0, 300.0, 50.0], Kind::Text { text: "Página {n} de {total} ñandú".into(), style: style("Poppins Bold") }));
    p.elements.push(Element { angle: 30.0, ..el(2, [50.0, 200.0, 300.0, 50.0], Kind::Text { text: "Girado".into(), style: style("Great Vibes") }) });
    p.elements.push(Element { opacity: 0.5, ..el(3, [50.0, 300.0, 100.0, 60.0], Kind::Shape { shape: ShapeKind::Ellipse, stroke: Some([0, 0, 255]), width: 2.0, fill: Some([255, 0, 0]), flip: false }) });
    p.elements.push(el(4, [50.0, 400.0, 100.0, 60.0], Kind::Ink { strokes: vec![vec![[0.0, 0.0, 1.0], [1.0, 1.0, 1.0]]].into(), color: [0; 3], width: 2.0 }));
    p.turns = 1;
    d.pages.push(p);
    let out = reopen(export::build(&d, &[0], &Default::default()).unwrap());
    assert_eq!((out.pages[0].size.0.round(), out.pages[0].size.1.round()), (842.0, 595.0));
    let t = render::text(&out, 0).unwrap();
    assert!(t.contains("Página 1 de 1 ñandú") && t.contains("Girado"), "{t}");
    // El elipse rojo al 50 % se ve rosado en su centro, ya girado un cuarto de vuelta.
    let img = render::full(&d, 0, 1.0).unwrap();
    let px = img.get_pixel((A4.1 - 330.0) as u32, 100).0;
    assert!(px[0] > 245 && (110..145).contains(&px[1]), "{px:?}");
}

#[test]
fn rotated_source_places_elements_upright() {
    let mut d = sample();
    d.pages[0].turns = 3;
    let mut r = reopen(export::build(&d, &[0], &Default::default()).unwrap());
    assert!(r.pages[0].size.0 > r.pages[0].size.1);
    r.pages[0].elements.push(el(9, [100.0, 80.0, 50.0, 30.0], Kind::Shape { shape: ShapeKind::Rect, stroke: None, width: 0.0, fill: Some([0, 200, 0]), flip: false }));
    let img = render::full(&r, 0, 1.0).unwrap();
    assert_eq!(img.get_pixel(125, 95).0[..3], [0, 200, 0]);
    // Lo mismo si además se cambió el tamaño de la hoja (otro camino de exportación).
    r.pages[0].resize(400.0, 400.0);
    let e = r.pages[0].elements[0].rect;
    let img = render::full(&r, 0, 1.0).unwrap();
    assert_eq!(img.get_pixel((e[0] + e[2] / 2.0) as u32, (e[1] + e[3] / 2.0) as u32).0[..3], [0, 200, 0]);
    let pc = objects(&reopen(export::build(&d, &[0], &Default::default()).unwrap()), 0);
    find(&pc, "Contrato");
}

#[test]
fn redaction_removes_text() {
    let mut d = sample();
    let pc = objects(&d, 0);
    let r = pc.objects[find(&pc, "Ana")].rect;
    d.pages[0].elements.push(el(5, r, Kind::Redact));
    let bytes = export::build(&d, &[0], &Default::default()).unwrap();
    let out = reopen(bytes);
    assert_eq!(render::text(&out, 0).unwrap().trim(), "");
    let img = render::full(&out, 0, 1.0).unwrap();
    let px = img.get_pixel((r[0] + r[2] / 2.0) as u32, (r[1] + r[3] / 2.0) as u32).0;
    assert!(px[..3].iter().all(|v| *v < 20), "{px:?}");
}

#[test]
fn password() {
    let d = sample();
    let opt = export::Options { password: Some("clavé123".into()), ..Default::default() };
    let b = export::build(&d, &all(&d), &opt).unwrap();
    assert_eq!(import::pdf("x".into(), b.clone(), None).err().as_deref(), Some("password"));
    assert_eq!(import::pdf("x".into(), b.clone(), Some("no")).err().as_deref(), Some("password"));
    let s = import::pdf("x".into(), b, Some("clavé123")).unwrap();
    let mut o = Doc::new("o");
    o.add_pdf(s, 0).unwrap();
    assert!(render::text(&o, 0).unwrap().contains("Contrato"));
}

#[test]
fn nup_and_order() {
    let mut d = sample();
    let t = |d: &mut Doc, s: &str| {
        let mut p = d.blank(A4.0, A4.1);
        p.elements.push(el(1, [50.0, 60.0, 300.0, 50.0], Kind::Text { text: s.into(), style: Default::default() }));
        p
    };
    for s in ["dos", "tres"] {
        let p = t(&mut d, s);
        d.pages.push(p);
    }
    d.duplicate_page(1);
    assert_ne!(d.pages[1].id, d.pages[2].id);
    let b = export::build(&d, &[3, 1, 0], &Default::default()).unwrap();
    let o = reopen(b.clone());
    assert!(render::text(&o, 0).unwrap().contains("tres") && render::text(&o, 2).unwrap().contains("Contrato"));
    let n = reopen(export::nup(&b, 2, 1, (A4.1, A4.0)).unwrap());
    assert_eq!(n.pages.len(), 2);
    let t = render::text(&n, 0).unwrap();
    assert!(t.contains("tres") && t.contains("dos"), "{t}");
}

#[test]
fn project_roundtrip() {
    let mut d = sample();
    let a = d.add_asset(import::from_image("foto".into(), &photo(40, 30), 90).unwrap());
    let p = d.image_page(a);
    d.pages.push(p);
    d.add_asset(import::from_image("sin uso".into(), &photo(4, 3), 90).unwrap());
    let r = store::unpack(&store::pack(&d).unwrap()).unwrap();
    assert_eq!(r.pages, d.pages);
    assert_eq!(r.assets.len(), 1);
    assert_eq!(export::build(&r, &all(&r), &Default::default()).unwrap().len(), export::build(&d, &all(&d), &Default::default()).unwrap().len());
}

#[test]
fn image_formats() {
    let img = photo(64, 48);
    for f in Format::ALL {
        let b = images::encode(&img, f, 90).unwrap_or_else(|e| panic!("{f:?}: {e}"));
        if f == Format::Pdf {
            assert_eq!(reopen(b).pages.len(), 1);
            continue;
        }
        let back = images::decode(&b, f.ext()).unwrap_or_else(|e| panic!("{f:?}: {e}"));
        assert_eq!(back.dimensions(), (64, 48), "{f:?}");
        let (a, b) = (img.to_rgb8().get_pixel(50, 10).0, back.to_rgb8().get_pixel(50, 10).0);
        assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 24), "{f:?}: {a:?} {b:?}");
    }
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20"><rect width="10" height="20" fill="red"/></svg>"#;
    let i = images::decode(svg, "svg").unwrap();
    assert_eq!(i.height(), i.width() * 2);
}

#[test]
fn tweaks() {
    let img = photo(100, 50);
    let t = Tweaks { turns: 1, crop: Some([0.0, 0.0, 0.5, 0.5]), resize: Resize::Percent(200), gray: true, ..Default::default() };
    let o = t.apply(&img, None);
    assert_eq!(o.dimensions(), (50, 100));
    assert_eq!(o.dimensions(), t.final_size((100, 50)));
    let p = o.to_rgb8().get_pixel(5, 5).0;
    assert!(p[0] == p[1] && p[1] == p[2]);
    let white = image::DynamicImage::from(image::RgbImage::from_pixel(4, 4, image::Rgb([255; 3])));
    assert_eq!(Tweaks { no_white: true, ..Default::default() }.apply(&white, None).to_rgba8().get_pixel(0, 0).0[3], 0);
}

#[test]
fn compress_shrinks_photos() {
    let mut d = Doc::new("c");
    let noisy: image::DynamicImage = image::RgbImage::from_fn(1500, 1000, |x, y| image::Rgb([(x * y % 251) as u8, (x ^ y) as u8, (x * 7 + y * 3) as u8])).into();
    let a = d.add_asset(import::from_image("f".into(), &noisy, 95).unwrap());
    let p = d.image_page(a);
    d.pages.push(p);
    let big = export::build(&d, &[0], &Default::default()).unwrap().len();
    let small = export::build(&d, &[0], &export::Options { compress: Some((800, 55)), ..Default::default() }).unwrap().len();
    assert!(small * 3 < big, "{small} {big}");
}

#[test]
fn office_and_text_formats() {
    let html = "<html><head><style>x{}</style></head><body><h1>T&iacute;tulo</h1><p>Hola <b>mundo</b> lindo</p><table><tr><th>A</th></tr><tr><td>celda</td></tr></table></body></html>";
    for (src, ext, want) in [
        (html, "html", vec!["Título", "Hola mundo lindo", "celda"]),
        ("a;b\n\"x;y\";3\n", "csv", vec!["x;y"]),
        ("{\\rtf1{\\fonttbl{\\f0 Arial;}}Hola {\\b negrita} \\'e1\\par chau}", "rtf", vec!["Hola negrita á", "chau"]),
        ("uno\ndos", "txt", vec!["uno", "dos"]),
        ("fn main() {}", "rs", vec!["fn main() {}"]),
    ] {
        let t = render::text(&reopen(flow::to_pdf(src.as_bytes(), ext).unwrap()), 0).unwrap();
        for w in want {
            assert!(t.contains(w), "{ext}: falta {w:?} en {t:?}");
        }
    }
}

#[test]
fn digital_signature_covers_file() {
    let p12 = sign::create_p12("José, el \"Firmante\"", "jose@example.com", "secreta").unwrap();
    assert!(sign::open_p12(&p12, "otra").is_err());
    let id = sign::open_p12(&p12, "secreta").unwrap();
    assert!(id.name.contains("Firmante"), "{}", id.name);
    let d = sample();
    let b = sign::sign(export::assemble(&d, &all(&d), &Default::default()).unwrap(), &id, "Conforme").unwrap();
    assert!(render::text(&reopen(b.clone()), 0).unwrap().contains("Contrato"));
    if let Some(dir) = std::env::var_os("PDFCITO_OUT") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::write(dir.join("firmado.pdf"), b).unwrap();
        std::fs::write(dir.join("id.p12"), p12).unwrap();
        let opt = export::Options { password: Some("abc".into()), ..Default::default() };
        std::fs::write(dir.join("clave.pdf"), export::build(&d, &all(&d), &opt).unwrap()).unwrap();
        let mut e = sample();
        let pc = objects(&e, 0);
        e.pages[0].edit_mut(find(&pc, "Contrato")).d = (30.0, 10.0);
        e.pages[0].edit_mut(find(&pc, "Ana")).color = Some([220, 40, 40]);
        std::fs::write(dir.join("editado.pdf"), export::build(&e, &all(&e), &Default::default()).unwrap()).unwrap();
    }
}

/// Dos ventanas abiertas a la vez no se pisan los ajustes.
#[test]
fn two_windows_share_settings() {
    use pdfcito::core::store::{Recent, Settings, Signature};
    let rec = |id: &str, when| Recent { id: id.into(), name: id.into(), pages: 1, when, path: None };
    let sig = |t: &str| Signature::Typed { text: t.into(), font: "Caveat".into(), color: [0, 0, 0] };
    let start = Settings { recents: vec![rec("viejo", 10), rec("otro", 5)], signatures: vec![sig("Ana"), sig("Beto")], ..Settings::default() };
    let mut mine = Settings { panel: 333.0, signatures: vec![sig("Ana")], ..start.clone() };
    mine.touch(rec("mío", 20));
    let disk = Settings { dark: true, recents: vec![rec("viejo", 40), rec("suyo", 30)], signatures: vec![sig("Caro"), sig("Ana"), sig("Beto")], ..start.clone() };
    let all = mine.join(&start, disk);
    // Queda lo que sumó cada una, lo editado más tarde primero, y se va lo que borró cualquiera.
    assert_eq!(all.recents, [rec("viejo", 40), rec("suyo", 30), rec("mío", 20)]);
    assert_eq!(all.signatures, [sig("Ana"), sig("Caro")]);
    assert_eq!((mine.recents.len(), mine.signatures.len()), (3, 2));
    // Cada preferencia vale según quién la cambió, sin tocarle el tema a la ventana que está abierta.
    assert!(all.dark && all.panel == 333.0 && !mine.dark);
}
