//! Buscar y reemplazar sobre PDFs de verdad.
mod common;
use common::*;
use pdfcito::core::export::{Options, build};
use pdfcito::core::find::{self, Hit, Query, Spot, Words};
use pdfcito::core::lines;
use pdfcito::core::model::*;

fn words(d: &Doc) -> Words {
    let PageKind::Pdf { src, index } = d.pages[0].kind else { panic!() };
    d.sources[&src].words(index).unwrap()
}
fn hits(d: &Doc, q: &str) -> Vec<Hit> {
    find::find(&find::pieces(&d.pages[0], &find::off(d), &|_, _| Some(Box::leak(Box::new(words(d))))), &Query::new(q, false).unwrap())
}
fn swap(d: &mut Doc, q: &str, with: &str) -> usize {
    let h = hits(d, q);
    let h: Vec<_> = h.iter().filter(|h| !h.fixed).collect();
    lines::swap(d, 0, &h, with, false).unwrap().put(d, 0);
    h.len()
}
/// Las cajas de cada resultado.
fn spots(d: &Doc, q: &str) -> Vec<Vec<([f32; 4], f32)>> {
    let w = words(d);
    let read = |src: u32, index: usize| d.sources[&src].content(index).ok();
    hits(d, q).iter().map(|h| h.parts.iter().flat_map(|x| lines::boxes(&d.pages[0], x, &|_, _| Some(Box::leak(Box::new(w.clone()))), &read)).collect()).collect()
}
fn exported(d: &Doc) -> Doc {
    reopen(build(d, &[0], &Options::default()).unwrap())
}
fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.15
}

#[test]
fn marks_land_on_the_letters() {
    // Una horizontal, una hacia arriba y una con el espacio hecho a fuerza de correrse.
    let d = drawn("BT /F1 20 Tf 50 300 Td (Hola capas) Tj ET BT /F1 20 Tf 0 1 -1 0 200 100 Tm (Hola capas) Tj ET BT /F1 20 Tf 50 60 Td [(Ho) -500 (la)] TJ ET");
    let w = words(&d);
    let span = |l: usize, a, b| w.0[l].ruler.span(w.0[l].rect, w.0[l].rect, a, b);
    let (hola, capas) = (2334.0 * 0.02, 2668.0 * 0.02);
    let (r, a) = span(0, 5, 10);
    assert!(close(r[0], 50.0 + hola) && close(r[2], capas) && a == 0.0, "{r:?}");
    let (r, a) = span(1, 5, 10);
    let y = 300.0 - hola - capas / 2.0;
    assert!(close(r[1] + r[3] / 2.0, y) && close(r[2], capas) && close(a, -90.0), "{r:?} {a}");
    assert!(close(r[3], w.0[0].rect[3]), "el alto es el de un renglón derecho");
    assert_eq!(w.0[2].text, "Ho la");
    let (r, _) = span(2, 3, 5);
    assert!(close(r[0], 50.0 + 1778.0 * 0.02) && close(r[2], 778.0 * 0.02), "{r:?}");
    // Agrandado al doble, todo cae al doble de distancia.
    let was = w.0[0].rect;
    let (r, _) = w.0[0].ruler.span(was, [100.0, 0.0, was[2] * 2.0, was[3] * 2.0], 5, 10);
    assert!(close(r[0], 100.0 + 2.0 * hola) && close(r[2], 2.0 * capas), "{r:?}");
}

#[test]
fn text_over_a_scan_is_found_but_not_changed() {
    let mut d = drawn("BT /F1 20 Tf 3 Tr 50 300 Td (Factura 42) Tj ET BT /F1 10 Tf 0 Tr 50 200 Td (Otra factura) Tj ET");
    let h = hits(&d, "factura");
    assert_eq!(h.iter().map(|h| (h.parts[0].spot, h.fixed)).collect::<Vec<_>>(), [(Spot::Ghost(0), true), (Spot::Obj(0), false)]);
    assert_eq!(swap(&mut d, "factura", "boleta"), 1);
    assert_eq!((hits(&d, "boleta").len(), hits(&d, "factura").len()), (1, 1));
}

