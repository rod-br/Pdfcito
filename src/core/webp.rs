//! WebP con pérdida: un cuadro VP8 (RFC 6386) dentro de un RIFF (RFC 9649).
//!
//! Para cada bloque prueba las predicciones, rehace lo que va a ver quien abra el archivo y se
//! queda con la que da menos error por bit. Las probabilidades se eligen al final, ya con todo medido.
mod tables;

use super::{Msg, Res};
use image::{DynamicImage, GrayImage, ImageFormat, RgbaImage};
use std::io::Cursor;
use std::sync::LazyLock;
use tables::{AC, DC, KEEP, START, SUB};

/// Lado máximo de un WebP, en píxeles.
const MAX: u32 = 16383;

/// De 1 a 99 con pérdida; en 100, idéntica a la original.
pub fn encode(img: &DynamicImage, quality: u8) -> Res<Vec<u8>> {
    if img.width().max(img.height()) > MAX { return Err(format!("Un WebP llega hasta {MAX} píxeles de lado. Achicala antes de convertir.")) }
    if quality >= 100 { return exact(img) }
    let mut px = img.to_rgba8();
    let clear = px.pixels().any(|p| p.0[3] < 255);
    let mut body = b"WEBP".to_vec();
    if clear {
        let size = |v: u32| (v - 1).to_le_bytes();
        let (w, h) = (size(px.width()), size(px.height()));
        chunk(&mut body, b"VP8X", &[0x10, 0, 0, 0, w[0], w[1], w[2], h[0], h[1], h[2]]);
        // La transparencia va aparte: la misma compresión de un WebP sin pérdida, sin su encabezado.
        let f = exact(&GrayImage::from_fn(px.width(), px.height(), |x, y| image::Luma([px.get_pixel(x, y).0[3]])).into())?;
        let end = 20 + u32::from_le_bytes([f[16], f[17], f[18], f[19]]) as usize;
        chunk(&mut body, b"ALPH", &[&[1], &f[25..end]].concat());
        let row = px.width() as usize * 4;
        bleed(&mut px, row);
    }
    chunk(&mut body, b"VP8 ", &Coder::new(&px, quality).run(true)?);
    let mut out = vec![];
    chunk(&mut out, b"RIFF", &body);
    Ok(out)
}
fn exact(img: &DynamicImage) -> Res<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    img.write_to(&mut out, ImageFormat::WebP).msg("No pude crear el WebP")?;
    Ok(out.into_inner())
}
/// Lo que no se ve copia el color visible más cercano: así no gasta bits ni ensucia los bordes.
fn bleed(px: &mut [u8], row: usize) {
    let mut last = None;
    for y in 0..px.len() / row {
        let at = y * row;
        let line = &mut px[at..at + row];
        match line.chunks(4).position(|p| p[3] > 0) {
            Some(i) => {
                let mut near = [line[i * 4], line[i * 4 + 1], line[i * 4 + 2]];
                for p in line.chunks_mut(4) {
                    if p[3] == 0 { p[..3].copy_from_slice(&near) } else { near.copy_from_slice(&p[..3]) }
                }
                if last.is_none() { for t in 0..y { px.copy_within(at..at + row, t * row) } }
                last = Some(at);
            }
            None => if let Some(l) = last { px.copy_within(l..l + row, at) },
        }
    }
}
fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
    out.extend(tag);
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    if body.len() % 2 == 1 { out.push(0) }
}

