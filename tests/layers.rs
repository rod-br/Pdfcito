//! Capas: las propias, las que trae el PDF y lo que sale al exportar.
mod common;
use common::*;
use image::RgbaImage;
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use pdfcito::core::content::ObjKind;
use pdfcito::core::export::{Options, build};
use pdfcito::core::images::Tweaks;
use pdfcito::core::model::*;
use pdfcito::core::{import, render, store};

/// Hoja de 400 × 400 con capas propias, una foto recortada, un degradado y un formulario.
fn layered() -> Doc {
    let mut d = Document::with_version("1.7");
    let ocg = |d: &mut Document, n: &str| d.add_object(dictionary! { "Type" => "OCG", "Name" => lopdf::text_string(n) });
    let (back, notes, form) = (ocg(&mut d, "Fondo"), ocg(&mut d, "Notas"), ocg(&mut d, "Sello ñ"));
    let photo = d.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 1, "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB" },
        vec![0, 0, 255, 0, 0, 255],
    ));
    let f = dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => vec![1.into(), 0.into(), 1.into()], "C1" => vec![1.into(), 0.into(), 1.into()], "N" => 1 };
    let sh = dictionary! { "ShadingType" => 2, "ColorSpace" => "DeviceRGB", "Coords" => vec![250.into(), 0.into(), 350.into(), 0.into()], "Function" => f, "Extend" => vec![true.into(), true.into()] };
    let stamp = d.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 400.into(), 400.into()], "OC" => form },
        b"0 1 1 rg 300 20 40 40 re f".to_vec(),
    ));
    let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    let body = b"q 5 5 390 390 re W n\n/OC /MC0 BDC q 0 1 0 rg 20 300 80 60 re f Q EMC\n/OC /MC1 BDC q 1 0 0 rg 150 300 80 60 re f Q\nBT /F1 10 Tf 150 290 Td (Secreto) Tj ET EMC\nq 50 100 40 40 re W n q 100 0 0 100 20 70 cm /Im0 Do Q Q\nq 250 100 100 100 re W n /Sh0 sh Q\nBT /F1 18 Tf 50 220 Td (Hola capas) Tj ET\n/Fm0 Do Q".to_vec();
    let body = d.add_object(Stream::new(Dictionary::new(), body));
    let tree = d.new_object_id();
    let page = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => tree, "MediaBox" => vec![0.into(), 0.into(), 400.into(), 400.into()], "Contents" => body,
        "Resources" => dictionary! {
            "Font" => dictionary! { "F1" => font }, "XObject" => dictionary! { "Im0" => photo, "Fm0" => stamp }, "Shading" => dictionary! { "Sh0" => sh },
            "Properties" => dictionary! { "MC0" => back, "MC1" => notes }
        }
    });
    d.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into());
    let root = d.add_object(dictionary! {
        "Type" => "Catalog", "Pages" => tree,
        "OCProperties" => dictionary! {
            "OCGs" => vec![back.into(), notes.into(), form.into()],
            "D" => dictionary! { "OFF" => vec![notes.into()], "Order" => vec![back.into(), Object::Array(vec![notes.into()]), Object::Array(vec![Object::string_literal("Carpeta"), form.into()])] }
        }
    });
    d.trailer.set("Root", root);
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    reopen(out)
}
fn px(i: &RgbaImage, x: f32, y: f32) -> [u8; 3] {
    let p = i.get_pixel(x as u32, y as u32).0;
    [p[0], p[1], p[2]]
}
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 14)
}
fn rect(id: u64, r: [f32; 4], c: Rgb) -> Element {
    el(id, r, Kind::Shape { shape: ShapeKind::Rect, stroke: None, width: 0.0, fill: Some(c), flip: false })
}
fn view(d: &Doc) -> RgbaImage {
    render::full(d, 0, 1.0).unwrap()
}
/// Cómo la ve otro programa, con las capas adentro del archivo.
fn with_layers(d: &Doc) -> Doc {
    reopen(build(d, &all(d), &Options { layers: true, ..Default::default() }).unwrap())
}
fn raw(d: &Doc, layers: bool) -> String {
    let pdf = build(d, &all(d), &Options { layers, ..Default::default() }).unwrap();
    let pdf = Document::load_mem(&pdf).unwrap();
    pdf.page_iter().map(|p| String::from_utf8_lossy(&pdf.get_page_content(p)).into_owned()).collect()
}
const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255; 3];

