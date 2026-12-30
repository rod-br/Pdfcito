//! Documentos de texto (Word, Markdown, planillas, HTML, código…) a PDF, con diagramado propio.
use super::fonts::{self, join};
use super::model::*;
use super::{Msg, Res, export, import};
use quick_xml::events::{BytesStart, Event};
use std::collections::HashMap;
use std::io::{Cursor, Read};

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub link: bool,
}

#[derive(Debug, PartialEq)]
pub enum Block {
    /// `level` 0 es texto común; 1 a 6, títulos.
    Text { spans: Vec<Span>, level: u8, align: Align, bullet: Option<String>, indent: u8 },
    Code(String),
    Table(Vec<Vec<String>>),
    Image(Vec<u8>),
    Rule,
    Break,
}
use Block::*;

fn para(spans: Vec<Span>) -> Block {
    Text { spans, level: 0, align: Align::Left, bullet: None, indent: 0 }
}

pub fn to_pdf(bytes: &[u8], ext: &str) -> Res<Vec<u8>> {
    let blocks = match ext {
        "docx" => docx(bytes)?,
        "odt" => odt(bytes)?,
        "xlsx" | "xls" | "xlsb" | "ods" => sheet(bytes)?,
        "csv" => vec![Table(csv(&utf8(bytes), None))],
        "tsv" => vec![Table(csv(&utf8(bytes), Some('\t')))],
        "md" | "markdown" => markdown(&utf8(bytes)),
        "html" | "htm" => html(&utf8(bytes)),
        "rtf" => rtf(&utf8(bytes)),
        "txt" | "log" => utf8(bytes).split('\n').map(|l| para(vec![Span { text: l.trim_end().into(), ..Default::default() }])).collect(),
        _ => vec![Code(utf8(bytes))],
    };
    let doc = layout(blocks);
    export::build(&doc, &(0..doc.pages.len()).collect::<Vec<_>>(), &Default::default())
}

fn utf8(b: &[u8]) -> String {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    // Si no es UTF-8 casi seguro es Latin-1, donde cada byte es su carácter.
    let s = std::str::from_utf8(b).map(str::to_owned).unwrap_or_else(|_| b.iter().map(|c| *c as char).collect());
    s.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ")
}

struct Flow {
    doc: Doc,
    size: (f32, f32),
    y: f32,
}
const M: f32 = 62.0;

impl Flow {
    fn page(&mut self) {
        let p = self.doc.blank(self.size.0, self.size.1);
        self.doc.pages.push(p);
        self.y = M;
    }
    fn room(&mut self, h: f32) {
        if self.y + h > self.size.1 - M && self.y > M {
            self.page();
        }
    }
    fn push(&mut self, rect: [f32; 4], kind: Kind) {
        let id = self.doc.id();
        self.doc.pages.last_mut().unwrap().elements.push(Element::new(id, rect, kind));
    }
    fn text(&mut self, x: f32, y: f32, text: String, style: TextStyle) {
        // Ancho de sobra: el corte de línea ya está resuelto acá.
        self.push([x, y, 4000.0, style.size * style.line], Kind::Text { text, style });
    }
    fn rect(&mut self, r: [f32; 4], c: Rgb) {
        self.push(r, Kind::Shape { shape: ShapeKind::Rect, stroke: None, width: 0.0, fill: Some(c), flip: false });
    }

