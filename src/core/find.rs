//! Buscar un texto en las hojas, sin que importen mayúsculas ni tildes, y armar los renglones con el reemplazo.
use super::content::{Obj, ObjKind, PageContent, Ruler};
use super::model::{Doc, Kind, Page, PageKind};
use std::borrow::Cow;

/// Un renglón de un PDF, sin nada de lo que hace falta para dibujarlo.
#[derive(Clone, Debug)]
pub struct Line {
    /// Sin objeto es letra invisible, como la que deja el reconocimiento de texto sobre un escaneo: se encuentra, pero no se cambia.
    pub obj: Option<usize>,
    pub text: String,
    pub rect: [f32; 4],
    pub ruler: Ruler,
    pub layer: Option<(u32, u16)>,
    /// Sigue la palabra del anterior.
    glued: bool,
}
/// Los renglones de una página, en el orden en que los escribe el archivo.
#[derive(Clone, Debug, Default)]
pub struct Words(pub Vec<Line>);
impl Words {
    pub fn of(pc: &PageContent) -> Words {
        let mut v: Vec<(Option<usize>, &Obj)> = pc.objects.iter().enumerate().map(|(i, o)| (Some(i), o)).chain(pc.unseen.iter().map(|o| (None, o))).filter(|(_, o)| o.seen).collect();
        v.sort_by_key(|(_, o)| o.z());
        let mut out: Vec<Line> = vec![];
        let mut last: Option<&Obj> = None;
        for (obj, o) in v {
            let ObjKind::Text { text, .. } = &o.kind else { continue };
            let glued = last.is_some_and(|l| l.leads(o).is_some_and(|(gap, size)| gap < size * 0.14)) && !text.starts_with(' ');
            out.push(Line { obj, text: text.clone(), rect: o.rect, ruler: o.ruler(), layer: o.layer, glued });
            last = Some(o);
        }
        Words(out)
    }
}

/// Dónde está escrito algo.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Spot {
    /// Un renglón del PDF.
    Obj(usize),
    /// Una capa agregada.
    El(u64),
    /// Letra invisible, por su lugar entre los renglones.
    Ghost(usize),
}
pub struct Piece<'a> {
    pub spot: Spot,
    pub text: Cow<'a, str>,
    glued: bool,
    /// Está trabado o no se puede reescribir.
    fixed: bool,
}

/// Capas propias de los PDF que están apagadas: `(archivo, capa)`.
pub fn off(doc: &Doc) -> Vec<(u32, (u32, u16))> {
    doc.native.iter().filter(|n| !n.on).map(|n| (n.src, n.id)).collect()
}
/// Todo lo que se lee en una hoja, como está ahora. `words` da los renglones de una página de un archivo.
pub fn pieces<'a>(p: &'a Page, off: &[(u32, (u32, u16))], words: &impl Fn(u32, usize) -> Option<&'a Words>) -> Vec<Piece<'a>> {
    let mut out = vec![];
    if let (PageKind::Pdf { src, index }, false) = (&p.kind, p.base.hidden) {
        for (k, l) in words(*src, *index).into_iter().flat_map(|w| w.0.iter().enumerate()) {
            if l.layer.is_some_and(|id| off.contains(&(*src, id))) { continue }
            let e = l.obj.and_then(|o| p.edit(o));
            if e.is_some_and(|e| e.gone()) { continue }
            let text = Cow::Borrowed(e.and_then(|e| e.text.as_deref()).unwrap_or(&l.text));
            out.push(Piece { spot: l.obj.map_or(Spot::Ghost(k), Spot::Obj), text, glued: l.glued, fixed: l.obj.is_none() || p.base.locked || e.is_some_and(|e| e.locked) });
        }
    }
    for e in p.elements.iter().filter(|e| p.shown(e) && e.opacity > 0.0) {
        let text = match &e.kind {
            Kind::Text { text, .. } => text.as_str(),
            Kind::Object { src, index, edit } => {
                let line = || words(*src, *index)?.0.iter().find(|l| l.obj == Some(edit.obj)).map(|l| l.text.as_str());
                let Some(t) = edit.text.as_deref().or_else(line) else { continue };
                t
            }
            _ => continue,
        };
        out.push(Piece { spot: Spot::El(e.id), text: Cow::Borrowed(text), glued: false, fixed: p.fixed(e) });
    }
    out
}