#[test]
fn reads_native_layers() {
    let d = layered();
    let l: Vec<_> = d.native.iter().map(|n| (n.name.as_str(), n.on, n.depth, n.id.0 != 0)).collect();
    assert_eq!(l, [("Fondo", true, 0, true), ("Notas", false, 1, true), ("Carpeta", true, 0, false), ("Sello ñ", true, 1, true)]);
    let pc = objects(&d, 0);
    let owner = |k: usize| d.native.iter().find(|n| Some(n.id) == pc.objects[k].layer).map(|n| n.name.as_str());
    assert_eq!(owner(0), Some("Fondo"));
    assert_eq!(owner(find(&pc, "Secreto")), Some("Notas"));
    assert_eq!(owner(find(&pc, "Hola")), None);
    let form = pc.objects.iter().position(|o| o.rect == [300.0, 340.0, 40.0, 40.0]).unwrap();
    assert_eq!(owner(form), Some("Sello ñ"));
    let photo = pc.objects.iter().find(|o| o.kind == ObjKind::Image).unwrap();
    assert_eq!(photo.rect, [50.0, 260.0, 40.0, 40.0], "la foto se mide como se ve, recortada");
    assert!(pc.objects.iter().any(|o| o.kind == ObjKind::Shading && o.rect == [250.0, 200.0, 100.0, 100.0]));
}

#[test]
fn native_layers_toggle_and_survive_export() {
    let mut d = layered();
    let i = view(&d);
    assert!(near(px(&i, 60.0, 70.0), GREEN) && near(px(&i, 190.0, 70.0), WHITE));
    for n in &mut d.native {
        n.on = n.name != "Fondo";
    }
    assert!(d.native_changed(d.native[0].src));
    // La pantalla, la exportación aplanada y la exportación con capas tienen que coincidir.
    let base = render::base(&d, &d.pages[0], 1.0).unwrap();
    assert_eq!(base.get_pixel(60, 70).0[3], 0, "sin papel, lo apagado queda transparente");
    assert!(near(px(&base, 190.0, 70.0), RED));
    let i = view(&d);
    assert!(near(px(&i, 60.0, 70.0), WHITE) && near(px(&i, 190.0, 70.0), RED));
    let out = with_layers(&d);
    let l: Vec<_> = out.native.iter().map(|n| (n.name.as_str(), n.on, n.depth)).collect();
    assert_eq!(l, [("Fondo", false, 0), ("Notas", true, 1), ("Carpeta", true, 0), ("Sello ñ", true, 1)]);
    let i = view(&out);
    assert!(near(px(&i, 60.0, 70.0), WHITE) && near(px(&i, 190.0, 70.0), RED));
}

#[test]
fn hidden_native_content_is_stripped() {
    let d = layered();
    assert!(!raw(&d, false).contains("1 0 0 rg 150") && !render::text(&d, 0).unwrap().contains("Secreto"));
    let flat = reopen(build(&d, &[0], &Default::default()).unwrap());
    assert!(flat.native.is_empty());
    assert!(render::text(&flat, 0).unwrap().contains("Hola capas"));
    let o = objects(&flat, 0);
    assert!(!o.objects.iter().any(|o| o.color == RED), "lo oculto no viaja en el archivo");
    // Con capas viaja, apagado.
    let mut kept = with_layers(&d);
    assert!(!render::text(&kept, 0).unwrap().contains("Secreto"));
    kept.native.iter_mut().for_each(|n| n.on = true);
    assert!(render::text(&kept, 0).unwrap().contains("Secreto"));
}

#[test]
fn moving_an_object_takes_its_clip_along() {
    let mut d = layered();
    let pc = objects(&d, 0);
    let photo = pc.objects.iter().position(|o| o.kind == ObjKind::Image).unwrap();
    let grad = pc.objects.iter().position(|o| o.kind == ObjKind::Shading).unwrap();
    d.pages[0].edit_mut(photo).d = (100.0, 60.0);
    let g = d.pages[0].edit_mut(grad);
    (g.d, g.s) = ((-100.0, 0.0), (0.5, 0.5));
    let i = view(&d);
    assert!(near(px(&i, 70.0, 280.0), WHITE), "ya no está donde estaba");
    assert!(near(px(&i, 170.0, 340.0), BLUE), "se ve en su lugar nuevo");
    assert!(near(px(&i, 195.0, 340.0), WHITE), "sigue recortada");
    assert!(near(px(&i, 175.0, 225.0), [255, 0, 255]) && near(px(&i, 275.0, 225.0), WHITE), "el degradado también");
    // Lo que venía después queda igual: texto, capa apagada y formulario.
    let t = render::text(&d, 0).unwrap();
    assert!(t.contains("Hola capas") && !t.contains("Secreto"), "{t}");
    assert!(near(px(&i, 320.0, 360.0), [0, 255, 255]) && near(px(&i, 190.0, 70.0), WHITE));
}