#[test]
fn what_follows_moves_along() {
    let body = "BT /F1 12 Tf 40 300 Td (El ) Tj /F2 12 Tf (cliente) Tj /F1 12 Tf ( pagara el total.) Tj ET BT /F1 12 Tf 300 300 Td (Otra columna) Tj ET";
    let mut d = drawn(body);
    assert_eq!(hits(&d, "el cliente pagara").len(), 1, "se lee de corrido");
    for (new, says) in [("comprador", "El comprador pagara"), ("yo", "El yo pagara"), ("", "El  pagara")] {
        let from = d.pages[0].edit(1).and_then(|e| e.text.clone()).unwrap_or("cliente".into());
        assert_eq!(swap(&mut d, &from, new), 1);
        let back = exported(&d);
        let h = hits(&back, says);
        assert_eq!(h.len(), 1, "{says}: {:?}", words(&back).0.iter().map(|l| (&l.text, l.rect[0])).collect::<Vec<_>>());
        let w = words(&back);
        let x = w.0.iter().find(|l| l.text.contains("Otra")).unwrap().rect[0];
        assert!(close(x, 300.0), "la otra columna no se toca");
        // Pegado: cada pedazo empieza justo donde termina el anterior.
        let row: Vec<_> = w.0.iter().filter(|l| !l.text.contains("Otra")).map(|l| l.rect).collect();
        assert!(row.windows(2).all(|p| close(p[0][0] + p[0][2], p[1][0])), "{row:?}");
    }
}

#[test]
fn a_missing_letter_becomes_a_text_box() {
    let mut d = drawn("BT /F1 12 Tf 40 300 Td (La ) Tj /F2 12 Tf (carga) Tj /F1 12 Tf ( maxima) Tj ET");
    assert_eq!(swap(&mut d, "carga", "resistencia Ω"), 1);
    let p = &d.pages[0];
    let e = &p.elements[0];
    assert!(e.id < d.next + 1 && p.edit(1).unwrap().delete);
    let Kind::Text { text, style } = &e.kind else { panic!() };
    assert_eq!((text.as_str(), style.size), ("resistencia Ω", 12.0));
    // Lo que seguía queda justo después del cuadro.
    let pc = objects(&d, 0);
    assert!(close(lines::obj_rect(p, &pc, 2)[0], e.rect[0] + e.rect[2] - 2.0));
    assert_eq!(hits(&d, "resistencia").len(), 1);
}

#[test]
fn changes_boxes_and_lifted_lines_too() {
    let mut d = drawn("BT /F1 12 Tf 40 300 Td (Precio del kilo) Tj 0 -40 Td (Precio trabado) Tj 0 -40 Td (Total) Tj ET");
    let src = *d.sources.keys().next().unwrap();
    let pc = objects(&d, 0);
    let style = TextStyle::default();
    let h = style.size * style.line;
    let p = &mut d.pages[0];
    p.edit_mut(1).locked = true;
    p.edit_mut(2).delete = true;
    p.elements = vec![
        el(5, [10.0, 10.0, 60.0, h], Kind::Text { text: "precio".into(), style }),
        el(6, pc.objects[2].rect, Kind::Object { src, index: 0, edit: Box::new(ObjEdit::new(2)) }),
    ];
    assert_eq!(hits(&d, "precio").iter().filter(|h| h.fixed).count(), 1);
    assert_eq!(swap(&mut d, "precio", "valor de referencia"), 2);
    assert_eq!(swap(&mut d, "total", "suma"), 1);
    let p = &d.pages[0];
    assert_eq!(p.edit(0).unwrap().text.as_deref(), Some("Valor de referencia del kilo"));
    assert_eq!(p.edit(1).unwrap().text, None, "con candado no se toca");
    // El cuadro creció hacia abajo: lo nuevo no entra en un renglón.
    assert!(p.elements[0].rect[1] == 10.0 && p.elements[0].rect[3] > h * 1.9, "{:?}", p.elements[0].rect);
    let Kind::Object { edit, .. } = &p.elements[1].kind else { panic!() };
    assert_eq!(edit.text.as_deref(), Some("Suma"));
    assert!(close(p.elements[1].rect[0], 40.0));
    // Sin nada en su lugar, la capa se va.
    swap(&mut d, "suma", "");
    assert_eq!(d.pages[0].elements.len(), 1);
}