    fn spans(&mut self, spans: &[Span], size: f32, all_bold: bool, align: Align, left: f32) {
        let max = self.size.0 - M - left;
        let style = |s: &Span| TextStyle {
            font: if s.mono { join("Liberation Mono", s.bold, s.italic) } else { join("Liberation Sans", s.bold || all_bold, s.italic) },
            size: if s.mono { size * 0.92 } else { size },
            color: if s.link { [26, 92, 200] } else { [28, 30, 36] },
            line: 1.0,
            ..Default::default()
        };
        // Palabras medidas, con su estilo.
        let mut lines: Vec<Vec<(String, usize, f32)>> = vec![vec![]];
        let mut w = 0.0;
        for (i, s) in spans.iter().enumerate() {
            let st = style(s);
            let face = fonts::face(&st.font);
            for (k, part) in s.text.split('\n').enumerate() {
                if k > 0 {
                    lines.push(vec![]);
                    w = 0.0;
                }
                for word in part.split_inclusive(' ') {
                    for piece in fonts::wrap(&face, st.size, word, max) {
                        let ww = fonts::width(&face, st.size, &piece);
                        let bare = fonts::width(&face, st.size, piece.trim_end());
                        if w + bare > max && w > 0.0 {
                            lines.push(vec![]);
                            w = 0.0;
                        }
                        w += ww;
                        match lines.last_mut().unwrap().last_mut() {
                            Some(l) if l.1 == i => { l.0.push_str(&piece); l.2 += ww }
                            _ => lines.last_mut().unwrap().push((piece, i, ww)),
                        }
                    }
                }
            }
        }
        let lh = size * 1.42;
        for l in lines {
            self.room(lh);
            let w: f32 = l.iter().map(|p| p.2).sum();
            let mut x = left + match align {
                Align::Left => 0.0,
                Align::Center => (max - w) / 2.0,
                Align::Right => max - w,
            };
            for (t, i, w) in l {
                let st = style(&spans[i]);
                let y = self.y + (size - st.size);
                if !t.trim().is_empty() {
                    self.text(x, y, t.trim_end().into(), st);
                }
                x += w;
            }
            self.y += lh;
        }
    }

    fn table(&mut self, rows: Vec<Vec<String>>) {
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        if cols == 0 {
            return;
        }
        let (size, pad) = (if cols > 8 { 7.0 } else { 9.0 }, 5.0);
        let (reg, bold) = (fonts::face("Liberation Sans"), fonts::face("Liberation Sans Bold"));
        let mut natural = vec![24.0f32; cols];
        for r in rows.iter().take(400) {
            for (c, t) in r.iter().enumerate() {
                natural[c] = natural[c].max(fonts::width(&bold, size, t) + pad * 2.0 + 2.0);
            }
        }
        let avail = self.size.0 - 2.0 * M;
        // Las columnas chicas mantienen su ancho; las grandes se reparten lo que queda.
        let mut w = natural.clone();
        let total: f32 = w.iter().sum();
        if total > avail {
            let fair = avail / cols as f32;
            let fixed: f32 = natural.iter().filter(|n| **n <= fair).sum();
            let rest: f32 = natural.iter().filter(|n| **n > fair).sum();
            for (w, n) in w.iter_mut().zip(&natural) {
                if *n > fair { *w = n * (avail - fixed) / rest }
            }
        } else if total > avail * 0.6 {
            w.iter_mut().for_each(|w| *w *= avail / total);
        }
        let full: f32 = w.iter().sum();
        self.y += 4.0;
        for (i, r) in rows.iter().enumerate() {
            let face = if i == 0 { &bold } else { &reg };
            let cells: Vec<Vec<String>> = r.iter().enumerate().map(|(c, t)| fonts::wrap(face, size, t, w[c] - pad * 2.0)).collect();
            let lh = size * 1.3;
            let max_lines = ((self.size.1 - 2.0 * M) / lh) as usize - 2;
            let h = cells.iter().map(|c| c.len().min(max_lines)).max().unwrap_or(1) as f32 * lh + pad * 1.6;
            self.room(h);
            if i == 0 {
                self.rect([M, self.y, full, h], [236, 238, 243]);
            }
            let mut x = M;
            for (c, lines) in cells.into_iter().enumerate() {
                for (k, l) in lines.into_iter().take(max_lines).enumerate().filter(|(_, l)| !l.is_empty()) {
                    let st = TextStyle { font: join("Liberation Sans", i == 0, false), size, line: 1.0, color: [28, 30, 36], ..Default::default() };
                    self.text(x + pad, self.y + pad * 0.8 + k as f32 * lh, l, st);
                }
                x += w[c];
            }
            self.y += h;
            self.rect([M, self.y - 0.25, full, 0.5], [205, 208, 216]);
        }
        self.y += 12.0;
    }
}