/// Coeficientes de un bloque, ya cuantizados y en zigzag.
type Levels = [i16; 16];
const ZIGZAG: [usize; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
const ZONE: [usize; 16] = [0, 1, 2, 3, 6, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 7];
/// Hasta dónde llega un bloque: la posición después del último que no es cero.
fn end(lv: &Levels) -> usize {
    lv.iter().rposition(|v| *v != 0).map_or(0, |i| i + 1)
}

// Los árboles de la norma: positivo, a qué par saltar; negativo o cero, una hoja.
const Y_TREE: [i8; 8] = [-4, 2, 4, 6, 0, -1, -2, -3];
const Y_PROBS: [u8; 4] = [145, 156, 163, 128];
const UV_TREE: [i8; 6] = [0, 2, -1, 4, -2, -3];
const UV_PROBS: [u8; 3] = [142, 114, 183];
const SUB_TREE: [i8; 18] = [0, 2, -1, 4, -2, 6, 8, 12, -3, 10, -5, -6, -4, 14, -7, 16, -8, -9];
/// El modo entero que más se parece a cada uno de los de 4x4.
const LIKE: [u8; 4] = [0, 2, 3, 1];
const SPLIT: u8 = 4;

/// El camino hasta una hoja: qué probabilidad mira cada paso y para dónde dobla.
fn path(tree: &[i8], leaf: u8) -> Vec<(usize, bool)> {
    let spot = |t: i8| tree.iter().position(|v| *v == t).unwrap();
    let mut i = spot(-(leaf as i8));
    let mut out = vec![(i / 2, i % 2 == 1)];
    while i > 1 {
        i = spot((i & !1) as i8);
        out.push((i / 2, i % 2 == 1));
    }
    out.reverse();
    out
}

/// Cuánto cuesta un sí o un no, en 1/256 de bit.
fn cost(p: u8, bit: bool) -> u32 {
    static BITS: LazyLock<Vec<u32>> = LazyLock::new(|| (0..257).map(|p| (-(p.max(1) as f64 / 256.0).log2() * 256.0).round() as u32).collect());
    BITS[if bit { 256 - p as usize } else { p as usize }]
}
fn costs(tree: &[i8], probs: &[u8], leaves: u8) -> Vec<u32> {
    (0..leaves).map(|l| path(tree, l).into_iter().map(|(i, b)| cost(probs[i], b)).sum()).collect()
}
static Y_COST: LazyLock<Vec<u32>> = LazyLock::new(|| costs(&Y_TREE, &Y_PROBS, 5));
static UV_COST: LazyLock<Vec<u32>> = LazyLock::new(|| costs(&UV_TREE, &UV_PROBS, 4));
/// Por modo de arriba, modo de la izquierda y modo elegido.
static SUB_COST: LazyLock<Vec<Vec<u32>>> = LazyLock::new(|| SUB.chunks(9).map(|p| costs(&SUB_TREE, p, 10)).collect());

/// Categorías de los valores grandes: desde cuánto y con qué probabilidad va cada bit que sobra.
const BIG: [(usize, &[u8]); 6] = [
    (5, &[159]), (7, &[165, 145]), (11, &[173, 148, 140]), (19, &[176, 155, 140, 135]),
    (35, &[180, 157, 141, 134, 130]), (67, &[254, 254, 243, 230, 196, 177, 153, 140, 133, 130, 129]),
];
const TOP: i32 = 2047;
/// Para cada valor, su casillero de precio y lo que suman el signo y los bits que sobran.
static VALUES: LazyLock<Vec<(usize, u32)>> = LazyLock::new(|| {
    (0..=TOP as usize).map(|v| match BIG.iter().rposition(|c| v >= c.0) {
        None => (v, if v > 0 { 256 } else { 0 }),
        Some(k) => {
            let (from, probs) = BIG[k];
            (5 + k, 256 + probs.iter().rev().enumerate().map(|(i, p)| cost(*p, (v - from) >> i & 1 == 1)).sum::<u32>())
        }
    }).collect()
});
fn slot(kind: usize, n: usize, near: usize) -> usize {
    (kind * 8 + ZONE[n]) * 3 + near
}

/// Lo que sale cada valor según dónde está y qué tiene cerca.
struct Prices(Vec<[u32; 13]>);
const STOP: usize = 11;
const GO: usize = 12;
impl Prices {
    fn new(probs: &[u8]) -> Self {
        Self(probs.chunks(11).map(|p| {
            let c = |i: usize, b: bool| cost(p[i], b);
            let big = c(1, true) + c(2, true);
            let (low, high) = (big + c(3, false), big + c(3, true));
            let (mid, wide) = (high + c(6, false), high + c(6, true));
            [
                c(1, false), c(1, true) + c(2, false), low + c(4, false), low + c(4, true) + c(5, false), low + c(4, true) + c(5, true),
                mid + c(7, false), mid + c(7, true),
                wide + c(8, false) + c(9, false), wide + c(8, false) + c(9, true), wide + c(8, true) + c(10, false), wide + c(8, true) + c(10, true),
                c(0, false), c(0, true),
            ]
        }).collect())
    }
    fn block(&self, kind: usize, mut near: usize, first: usize, lv: &Levels) -> u32 {
        let end = end(lv);
        if end <= first { return self.0[slot(kind, first, near)][STOP] }
        let (mut sum, mut asks) = (0, true);
        for n in first..end {
            let t = &self.0[slot(kind, n, near)];
            let v = lv[n].unsigned_abs() as usize;
            let (k, more) = VALUES[v];
            sum += t[k] + more + if asks { t[GO] } else { 0 };
            (asks, near) = (v > 0, v.min(2));
        }
        if end < 16 { sum += self.0[slot(kind, end, near)][STOP] }
        sum
    }
}

/// Los coeficientes anotados pregunta por pregunta, para escribirlos cuando estén las probabilidades.
struct Notes { asks: Vec<u16>, seen: Vec<[u32; 2]> }
const YES: u16 = 1 << 15;
const FIXED: u16 = 1 << 14;
impl Notes {
    fn ask(&mut self, i: usize, bit: bool) {
        self.asks.push(i as u16 | if bit { YES } else { 0 });
        self.seen[i][bit as usize] += 1;
    }
    fn fixed(&mut self, p: u8, bit: bool) {
        self.asks.push(p as u16 | FIXED | if bit { YES } else { 0 });
    }
    /// Devuelve si el bloque tiene algo.
    fn block(&mut self, kind: usize, mut near: usize, first: usize, lv: &Levels) -> bool {
        let stop = end(lv).max(first);
        let mut asks = true;
        for n in first..stop {
            let s = slot(kind, n, near) * 11;
            if asks { self.ask(s, true) }
            let v = lv[n].unsigned_abs() as usize;
            (asks, near) = (v > 0, v.min(2));
            self.ask(s + 1, v > 0);
            if v == 0 { continue }
            self.ask(s + 2, v > 1);
            if v > 1 { self.ask(s + 3, v > 4) }
            match v {
                1 => {}
                2..=4 => {
                    self.ask(s + 4, v > 2);
                    if v > 2 { self.ask(s + 5, v > 3) }
                }
                _ => {
                    let k = BIG.iter().rposition(|c| v >= c.0).unwrap();
                    self.ask(s + 6, k > 1);
                    if k > 1 { self.ask(s + 8, k > 3) }
                    self.ask(s + [7, 9, 10][k / 2], k % 2 == 1);
                    let (from, probs) = BIG[k];
                    for (i, p) in probs.iter().enumerate() { self.fixed(*p, (v - from) >> (probs.len() - 1 - i) & 1 == 1) }
                }
            }
            self.fixed(128, lv[n] < 0);
        }
        if stop < 16 { self.ask(slot(kind, stop, near) * 11, false) }
        stop > first
    }
    /// Las probabilidades que mejor le van a esta imagen, y cuáles conviene avisar que cambiaron.
    fn settle(&self) -> (Vec<u8>, Vec<bool>) {
        self.seen.iter().enumerate().map(|(i, [no, yes])| {
            let (was, all) = (START[i], *no as u64 + *yes as u64);
            if all == 0 { return (was, false) }
            let p = (255 - *yes as u64 * 255 / all).max(1) as u8;
            let sum = |p: u8| *no as u64 * cost(p, false) as u64 + *yes as u64 * cost(p, true) as u64;
            let gain = sum(was) + cost(KEEP[i], false) as u64 > sum(p) + 8 * 256 + cost(KEEP[i], true) as u64;
            (if gain { p } else { was }, gain)
        }).unzip()
    }
}

/// Codificador aritmético: cada pregunta gasta según lo esperable que era la respuesta.
struct Bits { out: Vec<u8>, range: u32, low: u32, room: u32 }
impl Bits {
    fn new() -> Self {
        Self { out: vec![], range: 255, low: 0, room: 24 }
    }
    fn put(&mut self, p: u8, bit: bool) {
        let split = 1 + (((self.range - 1) * p as u32) >> 8);
        if bit { (self.low, self.range) = (self.low + split, self.range - split) } else { self.range = split }
        while self.range < 128 {
            self.range <<= 1;
            if self.low >> 31 == 1 {
                // Me llevo uno.
                for b in self.out.iter_mut().rev() {
                    *b = b.wrapping_add(1);
                    if *b != 0 { break }
                }
            }
            self.low <<= 1;
            self.room -= 1;
            if self.room == 0 {
                self.out.push((self.low >> 24) as u8);
                (self.low, self.room) = (self.low & 0xff_ffff, 8);
            }
        }
    }
    fn num(&mut self, v: u32, bits: u32) {
        for i in (0..bits).rev() { self.put(128, v >> i & 1 == 1) }
    }
    fn walk(&mut self, path: &[(usize, bool)], probs: &[u8]) {
        for (i, b) in path { self.put(probs[*i], *b) }
    }
    fn done(mut self) -> Vec<u8> {
        self.num(0, 32);
        self.out
    }
}

/// Transformada de 4x4 y su vuelta. La vuelta es exacta: la norma dicta cada redondeo.
fn dct(d: &[i32; 16]) -> [i32; 16] {
    let (mut t, mut o) = ([0; 16], [0; 16]);
    for i in 0..4 {
        let r = &d[i * 4..i * 4 + 4];
        let (a, b, c, e) = ((r[0] + r[3]) * 8, (r[1] + r[2]) * 8, (r[1] - r[2]) * 8, (r[0] - r[3]) * 8);
        t[i * 4] = a + b;
        t[i * 4 + 1] = (c * 2217 + e * 5352 + 14500) >> 12;
        t[i * 4 + 2] = a - b;
        t[i * 4 + 3] = (e * 2217 - c * 5352 + 7500) >> 12;
    }
    for i in 0..4 {
        let (a, b, c, e) = (t[i] + t[12 + i], t[4 + i] + t[8 + i], t[4 + i] - t[8 + i], t[i] - t[12 + i]);
        o[i] = (a + b + 7) >> 4;
        o[4 + i] = ((c * 2217 + e * 5352 + 12000) >> 16) + (e != 0) as i32;
        o[8 + i] = (a - b + 7) >> 4;
        o[12 + i] = (e * 2217 - c * 5352 + 51000) >> 16;
    }
    o
}
fn undct(c: &[i32; 16]) -> [i32; 16] {
    let long = |v: i32| v + ((v * 20091) >> 16);
    let short = |v: i32| (v * 35468) >> 16;
    let turn = |p: [i32; 4]| {
        let (a, b) = (p[0] + p[2], p[0] - p[2]);
        let (c, d) = (short(p[1]) - long(p[3]), long(p[1]) + short(p[3]));
        [a + d, b + c, b - c, a - d]
    };
    let (mut t, mut o) = ([0; 16], [0; 16]);
    for i in 0..4 {
        let v = turn([c[i], c[4 + i], c[8 + i], c[12 + i]]);
        for j in 0..4 { t[j * 4 + i] = v[j] }
    }
    for j in 0..4 {
        let v = turn([t[j * 4], t[j * 4 + 1], t[j * 4 + 2], t[j * 4 + 3]]);
        for i in 0..4 { o[j * 4 + i] = (v[i] + 4) >> 3 }
    }
    o
}
/// Lo mismo para los 16 promedios de un macrobloque entero.
fn wht(d: &[i32; 16]) -> [i32; 16] {
    let (mut t, mut o) = ([0; 16], [0; 16]);
    for i in 0..4 {
        let r = &d[i * 4..i * 4 + 4];
        let (a, b, c, e) = ((r[0] + r[2]) * 4, (r[0] - r[2]) * 4, (r[1] - r[3]) * 4, (r[1] + r[3]) * 4);
        t[i * 4..i * 4 + 4].copy_from_slice(&[a + e + (a != 0) as i32, b + c, b - c, a - e]);
    }
    for i in 0..4 {
        let (a, b, c, e) = (t[i] + t[8 + i], t[i] - t[8 + i], t[4 + i] - t[12 + i], t[4 + i] + t[12 + i]);
        for (j, v) in [a + e, b + c, b - c, a - e].into_iter().enumerate() { o[j * 4 + i] = (v + (v < 0) as i32 + 3) >> 3 }
    }
    o
}
fn unwht(c: &[i32; 16]) -> [i32; 16] {
    let turn = |p: [i32; 4]| {
        let (a, b, c, d) = (p[0] + p[3], p[1] + p[2], p[1] - p[2], p[0] - p[3]);
        [a + b, c + d, a - b, d - c]
    };
    let (mut t, mut o) = ([0; 16], [0; 16]);
    for i in 0..4 {
        let v = turn([c[i], c[4 + i], c[8 + i], c[12 + i]]);
        for j in 0..4 { t[j * 4 + i] = v[j] }
    }
    for j in 0..4 {
        let v = turn([t[j * 4], t[j * 4 + 1], t[j * 4 + 2], t[j * 4 + 3]]);
        for i in 0..4 { o[j * 4 + i] = (v[i] + 3) >> 3 }
    }
    o
}

/// Pasos para el primer coeficiente y para el resto. `lean`: desde qué fracción (sobre 256) redondea para arriba, al revés.
struct Quant { step: [i32; 2], inv: [i32; 2], lean: [i32; 2] }
impl Quant {
    fn new(step: [i32; 2], lean: [i32; 2]) -> Self {
        Self { step, inv: step.map(|s| (1 << 17) / s), lean: lean.map(|b| b << 9) }
    }
    /// Los valores que se escriben y los que va a leer el otro lado.
    fn squash(&self, c: &[i32; 16], first: usize) -> (Levels, [i32; 16]) {
        let (mut lv, mut back) = ([0; 16], [0; 16]);
        for n in first..16 {
            let (i, k) = (ZIGZAG[n], (n > 0) as usize);
            let v = ((c[i].abs() * self.inv[k] + self.lean[k]) >> 17).min(TOP) * c[i].signum();
            (lv[n], back[i]) = (v as i16, v * self.step[k]);
        }
        (lv, back)
    }
}

/// Un plano como lo va a rehacer el lector, con el borde de arriba en 127 y el de la izquierda en 129.
struct Plane { row: usize, px: Vec<u8> }
impl Plane {
    fn new(w: usize, h: usize) -> Self {
        // Cuatro de más a la derecha: las diagonales miran hasta ahí.
        let row = w + 5;
        let mut px = vec![127; row * (h + 1)];
        px[row..].chunks_mut(row).for_each(|r| r[0] = 129);
        Self { row, px }
    }
    fn at(&self, x: usize, y: usize) -> usize {
        (y + 1) * self.row + x + 1
    }
    fn set(&mut self, x: usize, y: usize, n: usize, px: &[u8]) {
        for (j, r) in px.chunks(n).enumerate() {
            let at = self.at(x, y + j);
            self.px[at..at + n].copy_from_slice(r);
        }
    }
    /// Predicción de un cuadrado entero: promedio, lo de arriba, lo de la izquierda o el degradado de los dos.
    fn guess(&self, x: usize, y: usize, n: usize, mode: u8, out: &mut [u8]) {
        let (at, s) = (self.at(x, y), self.row);
        let up = &self.px[at - s..at - s + n];
        let side = |j: usize| self.px[at + j * s - 1];
        match mode {
            0 => {
                let (mut sum, mut all) = (0, 0);
                if y > 0 { (sum, all) = (up.iter().map(|v| *v as usize).sum(), n) }
                if x > 0 { (sum, all) = (sum + (0..n).map(|j| side(j) as usize).sum::<usize>(), all + n) }
                out.fill((sum + all / 2).checked_div(all).unwrap_or(128) as u8);
            }
            1 => out.chunks_mut(n).for_each(|r| r.copy_from_slice(up)),
            2 => out.chunks_mut(n).enumerate().for_each(|(j, r)| r.fill(side(j))),
            _ => {
                let corner = self.px[at - s - 1] as i32;
                for (j, r) in out.chunks_mut(n).enumerate() {
                    let d = side(j) as i32 - corner;
                    for (o, u) in r.iter_mut().zip(up) { *o = (*u as i32 + d).clamp(0, 255) as u8 }
                }
            }
        }
    }
    /// El borde de un bloque de 4x4: izquierda de abajo hacia arriba, esquina, y ocho de arriba.
    /// Los de la última columna miran siempre la fila de arriba del macrobloque.
    fn edge(&self, x: usize, y: usize) -> [i32; 13] {
        let (at, s) = (self.at(x, y), self.row);
        let far = if x % 16 == 12 { self.at(x, y & !15) } else { at } - s + 4;
        std::array::from_fn(|i| match i {
            0..=3 => self.px[at + (3 - i) * s - 1],
            4..=8 => self.px[at - s + i - 5],
            _ => self.px[far + i - 9],
        } as i32)
    }
}

/// Las diez predicciones de un bloque de 4x4.
fn sketch(mode: usize, e: &[i32; 13]) -> [u8; 16] {
    let two = |i: usize| (e[i] + e[i + 1] + 1) >> 1;
    let three = |i: usize| (e[i - 1] + 2 * e[i] + e[(i + 1).min(12)] + 2) >> 2;
    let (left, corner, up) = ([e[3], e[2], e[1], e[0]], e[4], &e[5..]);
    let px: [i32; 16] = std::array::from_fn(|k| {
        let (x, y) = (k % 4, k / 4);
        match mode {
            0 => (left.iter().sum::<i32>() + up[..4].iter().sum::<i32>() + 4) >> 3,
            1 => (left[y] + up[x] - corner).clamp(0, 255),
            2 => three(5 + x),
            3 => if y == 3 { (e[1] + 3 * e[0] + 2) >> 2 } else { three(3 - y) },
            4 => three(6 + x + y),
            5 => three(4 + x - y),
            6 => match (2 * x) as i32 - y as i32 {
                -3 => three(2),
                -2 => three(3),
                -1 => three(4),
                d if d % 2 == 0 => two(4 + d as usize / 2),
                d => three(5 + d as usize / 2),
            },
            7 => match (x, y) {
                (3, 2) => three(10),
                (3, 3) => three(11),
                _ if y % 2 == 0 => two(5 + x + y / 2),
                _ => three(6 + x + y / 2),
            },
            8 => match (2 * y) as i32 - x as i32 {
                -3 => three(6),
                -2 => three(5),
                -1 => three(4),
                d if d % 2 == 0 => two(3 - d as usize / 2),
                d => three(3 - d as usize / 2),
            },
            _ => match x + 2 * y {
                d if d > 5 => e[0],
                5 => (e[1] + 3 * e[0] + 2) >> 2,
                d if d % 2 == 0 => two(2 - d / 2),
                d => three(2 - d / 2),
            },
        }
    });
    px.map(|v| v as u8)
}

/// Lo que un macrobloque le deja a los vecinos: qué bloques tuvieron algo y con qué modo.
#[derive(Clone, Copy, Default)]
struct Edge { y: [bool; 4], uv: [[bool; 2]; 2], mean: bool, sub: [u8; 4] }

/// La luz de un macrobloque resuelta.
#[derive(Clone)]
struct Luma { mode: u8, sub: [u8; 16], modes: u32, means: Levels, rest: [Levels; 16], score: f32 }
struct Head { mode: u8, sub: [u8; 16], uv: u8, skip: bool }

struct Coder {
    size: (u32, u32),
    /// Tamaño en macrobloques.
    w: usize,
    h: usize,
    src: [Vec<u8>; 3],
    rec: [Plane; 3],
    base: usize,
    /// Cuánto más fino va el color.
    uv: u32,
    /// Luz, promedios y color.
    q: [Quant; 3],
    /// Error que vale la pena aceptar por cada 1/256 de bit.
    lam: f32,
    price: Prices,
    notes: Notes,
    up: Vec<Edge>,
    left: Edge,
}

fn grab<const N: usize>(px: &[u8], row: usize, x: usize, y: usize, n: usize) -> [u8; N] {
    std::array::from_fn(|i| px[(y + i / n) * row + x + i % n])
}
/// Lo que le falta a la predicción en el bloque `(x, y)`.
fn gap(a: &[u8], b: &[u8], x: usize, y: usize, n: usize) -> [i32; 16] {
    std::array::from_fn(|i| {
        let k = (y + i / 4) * n + x + i % 4;
        a[k] as i32 - b[k] as i32
    })
}
fn add(px: &mut [u8], x: usize, y: usize, n: usize, d: &[i32; 16]) {
    for (i, d) in d.iter().enumerate() {
        let p = &mut px[(y + i / 4) * n + x + i % 4];
        *p = (*p as i32 + d).clamp(0, 255) as u8;
    }
}
fn miss(a: &[u8], b: &[u8]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (*a as i32 - *b as i32).pow(2)).sum::<i32>() as f32
}

