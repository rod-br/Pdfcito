//! Todo lo que se le puede hacer a lo elegido. Lo usan los atajos, el menú contextual y los paneles.
use super::*;
use crate::core::{import, render};
use crate::ui::canvas::Side;
use crate::ui::draw::{grow, hull, unite};
use std::cell::RefCell;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    Cut,
    Copy,
    /// Lo elegido, o la hoja entera, como imagen para otros programas.
    Shot,
    Paste,
    Duplicate,
    Delete,
    All,
    Write,
    Box,
    Group,
    Ungroup,
    Front,
    Up,
    Down,
    Back,
    Lock,
    Hide,
    Rename,
    Loosen,
    /// Vuelve una sola imagen a todo lo elegido.
    Flatten,
    SavePng,
    Everywhere,
    Reset,
    Align(Side),
    Spread(bool),
}

/// Lo último que se copió. Es de toda la aplicación: se puede pegar en otro documento.
#[derive(Clone, Default)]
struct Clip {
    els: Vec<Element>,
    groups: Vec<Group>,
    assets: BTreeMap<u32, Arc<Asset>>,
    sources: BTreeMap<u32, Arc<Source>>,
    /// Lo que quedó en el portapapeles del sistema: si vuelve igual, la copia es ésta.
    text: String,
    from: u64,
    times: u32,
}
thread_local! {
    static CLIP: RefCell<Clip> = RefCell::default();
}
/// Lo que ven otros programas cuando lo copiado no tiene texto.
const MARK: &str = "Pdfcito: capas copiadas";

/// Adónde va la imagen que sale de juntar capas.
#[derive(Clone, Copy, PartialEq)]
enum To {
    Layer,
    File,
    Clipboard,
}

impl Cmd {
    pub fn look(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Cmd::Cut => (ic::SCISSORS, "Cortar", "Ctrl+X"),
            Cmd::Copy => (ic::COPY_SIMPLE, "Copiar", "Ctrl+C"),
            Cmd::Shot => (ic::CAMERA, "Copiar como imagen", "Ctrl+Mayús+C"),
            Cmd::Paste => (ic::CLIPBOARD, "Pegar", "Ctrl+V"),
            Cmd::Duplicate => (ic::COPY, "Duplicar", "Ctrl+D"),
            Cmd::Delete => (ic::TRASH, "Borrar", "Supr"),
            Cmd::All => (ic::SELECTION_ALL, "Elegir todo", "Ctrl+A"),
            Cmd::Write => (ic::PENCIL_SIMPLE, "Cambiar el texto", "Doble clic"),
            Cmd::Box => (ic::TEXTBOX, "Pasar a cuadro editable", ""),
            Cmd::Group => (ic::FOLDER_PLUS, "Agrupar", "Ctrl+G"),
            Cmd::Ungroup => (ic::FOLDER_MINUS, "Desagrupar", "Ctrl+Mayús+G"),
            Cmd::Front => (ic::ARROW_LINE_UP, "Traer al frente", "Ctrl+Mayús+↑"),
            Cmd::Up => (ic::ARROW_UP, "Subir una capa", "Ctrl+↑"),
            Cmd::Down => (ic::ARROW_DOWN, "Bajar una capa", "Ctrl+↓"),
            Cmd::Back => (ic::ARROW_LINE_DOWN, "Mandar al fondo", "Ctrl+Mayús+↓"),
            Cmd::Rename => (ic::PENCIL_LINE, "Cambiar el nombre", "F2"),
            Cmd::Lock => (ic::LOCK, "Trabar o destrabar", "Ctrl+L"),
            Cmd::Hide => (ic::EYE_CLOSED, "Ocultar o mostrar", "Ctrl+H"),
            Cmd::Loosen => (ic::STACK_PLUS, "Soltar como capa", ""),
            Cmd::Flatten => (ic::FILE_IMAGE, "Combinar en una imagen", ""),
            Cmd::SavePng => (ic::EXPORT, "Guardar como PNG", ""),
            Cmd::Everywhere => (ic::STACK, "Repetir en todas las hojas", ""),
            Cmd::Reset => (ic::ARROW_COUNTER_CLOCKWISE, "Dejar como estaba", ""),
            Cmd::Align(Side::Left) => (ic::ALIGN_LEFT, "Alinear a la izquierda", ""),
            Cmd::Align(Side::Middle) => (ic::ALIGN_CENTER_HORIZONTAL, "Centrar a lo ancho", ""),
            Cmd::Align(Side::Right) => (ic::ALIGN_RIGHT, "Alinear a la derecha", ""),
            Cmd::Align(Side::Top) => (ic::ALIGN_TOP, "Alinear arriba", ""),
            Cmd::Align(Side::Center) => (ic::ALIGN_CENTER_VERTICAL, "Centrar a lo alto", ""),
            Cmd::Align(Side::Bottom) => (ic::ALIGN_BOTTOM, "Alinear abajo", ""),
            Cmd::Spread(true) => (ic::ARROWS_HORIZONTAL, "Repartir a lo ancho", ""),
            Cmd::Spread(false) => (ic::ARROWS_VERTICAL, "Repartir a lo alto", ""),
        }
    }
}