/// Diagrama los bloques en hojas A4, apaisadas si hay una tabla ancha.
pub fn layout(blocks: Vec<Block>) -> Doc {
    let wide = blocks.iter().any(|b| matches!(b, Table(r) if r.iter().map(|r| r.len()).max().unwrap_or(0) > 7));
    let mut f = Flow { doc: Doc::new("doc"), size: if wide { (A4.1, A4.0) } else { A4 }, y: M };
    f.page();
    for b in blocks {
        match b {
            Text { spans, level, align, bullet, indent } => {
                let size = [10.5, 23.0, 18.0, 14.5, 12.5, 11.0, 10.5][level.min(6) as usize];
                if spans.iter().all(|s| s.text.trim().is_empty()) {
                    f.y += size * 0.9;
                    continue;
                }
                if level > 0 {
                    // Un título no queda solo al pie de la hoja.
                    f.room(size * 4.0);
                    if f.y > M { f.y += size * 0.6 }
                }
                let left = M + indent as f32 * 16.0 + if bullet.is_some() { 16.0 } else { 0.0 };
                if let Some(b) = bullet {
                    f.room(size * 1.42);
                    let st = TextStyle { size, line: 1.0, ..Default::default() };
                    let w = fonts::width(&fonts::face(&st.font), size, &b);
                    f.text(left - w - 6.0, f.y, b, st);
                }
                f.spans(&spans, size, level > 0, align, left);
                f.y += if level > 0 { size * 0.25 } else { 3.5 };
            }
            Code(t) => {
                let size = 8.8;
                let face = fonts::face("Liberation Mono");
                for l in t.trim_end().split('\n') {
                    for l in fonts::wrap(&face, size, l, f.size.0 - 2.0 * M) {
                        f.room(size * 1.4);
                        if !l.trim().is_empty() {
                            f.text(M, f.y, l, TextStyle { font: "Liberation Mono".into(), size, line: 1.0, ..Default::default() });
                        }
                        f.y += size * 1.4;
                    }
                }
                f.y += 8.0;
            }
            Table(r) => f.table(r),
            Image(bytes) => {
                let Ok(a) = import::asset(String::new(), bytes, "") else { continue };
                let (max_w, max_h) = (f.size.0 - 2.0 * M, f.size.1 - 2.0 * M);
                let k = (max_w / a.w as f32).min(max_h / a.h as f32).min(0.75);
                let (w, h) = (a.w as f32 * k, a.h as f32 * k);
                f.room(h);
                let (x, y) = (M + (max_w - w) / 2.0, f.y);
                let asset = f.doc.add_asset(a);
                f.push([x, y, w, h], Kind::Image { asset });
                f.y += h + 8.0;
            }
            Rule => {
                f.y += 8.0;
                f.rect([M, f.y, f.size.0 - 2.0 * M, 0.7], [205, 208, 216]);
                f.y += 10.0;
            }
            Break => f.page(),
        }
    }
    f.doc
}