impl Coder {
    fn new(px: &RgbaImage, quality: u8) -> Self {
        // La misma escala que usan los demás: el tamaño baja parejo con la calidad.
        let c = quality as f64 / 100.0;
        let base = (127.0 * (1.0 - (if c < 0.75 { c * 2.0 / 3.0 } else { 2.0 * c - 1.0 }).cbrt())) as usize;
        let (w, h) = (px.width().div_ceil(16) as usize, px.height().div_ceil(16) as usize);
        let (dc, ac) = (DC[base], AC[base]);
        // El color va un poco más fino: ya perdió la mitad del tamaño.
        let uv = base.saturating_sub(4);
        Self {
            size: px.dimensions(),
            w,
            h,
            src: split(px, w * 16, h * 16),
            rec: [Plane::new(w * 16, h * 16), Plane::new(w * 8, h * 8), Plane::new(w * 8, h * 8)],
            base,
            q: [Quant::new([dc, ac], [96, 110]), Quant::new([dc * 2, (ac * 155 / 100).max(8)], [96, 108]), Quant::new([DC[uv].min(132), AC[uv]], [110, 115])],
            uv: (base - uv) as u32,
            lam: 0.03 * (ac * ac) as f32 / 256.0,
            price: Prices::new(&START),
            notes: Notes { asks: vec![], seen: vec![[0; 2]; START.len()] },
            up: vec![Edge::default(); w],
            left: Edge::default(),
        }
    }