impl Editor {
    /// Capas agregadas que están elegidas.
    fn chosen(&self) -> Vec<&Element> {
        let ids = self.canvas.ids();
        self.canvas.page_of(&self.doc).map_or(vec![], |i| self.doc.pages[i].elements.iter().filter(|e| ids.contains(&e.id)).collect())
    }
    fn objs(&self) -> Vec<usize> {
        self.canvas.sel.iter().filter_map(|s| if let Sel::Obj(o) = s { Some(*o) } else { None }).collect()
    }
    /// ¿Tiene sentido ahora?
    pub fn can(&self, c: Cmd) -> bool {
        let any = !self.canvas.sel.is_empty();
        let page = self.canvas.page_of(&self.doc).map(|i| &self.doc.pages[i]);
        let text = || {
            let (Some(p), Some(s)) = (page, self.canvas.only()) else { return (false, false) };
            match s {
                Sel::El(id) => p.elements.iter().find(|e| e.id == id).map_or((false, false), |e| match &e.kind {
                    Kind::Text { .. } => (true, false),
                    Kind::Object { .. } => { let t = self.canvas.is_line(p, s); (t, t) }
                    _ => (false, false),
                }),
                Sel::Obj(_) => { let t = self.canvas.is_line(p, s); (t, t) }
            }
        };
        match c {
            Cmd::Paste | Cmd::All => true,
            Cmd::Write => text().0,
            Cmd::Box => text().1,
            Cmd::Ungroup => self.chosen().iter().any(|e| e.group != 0),
            Cmd::Group => any && self.whole_group().is_none(),
            Cmd::Loosen => !self.objs().is_empty(),
            Cmd::Shot if !any => true,
            Cmd::Flatten | Cmd::SavePng | Cmd::Shot => any && !self.chosen().iter().any(|e| matches!(e.kind, Kind::Adjust { .. } | Kind::Redact)),
            Cmd::Everywhere => self.doc.pages.len() > 1 && !self.chosen().is_empty() && self.objs().is_empty(),
            Cmd::Rename => self.canvas.only().is_some() || self.whole_group().is_some(),
            Cmd::Reset => page.is_some_and(|p| self.objs().iter().any(|o| p.edit(*o).is_some_and(|e| !e.is_noop()))),
            Cmd::Spread(_) => self.canvas.sel.len() > 2,
            Cmd::Hide => any && !self.chosen().iter().all(|e| e.kind == Kind::Redact) || !self.objs().is_empty(),
            _ => any,
        }
    }