fn markdown(s: &str) -> Vec<Block> {
    use pulldown_cmark::{Event as E, HeadingLevel, Options, Parser, Tag, TagEnd};
    let mut out = vec![];
    let mut st = Span::default();
    let mut spans: Vec<Span> = vec![];
    let mut lists: Vec<Option<u64>> = vec![];
    let mut bullet = None;
    let (mut level, mut code) = (0u8, None::<String>);
    let mut table: Option<Vec<Vec<String>>> = None;
    let mut cell = String::new();
    fn flush(out: &mut Vec<Block>, spans: &mut Vec<Span>, bullet: &mut Option<String>, level: u8, depth: usize) {
        if !spans.is_empty() {
            out.push(Text { spans: std::mem::take(spans), level, align: Align::Left, bullet: bullet.take(), indent: depth.saturating_sub(1) as u8 });
        }
    }
    for e in Parser::new_ext(s, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS) {
        match e {
            E::Start(Tag::Heading { level: l, .. }) => {
                level = match l { HeadingLevel::H1 => 1, HeadingLevel::H2 => 2, HeadingLevel::H3 => 3, HeadingLevel::H4 => 4, HeadingLevel::H5 => 5, _ => 6 }
            }
            E::End(TagEnd::Heading(_)) => { flush(&mut out, &mut spans, &mut bullet, level, 0); level = 0 }
            E::End(TagEnd::Paragraph) => flush(&mut out, &mut spans, &mut bullet, 0, lists.len()),
            E::Start(Tag::List(n)) => { flush(&mut out, &mut spans, &mut bullet, 0, lists.len()); lists.push(n) }
            E::End(TagEnd::List(_)) => { lists.pop(); }
            E::Start(Tag::Item) => bullet = Some(match lists.last_mut() {
                Some(Some(n)) => { *n += 1; format!("{}.", *n - 1) }
                _ => "•".into(),
            }),
            E::End(TagEnd::Item) => flush(&mut out, &mut spans, &mut bullet, 0, lists.len()),
            E::TaskListMarker(done) => bullet = Some(if done { "[x]" } else { "[ ]" }.into()),
            E::Start(Tag::Strong) => st.bold = true,
            E::End(TagEnd::Strong) => st.bold = false,
            E::Start(Tag::Emphasis) => st.italic = true,
            E::End(TagEnd::Emphasis) => st.italic = false,
            E::Start(Tag::Link { .. }) => st.link = true,
            E::End(TagEnd::Link) => st.link = false,
            E::Start(Tag::CodeBlock(_)) => code = Some(String::new()),
            E::End(TagEnd::CodeBlock) => out.extend(code.take().map(Code)),
            E::Start(Tag::Table(_)) => table = Some(vec![]),
            E::End(TagEnd::Table) => out.extend(table.take().map(Table)),
            E::Start(Tag::TableHead | Tag::TableRow) => if let Some(t) = &mut table { t.push(vec![]) },
            E::End(TagEnd::TableCell) => if let Some(r) = table.as_mut().and_then(|t| t.last_mut()) { r.push(std::mem::take(&mut cell)) },
            E::Rule => out.push(Rule),
            E::Text(t) | E::Code(t) if table.is_some() => cell.push_str(&t),
            E::Text(t) => match &mut code {
                Some(c) => c.push_str(&t),
                None => spans.push(Span { text: t.into_string(), ..st.clone() }),
            },
            E::Code(t) => spans.push(Span { text: t.into_string(), mono: true, ..st.clone() }),
            E::SoftBreak => spans.push(Span { text: " ".into(), ..st.clone() }),
            E::HardBreak => spans.push(Span { text: "\n".into(), ..st.clone() }),
            _ => {}
        }
    }
    flush(&mut out, &mut spans, &mut bullet, 0, 0);
    out
}

fn entity(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(j) = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(j, _)| j) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..j];
        let c = match name {
            "nbsp" => Some(' '), "lt" => Some('<'), "gt" => Some('>'), "amp" => Some('&'), "quot" => Some('"'), "apos" => Some('\''),
            "aacute" => Some('á'), "eacute" => Some('é'), "iacute" => Some('í'), "oacute" => Some('ó'), "uacute" => Some('ú'), "ntilde" => Some('ñ'),
            "Aacute" => Some('Á'), "Eacute" => Some('É'), "Iacute" => Some('Í'), "Oacute" => Some('Ó'), "Uacute" => Some('Ú'), "Ntilde" => Some('Ñ'),
            "uuml" => Some('ü'), "iquest" => Some('¿'), "iexcl" => Some('¡'), "copy" => Some('©'), "reg" => Some('®'), "euro" => Some('€'),
            "mdash" => Some('—'), "ndash" => Some('–'), "hellip" => Some('…'), "laquo" => Some('«'), "raquo" => Some('»'), "deg" => Some('°'),
            "ldquo" => Some('“'), "rdquo" => Some('”'), "lsquo" => Some('‘'), "rsquo" => Some('’'), "bull" => Some('•'), "middot" => Some('·'),
            n => n.strip_prefix("#x").or(n.strip_prefix("#X")).map(|h| u32::from_str_radix(h, 16)).or(n.strip_prefix('#').map(|d| d.parse())).and_then(|v| v.ok()).and_then(char::from_u32),
        };
        match c {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=j]),
        }
        rest = &rest[j + 1..];
    }
    out + rest
}