    /// Una sola predicción para los 16x16. Los promedios de los bloques van aparte.
    fn whole(&self, x: usize, y: usize, src: &[u8; 256]) -> (Luma, [u8; 256]) {
        let (up, left) = (&self.up[x / 16], &self.left);
        (0..4).map(|mode| {
            let mut px = [0; 256];
            self.rec[0].guess(x, y, 16, mode, &mut px);
            let coef: [[i32; 16]; 16] = std::array::from_fn(|b| dct(&gap(src, &px, b % 4 * 4, b / 4 * 4, 16)));
            let (means, back) = self.q[1].squash(&wht(&coef.map(|c| c[0])), 0);
            let mean = unwht(&back);
            let mut bits = Y_COST[mode as usize] + self.price.block(1, up.mean as usize + left.mean as usize, 0, &means);
            let (mut u, mut l) = (up.y, left.y);
            let rest = std::array::from_fn(|b| {
                let (i, j) = (b % 4, b / 4);
                let (lv, mut back) = self.q[0].squash(&coef[b], 1);
                bits += self.price.block(0, u[i] as usize + l[j] as usize, 1, &lv);
                u[i] = end(&lv) > 0;
                l[j] = u[i];
                back[0] = mean[b];
                add(&mut px, i * 4, j * 4, 16, &undct(&back));
                lv
            });
            (Luma { mode, sub: [LIKE[mode as usize]; 16], modes: Y_COST[mode as usize], means, rest, score: miss(src, &px) + self.lam * bits as f32 }, px)
        }).min_by(|a, b| a.0.score.total_cmp(&b.0.score)).unwrap()
    }