#[test]
fn text_moves_out_of_a_tight_clip() {
    let mut d = layered();
    let hello = find(&objects(&d, 0), "Hola");
    let before = objects(&d, 0).objects[hello].rect;
    let e = d.pages[0].edit_mut(hello);
    e.d = (400.0 - before[0] - before[2] + 3.0, 0.0);
    e.angle = 90.0;
    let out = reopen(build(&d, &[0], &Default::default()).unwrap());
    let pc = objects(&out, 0);
    let o = &pc.objects[find(&pc, "Hola")];
    assert!(o.rect[3] > o.rect[2] * 3.0, "quedó girado: {:?}", o.rect);
    let c = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let (a, b) = (c(o.rect), c([before[0] + d.pages[0].edits[0].d.0, before[1], before[2], before[3]]));
    assert!((a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 1.0, "{a:?} {b:?}");
}

/// La caja de una curva es lo que se ve, no hasta donde llegan sus manijas.
#[test]
fn curves_have_tight_boxes() {
    let k = 55.2285;
    let round = format!("200 100 m 200 {a} {b} 200 100 200 c {c} 200 0 {a} 0 100 c 0 {d} {c} 0 100 0 c {b} 0 200 {d} 200 100 c f", a = 100.0 + k, b = 100.0 + k, c = 100.0 - k, d = 100.0 - k);
    // Las otras dos formas de escribir una curva, y todo girado 45 grados.
    let others = "1 0 0 1 300 300 cm 0 0 m 0 100 100 100 v f 0 0 m 100 0 100 100 y f";
    let mut d = Document::with_version("1.7");
    let body = d.add_object(Stream::new(Dictionary::new(), format!("q {round} Q q 0.7071 0.7071 -0.7071 0.7071 200 250 cm {round} Q q {others} Q").into_bytes()));
    let pages = d.new_object_id();
    let page = d.add_object(dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => body, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()] });
    d.set_object(pages, dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 });
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    d.trailer.set("Root", root);
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    let pc = objects(&reopen(out), 0);
    let size: Vec<_> = pc.objects.iter().map(|o| (o.rect[2].round(), o.rect[3].round())).collect();
    assert_eq!(size, [(200.0, 200.0), (200.0, 200.0), (100.0, 100.0), (100.0, 100.0)], "un círculo mide lo mismo girado");
}

/// Chrome y otros parten una misma letra en varias fuentes: la palabra se ofrece entera y se reescribe usando todas.
#[test]
fn split_fonts_make_one_word() {
    let mut d = Document::with_version("1.7");
    // Cada mitad dibuja lo suyo con los mismos códigos, y dice su nombre donde le toca.
    let mut font = |half: &str, name: &str, kind: &str| {
        let names: Vec<Object> = std::iter::once(65.into()).chain(half.split(' ').map(|n| Object::Name(n.into()))).collect();
        let mut f = dictionary! {
            "Type" => "Font", "Subtype" => kind, "FirstChar" => 65, "LastChar" => 68, "Widths" => vec![600.into(); 4],
            "Encoding" => dictionary! { "Type" => "Encoding", "Differences" => names }
        };
        if kind == "Type3" { f.set("FontDescriptor", dictionary! { "Type" => "FontDescriptor", "FontName" => name }) } else { f.set("BaseFont", name) }
        d.add_object(f)
    };
    let (one, two) = (font("C u e r", "AAAAAA+Helvetica", "Type1"), font("a d n o", "BBBBBB+Helvetica", "Type3"));
    let body = "BT /F1 20 Tf 50 300 Td (AB) Tj /F2 20 Tf 24 0 Td (AB) Tj /F1 20 Tf 24 0 Td (CD) Tj /F2 20 Tf 24 0 Td (CD) Tj ET";
    let body = d.add_object(Stream::new(Dictionary::new(), body.into()));
    let tree = d.new_object_id();
    let page = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => tree, "MediaBox" => vec![0.into(), 0.into(), 400.into(), 400.into()], "Contents" => body,
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => one, "F2" => two } }
    });
    d.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into());
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    d.trailer.set("Root", root);
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    let mut doc = reopen(out);
    let words = |d: &Doc| -> Vec<(String, f32)> {
        objects(d, 0).objects.iter().filter_map(|o| if let ObjKind::Text { text, .. } = &o.kind { Some((text.clone(), o.rect[2].round())) } else { None }).collect()
    };
    assert_eq!(words(&doc), [("Cuaderno".to_string(), 96.0)]);
    assert!(!objects(&doc, 0).can_encode(0, "Cuadros"), "la ese no está en ninguna");
    doc.pages[0].edits.push(ObjEdit { text: Some("Cuerda rueda".into()), ..ObjEdit::new(0) });
    let out = reopen(build(&doc, &all(&doc), &Options::default()).unwrap());
    // Once letras de 12 puntos y un espacio de 5,4.
    assert_eq!(words(&out), [("Cuerda rueda".to_string(), 137.0)]);
}