fn html(s: &str) -> Vec<Block> {
    let mut out = vec![];
    let mut st = Span::default();
    let mut spans: Vec<Span> = vec![];
    let mut lists: Vec<Option<u32>> = vec![];
    let mut bullet: Option<String> = None;
    let mut level = 0u8;
    let mut pre: Option<String> = None;
    let mut table: Option<Vec<Vec<String>>> = None;
    let mut rest = s;
    macro_rules! flush {
        () => {
            if spans.iter().any(|s| !s.text.trim().is_empty()) {
                out.push(Text { spans: std::mem::take(&mut spans), level, align: Align::Left, bullet: bullet.take(), indent: lists.len().saturating_sub(1) as u8 });
            }
            spans.clear();
        };
    }
    while !rest.is_empty() {
        let lt = rest.find('<').unwrap_or(rest.len());
        let text = entity(&rest[..lt]);
        if let Some(p) = &mut pre {
            p.push_str(&text);
        } else if !text.is_empty() {
            let mut t = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.starts_with(char::is_whitespace) && spans.last().is_some_and(|s| !s.text.ends_with(' ')) { t.insert(0, ' ') }
            if text.ends_with(char::is_whitespace) && !t.ends_with(' ') { t.push(' ') }
            let in_table = table.is_some();
            match table.as_mut().and_then(|t| t.last_mut()).and_then(|r| r.last_mut()) {
                Some(c) => c.push_str(&t),
                None if in_table => {}
                None if !t.trim().is_empty() || !spans.is_empty() => spans.push(Span { text: t, ..st.clone() }),
                None => {}
            }
        }
        rest = &rest[lt..];
        if rest.is_empty() { break }
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |i| &rest[i + 3..]);
            continue;
        }
        let gt = rest.find('>').unwrap_or(rest.len() - 1);
        let tag = &rest[1..gt.max(1)];
        rest = &rest[(gt + 1).min(rest.len())..];
        let (open, tag) = tag.strip_prefix('/').map_or((true, tag), |t| (false, t));
        let name = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_lowercase();
        match name.as_str() {
            "script" | "style" | "head" | "svg" if open => {
                let end = format!("</{name}");
                let low = rest.to_ascii_lowercase();
                rest = low.find(&end).map_or("", |i| &rest[i..]);
            }
            "b" | "strong" => st.bold = open,
            "i" | "em" => st.italic = open,
            "code" | "kbd" | "tt" if pre.is_none() => st.mono = open,
            "a" => st.link = open,
            "br" => match &mut pre { Some(p) => p.push('\n'), None => spans.push(Span { text: "\n".into(), ..st.clone() }) },
            "hr" => { flush!(); out.push(Rule) }
            "pre" => if open { flush!(); pre = Some(String::new()) } else { out.extend(pre.take().map(Code)) },
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if open { flush!(); level = name.as_bytes()[1] - b'0' } else { flush!(); level = 0 }
            }
            "ul" | "ol" => { flush!(); if open { lists.push((name == "ol").then_some(0)) } else { lists.pop(); } }
            "li" => {
                flush!();
                if open {
                    bullet = Some(match lists.last_mut() { Some(Some(n)) => { *n += 1; format!("{n}.") } _ => "•".into() });
                }
            }
            "table" => { flush!(); if open { table = Some(vec![]) } else { out.extend(table.take().map(Table)) } }
            "tr" if open => if let Some(t) = &mut table { t.push(vec![]) },
            "td" | "th" if open => if let Some(r) = table.as_mut().and_then(|t| t.last_mut()) { r.push(String::new()) },
            "p" | "div" | "section" | "article" | "header" | "footer" | "blockquote" | "title" | "body" | "main" if table.is_none() => { flush!(); }
            _ => {}
        }
    }
    flush!();
    out
}