    /// Una predicción por cada bloque de 4x4. Abandona apenas pasa `limit`.
    fn pieces(&mut self, x: usize, y: usize, src: &[u8; 256], limit: f32) -> Option<Luma> {
        let (up, left) = (self.up[x / 16], self.left);
        let (mut u, mut l) = (up.y, left.y);
        let modes = Y_COST[SPLIT as usize];
        let mut out = Luma { mode: SPLIT, sub: [0; 16], modes, means: [0; 16], rest: [[0; 16]; 16], score: self.lam * modes as f32 };
        for b in 0..16 {
            let (i, j) = (b % 4, b / 4);
            let above = if j > 0 { out.sub[b - 4] } else { up.sub[i] };
            let beside = if i > 0 { out.sub[b - 1] } else { left.sub[j] };
            let price = &SUB_COST[above as usize * 10 + beside as usize];
            let edge = self.rec[0].edge(x + i * 4, y + j * 4);
            let want: [u8; 16] = grab(src, 16, i * 4, j * 4, 4);
            // Un vistazo a todas y después la cuenta entera sólo de las que prometen.
            let hope = self.q[0].step[1] as f32 * 0.06;
            let mut all: [_; 10] = std::array::from_fn(|m| {
                let px = sketch(m, &edge);
                let c = dct(&gap(&want, &px, 0, 0, 4));
                (c.iter().map(|c| c.abs()).sum::<i32>() as f32 * hope + self.lam * price[m] as f32, m, px, c)
            });
            // En la última columna, cada lector completa distinto lo que hay más a la derecha.
            if i == 3 && y > 0 && x / 16 + 1 == self.w { for m in [4, 7] { all[m].0 = f32::MAX } }
            all.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let near = u[i] as usize + l[j] as usize;
            let (score, m, px, lv) = all[..4].iter().map(|(_, m, px, c)| {
                let (lv, back) = self.q[0].squash(c, 0);
                let mut px = *px;
                add(&mut px, 0, 0, 4, &undct(&back));
                (miss(&want, &px) + self.lam * (price[*m] + self.price.block(3, near, 0, &lv)) as f32, *m, px, lv)
            }).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            (out.score, out.modes) = (out.score + score, out.modes + price[m]);
            if out.score >= limit { return None }
            self.rec[0].set(x + i * 4, y + j * 4, 4, &px);
            (out.sub[b], out.rest[b]) = (m as u8, lv);
            u[i] = end(&lv) > 0;
            l[j] = u[i];
        }
        Some(out)
    }