/// Cambiar un texto respeta su columna: los precios siguen alineados a la derecha y el título, centrado.
#[test]
fn rewriting_keeps_the_alignment() {
    let mut d = Document::with_version("1.7");
    let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier", "Encoding" => "WinAnsiEncoding" });
    // Courier: cada letra mide 6 puntos en cuerpo 10. La hoja mide 400.
    let line = |x: i32, y: i32, t: &str| format!("BT /F1 10 Tf {x} {y} Td ({t}) Tj ET ");
    let body = [
        line(200 - 15, 380, "Carta"), line(200 - 21, 360, "de hoy."),
        line(40, 300, "Rabas"), line(300 - 24, 300, "9800"), line(40, 280, "Pan"), line(300 - 18, 280, "120"), line(40, 260, "Surubi"), line(300 - 30, 260, "12500"),
        line(40, 200, "uno dos tres"), line(40, 190, "cuatro cinco"), line(40, 180, "seis siete.."),
    ];
    let body = d.add_object(Stream::new(Dictionary::new(), body.concat().into_bytes()));
    let tree = d.new_object_id();
    let page = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => tree, "MediaBox" => vec![0.into(), 0.into(), 400.into(), 400.into()], "Contents" => body,
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } }
    });
    d.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into());
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    d.trailer.set("Root", root);
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    let pc = objects(&reopen(out), 0);
    for (t, side) in [("Carta", 0.5), ("Rabas", 0.0), ("9800", 1.0), ("120", 1.0), ("12500", 1.0), ("cuatro cinco", 0.0)] {
        let i = find(&pc, t);
        let r = pc.objects[i].rect;
        assert_eq!(pc.side(i), side, "{t}");
        for turn in [0.0, 90.0] {
            let e = pc.reworded(&ObjEdit { angle: turn, ..ObjEdit::new(i) }, "10500 largo");
            let n = e.apply(pc.natural(&e));
            assert!((n[2] - 66.0).abs() < 0.1);
            // El punto de apoyo, antes y después, medido desde el centro de cada caja.
            let hold = |r: [f32; 4]| { let k = (side - 0.5) * r[2]; let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0); if turn == 0.0 { (x + k, y) } else { (x, y + k) } };
            let (a, b) = (hold(r), hold(n));
            assert!((a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1, "{t} girado {turn}: {a:?} {b:?}");
        }
    }
}

/// Un texto cambiado por otro más largo ocupa más lugar y se ve entero, aunque el original estuviera en un recorte justo.
#[test]
fn longer_text_grows_out_of_its_clip() {
    let mut d = Document::with_version("1.7");
    let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    let body = d.add_object(Stream::new(Dictionary::new(), b"q 48 214 60 22 re W n BT /F1 18 Tf 50 220 Td (Corto) Tj ET Q".to_vec()));
    let tree = d.new_object_id();
    let page = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => tree, "MediaBox" => vec![0.into(), 0.into(), 400.into(), 400.into()], "Contents" => body,
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } }
    });
    d.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into());
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    d.trailer.set("Root", root);
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    let mut d = reopen(out);
    let pc = objects(&d, 0);
    let was = pc.objects[0].rect;
    let e = ObjEdit { text: Some("Bastante más largo".into()), ..ObjEdit::new(0) };
    let r = pc.natural(&e);
    assert!(r[2] > was[2] * 2.5 && (r[0] - was[0]).abs() < 0.5 && (r[3] - was[3]).abs() < 0.5, "{was:?} {r:?}");
    // Tinta más a la derecha que el recorte original.
    let ink = |i: &RgbaImage| i.enumerate_pixels().filter(|(x, _, p)| *x as f32 > was[0] + was[2] + 20.0 && p.0[0] < 128).count();
    assert_eq!(ink(&view(&d)), 0);
    d.pages[0].edits = vec![e.clone()];
    let put = ink(&view(&d));
    assert!(put > 120, "en su lugar: {put}");
    // Suelto, como capa, tampoco se corta.
    let PageKind::Pdf { src, index } = d.pages[0].kind else { panic!() };
    d.pages[0].edits = vec![ObjEdit { delete: true, ..ObjEdit::new(0) }];
    d.pages[0].elements = vec![el(9, r, Kind::Object { src, index, edit: Box::new(e) })];
    let loose = ink(&view(&d));
    assert!(loose.abs_diff(put) < put / 5, "suelto: {loose}, en su lugar: {put}");
    let img = render::layer(&d, &d.pages[0].elements[0], 2.0, 0.0).unwrap();
    let edge = (0..img.height()).filter(|y| img.get_pixel(img.width() - 1, *y).0[3] > 0).count();
    assert!(edge < img.height() as usize / 2, "la muestra de la capa llega hasta el final del texto");
}