/// Lo que se busca.
#[derive(Clone, PartialEq, Debug)]
pub struct Query {
    low: Vec<char>,
    /// Cuentan las mayúsculas y las tildes.
    exact: bool,
}
impl Query {
    pub fn new(text: &str, exact: bool) -> Option<Query> {
        let mut all = vec![];
        for c in text.trim().chars() { put(c, exact, (0, 0), &mut all) }
        all.dedup_by(|a, b| a.0 == ' ' && b.0 == ' ');
        (!all.is_empty()).then(|| Query { low: all.into_iter().map(|c| c.0).collect(), exact })
    }
}

/// Letras `from..to` de un pedazo.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Part {
    pub spot: Spot,
    pub from: usize,
    pub to: usize,
}
/// Un resultado. Casi siempre tiene una sola parte; más, si cambia de letra o de renglón por la mitad.
#[derive(Clone, PartialEq, Debug)]
pub struct Hit {
    pub parts: Vec<Part>,
    pub fixed: bool,
}

/// Cada letra ya emparejada, y de qué pedazo y lugar salió.
type Read = (char, (u32, u32));
const SEAM: (u32, u32) = (u32::MAX, 0);

fn put(c: char, exact: bool, at: (u32, u32), out: &mut Vec<Read>) {
    // Guiones optativos y espacios de ancho cero no se leen.
    if matches!(c, '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}') { return }
    let whole = match c {
        c if c.is_whitespace() => " ",
        'ﬀ' => "ff",
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        'ﬃ' => "ffi",
        'ﬄ' => "ffl",
        _ => "",
    };
    if !whole.is_empty() { return out.extend(whole.chars().map(|c| (c, at))) }
    if exact { return out.push((c, at)) }
    match (c, out.last_mut()) {
        // La tilde suelta que sigue a la letra, y la que algunos archivos ponen antes.
        ('\u{303}', Some(l)) if l.0 == 'n' => return l.0 = 'ñ',
        ('\u{300}'..='\u{36f}' | '´' | '¨', _) => return,
        _ => {}
    }
    for l in c.to_lowercase() {
        let plain = match l {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => "a",
            'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => "e",
            'í' | 'ì' | 'î' | 'ï' | 'ī' | 'ı' => "i",
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ō' | 'ő' => "o",
            'ú' | 'ù' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => "u",
            'ý' | 'ÿ' => "y",
            'ç' | 'ć' | 'č' => "c",
            'ń' | 'ň' => "n",
            'ś' | 'š' | 'ş' => "s",
            'ź' | 'ż' | 'ž' => "z",
            'æ' => "ae",
            'œ' => "oe",
            'ß' => "ss",
            '’' | '‘' | '`' | 'ʼ' => "'",
            '“' | '”' | '„' | '«' | '»' => "\"",
            '‐' | '‑' | '‒' | '–' | '—' | '−' => "-",
            '…' => "...",
            // El punto que queda suelto al pasar «İ» a minúscula.
            '\u{307}' => continue,
            l => { out.push((l, at)); continue }
        };
        out.extend(plain.chars().map(|c| (c, at)));
    }
}

pub fn find(pieces: &[Piece], q: &Query) -> Vec<Hit> {
    // Todo seguido: así también aparece lo que sigue en el renglón de abajo.
    let mut all: Vec<Read> = vec![];
    for (i, p) in pieces.iter().enumerate() {
        if !p.glued && !all.is_empty() { all.push((' ', SEAM)) }
        for (k, c) in p.text.chars().enumerate() { put(c, q.exact, (i as u32, k as u32), &mut all) }
    }
    let end = |mut i: usize| {
        for c in &q.low {
            let from = i;
            if *c == ' ' { while all.get(i).is_some_and(|x| x.0 == ' ') { i += 1 } } else if all.get(i)?.0 == *c { i += 1 }
            if i == from { return None }
        }
        Some(i)
    };
    // De una letra que vale por dos, como «ﬁ», no se puede cambiar la mitad.
    let whole = |i: usize| i == 0 || i == all.len() || all[i].1 == SEAM || all[i - 1].1 != all[i].1;
    let (mut out, mut i): (Vec<Hit>, usize) = (vec![], 0);
    while i < all.len() {
        let Some(e) = end(i) else { i += 1; continue };
        let mut hit = Hit { parts: vec![], fixed: !whole(i) || !whole(e) };
        for (n, (_, (piece, k))) in all[i..e].iter().enumerate().filter(|x| x.1.1 != SEAM) {
            let (p, k) = (&pieces[*piece as usize], *k as usize);
            // Hasta donde empieza la que sigue: se lleva las tildes sueltas.
            let to = all.get(i + n + 1).filter(|x| x.1.0 == *piece).map_or_else(|| p.text.chars().count(), |x| x.1.1 as usize).max(k + 1);
            match hit.parts.last_mut() {
                Some(l) if l.spot == p.spot => l.to = to,
                _ => { hit.parts.push(Part { spot: p.spot, from: k, to }); hit.fixed |= p.fixed }
            }
        }
        if !hit.parts.is_empty() && out.last().is_none_or(|h| h.parts != hit.parts) { out.push(hit) }
        i = e;
    }
    out
}