fn rtf(s: &str) -> Vec<Block> {
    let (mut out, mut st, mut spans) = (vec![], Span::default(), vec![]);
    let mut stack: Vec<(Span, bool)> = vec![];
    let mut skip = false;
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    let push = |spans: &mut Vec<Span>, st: &Span, c: char| match spans.last_mut() {
        Some(l) if l.bold == st.bold && l.italic == st.italic => l.text.push(c),
        _ => spans.push(Span { text: c.into(), ..st.clone() }),
    };
    while i < b.len() {
        match b[i] {
            '{' => stack.push((st.clone(), skip)),
            '}' => if let Some(x) = stack.pop() { (st, skip) = x },
            '\\' if i + 1 < b.len() => {
                i += 1;
                if b[i] == '\'' && i + 2 < b.len() {
                    let h: String = b[i + 1..i + 3].iter().collect();
                    if let (Ok(v), false) = (u8::from_str_radix(&h, 16), skip) { push(&mut spans, &st, v as char) }
                    i += 3;
                    continue;
                }
                if !b[i].is_ascii_alphabetic() {
                    match b[i] { '*' => skip = true, '~' if !skip => push(&mut spans, &st, ' '), c @ ('\\' | '{' | '}') if !skip => push(&mut spans, &st, c), _ => {} }
                    i += 1;
                    continue;
                }
                let a = i;
                while i < b.len() && b[i].is_ascii_alphabetic() { i += 1 }
                let word: String = b[a..i].iter().collect();
                let a = i;
                while i < b.len() && (b[i].is_ascii_digit() || (b[i] == '-' && i == a)) { i += 1 }
                let n: Option<i32> = b[a..i].iter().collect::<String>().parse().ok();
                if i < b.len() && b[i] == ' ' { i += 1 }
                match word.as_str() {
                    "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "header" | "footer" | "generator" => skip = true,
                    "b" => st.bold = n != Some(0),
                    "i" => st.italic = n != Some(0),
                    "plain" => st = Span::default(),
                    "par" | "line" if !skip => out.push(para(std::mem::take(&mut spans))),
                    "page" if !skip => { out.push(para(std::mem::take(&mut spans))); out.push(Break) }
                    "tab" if !skip => (0..4).for_each(|_| push(&mut spans, &st, ' ')),
                    "u" if !skip => {
                        if let Some(c) = n.and_then(|n| char::from_u32(if n < 0 { n + 65536 } else { n } as u32)) { push(&mut spans, &st, c) }
                        // El carácter que sigue es el reemplazo para lectores viejos.
                        if i < b.len() && b[i] == '\\' && b.get(i + 1) == Some(&'\'') { i += 4 } else if i < b.len() && b[i] == '?' { i += 1 }
                    }
                    _ => {}
                }
                continue;
            }
            '\n' => {}
            c if !skip => push(&mut spans, &st, c),
            _ => {}
        }
        i += 1;
    }
    out.push(para(spans));
    out
}

fn csv(s: &str, sep: Option<char>) -> Vec<Vec<String>> {
    let first = s.lines().next().unwrap_or("");
    let sep = sep.unwrap_or_else(|| *[',', ';', '|'].iter().max_by_key(|c| first.matches(**c).count()).unwrap());
    let (mut rows, mut cell, mut quoted) = (vec![vec![]], String::new(), false);
    let mut it = s.trim_end().chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => { cell.push('"'); it.next(); }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => rows.last_mut().unwrap().push(std::mem::take(&mut cell)),
            '\n' if !quoted => { rows.last_mut().unwrap().push(std::mem::take(&mut cell)); rows.push(vec![]) }
            c => cell.push(c),
        }
    }
    rows.last_mut().unwrap().push(cell);
    rows
}

fn sheet(bytes: &[u8]) -> Res<Vec<Block>> {
    use calamine::Reader;
    let mut wb = calamine::open_workbook_auto_from_rs(Cursor::new(bytes.to_vec())).unread("No pude leer el archivo")?;
    let names = wb.sheet_names();
    let mut out = vec![];
    for n in &names {
        let Ok(r) = wb.worksheet_range(n) else { continue };
        if r.is_empty() { continue }
        if !out.is_empty() { out.push(Break) }
        if names.len() > 1 {
            out.push(Text { spans: vec![Span { text: n.clone(), ..Default::default() }], level: 2, align: Align::Left, bullet: None, indent: 0 });
        }
        out.push(Table(r.rows().map(|r| r.iter().map(|c| c.to_string()).collect()).collect()));
    }
    if out.is_empty() { Err("La planilla está vacía".into()) } else { Ok(out) }
}

fn zip_read(z: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let mut v = vec![];
    // Tope contra archivos comprimidos maliciosos.
    z.by_name(name).ok()?.take(200 << 20).read_to_end(&mut v).ok()?;
    Some(v)
}

fn attr(e: &BytesStart, name: &str) -> Option<String> {
    e.attributes().flatten().find(|a| a.key.as_ref() == name).map(|a| entity(&a.value))
}