#[test]
fn object_opacity_and_blend() {
    let mut d = layered();
    let pc = objects(&d, 0);
    let green = pc.objects.iter().position(|o| o.color == GREEN).unwrap();
    d.pages[0].edit_mut(green).opacity = 0.5;
    assert!(near(px(&view(&d), 60.0, 70.0), [128, 255, 128]));
    d.pages[0].bg = Some([255, 255, 0]);
    let e = d.pages[0].edit_mut(green);
    (e.opacity, e.blend) = (1.0, Blend::Difference);
    assert!(near(px(&view(&d), 60.0, 70.0), RED), "|amarillo − verde| = rojo");
    // Esconder no es borrar: queda en la lista pero no en el archivo.
    let e = d.pages[0].edit_mut(green);
    (e.blend, e.hidden) = (Blend::Normal, true);
    assert!(near(px(&view(&d), 60.0, 70.0), [255, 255, 0]));
}

#[test]
fn lifted_object_looks_the_same() {
    let d = layered();
    let pc = objects(&d, 0);
    let before = view(&d);
    for (k, o) in pc.objects.iter().enumerate().filter(|(_, o)| o.layer != Some(d.native[1].id)) {
        let mut l = d.clone();
        let PageKind::Pdf { src, index } = l.pages[0].kind else { panic!() };
        l.pages[0].edit_mut(k).delete = true;
        l.pages[0].elements.push(el(9, o.rect, Kind::Object { src, index, edit: Box::new(ObjEdit::new(k)) }));
        let after = view(&l);
        let worst = before.pixels().zip(after.pixels()).filter(|(a, b)| a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 24)).count();
        assert!(worst < 30, "objeto {k} {:?}: {worst} puntos distintos", o.kind);
        // Y se puede guardar y volver a abrir.
        let r = store::unpack(&store::pack(&l).unwrap()).unwrap();
        assert_eq!((r.pages[0].elements.len(), r.native.len()), (1, 4));
    }
}

#[test]
fn stack_order_and_hidden() {
    let mut d = layered();
    let mut under = rect(1, [0.0, 0.0, 400.0, 400.0], [255, 230, 0]);
    under.under = true;
    let mut ghost = rect(2, [0.0, 0.0, 400.0, 400.0], [0; 3]);
    ghost.hidden = true;
    d.pages[0].elements = vec![under, ghost, rect(3, [40.0, 60.0, 20.0, 20.0], BLUE)];
    let i = view(&d);
    assert!(near(px(&i, 380.0, 20.0), [255, 230, 0]) && near(px(&i, 90.0, 90.0), GREEN) && near(px(&i, 50.0, 70.0), BLUE));
    let out = with_layers(&d);
    let l: Vec<_> = out.native.iter().filter(|n| n.id.0 != 0).map(|n| (n.name.as_str(), n.on)).collect();
    for want in [("Contenido original", true), ("Forma", true), ("Forma", false), ("Notas", false)] {
        assert!(l.contains(&want), "falta {want:?} en {l:?}");
    }
    let j = view(&out);
    assert!(near(px(&j, 380.0, 20.0), [255, 230, 0]) && near(px(&j, 90.0, 90.0), GREEN) && near(px(&j, 50.0, 70.0), BLUE));
    d.pages[0].base.hidden = true;
    let i = view(&d);
    assert!(near(px(&i, 90.0, 90.0), [255, 230, 0]) && !raw(&d, false).contains("Sh0"));
    d.pages[0].base = Base { opacity: 0.5, ..Default::default() };
    assert!(near(px(&view(&d), 90.0, 90.0), [128, 242, 0]));
}