/// Escribe `with` como estaba lo encontrado: CASA → HOGAR, Casa → Hogar. Si ya trae mayúsculas, se respeta.
fn like(found: &str, with: &str) -> String {
    let big = |c: char| c.is_uppercase();
    let letters: Vec<char> = found.chars().filter(|c| c.is_alphabetic()).collect();
    if with.chars().any(big) || !letters.first().is_some_and(|c| big(*c)) { return with.into() }
    if letters.len() > 1 && letters.iter().all(|c| big(*c)) { return with.to_uppercase() }
    let mut c = with.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Un pedazo con el reemplazo hecho.
pub struct Change {
    pub spot: Spot,
    pub text: String,
    /// Letras que ocupa lo nuevo, de cada resultado que empieza acá.
    pub fresh: Vec<(usize, usize)>,
}
/// Cómo queda cada pedazo al cambiar estos resultados por `with`.
pub fn swap(pieces: &[Piece], hits: &[&Hit], with: &str, exact: bool) -> Vec<Change> {
    pieces.iter().filter_map(|p| {
        let all: Vec<char> = p.text.chars().collect();
        let (mut text, mut at, mut any, mut fresh) = (String::new(), 0, false, vec![]);
        for h in hits {
            let Some(k) = h.parts.iter().position(|x| x.spot == p.spot) else { continue };
            let x = h.parts[k];
            text.extend(&all[at..x.from]);
            (at, any) = (x.to, true);
            // Lo nuevo va entero donde empezaba.
            let new = if k > 0 { String::new() } else if exact { with.into() } else { like(&all[x.from..x.to].iter().collect::<String>(), with) };
            let from = text.chars().count();
            text += &new;
            if !new.is_empty() { fresh.push((from, from + new.chars().count())) }
            // Sin nada en su lugar, no quedan dos espacios seguidos ni uno en la punta.
            if new.is_empty() && text.chars().last().is_none_or(char::is_whitespace) {
                while all.get(at).is_some_and(|c| c.is_whitespace()) { at += 1 }
                if at == all.len() { text.truncate(text.trim_end().len()) }
            }
        }
        text.extend(&all[at..]);
        any.then_some(Change { spot: p.spot, text, fresh })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{Element, ObjEdit, TextStyle};

    const SRC: PageKind = PageKind::Pdf { src: 1, index: 0 };
    fn words(lines: &[&str]) -> Words {
        Words(lines.iter().enumerate().map(|(i, t)| Line { obj: Some(i), text: t.to_string(), rect: [0.0; 4], ruler: Ruler::default(), layer: None, glued: false }).collect())
    }
    fn page() -> Page {
        Doc::new("x").make_page(SRC, (400.0, 400.0))
    }
    fn hits(p: &Page, w: &Words, q: &str, exact: bool) -> Vec<Hit> {
        find(&pieces(p, &[], &|_, _| Some(w)), &Query::new(q, exact).unwrap())
    }
    /// Lo que encuentra, dicho como `(renglón, desde, hasta)`.
    fn at(w: &Words, q: &str, exact: bool) -> Vec<Vec<(usize, usize, usize)>> {
        hits(&page(), w, q, exact).iter().map(|h| h.parts.iter().map(|x| (if let Spot::Obj(o) = x.spot { o } else { 99 }, x.from, x.to)).collect()).collect()
    }
    fn change(p: &Page, w: &Words, q: &str, with: &str, exact: bool) -> Vec<(Spot, String)> {
        let all = pieces(p, &[], &|_, _| Some(w));
        let h = find(&all, &Query::new(q, exact).unwrap());
        swap(&all, &h.iter().filter(|h| !h.fixed).collect::<Vec<_>>(), with, exact).into_iter().map(|c| (c.spot, c.text)).collect()
    }
    fn lines(p: &Page, w: &Words, q: &str, with: &str) -> Vec<String> {
        change(p, w, q, with, false).into_iter().map(|x| x.1).collect()
    }

    #[test]
    fn accents_and_case_do_not_matter() {
        let w = words(&["El Camión rojo", "de los ñandúes"]);
        assert_eq!(at(&w, "camion", false), [[(0, 3, 9)]]);
        assert_eq!(at(&w, "CAMIÓN", false), [[(0, 3, 9)]]);
        assert_eq!(at(&w, "Ñandu", false), [[(1, 7, 12)]]);
        assert!(at(&w, "nandu", false).is_empty(), "la ñ es otra letra");
        assert!(at(&w, "camion", true).is_empty());
        assert_eq!(at(&w, "Camión", true), [[(0, 3, 9)]]);
        assert!(Query::new("  \n ", false).is_none());
    }
    #[test]
    fn loose_accents_and_ligatures() {
        // Tilde combinada, tilde puesta antes de la letra y guion optativo.
        assert_eq!(at(&words(&["Camio\u{301}n n\u{303}andu\u{301} y"]), "camion ñandú", false), [[(0, 0, 15)]]);
        assert_eq!(at(&words(&["Cami´on"]), "camión", false), [[(0, 0, 7)]]);
        assert_eq!(at(&words(&["con\u{ad}trato"]), "contrato", true), [[(0, 0, 9)]]);
        let w = words(&["la oﬁcina"]);
        assert_eq!(at(&w, "oficina", true), [[(0, 3, 9)]]);
        let half = hits(&page(), &w, "of", false);
        assert!(half.len() == 1 && half[0].fixed, "la mitad de una letra se encuentra, pero no se cambia");
        assert_eq!(at(&words(&["«Hola» — dijo…"]), "\"hola\" - dijo...", false), [[(0, 0, 14)]]);
    }
    #[test]
    fn follows_on_the_next_line() {
        let mut w = words(&["Al fin de", "línea  siguiente", "Con", "trato"]);
        w.0[3].glued = true;
        assert_eq!(at(&w, "de linea siguiente", false), [[(0, 7, 9), (1, 0, 16)]]);
        assert_eq!(at(&w, "contrato", false), [[(2, 0, 3), (3, 0, 5)]]);
        assert!(at(&w, "con trato", false).is_empty());
        // Lo nuevo queda donde empezaba, y el renglón de abajo pierde su parte sin dejar un hueco.
        assert_eq!(lines(&page(), &w, "de linea", "del renglón"), ["Al fin del renglón", "siguiente"]);
        assert_eq!(lines(&page(), &w, "contrato", "convenio"), ["Convenio", ""]);
    }
    #[test]
    fn keeps_the_case_it_had() {
        let w = words(&["CASA, casa y Casa. Mi casa"]);
        assert_eq!(lines(&page(), &w, "casa", "hogar"), ["HOGAR, hogar y Hogar. Mi hogar"]);
        assert_eq!(lines(&page(), &w, "casa", "DePto"), ["DePto, DePto y DePto. Mi DePto"]);
        assert_eq!(change(&page(), &w, "casa", "hogar", true), [(Spot::Obj(0), "CASA, hogar y Casa. Mi hogar".into())]);
        assert_eq!(lines(&page(), &words(&["A 1"]), "a", "un"), ["Un 1"]);
    }
    #[test]
    fn removing_leaves_no_double_spaces() {
        let w = words(&["uno dos tres dos", "dos", "a dos."]);
        assert_eq!(lines(&page(), &w, "dos", ""), ["uno tres", "", "a ."]);
        assert_eq!(at(&words(&["aaaa"]), "aa", false).len(), 2, "no se pisan");
    }
    #[test]
    fn looks_only_where_it_can_be_seen() {
        let w = words(&["clave uno", "clave dos", "clave tres", "clave cuatro", "nada"]);
        let mut p = page();
        p.edits = vec![
            ObjEdit { delete: true, ..ObjEdit::new(0) },
            ObjEdit { hidden: true, ..ObjEdit::new(1) },
            ObjEdit { locked: true, ..ObjEdit::new(2) },
            ObjEdit { text: Some("otra cosa".into()), ..ObjEdit::new(3) },
            ObjEdit { text: Some("ahora clave".into()), ..ObjEdit::new(4) },
        ];
        let text = |t: &str| Kind::Text { text: t.into(), style: TextStyle::default() };
        p.elements = vec![Element::new(7, [0.0; 4], text("Clave\nnueva")), Element { hidden: true, ..Element::new(8, [0.0; 4], text("clave")) }];
        let h = hits(&p, &w, "clave", false);
        let seen: Vec<_> = h.iter().map(|h| (h.parts[0].spot, h.fixed)).collect();
        assert_eq!(seen, [(Spot::Obj(2), true), (Spot::Obj(4), false), (Spot::El(7), false)]);
        assert_eq!(change(&p, &w, "clave nueva", "firma", false), [(Spot::El(7), "Firma".into())]);
        p.base.locked = true;
        assert!(hits(&p, &w, "ahora", false)[0].fixed);
        p.base.hidden = true;
        assert_eq!(hits(&p, &w, "clave", false).len(), 1);
    }
}