    /// El color: la misma predicción para los dos planos.
    fn tint(&mut self, x: usize, y: usize) -> (u8, [Levels; 8]) {
        let (up, left) = (&self.up[x / 8], &self.left);
        let src = [1, 2].map(|p| grab::<64>(&self.src[p], self.w * 8, x, y, 8));
        let (_, mode, lv, px) = (0..4).map(|mode| {
            let mut px = [[0; 64]; 2];
            let mut bits = UV_COST[mode as usize];
            let mut lv = [[0; 16]; 8];
            for p in 0..2 {
                self.rec[p + 1].guess(x, y, 8, mode, &mut px[p]);
                let (mut u, mut l) = (up.uv[p], left.uv[p]);
                for b in 0..4 {
                    let (i, j) = (b % 2, b / 2);
                    let (v, back) = self.q[2].squash(&dct(&gap(&src[p], &px[p], i * 4, j * 4, 8)), 0);
                    bits += self.price.block(2, u[i] as usize + l[j] as usize, 0, &v);
                    u[i] = end(&v) > 0;
                    l[j] = u[i];
                    add(&mut px[p], i * 4, j * 4, 8, &undct(&back));
                    lv[p * 4 + b] = v;
                }
            }
            (miss(&src[0], &px[0]) + miss(&src[1], &px[1]) + self.lam * bits as f32, mode, lv, px)
        }).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        for p in 0..2 { self.rec[p + 1].set(x, y, 8, &px[p]) }
        (mode, lv)
    }