#[test]
fn groups_and_tidy() {
    let mut p = Doc::new("x").blank(100.0, 100.0);
    let g = |id, group, under| Element { group, under, ..rect(id, [0.0; 4], RED) };
    p.groups = vec![Group { id: 7, name: "A".into(), open: true, hidden: true, locked: false }, Group { id: 8, name: "vacío".into(), open: true, hidden: false, locked: false }];
    p.elements = vec![g(1, 7, false), g(2, 0, false), g(3, 7, false), g(4, 0, true), g(5, 99, false), Element { under: true, ..el(6, [0.0; 4], Kind::Redact) }];
    p.tidy();
    let order: Vec<_> = p.elements.iter().map(|e| (e.id, e.group, e.under)).collect();
    assert_eq!(order, [(4, 0, true), (1, 7, false), (3, 7, false), (2, 0, false), (5, 0, false), (6, 0, false)]);
    assert_eq!((p.groups.len(), p.below()), (1, 1));
    assert!(!p.shown(&p.elements[1]) && p.shown(&p.elements[3]));
}

fn stack(d: &Doc) -> String {
    let p = &d.pages[0];
    let mut v: Vec<String> = p.elements.iter().map(|e| if e.group == 0 { e.id.to_string() } else { format!("{}g{}", e.id, e.group) }).collect();
    v.insert(p.below(), "·".into());
    v.join(" ")
}

#[test]
fn restacking() {
    let mut d = layered();
    d.pages[0].elements = (1..=5).map(|i| rect(i, [0.0, 0.0, 9.0, 9.0], RED)).collect();
    d.pages[0].elements[0].under = true;
    assert_eq!(stack(&d), "1 · 2 3 4 5");
    let mut go = |f: &dyn Fn(&mut Page)| { f(&mut d.pages[0]); stack(&d) };
    // El contenido original es un lugar más de la pila.
    assert_eq!(go(&|p| p.step(&[1], true)), "· 1 2 3 4 5");
    assert_eq!(go(&|p| p.step(&[1], false)), "1 · 2 3 4 5");
    assert_eq!(go(&|p| p.step(&[1], false)), "1 · 2 3 4 5");
    assert_eq!(go(&|p| p.step(&[5], true)), "1 · 2 3 4 5");
    // Al fondo: primero sobre el original, después por debajo.
    assert_eq!(go(&|p| p.send(&[5], false)), "1 · 5 2 3 4");
    assert_eq!(go(&|p| p.send(&[5], false)), "5 1 · 2 3 4");
    assert_eq!(go(&|p| p.send(&[5, 2], true)), "1 · 3 4 5 2");
    assert_eq!(go(&|p| p.gather(&[3, 5], 9, "G".into())), "1 · 4 3g9 5g9 2");
    // Una capa ajena salta la carpeta; una de adentro se mueve en ella y sale por la punta.
    assert_eq!(go(&|p| p.step(&[4], true)), "1 · 3g9 5g9 4 2");
    assert_eq!(go(&|p| p.step(&[4], false)), "1 · 4 3g9 5g9 2");
    assert_eq!(go(&|p| p.step(&[3], true)), "1 · 4 5g9 3g9 2");
    assert_eq!(go(&|p| p.step(&[3, 5], true)), "1 · 4 2 5g9 3g9");
    assert_eq!(go(&|p| p.step(&[3], true)), "1 · 4 2 5g9 3");
    assert_eq!(go(&|p| p.restack(&[3], 5, Some(9))), "1 · 4 2 5g9 3g9");
    assert_eq!(go(&|p| p.send(&[3], false)), "1 · 4 2 3g9 5g9");
    // La carpeta entera puede ir debajo del contenido; la censura, no.
    assert_eq!(go(&|p| p.restack(&[3, 5], 0, None)), "3g9 5g9 1 · 4 2");
    d.pages[0].elements.push(el(7, [0.0; 4], Kind::Redact));
    let mut go = |f: &dyn Fn(&mut Page)| { f(&mut d.pages[0]); stack(&d) };
    assert_eq!(go(&|p| p.restack(&[7], 0, None)), "3g9 5g9 1 · 7 4 2");
}

#[test]
fn merged_layers_keep_their_alpha() {
    let mut d = layered();
    let els = [Element { opacity: 0.5, ..rect(1, [10.0, 10.0, 20.0, 20.0], RED) }, rect(2, [40.0, 10.0, 10.0, 20.0], BLUE)];
    let i = pdfcito::core::render::merged(&d, &els, [10.0, 10.0, 40.0, 20.0], 2.0).unwrap();
    assert_eq!((i.width(), i.height()), (80, 40));
    let (a, b, c) = (i.get_pixel(20, 20).0, i.get_pixel(50, 20).0, i.get_pixel(70, 20).0);
    assert!(a[0] > 250 && a[1] < 5 && a[3].abs_diff(128) < 3, "{a:?}");
    assert!(b[3] == 0 && c == [0, 0, 255, 255], "{b:?} {c:?}");
    // Como imagen queda igual que las capas sueltas.
    d.pages[0].elements = els.to_vec();
    let loose = view(&d);
    let id = d.add_asset(pdfcito::core::import::from_image("x".into(), &i.into(), 92).unwrap());
    d.pages[0].elements = vec![el(3, [10.0, 10.0, 40.0, 20.0], Kind::Image { asset: id })];
    let one = view(&d);
    assert!(near(px(&loose, 20.0, 20.0), px(&one, 20.0, 20.0)) && near(px(&loose, 45.0, 20.0), px(&one, 45.0, 20.0)));
}