    pub fn run(&mut self, c: Cmd, ctx: &egui::Context) {
        if !self.can(c) { return }
        let Editor { canvas, doc, .. } = self;
        let at = canvas.page_of(doc);
        let changed = match (c, at) {
            (Cmd::All, _) => { self.pick_all(); false }
            // El sistema contesta en el cuadro siguiente, con lo último que se haya copiado en cualquier programa.
            (Cmd::Paste, _) => { self.ask(|app, ctx| app.paste(ctx)); false }
            (Cmd::Copy, _) => { ctx.copy_text(self.copy()); false }
            (Cmd::Cut, _) => { ctx.copy_text(self.copy()); self.canvas.delete(&mut self.doc) }
            (Cmd::Duplicate, _) => canvas.duplicate(doc, 14.0),
            (Cmd::Delete, _) => canvas.delete(doc),
            (Cmd::Align(s), _) => canvas.align(doc, s),
            (Cmd::Spread(x), _) => canvas.distribute(doc, x),
            (Cmd::Loosen, _) => canvas.loosen(doc),
            (Cmd::Write, Some(i)) => { let s = canvas.sel[0]; canvas.start_typing(doc, i, s); false }
            (Cmd::Box, Some(i)) => { let s = canvas.sel[0]; canvas.convert(doc, i, s, None); true }
            (Cmd::Group, Some(i)) => {
                canvas.loosen(doc);
                let id = doc.id();
                let n = doc.pages[i].groups.len() + 1;
                doc.pages[i].gather(&canvas.ids(), id, format!("Carpeta {n}"));
                true
            }
            (Cmd::Ungroup, Some(i)) => {
                let ids = canvas.ids();
                let p = &mut doc.pages[i];
                let out: Vec<u64> = p.elements.iter().filter(|e| ids.contains(&e.id)).map(|e| e.group).filter(|g| *g != 0).collect();
                p.elements.iter_mut().filter(|e| out.contains(&e.group)).for_each(|e| e.group = 0);
                p.tidy();
                true
            }
            (Cmd::Front | Cmd::Back | Cmd::Up | Cmd::Down, Some(i)) => {
                let loose = canvas.loosen(doc);
                let (ids, p) = (canvas.ids(), &mut doc.pages[i]);
                match c {
                    Cmd::Front => p.send(&ids, true),
                    // Soltarlo ya lo deja encima del resto: eso es subir.
                    Cmd::Up => if !loose { p.step(&ids, true) },
                    Cmd::Down => p.step(&ids, false),
                    _ if loose => p.restack(&ids, 0, None),
                    _ => p.send(&ids, false),
                }
                true
            }
            (Cmd::Lock, Some(i)) => {
                let (ids, objs) = (canvas.ids(), canvas.sel.iter().filter_map(|s| if let Sel::Obj(o) = s { Some(*o) } else { None }).collect::<Vec<_>>());
                let p = &mut doc.pages[i];
                let on = p.elements.iter().any(|e| ids.contains(&e.id) && !e.locked) || objs.iter().any(|o| !p.edit(*o).is_some_and(|e| e.locked));
                p.elements.iter_mut().filter(|e| ids.contains(&e.id)).for_each(|e| e.locked = on);
                objs.iter().for_each(|o| p.edit_mut(*o).locked = on);
                true
            }
            (Cmd::Hide, Some(i)) => {
                let (ids, objs) = (canvas.ids(), canvas.sel.iter().filter_map(|s| if let Sel::Obj(o) = s { Some(*o) } else { None }).collect::<Vec<_>>());
                let p = &mut doc.pages[i];
                let on = p.elements.iter().any(|e| ids.contains(&e.id) && !e.hidden && e.kind != Kind::Redact) || objs.iter().any(|o| !p.edit(*o).is_some_and(|e| e.hidden));
                p.elements.iter_mut().filter(|e| ids.contains(&e.id) && e.kind != Kind::Redact).for_each(|e| e.hidden = on);
                objs.iter().for_each(|o| p.edit_mut(*o).hidden = on);
                true
            }
            (Cmd::Reset, Some(i)) => {
                let objs: Vec<usize> = canvas.sel.iter().filter_map(|s| if let Sel::Obj(o) = s { Some(*o) } else { None }).collect();
                doc.pages[i].edits.retain(|e| !objs.contains(&e.obj));
                true
            }
            (Cmd::Everywhere, Some(i)) => {
                let els: Vec<Element> = self.chosen().into_iter().cloned().collect();
                for k in (0..self.doc.pages.len()).filter(|k| *k != i) {
                    for e in &els {
                        let id = self.doc.id();
                        self.doc.pages[k].elements.push(Element { id, group: 0, ..e.clone() });
                    }
                    self.doc.pages[k].tidy();
                }
                self.say("Listo: está en todas las hojas");
                true
            }
            (Cmd::Rename, _) => { self.start_rename(); false }
            (Cmd::Flatten, Some(i)) => { self.merge(i, To::Layer); false }
            (Cmd::SavePng, Some(i)) => { self.merge(i, To::File); false }
            (Cmd::Shot, at) => { self.merge(at.unwrap_or_else(|| self.focus_page()), To::Clipboard); false }
            _ => false,
        };
        if changed { self.touch() }
    }