/// Recorre un XML avisando `(nombre, etiqueta, abre, cierra)` y el texto.
fn walk(xml: &[u8], mut on: impl FnMut(Node)) -> Res<()> {
    let mut r = quick_xml::Reader::from_reader(xml);
    r.config_mut().check_end_names = false;
    let mut buf = vec![];
    loop {
        match r.read_event_into(&mut buf).unread("No pude leer el documento")? {
            Event::Start(e) => on(Node::Open(e.name().as_ref(), &e)),
            Event::Empty(e) => {
                let n = e.name().as_ref().to_string();
                on(Node::Open(&n, &e));
                on(Node::Close(&n));
            }
            Event::End(e) => on(Node::Close(e.name().as_ref())),
            Event::Text(t) => on(Node::Text(&entity(&t))),
            Event::GeneralRef(t) => on(Node::Text(&entity(&format!("&{};", &*t)))),
            Event::Eof => return Ok(()),
            _ => {}
        }
        buf.clear();
    }
}
enum Node<'a> {
    Open(&'a str, &'a BytesStart<'a>),
    Close(&'a str),
    Text(&'a str),
}

fn docx(bytes: &[u8]) -> Res<Vec<Block>> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unread("No pude leer el Word")?;
    let xml = zip_read(&mut z, "word/document.xml").ok_or("El Word no tiene contenido")?;
    let mut rels = HashMap::new();
    if let Some(r) = zip_read(&mut z, "word/_rels/document.xml.rels") {
        walk(&r, |n| if let Node::Open("Relationship", e) = n {
            if let (Some(i), Some(t)) = (attr(e, "Id"), attr(e, "Target")) { rels.insert(i, t); }
        })?;
    }
    let mut out: Vec<Block> = vec![];
    let mut images: Vec<(usize, String)> = vec![];
    let (mut spans, mut st) = (vec![], Span::default());
    let (mut level, mut align, mut bullet, mut indent) = (0u8, Align::Left, None, 0u8);
    let (mut in_text, mut in_run) = (false, false);
    let mut table: Vec<Vec<Vec<String>>> = vec![];
    walk(&xml, |n| match n {
        Node::Open(name, e) => {
            let on = || attr(e, "w:val").is_none_or(|v| v != "0" && v != "false");
            match name {
                "w:p" => { spans.clear(); level = 0; align = Align::Left; bullet = None; indent = 0 }
                "w:pStyle" => {
                    let v = attr(e, "w:val").unwrap_or_default().to_lowercase();
                    level = if v == "title" || v.starts_with("ttulo") && !v.ends_with(|c: char| c.is_ascii_digit()) { 1 }
                        else if v.starts_with("heading") || v.starts_with("ttulo") || v.starts_with("titulo") {
                            v.chars().last().and_then(|c| c.to_digit(10)).unwrap_or(1) as u8
                        } else { 0 };
                }
                "w:jc" if !in_run => align = match attr(e, "w:val").as_deref() { Some("center") => Align::Center, Some("right" | "end") => Align::Right, _ => Align::Left },
                "w:numPr" => bullet = Some("•".to_string()),
                "w:ilvl" => indent = attr(e, "w:val").and_then(|v| v.parse().ok()).unwrap_or(0),
                "w:r" => { in_run = true; st = Span::default() }
                "w:b" if in_run => st.bold = on(),
                "w:i" if in_run => st.italic = on(),
                "w:t" => in_text = true,
                "w:tab" if in_run => spans.push(Span { text: "    ".into(), ..st.clone() }),
                "w:br" if attr(e, "w:type").as_deref() == Some("page") => {
                    if table.is_empty() { out.push(para(std::mem::take(&mut spans))); out.push(Break) }
                }
                "w:br" => spans.push(Span { text: "\n".into(), ..st.clone() }),
                "a:blip" => if let Some(t) = attr(e, "r:embed").and_then(|i| rels.get(&i)) { images.push((out.len(), t.clone())) },
                "w:tbl" => table.push(vec![]),
                "w:tr" => if let Some(t) = table.last_mut() { t.push(vec![]) },
                "w:tc" => if let Some(r) = table.last_mut().and_then(|t| t.last_mut()) { r.push(String::new()) },
                _ => {}
            }
        }
        Node::Text(t) if in_text => spans.push(Span { text: t.into(), ..st.clone() }),
        Node::Text(_) => {}
        Node::Close(name) => match name {
            "w:t" => in_text = false,
            "w:r" => in_run = false,
            "w:p" => match table.last_mut().and_then(|t| t.last_mut()).and_then(|r| r.last_mut()) {
                Some(c) => {
                    if !c.is_empty() { c.push('\n') }
                    spans.drain(..).for_each(|s| c.push_str(&s.text));
                }
                None => out.push(Text { spans: std::mem::take(&mut spans), level, align, bullet: bullet.take(), indent }),
            },
            "w:tbl" => if let Some(t) = table.pop() {
                match table.last_mut().and_then(|t| t.last_mut()).and_then(|r| r.last_mut()) {
                    Some(c) => c.push_str(&t.into_iter().flatten().collect::<Vec<_>>().join(" ")),
                    None => out.push(Table(t)),
                }
            },
            _ => {}
        },
    })?;
    for (at, t) in images.into_iter().rev() {
        if let Some(b) = zip_read(&mut z, &format!("word/{}", t.trim_start_matches("/word/"))) {
            out.insert(at.min(out.len()), Image(b));
        }
    }
    Ok(out)
}

fn odt(bytes: &[u8]) -> Res<Vec<Block>> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unread("No pude leer el documento")?;
    let xml = zip_read(&mut z, "content.xml").ok_or("El documento no tiene contenido")?;
    let mut styles: HashMap<String, (bool, bool)> = HashMap::new();
    let mut style = String::new();
    let mut out: Vec<Block> = vec![];
    let mut images: Vec<(usize, String)> = vec![];
    let (mut spans, mut st, mut stack): (Vec<Span>, Span, Vec<Span>) = (vec![], Span::default(), vec![]);
    let (mut level, mut depth, mut inside, mut first) = (0u8, 0u8, 0u32, false);
    let mut table: Option<Vec<Vec<String>>> = None;
    walk(&xml, |n| match n {
        Node::Open(name, e) => match name {
            "style:style" => style = attr(e, "style:name").unwrap_or_default(),
            "style:text-properties" => {
                styles.insert(style.clone(), (attr(e, "fo:font-weight").as_deref() == Some("bold"), attr(e, "fo:font-style").as_deref() == Some("italic")));
            }
            "text:p" | "text:h" => {
                inside += 1;
                level = if name == "text:h" { attr(e, "text:outline-level").and_then(|v| v.parse().ok()).unwrap_or(1) } else { 0 };
                let s = attr(e, "text:style-name").and_then(|s| styles.get(&s)).copied().unwrap_or_default();
                st = Span { bold: s.0, italic: s.1, ..Default::default() };
            }
            "text:span" => {
                stack.push(st.clone());
                let s = attr(e, "text:style-name").and_then(|s| styles.get(&s)).copied().unwrap_or_default();
                st.bold |= s.0;
                st.italic |= s.1;
            }
            "text:s" | "text:tab" => spans.push(Span { text: " ".into(), ..st.clone() }),
            "text:line-break" => spans.push(Span { text: "\n".into(), ..st.clone() }),
            "text:list" => depth += 1,
            "text:list-item" => first = true,
            "draw:image" => if let Some(h) = attr(e, "xlink:href") { images.push((out.len(), h)) },
            "table:table" => table = Some(vec![]),
            "table:table-row" => if let Some(t) = &mut table { t.push(vec![]) },
            "table:table-cell" => if let Some(r) = table.as_mut().and_then(|t| t.last_mut()) { r.push(String::new()) },
            _ => {}
        },
        Node::Text(t) if inside > 0 => spans.push(Span { text: t.into(), ..st.clone() }),
        Node::Text(_) => {}
        Node::Close(name) => match name {
            "text:span" => st = stack.pop().unwrap_or_default(),
            "text:list" => depth = depth.saturating_sub(1),
            "text:p" | "text:h" => {
                inside = inside.saturating_sub(1);
                match table.as_mut().and_then(|t| t.last_mut()).and_then(|r| r.last_mut()) {
                    Some(c) => spans.drain(..).for_each(|s| c.push_str(&s.text)),
                    None => {
                        let bullet = (depth > 0 && std::mem::take(&mut first)).then(|| "•".to_string());
                        out.push(Text { spans: std::mem::take(&mut spans), level, align: Align::Left, bullet, indent: depth.saturating_sub(1) });
                    }
                }
            }
            "table:table" => out.extend(table.take().map(Table)),
            _ => {}
        },
    })?;
    for (at, h) in images.into_iter().rev() {
        if let Some(b) = zip_read(&mut z, &h) { out.insert(at.min(out.len()), Image(b)) }
    }
    Ok(out)
}