#[test]
fn blend_modes_and_adjustments() {
    let mut d = Doc::new("b");
    let mut p = d.blank(200.0, 200.0);
    let blend = |e: Element, m| Element { blend: Some(m), ..e };
    p.elements = vec![
        rect(1, [0.0, 0.0, 200.0, 100.0], [200, 100, 50]),
        blend(rect(2, [0.0, 0.0, 50.0, 200.0], [128, 128, 128]), Blend::Multiply),
        blend(rect(3, [50.0, 0.0, 50.0, 200.0], [128, 128, 128]), Blend::Screen),
        el(4, [100.0, 0.0, 50.0, 200.0], Kind::Highlight { color: [255, 255, 0] }),
    ];
    d.pages.push(p);
    let i = view(&d);
    assert!(near(px(&i, 25.0, 50.0), [100, 50, 25]) && near(px(&i, 25.0, 150.0), [128; 3]));
    assert!(near(px(&i, 75.0, 50.0), [228, 178, 153]) && near(px(&i, 75.0, 150.0), WHITE), "aclarar sobre el papel no lo oscurece");
    assert!(near(px(&i, 125.0, 50.0), [200, 100, 0]) && near(px(&i, 125.0, 150.0), [255, 255, 0]));
    d.pages[0].elements.push(blend(el(5, [0.0; 4], Kind::Adjust { color: [128; 3] }), Blend::Saturation));
    let g = px(&view(&d), 175.0, 50.0);
    assert!(g[0].abs_diff(g[1]) < 3 && g[1].abs_diff(g[2]) < 3, "{g:?}");
    d.pages[0].elements[4] = blend(el(5, [0.0; 4], Kind::Adjust { color: WHITE }), Blend::Difference);
    assert!(near(px(&view(&d), 175.0, 50.0), [55, 155, 205]) && near(px(&view(&d), 175.0, 150.0), [0; 3]));
}

#[test]
fn group_opacity_hides_overlaps() {
    let mut d = Doc::new("o");
    let mut p = d.blank(200.0, 200.0);
    let strokes = vec![vec![[0.0, 0.5, 1.0], [0.5, 0.5, 1.0], [1.0, 0.5, 1.0]]].into();
    p.elements.push(Element { opacity: 0.5, ..el(1, [20.0, 20.0, 160.0, 40.0], Kind::Ink { strokes, color: [0; 3], width: 20.0 }) });
    d.pages.push(p);
    let i = view(&d);
    assert!(near(px(&i, 100.0, 40.0), px(&i, 60.0, 40.0)) && near(px(&i, 60.0, 40.0), [128; 3]), "la unión de dos tramos no se nota");
}

#[test]
fn image_effects() {
    let mut d = Doc::new("i");
    let a = d.add_asset(import::from_image("f".into(), &image::RgbImage::from_pixel(80, 80, image::Rgb([200, 60, 40])).into(), 95).unwrap());
    let mut p = d.blank(200.0, 200.0);
    let shadow = Some(Shadow { dx: 0.0, dy: 30.0, blur: 4.0, color: [0; 3], alpha: 1.0 });
    p.elements.push(Element { round: 40.0, border: Some(([0, 0, 255], 4.0)), shadow, ..el(1, [60.0, 40.0, 80.0, 80.0], Kind::Image { asset: a }) });
    p.elements.push(Element { adjust: Some(Tweaks { gray: true, ..Default::default() }), ..el(2, [0.0, 150.0, 40.0, 40.0], Kind::Image { asset: a }) });
    d.pages.push(p);
    let i = view(&d);
    assert!(near(px(&i, 100.0, 80.0), [200, 60, 40]) && near(px(&i, 63.0, 43.0), WHITE) && near(px(&i, 100.0, 40.0), BLUE));
    assert!(near(px(&i, 100.0, 135.0), [0; 3]) && near(px(&i, 100.0, 175.0), WHITE), "{:?}", px(&i, 100.0, 135.0));
    let g = px(&i, 20.0, 170.0);
    assert!(g[0].abs_diff(g[2]) < 4, "{g:?}");
}