    /// El cuadro entero. `smooth`: que el lector suavice las uniones entre bloques.
    fn run(&mut self, smooth: bool) -> Res<Vec<u8>> {
        const FIRST: usize = 1 << 19;
        let mut heads: Vec<Head> = Vec::with_capacity(self.w * self.h);
        // La primera parte del archivo tiene un tope: si los modos la van llenando, se usan menos bloques chicos.
        let (mut spent, each) = (0u64, FIRST as f64 * 8.0 * 256.0 * 0.9 / (self.w * self.h) as f64);
        let every = (self.w * self.h / 12).max(64);
        for y in 0..self.h {
            self.left = Edge::default();
            for x in 0..self.w {
                if heads.len() % every == every - 1 { self.price = Prices::new(&self.notes.settle().0) }
                let (px, py) = (x * 16, y * 16);
                let src = grab(&self.src[0], self.w * 16, px, py, 16);
                let (mut luma, whole) = self.whole(px, py, &src);
                let tight = spent as f64 > each * heads.len() as f64;
                // Un bloque que ya salió casi gratis no se parte.
                match if tight || luma.score < self.lam * 1500.0 { None } else { self.pieces(px, py, &src, luma.score) } {
                    Some(l) => luma = l,
                    None => self.rec[0].set(px, py, 16, &whole),
                }
                spent += luma.modes as u64 + 512;
                let (uv, tint) = self.tint(x * 8, y * 8);
                let whole = luma.mode != SPLIT;
                let skip = [luma.means].iter().chain(&luma.rest).chain(&tint).all(|l| end(l) == 0);
                let (up, left) = (&mut self.up[x], &mut self.left);
                if skip {
                    let mean = (up.mean && !whole, left.mean && !whole);
                    (*up, *left) = (Edge { mean: mean.0, ..Edge::default() }, Edge { mean: mean.1, ..Edge::default() });
                } else {
                    if whole {
                        up.mean = self.notes.block(1, up.mean as usize + left.mean as usize, 0, &luma.means);
                        left.mean = up.mean;
                    }
                    for (b, lv) in luma.rest.iter().enumerate() {
                        let (u, l) = (&mut up.y[b % 4], &mut left.y[b / 4]);
                        *u = self.notes.block(if whole { 0 } else { 3 }, *u as usize + *l as usize, whole as usize, lv);
                        *l = *u;
                    }
                    for (b, lv) in tint.iter().enumerate() {
                        let (u, l) = (&mut up.uv[b / 4][b % 2], &mut left.uv[b / 4][b % 4 / 2]);
                        *u = self.notes.block(2, *u as usize + *l as usize, 0, lv);
                        *l = *u;
                    }
                }
                up.sub.copy_from_slice(&luma.sub[12..]);
                left.sub = [3, 7, 11, 15].map(|b| luma.sub[b]);
                heads.push(Head { mode: luma.mode, sub: luma.sub, uv, skip });
            }
        }
        let first = self.first(&heads, smooth);
        if first.len() >= FIRST { return Err("La imagen es demasiado grande para un WebP. Achicala antes de convertir.".into()) }
        let (probs, _) = self.notes.settle();
        let mut b = Bits::new();
        for a in &self.notes.asks { b.put(if a & FIXED > 0 { *a as u8 } else { probs[(a & 0x3fff) as usize] }, a & YES > 0) }
        let tag = (first.len() as u32) << 5 | 1 << 4;
        let (w, h) = (self.size.0.to_le_bytes(), self.size.1.to_le_bytes());
        Ok([&tag.to_le_bytes()[..3], &[0x9d, 1, 0x2a, w[0], w[1], h[0], h[1]], &first, &b.done()].concat())
    }

    /// Primera parte: ajustes del cuadro y los modos de cada macrobloque.
    fn first(&self, heads: &[Head], smooth: bool) -> Vec<u8> {
        let mut b = Bits::new();
        b.num(0, 2); // Colores comunes, con tope.
        b.num(0, 1); // Una sola calidad para todo.
        let soft = AC[self.base] / 4 * 300 / 256;
        b.num(0, 1); // Suavizado completo.
        b.num(if smooth && soft > 1 { soft.min(63) as u32 } else { 0 }, 6);
        b.num(0, 3 + 1 + 2); // Sin afilar, sin excepciones y en una sola parte.
        b.num(self.base as u32, 7);
        b.num(0, 3); // La luz, sin corrimientos.
        for _ in 0..2 {
            // Un aviso, cuánto y el signo.
            b.num(1, 1);
            b.num(self.uv, 4);
            b.num(1, 1);
        }
        b.num(0, 1); // No hay otro cuadro que herede las probabilidades.
        let (probs, new) = self.notes.settle();
        for i in 0..probs.len() {
            b.put(KEEP[i], new[i]);
            if new[i] { b.num(probs[i] as u32, 8) }
        }
        let full = heads.iter().filter(|h| !h.skip).count();
        let busy = (full * 255 / heads.len()).clamp(1, 255) as u8;
        b.num(1, 1);
        b.num(busy as u32, 8);
        let ways = |t: &[i8], n: u8| (0..n).map(|l| path(t, l)).collect::<Vec<_>>();
        let (ys, uvs, subs) = (ways(&Y_TREE, 5), ways(&UV_TREE, 4), ways(&SUB_TREE, 10));
        let mut up = vec![[0; 4]; self.w];
        for row in heads.chunks(self.w) {
            let mut left = [0; 4];
            for (h, up) in row.iter().zip(&mut up) {
                b.put(busy, h.skip);
                b.walk(&ys[h.mode as usize], &Y_PROBS);
                for (k, m) in h.sub.iter().enumerate() {
                    let (u, l) = (&mut up[k % 4], &mut left[k / 4]);
                    if h.mode == SPLIT { b.walk(&subs[*m as usize], &SUB[(*u as usize * 10 + *l as usize) * 9..]) }
                    (*u, *l) = (*m, *m);
                }
                b.walk(&uvs[h.uv as usize], &UV_PROBS);
            }
        }
        b.done()
    }
}