#[test]
fn boxes_follow_what_was_moved() {
    let mut d = drawn("BT /F1 20 Tf 50 300 Td (Hola capas) Tj 0 -60 Td (Hola capas) Tj 0 -60 Td (Hola capas) Tj ET");
    let (hola, capas) = (2334.0 * 0.02, 2668.0 * 0.02);
    let near = |b: &[([f32; 4], f32)], x: f32, y: f32, w: f32, a: f32| {
        let (r, t) = b[0];
        assert!(b.len() == 1 && close(r[0] + r[2] / 2.0, x) && close(r[1] + r[3] / 2.0, y) && close(r[2], w) && close(t, a), "{r:?} {t}, tendría que estar en {x} {y}");
    };
    let plain = spots(&d, "capas");
    let mid = |k: usize| plain[k][0].0[1] + plain[k][0].0[3] / 2.0;
    let (y0, y1, x) = (mid(0), mid(1), 50.0 + hola + capas / 2.0);
    // Uno corrido y con otro texto, uno girado de costado y uno suelto como capa al doble de tamaño.
    let (src, pc) = (*d.sources.keys().next().unwrap(), objects(&d, 0));
    let r = pc.objects[2].rect;
    let p = &mut d.pages[0];
    *p.edit_mut(0) = pc.reworded(&ObjEdit { d: (30.0, -10.0), ..ObjEdit::new(0) }, "Hola las capas");
    p.edit_mut(1).angle = 90.0;
    p.edit_mut(2).delete = true;
    p.elements = vec![el(9, [100.0, 20.0, r[2] * 2.0, r[3] * 2.0], Kind::Object { src, index: 0, edit: Box::new(ObjEdit::new(2)) })];
    let b = spots(&d, "capas");
    let las = (222.0 + 556.0 + 500.0 + 278.0) * 0.02;
    near(&b[0], x + 30.0 + las, y0 - 10.0, capas, 0.0);
    // Al girar sobre el centro del renglón, lo que estaba a la derecha queda abajo.
    let center = 50.0 + (hola + capas) / 2.0;
    near(&b[1], center, y1 + x - center, capas, 90.0);
    near(&b[2], 100.0 + 2.0 * hola + capas, 20.0 + r[3], capas * 2.0, 0.0);
    // Con la hoja achicada, las marcas se achican con ella.
    d.pages[0].elements.clear();
    d.pages[0].resize(200.0, 200.0);
    near(&spots(&d, "las capas")[0], (x + 30.0 + las / 2.0) / 2.0, (y0 - 10.0) / 2.0, (las + capas) / 2.0, 0.0);
    // Un cuadro propio, en dos renglones.
    let style = TextStyle { font: "Inter".into(), size: 10.0, ..Default::default() };
    d.pages[0].elements = vec![el(9, [10.0, 20.0, 60.0, 40.0], Kind::Text { text: "una frase bien larguita".into(), style })];
    let b = &spots(&d, "frase bien larguita")[0];
    assert!(b.len() >= 2 && b[1].0[1] > b[0].0[1] && close(b[1].0[0], 10.0), "{b:?}");
}

#[test]
fn a_real_contract() {
    let mut d = sample();
    assert_eq!(hits(&d, "ana perez y juan gomez se").len(), 1);
    assert_eq!(hits(&d, "PUNTO").len(), 2);
    assert_eq!(swap(&mut d, "punto", "tema"), 2);
    let back = exported(&d);
    assert_eq!((hits(&back, "primer tema").len(), hits(&back, "segundo tema").len(), hits(&back, "punto").len()), (1, 1, 0));
}