    fn pick_all(&mut self) {
        let i = self.focus_page();
        let Some(p) = self.doc.pages.get(i) else { return };
        let mut v: Vec<Sel> = p.elements.iter().filter(|e| p.shown(e) && !p.fixed(e)).map(|e| Sel::El(e.id)).collect();
        // Con capas propias, alcanza con ellas; si no hay ninguna, se elige lo del archivo.
        if v.is_empty() { v = self.canvas.objects(&self.doc, p).map(|(k, _)| Sel::Obj(k)).collect() }
        let id = p.id;
        self.canvas.tool = Tool::Select;
        self.canvas.select(id, v);
    }

    /// Guarda lo elegido y devuelve lo que va al portapapeles del sistema: el texto, si todo lo es.
    fn copy(&mut self) -> String {
        let Some(i) = self.canvas.page_of(&self.doc) else { return MARK.into() };
        let p = &self.doc.pages[i];
        let mut words: Vec<_> = self.canvas.sel.iter().map(|s| Some((self.canvas.sel_rect(p, *s)?.0, self.canvas.words(p, *s)?))).collect::<Option<_>>().unwrap_or_default();
        words.sort_by(|(a, _), (b, _)| (a[1].round(), a[0]).partial_cmp(&(b[1].round(), b[0])).unwrap());
        let text = if words.is_empty() { MARK.into() } else { words.into_iter().map(|w| w.1).collect::<Vec<_>>().join("\n") };
        let ids = self.canvas.ids();
        let mut els: Vec<Element> = self.canvas.sel.iter().filter_map(|s| if let Sel::Obj(o) = s { self.canvas.piece(p, *o) } else { None }).collect();
        els.extend(p.elements.iter().filter(|e| ids.contains(&e.id)).cloned());
        let (mut assets, mut sources) = (BTreeMap::new(), BTreeMap::new());
        for e in &els {
            match &e.kind {
                Kind::Image { asset } => { self.doc.assets.get(asset).map(|a| assets.insert(*asset, a.clone())); }
                Kind::Object { src, .. } => { self.doc.sources.get(src).map(|a| sources.insert(*src, a.clone())); }
                _ => {}
            }
        }
        CLIP.set(Clip { els, groups: p.groups.clone(), assets, sources, text: text.clone(), from: p.id, times: 0 });
        text
    }