#[test]
fn redaction_cannot_be_hidden() {
    let mut d = layered();
    let r = objects(&d, 0).objects[find(&objects(&d, 0), "Hola")].rect;
    d.pages[0].elements.push(Element { hidden: true, opacity: 0.1, blend: Some(Blend::Screen), ..el(5, r, Kind::Redact) });
    let bytes = build(&d, &[0], &Options { layers: true, ..Default::default() }).unwrap();
    let out = reopen(bytes);
    assert_eq!(render::text(&out, 0).unwrap().trim(), "");
    assert!(near(px(&view(&out), r[0] + 5.0, r[1] + r[3] / 2.0), [0; 3]));
}

#[test]
fn old_projects_still_open() {
    let mut d = sample();
    d.pages[0].elements.push(rect(3, [0.0, 0.0, 10.0, 10.0], RED));
    d.pages[0].edit_mut(1).d = (4.0, 0.0);
    let mut v = serde_json::to_value(&d).unwrap();
    v.as_object_mut().unwrap().remove("native");
    let p = &mut v["pages"][0];
    for k in ["base", "groups"] { p.as_object_mut().unwrap().remove(k); }
    for k in ["name", "hidden", "locked", "blend", "under", "group", "shadow", "round", "border", "adjust"] { p["elements"][0].as_object_mut().unwrap().remove(k); }
    for k in ["angle", "opacity", "blend", "hidden", "locked", "name"] { p["edits"][0].as_object_mut().unwrap().remove(k); }
    let o: Doc = serde_json::from_value(v).unwrap();
    assert_eq!(o.pages, d.pages);
}

#[test]
fn old_projects_recover_native_layers() {
    use std::io::{Read, Write};
    let d = layered();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(store::pack(&d).unwrap())).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let (name, mut b) = (f.name().unwrap().into_owned(), vec![]);
        f.read_to_end(&mut b).unwrap();
        if name == "proyecto.json" {
            let mut v: serde_json::Value = serde_json::from_slice(&b).unwrap();
            v.as_object_mut().unwrap().remove("native");
            b = serde_json::to_vec(&v).unwrap();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        out.write_all(&b).unwrap();
    }
    let r = store::unpack(&out.finish().unwrap().into_inner()).unwrap();
    assert_eq!(r.native, d.native);
}

/// Con `PDFCITO_OUT=carpeta` deja una hoja con todo mezclado para compararla en otro lector.
#[test]
fn kitchen_sink() {
    let mut d = layered();
    let a = d.add_asset(import::from_image("f".into(), &photo(120, 90), 95).unwrap());
    let pc = objects(&d, 0);
    let PageKind::Pdf { src, index } = d.pages[0].kind else { panic!() };
    let hello = find(&pc, "Hola");
    let r = pc.objects[hello].rect;
    d.pages[0].elements = vec![
        Element { under: true, ..rect(1, [0.0, 0.0, 400.0, 200.0], [255, 240, 200]) },
        Element { round: 18.0, angle: 12.0, shadow: Some(Default::default()), border: Some(([255; 3], 5.0)), ..el(2, [180.0, 60.0, 120.0, 90.0], Kind::Image { asset: a }) },
        Element { blend: Some(Blend::Multiply), angle: -20.0, shadow: Some(Shadow { dx: 4.0, dy: 4.0, blur: 2.0, ..Default::default() }), ..el(3, [120.0, 300.0, r[2] * 1.5, r[3] * 1.5], Kind::Object { src, index, edit: Box::new(ObjEdit::new(hello)) }) },
        Element { opacity: 0.6, blend: Some(Blend::HardLight), ..el(4, [30.0, 40.0, 90.0, 90.0], Kind::Shape { shape: ShapeKind::Ellipse, stroke: Some([0; 3]), width: 6.0, fill: Some([240, 80, 60]), flip: false }) },
    ];
    let bytes = build(&d, &[0], &Options { layers: true, ..Default::default() }).unwrap();
    let ours = view(&reopen(bytes.clone()));
    let flat = view(&d);
    assert!(ours.pixels().zip(flat.pixels()).all(|(a, b)| a.0.iter().zip(b.0).all(|(a, b)| a.abs_diff(b) < 4)), "con y sin capas se tiene que ver igual");
    if let Some(dir) = std::env::var_os("PDFCITO_OUT") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::write(dir.join("capas.pdf"), bytes).unwrap();
        render::full(&d, 0, 2.0).unwrap().save(dir.join("capas-nuestro.png")).unwrap();
    }
}
