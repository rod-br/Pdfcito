//! Capas que ya vienen en el PDF (contenido opcional): leerlas, saber qué se ve y volver a escribirlas.
use super::model::Native;
use lopdf::{Dictionary, Document, Object, ObjectId, decode_text_string};
use std::collections::HashMap;

fn refs(doc: &Document, d: &Dictionary, key: &[u8]) -> Vec<ObjectId> {
    match d.get_deref(key, doc) {
        Ok(Object::Array(a)) => a.iter().filter_map(|o| o.as_reference().ok()).collect(),
        // Una sola capa puede ir suelta, sin lista.
        Ok(_) => d.get(key).and_then(|o| o.as_reference()).into_iter().collect(),
        Err(_) => vec![],
    }
}

/// Las capas de un PDF, en el orden en que las muestra un lector.
pub fn read(doc: &Document, src: u32) -> Vec<Native> {
    let Some(p) = doc.catalog().ok().and_then(|c| c.get_deref(b"OCProperties", doc).ok()?.as_dict().ok()) else { return vec![] };
    let empty = Dictionary::new();
    let d = p.get_deref(b"D", doc).and_then(|o| o.as_dict()).unwrap_or(&empty);
    let hidden = d.get_deref(b"BaseState", doc).and_then(|o| o.as_name()).is_ok_and(|n| n == b"OFF");
    let (on, off) = (refs(doc, d, b"ON"), refs(doc, d, b"OFF"));
    let all = refs(doc, p, b"OCGs");
    let mut out = vec![];
    let add = |id: ObjectId, depth: u8, out: &mut Vec<Native>| {
        if out.len() > 2000 || out.iter().any(|n: &Native| n.id == id) { return }
        let Ok(g) = doc.get_dictionary(id) else { return };
        let name = g.get_deref(b"Name", doc).ok().and_then(|n| decode_text_string(n).ok()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Capa".into());
        let v = if hidden { on.contains(&id) } else { !off.contains(&id) };
        out.push(Native { src, id, name, on: v, initial: v, depth });
    };
    fn walk(doc: &Document, src: u32, list: &[Object], depth: u8, add: &dyn Fn(ObjectId, u8, &mut Vec<Native>), out: &mut Vec<Native>) {
        if depth > 12 { return }
        for (i, o) in list.iter().enumerate() {
            let inner = doc.dereference(o).map(|x| x.1).unwrap_or(o);
            match (o, inner) {
                (_, Object::Array(a)) => {
                    // Una lista que empieza con un texto es una carpeta con título; si no, son hijas de la anterior.
                    let titled = matches!(a.first(), Some(Object::String(..)));
                    walk(doc, src, a, if titled || i == 0 { depth } else { depth + 1 }, add, out);
                }
                (_, Object::String(..)) if i == 0 => {
                    let name = decode_text_string(inner).unwrap_or_default();
                    out.push(Native { src, id: (0, 0), name, on: true, initial: true, depth });
                    return walk(doc, src, &list[1..], depth + 1, add, out);
                }
                (Object::Reference(id), _) => add(*id, depth, out),
                _ => {}
            }
        }
    }
    if let Ok(o) = d.get_deref(b"Order", doc).and_then(|o| o.as_array()) {
        walk(doc, src, o, 0, &add, &mut out);
    }
    // Las que no figuran en el orden igual existen.
    all.iter().for_each(|id| add(*id, 0, &mut out));
    // Un título sin capas debajo no dice nada.
    let keep: Vec<bool> = (0..out.len()).map(|i| out[i].id.0 != 0 || out.get(i + 1).is_some_and(|n| n.depth > out[i].depth)).collect();
    let mut k = keep.into_iter();
    out.retain(|_| k.next().unwrap());
    out
}

/// Qué capas están prendidas.
pub struct State<'a> {
    pub doc: &'a Document,
    pub on: HashMap<ObjectId, bool>,
}
impl<'a> State<'a> {
    pub fn new(doc: &'a Document, src: u32, list: &[Native]) -> Self {
        Self { doc, on: list.iter().filter(|n| n.src == src && n.id.0 != 0).map(|n| (n.id, n.on)).collect() }
    }
    pub fn all_on(&self) -> bool {
        self.on.values().all(|v| *v)
    }
    /// ¿Se ve lo que está marcado con esta capa, o con esta combinación de capas?
    pub fn shows(&self, o: &Object) -> bool {
        self.eval(o, 0)
    }
    fn eval(&self, o: &Object, depth: u8) -> bool {
        if depth > 16 { return true }
        if let Some(v) = o.as_reference().ok().and_then(|id| self.on.get(&id)) { return *v }
        let Some(d) = self.doc.dereference(o).ok().and_then(|(_, o)| o.as_dict().ok()) else { return true };
        if !d.has_type(b"OCMD") { return true }
        if let Ok(v) = d.get_deref(b"VE", self.doc).and_then(|v| v.as_array()) { return self.expr(v, depth + 1) }
        let list: Vec<bool> = refs(self.doc, d, b"OCGs").iter().filter_map(|id| self.on.get(id).copied()).collect();
        if list.is_empty() { return true }
        match d.get_deref(b"P", self.doc).and_then(|p| p.as_name()).unwrap_or(b"AnyOn") {
            b"AllOn" => list.iter().all(|v| *v),
            b"AnyOff" => list.iter().any(|v| !*v),
            b"AllOff" => list.iter().all(|v| !*v),
            _ => list.iter().any(|v| *v),
        }
    }
    fn expr(&self, v: &[Object], depth: u8) -> bool {
        let part = |o: &Object| match self.doc.dereference(o) {
            Ok((_, Object::Array(a))) if depth < 16 => self.expr(a, depth + 1),
            _ => self.eval(o, depth + 1),
        };
        let Some((head, rest)) = v.split_first() else { return true };
        match head.as_name().unwrap_or_default() {
            b"Not" => !rest.first().is_some_and(part),
            b"Or" => rest.iter().any(part),
            _ => rest.iter().all(part),
        }
    }
}

/// La capa concreta detrás de una marca, para saber en qué carpeta mostrar cada objeto.
pub fn owner(doc: &Document, o: &Object) -> Option<ObjectId> {
    let id = o.as_reference().ok();
    let d = doc.dereference(o).ok()?.1.as_dict().ok()?;
    if d.has_type(b"OCMD") { refs(doc, d, b"OCGs").first().copied() } else { id }
}

/// `Order` con las carpetas rearmadas a partir de la profundidad de cada capa.
pub fn order(list: &[(u8, Object)]) -> Vec<Object> {
    let mut out = vec![];
    let mut i = 0;
    while i < list.len() {
        let (d, o) = &list[i];
        let end = list[i + 1..].iter().position(|n| n.0 <= *d).map_or(list.len(), |k| i + 1 + k);
        let inner = order(&list[i + 1..end]);
        match o {
            Object::String(..) => out.push(Object::Array([vec![o.clone()], inner].concat())),
            _ => {
                out.push(o.clone());
                if !inner.is_empty() { out.push(Object::Array(inner)) }
            }
        }
        i = end;
    }
    out
}