    fn paste_clip(&mut self) {
        let mut c = CLIP.with_borrow_mut(|c| { c.times += 1; c.clone() });
        let i = self.focus_page();
        let Some(page) = self.doc.pages.get(i).map(|p| (p.id, p.size)) else { return };
        // Lo que ya está en este documento no se vuelve a guardar.
        let asset = |doc: &mut Doc, id: u32| -> u32 {
            let Some(a) = c.assets.get(&id) else { return id };
            if let Some((k, _)) = doc.assets.iter().find(|(_, x)| Arc::ptr_eq(x, a)) { return *k }
            let k = doc.id() as u32;
            doc.assets.insert(k, a.clone());
            k
        };
        let source = |doc: &mut Doc, id: u32| -> u32 {
            let Some(a) = c.sources.get(&id) else { return id };
            if let Some((k, _)) = doc.sources.iter().find(|(_, x)| Arc::ptr_eq(x, a)) { return *k }
            let k = doc.id() as u32;
            doc.sources.insert(k, a.clone());
            k
        };
        for e in &mut c.els {
            match &mut e.kind {
                Kind::Image { asset: a } => *a = asset(&mut self.doc, *a),
                Kind::Object { src, .. } => *src = source(&mut self.doc, *src),
                _ => {}
            }
        }
        // En la misma hoja sale corrida para que se note; en otra, en el mismo lugar si entra.
        let by = if c.from == page.0 { 14.0 * c.times as f32 } else { 0.0 };
        let f = c.els.iter().map(|e| hull(e.rect, e.angle)).reduce(unite).unwrap_or_default();
        let inside = f[0] + by < page.1.0 - 10.0 && f[1] + by < page.1.1 - 10.0 && f[0] + f[2] + by > 10.0 && f[1] + f[3] + by > 10.0;
        let d = if inside { (by, by) } else { ((page.1.0 - f[2]) / 2.0 - f[0], (page.1.1 - f[3]) / 2.0 - f[1]) };
        let mut map = BTreeMap::new();
        let mut sel = vec![];
        for mut e in c.els {
            e.id = self.doc.id();
            e.rect[0] += d.0;
            e.rect[1] += d.1;
            (e.hidden, e.under) = (false, false);
            if e.group != 0 {
                let id = *map.entry(e.group).or_insert_with(|| self.doc.id());
                if let (Some(g), None) = (c.groups.iter().find(|g| g.id == e.group), self.doc.pages[i].group(id)) {
                    self.doc.pages[i].groups.push(Group { id, hidden: false, ..g.clone() });
                }
                e.group = id;
            }
            sel.push(Sel::El(e.id));
            self.doc.pages[i].elements.push(e);
        }
        self.doc.pages[i].tidy();
        self.canvas.tool = Tool::Select;
        self.canvas.select(page.0, sel);
        self.touch();
    }
    /// Dónde poner algo de ese tamaño para que quede a la vista y adentro de la hoja.
    fn spot(&self, i: usize, w: f32, h: f32) -> [f32; 4] {
        let p = &self.doc.pages[i];
        let c = self.canvas.heart(p);
        [(c.x - w / 2.0).clamp(0.0, (p.size.0 - w).max(0.0)), (c.y - h / 2.0).clamp(0.0, (p.size.1 - h).max(0.0)), w, h]
    }
    /// Lo que llega del portapapeles: capas propias, texto o una imagen.
    pub(super) fn paste_event(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() { return }
        let (text, image) = ctx.input(|i| (
            i.events.iter().find_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None }),
            i.events.iter().find_map(|e| if let egui::Event::PasteImage(t) = e { Some(t.clone()) } else { None }),
        ));
        if let Some(img) = image {
            let mut px = image::RgbaImage::new(img.width() as u32, img.height() as u32);
            px.pixels_mut().zip(img.pixels()).for_each(|(a, b)| a.0 = b.to_srgba_unmultiplied());
            match import::from_image("Imagen pegada".into(), &px.into(), 92) {
                Ok(a) => {
                    let i = self.focus_page();
                    let (w, h) = self.doc.pages[i].size;
                    let k = (w * 0.7 / a.w as f32).min(h * 0.7 / a.h as f32).min(0.75);
                    let (r, name) = (self.spot(i, a.w as f32 * k, a.h as f32 * k), a.name.clone());
                    let asset = self.doc.add_asset(a);
                    self.add(Element { name, ..Element::new(0, r, Kind::Image { asset }) });
                }
                Err(e) => self.fail(e),
            }
            return;
        }
        let Some(t) = text.filter(|t| !t.trim().is_empty()) else { return };
        if CLIP.with_borrow(|c| !c.els.is_empty() && c.text.trim() == t.trim()) { return self.paste_clip() }
        if t == MARK { return self.say("Esas capas se copiaron en otra ventana") }
        let style = self.canvas.style.text.clone();
        let i = self.focus_page();
        let (pw, _) = self.doc.pages[i].size;
        let w = (docfonts::width(&docfonts::face(&style.font), style.size, t.lines().max_by_key(|l| l.len()).unwrap_or_default()) + 6.0).min(pw * 0.7);
        let h = export::text_height(&style, &t, w);
        let r = self.spot(i, w, h);
        self.add(Element::new(0, r, Kind::Text { text: t, style }));
    }
    /// Suma una capa arriba de todo en la hoja actual y la deja elegida.
    pub fn add(&mut self, e: Element) {
        let i = self.focus_page();
        let id = self.doc.id();
        self.doc.pages[i].elements.push(Element { id, ..e });
        self.canvas.tool = Tool::Select;
        self.canvas.select(self.doc.pages[i].id, vec![Sel::El(id)]);
        self.touch();
    }

    /// Dibuja lo elegido, o la hoja entera si no hay nada, en una sola imagen.
    fn merge(&mut self, i: usize, to: To) {
        let p = &self.doc.pages[i];
        let (n, total) = (i + 1, self.doc.pages.len());
        let objs: Vec<Element> = self.objs().into_iter().filter_map(|o| self.canvas.piece(p, o)).collect();
        let mut els: Vec<Element> = objs.into_iter().chain(self.chosen().into_iter().cloned()).collect();
        let r = els.iter().map(|e| {
            let s = e.shadow.map_or(0.0, |s| s.blur * 2.2 + s.dx.abs().max(s.dy.abs()));
            grow(hull(e.rect, e.angle), e.bleed().min(24.0) + s)
        }).reduce(unite).unwrap_or([0.0, 0.0, p.size.0, p.size.1]);
        for e in &mut els { if let Kind::Text { text, .. } = &mut e.kind { *text = expand(text, n, total) } }
        let (doc, page, was) = (self.doc.clone(), p.id, self.canvas.sel.clone());
        let name = if let [e] = &els[..] { e.title() } else { format!("{} capas", els.len()) };
        // Para un mail o un chat alcanza con menos puntos que para guardar.
        let (dpi, most) = if to == To::Clipboard { (200.0, 2400.0) } else { (300.0, 5000.0) };
        let scale = (dpi / 72.0f32).min(most / r[2].max(r[3]).max(1.0));
        self.ask(move |app, _| {
            let as_png = app.wants_png();
            app.jobs.run(move || {
                let img = if els.is_empty() { render::full(&doc, i, scale) } else { render::merged(&doc, &els, r, scale) };
                if to == To::Clipboard {
                    let png = img.as_ref().ok().filter(|_| as_png).and_then(|i| images::encode(&i.clone().into(), images::Format::Png, 100).ok());
                    let img = img.map(|i| egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i));
                    return Box::new(move |app: &mut App, ctx: &egui::Context| match img {
                        Ok(i) => { app.copy_image(ctx, i, png); app.cito.react(Act::Flash); app.say("Copiado como imagen") }
                        Err(e) => app.failed(e),
                    })
                }
                let res = img.and_then(|i| images::encode(&i.into(), images::Format::Png, 100));
                Box::new(move |app: &mut App, _: &egui::Context| match res {
                    Ok(b) if to == To::File => app.pick_save(&name, "png", move |app, ctx, path| match store::write_safe(&path, &b) { Ok(()) => app.done(ctx, "Imagen lista", Some(path)), Err(e) => app.failed(e) }),
                    Ok(b) => match (import::asset(name.clone(), b, "png"), &mut app.ed) {
                        (Ok(a), Some(ed)) => ed.swap(page, &was, a, name, r),
                        (Err(e), _) => app.failed(e),
                        _ => {}
                    },
                    Err(e) => app.failed(e),
                })
            });
        });
    }
    /// La imagen toma el lugar de las capas que la formaron.
    fn swap(&mut self, page: u64, was: &[Sel], a: Asset, name: String, r: [f32; 4]) {
        let Some(i) = self.doc.pages.iter().position(|p| p.id == page) else { return };
        let (asset, id) = (self.doc.add_asset(a), self.doc.id());
        let p = &mut self.doc.pages[i];
        let top = p.elements.iter().rposition(|e| was.contains(&Sel::El(e.id)));
        let (at, under) = top.map_or((p.below(), false), |k| (k + 1, p.elements[k].under));
        p.elements.insert(at, Element { name, under, ..Element::new(id, r, Kind::Image { asset }) });
        for s in was {
            match s {
                Sel::El(id) => p.elements.retain(|e| e.id != *id),
                Sel::Obj(o) => p.edit_mut(*o).delete = true,
            }
        }
        p.tidy();
        self.canvas.select(page, vec![Sel::El(id)]);
        self.touch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ed() -> (Editor, egui::Context) {
        let mut d = Doc::new("x");
        for _ in 0..2 {
            let mut p = d.blank(400.0, 400.0);
            for k in 0..3 {
                let id = d.id();
                p.elements.push(Element::new(id, [10.0 + 50.0 * k as f32, 10.0, 40.0, 40.0], Kind::Highlight { color: [k, 0, 0] }));
            }
            d.pages.push(p);
        }
        let ctx = egui::Context::default();
        let mut e = Editor::new(&ctx, d, None);
        e.begin();
        (e, ctx)
    }
    fn shades(e: &Editor, i: usize) -> Vec<u8> {
        e.doc.pages[i].elements.iter().map(|e| if let Kind::Highlight { color } = e.kind { color[0] } else { 99 }).collect()
    }

    #[test]
    fn group_order_and_back() {
        let (mut e, ctx) = ed();
        e.run(Cmd::All, &ctx);
        assert_eq!(e.canvas.sel.len(), 3);
        let p = e.doc.pages[0].id;
        let ids = e.canvas.ids();
        e.canvas.select(p, vec![Sel::El(ids[0]), Sel::El(ids[1])]);
        e.run(Cmd::Group, &ctx);
        assert_eq!(e.doc.pages[0].groups.len(), 1);
        e.run(Cmd::Front, &ctx);
        assert_eq!(shades(&e, 0), [2, 0, 1]);
        e.run(Cmd::Ungroup, &ctx);
        assert!(e.doc.pages[0].groups.is_empty() && !e.can(Cmd::Ungroup));
        e.canvas.sel.truncate(1);
        e.run(Cmd::Up, &ctx);
        assert_eq!(shades(&e, 0), [2, 1, 0]);
        e.commit();
        e.undo();
        assert_eq!(shades(&e, 0), [0, 1, 2]);
    }
    #[test]
    fn copy_between_pages_and_documents() {
        let (mut e, ctx) = ed();
        let asset = e.doc.add_asset(Asset { name: "f".into(), w: 4, h: 4, bytes: Arc::new(vec![1]) });
        e.add(Element::new(0, [20.0, 20.0, 40.0, 40.0], Kind::Image { asset }));
        e.run(Cmd::Copy, &ctx);
        e.paste_clip();
        assert_eq!(e.doc.pages[0].elements.last().unwrap().rect[0], 34.0, "en la misma hoja sale corrida");
        assert_eq!(e.doc.assets.len(), 1);
        e.canvas.clear();
        e.canvas.current = 1;
        e.paste_clip();
        assert_eq!(e.doc.pages[1].elements.last().unwrap().rect[0], 20.0, "en otra hoja, en el mismo lugar");
        let (mut other, _) = ed();
        other.paste_clip();
        assert_eq!(other.doc.assets.len(), 1, "la foto viaja con la capa");
        let Kind::Image { asset } = other.doc.pages[0].elements.last().unwrap().kind else { panic!() };
        assert!(other.doc.assets.contains_key(&asset));
    }
    #[test]
    fn everywhere_lock_and_hide() {
        let (mut e, ctx) = ed();
        let (p, id) = (e.doc.pages[0].id, e.doc.pages[0].elements[0].id);
        e.canvas.select(p, vec![Sel::El(id)]);
        e.run(Cmd::Everywhere, &ctx);
        assert_eq!(shades(&e, 1), [0, 1, 2, 0]);
        e.run(Cmd::Lock, &ctx);
        assert!(e.doc.pages[0].elements[0].locked);
        e.run(Cmd::Lock, &ctx);
        e.run(Cmd::Hide, &ctx);
        let x = &e.doc.pages[0].elements[0];
        assert!(!x.locked && x.hidden);
    }
}