/// Separa la luz del color, con el color a la mitad de tamaño. Lo que falta para completar repite el borde.
fn split(px: &RgbaImage, w: usize, h: usize) -> [Vec<u8>; 3] {
    let (pw, ph) = (px.width() as usize, px.height() as usize);
    let raw = px.as_raw();
    let at = |x: usize, y: usize| {
        let i = (y.min(ph - 1) * pw + x.min(pw - 1)) * 4;
        [raw[i] as i32, raw[i + 1] as i32, raw[i + 2] as i32]
    };
    let mut out = [vec![0; w * h], vec![0; w * h / 4], vec![0; w * h / 4]];
    for (i, o) in out[0].iter_mut().enumerate() {
        let [r, g, b] = at(i % w, i / w);
        *o = ((16839 * r + 33059 * g + 6420 * b + (1 << 15) + (16 << 16)) >> 16) as u8;
    }
    for i in 0..w * h / 4 {
        let (x, y) = (i % (w / 2) * 2, i / (w / 2) * 2);
        let [r, g, b] = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().fold([0; 3], |s, (a, b)| { let p = at(x + a, y + b); [s[0] + p[0], s[1] + p[1], s[2] + p[2]] });
        let tone = |v: i32| ((v + (128 << 18) + (1 << 17)) >> 18).clamp(0, 255) as u8;
        out[1][i] = tone(-9719 * r - 19081 * g + 28800 * b);
        out[2][i] = tone(28800 * r - 24116 * g - 4684 * b);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image_webp::vp8::Vp8Decoder;

    /// Un poco de todo: degradado, ruido, bordes duros y zonas lisas.
    fn mixed(w: u32, h: u32) -> RgbaImage {
        let mut r = 7u32;
        RgbaImage::from_fn(w, h, |x, y| {
            r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let n = (r >> 24) as u8;
            image::Rgba(match (x / 24 + y / 24) % 4 {
                0 => [(x * 3) as u8, (y * 2) as u8, 120, 255],
                1 => [n, n / 2, 255 - n, 255],
                2 => if (x + y) % 9 < 4 { [200, 30, 40, 255] } else { [250, 245, 230, 255] },
                _ => [40, 90, 200, 255],
            })
        })
    }

    /// Lo que el codificador cree que se va a ver es exactamente lo que ve un lector.
    #[test]
    fn readers_see_what_was_promised() {
        for (w, h) in [(1, 1), (16, 16), (17, 33), (100, 40), (163, 129)] {
            for quality in [1, 30, 75, 92, 99] {
                let mut c = Coder::new(&mixed(w, h), quality);
                let file = c.run(false).unwrap();
                let f = Vp8Decoder::decode_frame(Cursor::new(file)).unwrap();
                for (p, got, k) in [(&c.rec[0], &f.ybuf, 16), (&c.rec[1], &f.ubuf, 8), (&c.rec[2], &f.vbuf, 8)] {
                    for y in 0..c.h * k {
                        let at = p.at(0, y);
                        assert_eq!(p.px[at..at + c.w * k], got[y * c.w * k..(y + 1) * c.w * k], "{w}x{h} calidad {quality}, fila {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn transparency_is_exact_and_colours_are_close() {
        let mut img = RgbaImage::from_fn(90, 70, |x, y| image::Rgba([(x * 2) as u8, 128, (y * 3) as u8, 255]));
        img.enumerate_pixels_mut().for_each(|(x, y, p)| p.0[3] = if x < 30 { 0 } else { (y * 3) as u8 });
        let back = image::load_from_memory(&encode(&img.clone().into(), 90).unwrap()).unwrap().to_rgba8();
        assert!(img.pixels().zip(back.pixels()).all(|(a, b)| a.0[3] == b.0[3]), "la transparencia queda igual");
        let far = img.pixels().zip(back.pixels()).filter(|(a, _)| a.0[3] > 0).map(|(a, b)| (0..3).map(|i| a.0[i].abs_diff(b.0[i])).max().unwrap()).max();
        assert!(far.unwrap() < 16, "{far:?}");
        // En 100 no se pierde nada.
        let same = image::load_from_memory(&encode(&img.clone().into(), 100).unwrap()).unwrap().to_rgba8();
        assert!(same == img);
    }
}
