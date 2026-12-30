//! Cito, el gato de la casa: una oreja doblada como la punta de una hoja y la cola mojada en tinta.
//! Una pose dice cómo está cada parte y dos poses se pueden mezclar. Todo se dibuja en un cuadro de 400×400
//! con el piso en 352 y el centro en 200; recién al final cae en la pantalla, deformado por la piel.
use super::fx::{lerp, part, smooth};
use super::ink::{At, Flat, Frame, INK, Pen, flat, oval, wire};
use super::theme::mix as tint;
use eframe::egui::{Color32, Painter, Pos2, Vec2, vec2};
use std::f32::consts::PI;

pub const FUR: Color32 = Color32::from_rgb(255, 253, 249);
pub const RED: Color32 = Color32::from_rgb(238, 91, 71);
pub const YELLOW: Color32 = Color32::from_rgb(246, 205, 91);
pub const BLUE: Color32 = Color32::from_rgb(111, 155, 232);
pub const PINK: Color32 = Color32::from_rgb(248, 192, 201);
pub const GREEN: Color32 = Color32::from_rgb(188, 214, 156);
pub const LILAC: Color32 = Color32::from_rgb(203, 185, 241);
pub const ORANGE: Color32 = Color32::from_rgb(245, 169, 100);
/// La tinta de la cola.
pub const DIP: Color32 = Color32::from_rgb(60, 105, 214);
const PAD: Color32 = Color32::from_rgb(247, 179, 173);
const MAW: Color32 = Color32::from_rgb(122, 36, 48);
const TONGUE: Color32 = Color32::from_rgb(245, 143, 143);

/// Alto del gato sentado, en unidades del dibujo.
pub const TALL: f32 = 300.0;
pub const FLOOR: Vec2 = vec2(200.0, 352.0);
pub const FACE: Vec2 = vec2(200.0, 150.0);
/// El cuadro del gato sin deformar, con los pies en `feet`.
pub fn world(feet: Pos2, k: f32) -> Frame { Frame::new(feet, k).shift(-FLOOR) }

pub type Blob = [Vec2; 40];
pub type Arm = [Vec2; 4];
pub type Tail = [Vec2; 10];

const fn v(x: f32, y: f32) -> Vec2 { Vec2 { x, y } }

/// Las orejas y la frente son siempre iguales; cambia lo que sigue.
fn blob(up: f32, rest: [Vec2; 27]) -> Blob {
    let head = [v(120.0, 52.0), v(134.0, 64.0), v(150.0, 78.0), v(162.0, 92.0), v(186.0, 86.0), v(214.0, 86.0), v(238.0, 92.0), v(246.0, 82.0), v(254.0, 72.0), v(262.0, 62.0), v(274.7, 73.3), v(287.3, 84.7), v(300.0, 96.0)];
    std::array::from_fn(|i| if i < 13 { head[i] - v(0.0, up) } else if i == 39 { head[0] - v(0.0, up) } else { rest[i - 13] })
}
/// Sentado: cachetes, caderas y estirón.
pub fn sit(puff: f32, hip: f32, up: f32) -> Blob {
    let (l, r, a, b) = (82.0 - puff, 318.0 + puff, 58.0 - hip, 342.0 + hip);
    blob(up, [
        v(306.0, 116.0 - up), v(r, 136.0 - up), v(r, 164.0 - up), v(r, 191.0 - up), v(308.0, 200.0 - up * 0.6), v(308.0, 221.0 - up * 0.5), v(308.0, 250.0 - up * 0.3), v(b, 264.0), v(b, 306.0),
        v(b, 338.0), v(314.0, 352.0), v(280.0, 352.0), v(230.0, 354.0), v(170.0, 354.0), v(120.0, 352.0), v(86.0, 352.0), v(a, 338.0), v(a, 306.0),
        v(a, 264.0), v(92.0, 250.0 - up * 0.3), v(92.0, 221.0 - up * 0.5), v(92.0, 200.0 - up * 0.6), v(l, 191.0 - up), v(l, 164.0 - up), v(l, 126.0 - up), v(108.0, 98.0 - up), v(120.0, 52.0 - up),
    ])
}
/// Cachetes llenos, como un hámster.
pub fn full() -> Blob {
    blob(0.0, [
        v(304.0, 110.0), v(310.0, 120.0), v(322.0, 132.0), v(352.0, 160.0), v(350.0, 212.0), v(310.0, 222.0), v(314.0, 244.0), v(344.0, 264.0), v(344.0, 306.0),
        v(344.0, 338.0), v(314.0, 352.0), v(280.0, 352.0), v(230.0, 354.0), v(170.0, 354.0), v(120.0, 352.0), v(86.0, 352.0), v(56.0, 338.0), v(56.0, 306.0),
        v(56.0, 264.0), v(86.0, 244.0), v(90.0, 222.0), v(50.0, 212.0), v(48.0, 160.0), v(78.0, 132.0), v(96.0, 114.0), v(110.0, 88.0), v(120.0, 52.0),
    ])
}
/// Hecho un pancito, todo peso.
pub fn loaf() -> Blob {
    blob(-40.0, [
        v(306.0, 152.0), v(314.0, 168.0), v(317.0, 188.0), v(319.0, 208.0), v(332.0, 222.0), v(346.0, 242.0), v(360.0, 262.0), v(365.0, 286.5), v(360.5, 306.7),
        v(356.0, 327.0), v(342.0, 343.0), v(318.0, 346.0), v(240.0, 355.0), v(160.0, 355.0), v(82.0, 346.0), v(58.0, 343.0), v(44.0, 327.0), v(39.5, 306.7),
        v(35.0, 286.5), v(40.0, 262.0), v(54.0, 242.0), v(68.0, 222.0), v(81.0, 208.0), v(83.0, 188.0), v(86.0, 162.0), v(108.0, 138.0), v(120.0, 92.0),
    ])
}
/// En el aire, con la panza al viento.
pub fn leap() -> Blob {
    blob(0.0, [
        v(306.0, 116.0), v(318.0, 136.0), v(318.0, 164.0), v(318.0, 191.0), v(308.0, 204.0), v(306.0, 222.0), v(304.0, 246.0), v(312.0, 270.0), v(308.0, 296.0),
        v(304.0, 326.0), v(280.0, 338.0), v(252.0, 340.0), v(218.0, 342.0), v(182.0, 342.0), v(148.0, 340.0), v(120.0, 338.0), v(96.0, 326.0), v(92.0, 296.0),
        v(88.0, 270.0), v(96.0, 246.0), v(94.0, 222.0), v(92.0, 204.0), v(82.0, 191.0), v(82.0, 164.0), v(82.0, 126.0), v(108.0, 98.0), v(120.0, 52.0),
    ])
}

fn pair(a: Arm) -> [Arm; 2] { [a, a.map(|p| v(402.0 - p.x, p.y))] }
/// Agarrando algo contra la panza, sobre la panza, para arriba, y en los cachetes.
pub fn hold() -> [Arm; 2] { pair([v(100.0, 266.0), v(110.0, 262.0), v(124.0, 268.0), v(136.0, 281.0)]) }
pub fn rest() -> [Arm; 2] { pair([v(104.0, 272.0), v(116.0, 278.0), v(134.0, 282.0), v(154.0, 274.0)]) }
pub fn up() -> [Arm; 2] { pair([v(112.0, 258.0), v(62.0, 244.0), v(36.0, 202.0), v(42.0, 146.0)]) }
/// Brazo que llega hasta `to`. El codo cae del lado de afuera y se marca más cuanto más cerca queda la mano.
pub fn reach(i: usize, to: Vec2) -> Arm {
    let d = [-1.0f32, 1.0][i];
    let root = v(200.0 + d * 98.0, 262.0);
    // Con la mano casi en el hombro sólo asoma el antebrazo, que sube desde abajo.
    let root = lerp(to + v(d * -4.0, 52.0), root, smooth(((to - root).length() - 14.0) / 36.0));
    let way = to - root;
    let far = way.length().max(1.0);
    let side = v(-way.y, way.x) / far;
    let out = side * (side.x * d + side.y * 0.8).signum() * (150.0 - far).clamp(32.0, 72.0) * 0.5 * smooth((far - 20.0) / 70.0);
    [root, root + way * 0.3 + out, root + way * 0.72 + out * 0.8, to]
}

/// La cola en reposo: sube y se enrula.
pub const CURL: Tail = [v(318.0, 330.0), v(345.0, 335.0), v(363.5, 327.5), v(372.7, 314.0), v(382.0, 300.5), v(382.0, 281.0), v(372.0, 262.0), v(358.0, 234.0), v(356.0, 212.0), v(378.0, 190.0)];
/// Baja y arrastrada, para cuando algo salió mal o está dormido.
pub const LOW: Tail = [v(318.0, 334.0), v(338.0, 342.0), v(356.0, 344.0), v(374.0, 340.0), v(392.0, 336.0), v(408.0, 340.0), v(424.0, 344.0), v(438.0, 347.0), v(450.0, 344.0), v(462.0, 336.0)];
/// Parada como un signo de admiración.
pub const TALLEST: Tail = [v(306.0, 326.0), v(334.0, 330.0), v(350.0, 306.0), v(352.0, 280.0), v(354.0, 252.0), v(350.0, 226.0), v(354.0, 200.0), v(357.0, 178.0), v(362.0, 158.0), v(368.0, 138.0)];
/// La cola en reposo, con la punta llevada hasta `to`.
pub fn tip_at(to: Vec2) -> Tail {
    let d = to - CURL[9];
    std::array::from_fn(|i| { let u = i as f32 / 9.0; CURL[i] + d * u * smooth(u * 1.15) })
}
/// La cola que sale por el costado, sube y cae por delante de la panza hasta `to`.
pub fn round_to(to: Vec2) -> Tail {
    let mid = v(lerp(338.0, to.x + 84.0, 0.5), lerp(236.0, to.y - 34.0, 0.5));
    [v(318.0, 330.0), v(352.0, 342.0), v(398.0, 336.0), v(400.0, 298.0), v(402.0, 258.0), mid + v(46.0, -14.0), mid, mid - v(34.0, -10.0), to + v(22.0, -26.0), to]
}
/// La cola como pluma: sale, da la vuelta y escribe en `to`.
pub fn quill(to: Vec2) -> Tail {
    let d = to - v(429.0, 350.0);
    [v(320.0, 325.0), v(420.0, 340.0), v(480.0, 297.0) + d * 0.35, v(477.0, 227.0) + d * 0.5, v(475.0, 172.0) + d * 0.6, v(410.0, 167.0) + d * 0.7, v(405.0, 222.0) + d * 0.8, v(401.0, 272.0) + d * 0.9, v(425.0, 310.0) + d, to]
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lips {
    Cat,
    /// Seria, desconfiada.
    Flat,
    /// Masticando.
    Chew,
}

#[derive(Clone, Copy)]
pub struct Pose {
    pub time: f32,
    pub body: Blob,
    /// Cuánto subió la cabeza respecto de estar sentado.
    pub rise: f32,
    /// Aplastado (positivo) o estirado.
    pub squash: f32,
    /// Se inclina el cuerpo entero, y aparte la cabeza.
    pub lean: f32,
    pub tilt: f32,
    pub turn: f32,
    /// Despegado del piso, en unidades del dibujo.
    pub lift: f32,
    pub look: Vec2,
    /// Ojos de costado (0) o redondos de asombro (1).
    pub wide: f32,
    /// Párpados: 1 abiertos.
    pub lids: f32,
    pub joy: f32,
    pub wink: f32,
    pub squeeze: f32,
    /// Bizco: las pupilas se juntan en la nariz.
    pub cross: f32,
    /// Medio ancho y alto de la boca abierta. Más de 40 de alto ya es para tragarse un expediente.
    pub mouth: Vec2,
    pub lips: Lips,
    /// Puntita de la lengua afuera, de concentración.
    pub blep: f32,
    pub blush: f32,
    pub ear: f32,
    /// Se manchó la nariz con su propia tinta.
    pub stain: f32,
    pub arms: [Arm; 2],
    /// Pies: plantas a la vista, parado, pataleando en el aire o manos guardadas.
    pub soles: f32,
    pub stand: f32,
    pub kick: f32,
    pub tuck: f32,
    pub tail: Tail,
    /// Grosor de la cola en la raíz y en la punta.
    pub thick: Vec2,
    pub wag: f32,
    /// La cola pasa por delante de todo.
    pub over: f32,
    /// De qué color es la tinta de la cola.
    pub dip: Color32,
}
impl Default for Pose {
    fn default() -> Self {
        Self {
            time: 0.0, body: sit(0.0, 0.0, 0.0), rise: 0.0, squash: 0.0, lean: 0.0, tilt: 0.0, turn: 0.0, lift: 0.0, look: v(0.6, 0.0), wide: 0.0, lids: 1.0, joy: 0.0, wink: 0.0, squeeze: 0.0, cross: 0.0,
            mouth: Vec2::ZERO, lips: Lips::Cat, blep: 0.0, blush: 1.0, ear: 0.0, stain: 0.0, arms: rest(), soles: 1.0, stand: 0.0, kick: 0.0, tuck: 0.0, tail: CURL, thick: v(25.0, 23.0), wag: 1.0, over: 0.0, dip: DIP,
        }
    }
}
impl Pose {
    /// Estirado con las patas arriba, esperando que le tiren algo.
    pub fn beg() -> Self {
        Self { body: sit(0.0, -22.0, 38.0), rise: 38.0, look: v(0.2, -1.2), wide: 1.0, mouth: v(17.0, 20.0), arms: up().map(|a| a.map(|p| p - v(0.0, 14.0))), soles: 0.0, stand: 1.0, tail: CURL.map(|p| p - v(6.0, 0.0)), ..Self::default() }
    }
    pub fn press() -> Self {
        Self { body: loaf(), rise: -40.0, lids: 0.0, soles: 0.0, tuck: 1.0, arms: hold(), tail: CURL.map(|p| p + v(14.0, -4.0)), ..Self::default() }
    }
    pub fn jump() -> Self {
        let tail = [v(280.0, 306.0), v(305.0, 320.0), v(329.0, 325.0), v(350.0, 321.0), v(371.0, 317.0), v(384.0, 309.0), v(392.0, 292.0), v(402.0, 266.0), v(396.0, 246.0), v(412.0, 228.0)];
        Self { body: leap(), joy: 1.0, mouth: v(17.0, 20.0), arms: up(), soles: 0.0, kick: 1.0, tail, ..Self::default() }
    }
    /// Mezcla dos poses: `t` 0 es `a` y 1 es `b`.
    pub fn mix(a: &Self, b: &Self, t: f32) -> Self {
        let f = |x: f32, y: f32| lerp(x, y, t);
        let w = |x: Vec2, y: Vec2| lerp(x, y, t);
        Self {
            time: b.time, body: std::array::from_fn(|i| w(a.body[i], b.body[i])), rise: f(a.rise, b.rise), squash: f(a.squash, b.squash), lean: f(a.lean, b.lean), tilt: f(a.tilt, b.tilt), turn: f(a.turn, b.turn),
            lift: f(a.lift, b.lift), look: w(a.look, b.look), wide: f(a.wide, b.wide), lids: f(a.lids, b.lids), joy: f(a.joy, b.joy), wink: f(a.wink, b.wink), squeeze: f(a.squeeze, b.squeeze), cross: f(a.cross, b.cross), stain: f(a.stain, b.stain), mouth: w(a.mouth, b.mouth),
            lips: if t < 0.5 { a.lips } else { b.lips }, blep: f(a.blep, b.blep), blush: f(a.blush, b.blush), ear: f(a.ear, b.ear), arms: std::array::from_fn(|i| std::array::from_fn(|j| w(a.arms[i][j], b.arms[i][j]))),
            soles: f(a.soles, b.soles), stand: f(a.stand, b.stand), kick: f(a.kick, b.kick), tuck: f(a.tuck, b.tuck), tail: std::array::from_fn(|i| w(a.tail[i], b.tail[i])), thick: w(a.thick, b.thick), wag: f(a.wag, b.wag), over: f(a.over, b.over), dip: tint(a.dip, b.dip, t),
        }
    }
}

/// Lleva el dibujo a la pantalla: lo aplasta contra el piso, lo inclina y le tuerce la cabeza.
#[derive(Clone, Copy)]
pub struct Skin {
    feet: Pos2,
    pub k: f32,
    rise: f32,
    squash: f32,
    lean: f32,
    tilt: f32,
    turn: f32,
    lift: f32,
}
impl Skin {
    pub fn new(feet: Pos2, size: f32, q: &Pose) -> Self {
        Self { feet, k: size / TALL, rise: q.rise, squash: q.squash, lean: q.lean, tilt: q.tilt, turn: q.turn, lift: q.lift }
    }
    /// Del cuadro de la cara a la pantalla.
    pub fn face(&self, p: Vec2) -> Pos2 { self.at(p + FACE - v(0.0, self.rise)) }
    /// Cuánto quedó girada la cabeza.
    pub fn angle(&self) -> f32 { self.tilt + self.turn }
}
impl At for Skin {
    fn at(&self, p: Vec2) -> Pos2 {
        let mut p = p - FLOOR;
        if self.tilt != 0.0 {
            let neck = v(0.0, -128.0 - self.rise * 0.5);
            let a = self.tilt * smooth((neck.y + 34.0 - p.y) / 60.0);
            let (s, c) = a.sin_cos();
            let d = p - neck;
            p = neck + v(d.x * c - d.y * s, d.x * s + d.y * c);
        }
        let h = -p.y / TALL;
        p.x += self.lean * 70.0 * h * h.max(0.0);
        p = v(p.x * (1.0 + self.squash * 0.55), p.y * (1.0 - self.squash));
        if self.turn != 0.0 {
            let (s, c) = self.turn.sin_cos();
            let d = p - v(0.0, -130.0);
            p = v(d.x * c - d.y * s, d.x * s + d.y * c - 130.0);
        }
        self.feet + v(p.x, p.y - self.lift) * self.k
    }
}

/// Momentos en que una escena puede meter algo: detrás del cuerpo, adentro de la boca, contra la panza, o delante de todo.
#[derive(Clone, Copy, PartialEq)]
pub enum Layer {
    Behind,
    Maw,
    Hold,
    Front,
}
#[derive(Clone, Copy)]
pub struct Spots {
    pub skin: Skin,
    /// El piso y lo que está alrededor: no se aplasta ni se inclina con el gato.
    pub world: Frame,
    pub mouth: Pos2,
    /// Medio ancho y borde de arriba de la boca, en píxeles.
    pub lips: f32,
    pub upper: f32,
    pub hands: [Pos2; 2],
    pub top: Pos2,
    pub tip: Pos2,
    pub head: Pos2,
}

pub fn paint(p: &Painter, feet: Pos2, size: f32, q: &Pose) -> Spots { paint_with(p, feet, size, q, |_, _, _, _| {}) }

pub fn paint_with(p: &Painter, feet: Pos2, size: f32, q: &Pose, mut add: impl FnMut(Layer, &Painter, &mut Pen, &Spots)) -> Spots {
    let skin = Skin::new(feet, size, q);
    let k = skin.k;
    let pen = &mut Pen::new(p, k);
    let tail = wagged(q);
    // La cola nace del cuerpo: no se tuerce cuando ladea la cabeza.
    let still = Skin { tilt: 0.0, ..skin };
    let mut s = Spots {
        skin, world: world(feet, k), mouth: skin.face(v(0.0, 34.0)), lips: q.mouth.x.max(8.0) * k, upper: 0.0, hands: [0, 1].map(|i| skin.at(q.arms[i][3])), top: skin.face(v(-80.0, -98.0)), tip: still.at(tail[9]), head: skin.face(v(0.0, -10.0)),
    };
    // Lo que queda detrás del cuerpo.
    let lash = |pen: &mut Pen| { pen.part(1); limb(pen, &still, &wire(&tail, 9), q.thick, 3.5, Paw::Ink(0.7, q.dip)) };
    if q.over < 0.5 { lash(pen) }
    let behind = |a: &Arm| a[3].y < 205.0 && (a[3].x - 200.0).abs() > 104.0;
    for i in 0..2 {
        pen.part(3 + i as u32);
        if behind(&q.arms[i]) { arm(pen, &skin, &q.arms[i]) }
    }
    if q.kick > 0.02 {
        for (i, d) in [-1.0f32, 1.0].into_iter().enumerate() {
            pen.part(5 + i as u32);
            let g = q.kick;
            let leg = [v(200.0 + d * 58.0, 314.0), v(200.0 + d * lerp(58.0, 72.0, g), 336.0), v(200.0 + d * lerp(58.0, 92.0, g), lerp(338.0, 350.0, g)), v(200.0 + d * lerp(58.0, 118.0, g), lerp(340.0, 352.0, g))];
            limb(pen, &skin, &wire(&leg, 8), v(46.0, 38.0), 3.5, Paw::Claws);
        }
    }
    pen.flush(p);
    add(Layer::Behind, p, pen, &s);

    // Cabeza y cuerpo son una sola línea.
    pen.part(8);
    let f = Flat::cubics(&q.body, 14, true);
    let line: Vec<Pos2> = f.outline().into_iter().map(|v| skin.at(v)).collect();
    pen.fan(&line, skin.at(v(200.0, 232.0 - q.rise * 0.5)), FUR);
    pen.trace(&f, &skin, 3.5, INK);
    face(pen, p, &skin, q, &mut s, &mut add);
    pen.flush(p);
    add(Layer::Hold, p, pen, &s);

    // Lo que va por delante.
    for i in 0..2 {
        pen.part(30 + i as u32);
        if !behind(&q.arms[i]) && q.tuck < 0.5 { arm(pen, &skin, &q.arms[i]) }
    }
    for (i, d) in [-1.0f32, 1.0].into_iter().enumerate() {
        pen.part(33 + i as u32);
        if q.stand > 0.02 { limb(pen, &skin, &[v(200.0 + d * 50.0, 354.0 - 22.0 * q.stand), v(200.0 + d * 54.0, 354.0)], v(44.0, 42.0), 3.5, Paw::Claws) }
        if q.tuck > 0.02 { bun(pen, &skin, d, q.tuck) }
        if q.soles > 0.02 { sole(pen, &skin, v(200.0 + d * 98.0, 327.0), d * 0.3, 0.96 * q.soles.min(1.0)) }
    }
    if q.over >= 0.5 { lash(pen) }
    pen.flush(p);
    add(Layer::Front, p, pen, &s);
    pen.flush(p);
    s
}

/// La cola nunca está quieta del todo: la onda crece hacia la punta.
fn wagged(q: &Pose) -> Tail {
    std::array::from_fn(|i| {
        let u = i as f32 / 9.0;
        q.tail[i] + v((q.time * 2.3 - u * 2.6).sin() * 9.0, (q.time * 1.7 - u * 2.0).cos() * 3.0) * u * u * q.wag
    })
}
fn arm(pen: &mut Pen, skin: &Skin, a: &Arm) { limb(pen, skin, &wire(a, 12), v(36.0, 31.5), 3.5, Paw::Claws) }

#[derive(Clone, Copy, PartialEq)]
pub enum Paw {
    Plain,
    Claws,
    /// Punta mojada en tinta, desde esa altura.
    Ink(f32, Color32),
}
/// Pata o cola: se engorda una línea central. La raíz queda abierta para que nazca del cuerpo.
pub fn limb(pen: &mut Pen, at: &dyn At, mid: &[Vec2], w: Vec2, line: f32, end: Paw) {
    let len: f32 = mid.windows(2).map(|a| (a[1] - a[0]).length()).sum();
    if len < 0.5 { return }
    let n = (len / 7.0).ceil().clamp(4.0, 44.0) as usize;
    let mut m = Vec::with_capacity(n + 1);
    let (mut i, mut done) = (0, 0.0);
    for j in 0..=n {
        let want = len * j as f32 / n as f32;
        while i + 2 < mid.len() && done + (mid[i + 1] - mid[i]).length() < want { done += (mid[i + 1] - mid[i]).length(); i += 1; }
        m.push(lerp(mid[i], mid[i + 1], ((want - done) / (mid[i + 1] - mid[i]).length().max(1e-4)).clamp(0.0, 1.0)));
    }
    let dir = |i: usize| (m[(i + 1).min(n)] - m[i.saturating_sub(1)]).normalized();
    let side = |i: usize, z: f32| { let d = dir(i); m[i] + v(d.y, -d.x) * lerp(w.x, w.y, i as f32 / n as f32) * 0.5 * z };
    let l: Vec<Vec2> = (0..=n).map(|i| side(i, 1.0)).collect();
    let r: Vec<Vec2> = (0..=n).map(|i| side(i, -1.0)).collect();
    let (e, g, h) = (m[n], dir(n).angle(), w.y * 0.5);
    let cap: Vec<Vec2> = (0..=14).map(|j| e + Vec2::angled(g + PI * (j as f32 / 14.0 - 0.5)) * h).collect();
    let to = |p: &[Vec2]| p.iter().map(|v| at.at(*v)).collect::<Vec<Pos2>>();
    pen.strip(&to(&l), &to(&r), FUR);
    let color = if let Paw::Ink(_, c) = end { c } else { FUR };
    // La punta empieza un paso antes: si sólo se tocan, entre las dos queda una costura.
    let round: Vec<Vec2> = [l[n - 1]].into_iter().chain(cap.iter().copied()).chain([r[n - 1]]).collect();
    pen.fan(&to(&round), at.at(e), color);
    if let Paw::Ink(cut, dip) = end {
        // El borde de la tinta es una onda, como pincel recién mojado.
        let i = (n as f32 * cut) as usize;
        let (d, hw) = (dir(i), lerp(w.x, w.y, cut) * 0.5);
        let nr = v(d.y, -d.x);
        let edge: Vec<Vec2> = (0..=12).map(|j| { let u = 1.0 - j as f32 / 6.0; m[i] + nr * hw * u + d * (6.5 * (u * PI * 1.5 + 0.5).cos() - 3.0 * (1.0 - u * u)) }).collect();
        let (base, past) = ((i + 2).min(n), (i + 3).min(n));
        let far: Vec<Vec2> = (0..=12).map(|j| lerp(l[past], r[past], j as f32 / 12.0)).collect();
        pen.strip(&to(&edge), &to(&far), dip);
        pen.strip(&to(&l[base..]), &to(&r[base..]), dip);
        let q = i + ((n - i) as f32 * 0.45) as usize;
        pen.oval(lerp(m[q], l[q], 0.45), v(4.6, 2.6), dir(q).angle(), at, tint(dip, Color32::WHITE, 0.45), 0.0);
    }
    let edge: Vec<Vec2> = l.iter().chain(&cap[1..14]).chain(r.iter().rev()).copied().collect();
    pen.stroke(&edge, at, line, 0.5, INK);
    if end == Paw::Claws && pen.k > 0.16 {
        let d = Vec2::angled(g);
        let nr = v(-d.y, d.x);
        for z in [-0.5f32, 0.0, 0.5] {
            let b = e + d * h * (1.0 - z.abs() * 0.35) + nr * z * h * 1.05;
            pen.stroke(&[b - d * 10.0, b + d * 0.8], at, 2.6, 0.8, INK);
        }
    }
}
/// Planta del pie con sus almohaditas.
pub fn sole(pen: &mut Pen, at: &dyn At, c: Vec2, a: f32, k: f32) {
    let (s, q) = a.sin_cos();
    let f = |p: Vec2| at.at(c + v(p.x * q - p.y * s, p.x * s + p.y * q) * k);
    pen.art("M -34 4 C -35 -20, -18 -33, 0 -33 C 18 -33, 35 -20, 34 4 C 33 24, 17 32, 0 32 C -17 32, -33 24, -34 4 Z", &f, FUR, 3.5);
    pen.paint("M 0 -4 C 9 -4, 17 5, 17 13 C 17 21, 8 22, 0 20 C -8 22, -17 21, -17 13 C -17 5, -9 -4, 0 -4 Z", &f, PAD);
    for (x, y, a) in [(-20.0, -7.0, -0.49f32), (-7.5, -17.5, -0.14), (7.5, -17.5, 0.14), (20.0, -7.0, 0.49)] { pen.oval(v(x, y), v(5.2, 6.4), a, &f, PAD, 0.0); }
}
/// Mano guardada bajo el pecho.
fn bun(pen: &mut Pen, at: &dyn At, d: f32, k: f32) {
    let f = |p: Vec2| at.at(v(200.0 + d * 43.0 + p.x, 354.0 + p.y * k));
    pen.art("M -31 -1 C -35 -26, -19 -40, 0 -40 C 19 -40, 35 -26, 31 0", &f, FUR, 3.5);
    if pen.k > 0.16 { for x in [-12.0, 0.0, 12.0] { pen.stroke(&[v(x, -18.0), v(x, -6.0)], &f, 2.6, 0.8, INK); } }
}

/// Deja de un polígono sólo lo que cae dentro de otro, que tiene que ser convexo.
fn within(poly: Vec<Vec2>, by: &[Vec2]) -> Vec<Vec2> {
    let n = by.len();
    let sign = (0..n).map(|i| { let (a, b) = (by[i], by[(i + 1) % n]); a.x * b.y - a.y * b.x }).sum::<f32>().signum();
    let mut out = poly;
    for i in 0..n {
        let (a, b) = (by[i], by[(i + 1) % n]);
        let side = |p: Vec2| ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)) * sign;
        let was = std::mem::take(&mut out);
        for j in 0..was.len() {
            let (p, q) = (was[j], was[(j + 1) % was.len()]);
            let (u, w) = (side(p), side(q));
            if u >= 0.0 { out.push(p) }
            if (u >= 0.0) != (w >= 0.0) { out.push(p + (q - p) * (u / (u - w))) }
        }
        if out.len() < 3 { return vec![] }
    }
    out
}
fn plain(p: Vec2) -> Pos2 { p.to_pos2() }
fn round(c: Vec2, r: Vec2, k: f32) -> Vec<Vec2> { oval(c, r, 0.0, k, &plain).into_iter().map(|p| p.to_vec2()).collect() }

fn face(pen: &mut Pen, p: &Painter, skin: &Skin, q: &Pose, s: &mut Spots, add: &mut impl FnMut(Layer, &Painter, &mut Pen, &Spots)) {
    let at = |p: Vec2| skin.face(p);
    let k = pen.k;
    // Punta doblada: se ve el revés colorado.
    pen.part(12);
    let flap = Flat::cubics(&[v(62.0, -88.0), v(74.7, -76.7), v(87.3, -65.3), v(100.0, -54.0), v(90.0, -48.0), v(78.0, -43.0), v(63.0, -38.0 + q.ear), v(67.0, -55.0), v(66.0, -72.0), v(62.0, -88.0)], 8, true);
    let line: Vec<Pos2> = flap.outline().into_iter().map(at).collect();
    pen.fan(&line, at(v(75.0, -60.0)), RED);
    pen.trace(&flap, &at, 3.3, INK);

    // Todo lo demás se corre un poco hacia donde mira: parece que gira la cabeza.
    let d = v(q.look.x * 5.0, q.look.y * 3.5);
    let at = |p: Vec2| skin.face(p + d);
    let g = part(q.mouth.y, 24.0, 84.0);
    let full = (q.body[15].x - 318.0).max(0.0) / 34.0;
    let blush = v(14.0, 8.5) * (1.0 + 0.35 * full) * q.blush;
    if q.blush > 0.02 { for x in [-1.0f32, 1.0] { pen.oval(v(x * (76.0 + 24.0 * full + 10.0 * g), 30.0 + 8.0 * full), blush, 0.0, &at, PAD, 0.0); } }
    for (i, x) in [-1.0f32, 1.0].into_iter().enumerate() {
        pen.part(14 + i as u32);
        eye(pen, &at, v(x * lerp(41.0, 43.0, q.wide.max(g)), 3.0 - 3.0 * q.wide - 11.0 * g), x, q, if i == 1 { q.joy.max(q.wink) } else { q.joy });
    }

    pen.part(17);
    let nose = v(0.0, -15.0 * g - if q.lips == Lips::Chew { 5.0 } else { 0.0 });
    let under = |p: Vec2| at(p + nose);
    s.mouth = at(v(0.0, 34.0));
    if q.mouth.y > 1.5 {
        let (w, h) = (q.mouth.x, q.mouth.y);
        let y = lerp(27.0, 20.0, g);
        let c = |a: f32, b: f32| lerp(a, b, g);
        let shape = [
            v(-w, y), v(-w * 0.5, y + c(5.0, -9.0)), v(w * 0.5, y + c(5.0, -9.0)), v(w, y), v(w + c(0.0, 6.0), y + h * c(0.8, 0.62)), v(w * c(0.5, 0.6), y + h), v(0.0, y + h),
            v(-w * c(0.5, 0.6), y + h), v(-w - c(0.0, 6.0), y + h * c(0.8, 0.62)), v(-w, y),
        ];
        let f = Flat::cubics(&shape, 10, true);
        let line = f.outline();
        let on: Vec<Pos2> = line.iter().map(|p| at(*p)).collect();
        pen.fan(&on, at(v(0.0, y + h * 0.5)), MAW);
        // La lengua se recorta contra el labio de abajo.
        let jaw: Vec<Vec2> = line.iter().copied().filter(|p| p.y >= y - 0.01).collect();
        let tongue = within(round(v(0.0, y + h * 1.02), v(w * 0.72, h * 0.44), k), &jaw);
        let mid = at(v(0.0, y + h * 0.8));
        pen.fan(&tongue.iter().map(|p| at(*p)).collect::<Vec<_>>(), mid, TONGUE);
        pen.trace(&f, &at, 3.1, INK);
        s.mouth = at(v(0.0, y + h * 0.45));
        s.lips = w * k;
        s.upper = at(v(0.0, y - 4.0 * g)).y;
        pen.flush(p);
        add(Layer::Maw, p, pen, s);
        pen.part(19);
        if g > 0.3 {
            let z = part(g, 0.3, 0.8);
            for x in [-1.0f32, 1.0] {
                let t = |p: Vec2| at(v(x * p.x, y - 3.0 + p.y * z));
                pen.art("M 12 -2 C 13 8, 17 15, 21 19 C 25 16, 29 9, 30 -1 Z", &t, Color32::WHITE, 2.8);
            }
        }
    } else {
        match q.lips {
            Lips::Cat => {
                if q.blep > 0.02 {
                    let b = 15.0 * q.blep;
                    let f = Flat::cubics(&[v(-7.0, 32.0), v(-8.0, 32.0 + b), v(9.0, 34.0 + b), v(8.0, 32.0)], 10, false);
                    pen.fan(&f.runs[0].iter().map(|p| under(*p)).collect::<Vec<_>>(), under(v(0.5, 32.0 + b * 0.4)), TONGUE);
                    pen.trace(&f, &under, 2.8, INK);
                }
                pen.ink("M -12 28 C -10 36, -1 35, 0 26 C 1 35, 10 36, 12 28", &under, 3.1, 0.6, INK);
            }
            Lips::Flat => pen.ink("M -9 34 C -4 30, 4 30, 9 34", &under, 3.1, 0.5, INK),
            Lips::Chew => {
                let (a, b) = ((q.time * 13.0).sin(), (q.time * 13.0).cos());
                let y = |z: f32| 37.0 + z * (2.5 + 2.5 * b);
                let wave = [v(-17.0, y(0.0)), v(-12.0, y(-1.2)), v(-7.0, y(1.2)), v(-1.0, y(0.0)), v(3.0, y(-1.0)), v(7.0, y(1.0)), v(12.0, y(0.0))].map(|p| p + v(2.0 + a * 4.0, 0.0));
                pen.stroke(&wire(&wave, 8), &under, 3.3, 0.7, INK);
            }
        }
    }
    if q.stain > 0.02 {
        let z = q.stain;
        pen.oval(v(2.0, 17.0), v(17.0, 11.0) * z, -0.2, &under, q.dip, 0.0);
        pen.oval(v(-58.0, 12.0), v(9.0, 5.5) * z, 0.5, &at, q.dip, 0.0);
        pen.oval(v(23.0, 27.0), v(4.0, 3.4) * z, 0.0, &under, q.dip, 0.0);
    }
    pen.paint("M -6.6 15.4 C -3 13, 3 13, 6.6 15.4 C 6 20.6, 2 22.6, 0 23.4 C -2 22.6, -6 20.6, -6.6 15.4 Z", &under, INK);
}

fn eye(pen: &mut Pen, at: &dyn At, c: Vec2, side: f32, q: &Pose, joy: f32) {
    let arc = |pen: &mut Pen, r: f32, a: f32, b: f32| pen.stroke(&wire(&[c + v(-r, a), c + v(-r * 0.6, b), c + v(r * 0.6, b), c + v(r, a)], 12), at, 4.0, 0.6, INK);
    if q.squeeze > 0.5 {
        let r = 14.0;
        pen.stroke(&[c + v(side * r, -r * 0.78), c - v(side * r * 0.75, 0.0)], at, 3.9, 0.8, INK);
        return pen.stroke(&[c - v(side * r * 0.75, 0.0), c + v(side * r, r * 0.78)], at, 3.9, 0.8, INK);
    }
    if joy > 0.5 { let u = part(joy, 0.5, 1.0); return arc(pen, 18.0, 5.0, lerp(4.0, -9.0, u)) }
    let open = q.lids.clamp(0.0, 1.15) * (1.0 - part(joy, 0.0, 0.5)) * (1.0 - part(q.squeeze, 0.0, 0.5));
    if open < 0.14 { return arc(pen, 18.0, -4.0, 8.0) }
    let wide = q.wide;
    let r = v(lerp(24.0, 25.0, wide), lerp(11.5, 26.0, wide) * open);
    let white = round(c, r, pen.k);
    pen.fan(&white.iter().map(|p| at.at(*p)).collect::<Vec<_>>(), at.at(c), Color32::WHITE);
    let pup = v(lerp(10.0, 20.0, wide), lerp(10.0, 21.0, wide));
    let gaze = lerp(q.look.x, -side * 0.95, q.cross);
    let to = c + v(lerp(gaze * (r.x - pup.x * 0.72), gaze * 6.0, wide), lerp(q.look.y * r.y * 0.55, q.look.y * 5.0, wide));
    let ball = within(round(to, pup, pen.k), &white);
    if !ball.is_empty() {
        let m = ball.iter().fold(Vec2::ZERO, |a, p| a + *p) / ball.len() as f32;
        pen.fan(&ball.iter().map(|p| at.at(*p)).collect::<Vec<_>>(), at.at(m), INK);
    }
    if wide > 0.3 && open > 0.6 {
        let z = part(wide, 0.3, 1.0) * 25.0;
        pen.oval(to - v(0.27, 0.32) * 25.0, Vec2::splat(z * 0.27), 0.0, at, Color32::WHITE, 0.0);
        pen.oval(to + v(0.3, 0.3) * 25.0, Vec2::splat(z * 0.12), 0.0, at, Color32::WHITE, 0.0);
    }
    pen.line(&white.iter().map(|p| at.at(*p)).collect::<Vec<_>>(), true, 3.1, 1.0, INK);
}

/// Sólo la cabeza, para asomarse. `o` es el centro de la cara.
pub fn head(pen: &mut Pen, p: &Painter, o: Pos2, size: f32, q: &Pose) -> Spots {
    let k = size / TALL;
    let q = Pose { squash: 0.0, lift: 0.0, turn: 0.0, lean: 0.0, rise: 0.0, ..*q };
    let skin = Skin::new(o + v(0.0, 202.0) * k, size, &q);
    pen.k = k;
    pen.part(8);
    let f = flat("M 120 52 C 134 64, 150 78, 162 92 C 186 86, 214 86, 238 92 C 246 82, 254 72, 262 62 L 300 96 C 306 116, 318 136, 318 164 C 318 214, 266 236, 200 236 C 134 236, 82 214, 82 164 C 82 126, 108 98, 120 52 Z");
    pen.fill(&f, &skin, FUR);
    pen.trace(&f, &skin, 3.5, INK);
    let mut s = Spots { skin, world: world(o + v(0.0, 202.0) * k, k), mouth: o, lips: 0.0, upper: 0.0, hands: [o; 2], top: skin.face(v(-80.0, -98.0)), tip: o, head: o };
    face(pen, p, &skin, &q, &mut s, &mut |_, _, _, _| {});
    s
}

/// Dormido hecho un ovillo, con la cola de almohada. `feet` es donde apoya.
pub fn curled(p: &Painter, feet: Pos2, size: f32, time: f32, dip: Color32) -> Spots {
    let k = size / TALL;
    let pen = &mut Pen::new(p, k);
    let b = (time * 1.6).sin();
    let at = |q: Vec2| { let h = ((308.0 - q.y) / 140.0).max(0.0); feet + v((q.x - 213.0) * (1.0 + b * 0.006), (q.y - 312.0) * (1.0 + b * 0.022 * h.min(1.0))) * k };
    pen.part(1);
    pen.art("M 84 262 C 90 202, 156 162, 224 166 C 300 170, 348 212, 342 260 C 338 298, 292 308, 220 308 C 150 308, 78 302, 84 262 Z", &at, FUR, 3.5);
    pen.ink("M 292 222 C 314 238, 320 264, 304 284", &at, 3.0, 0.5, INK);
    let q = Pose { time, lids: 0.0, tilt: -0.09, look: Vec2::ZERO, ear: b * 1.5, ..Pose::default() };
    let s = head(pen, p, at(v(138.0, 232.0 + b * 1.2)), size * 0.76, &q);
    pen.k = k;
    pen.part(22);
    let u = (time * 0.9).sin() * 5.0;
    limb(pen, &at, &wire(&[v(329.0, 256.0), v(327.0, 322.0), v(262.0, 322.0), v(192.0, 314.0 - u)], 18), v(25.0, 23.0), 3.5, Paw::Ink(0.64, dip));
    pen.flush(p);
    s
}

/// En cuatro patas, tosiendo. `heave` de 0 a 1 es la arcada y `spit` abre la boca.
pub fn cough(p: &Painter, feet: Pos2, size: f32, time: f32, heave: f32, spit: f32, dip: Color32) -> Spots {
    let k = size / TALL;
    let pen = &mut Pen::new(p, k);
    let at = |q: Vec2| {
        // El lomo se arquea y la cabeza se va para adelante.
        let u = ((q.x - 150.0) / 190.0).clamp(0.0, 1.0);
        let hump = (u * PI).sin() * ((330.0 - q.y) / 170.0).clamp(0.0, 1.0);
        feet + v(q.x - 236.0 - heave * 5.0 * (1.0 - u), q.y - 356.0 - heave * 16.0 * hump) * k
    };
    pen.part(1);
    let w = (time * 6.0).sin() * 4.0 * (1.0 - heave);
    limb(pen, &at, &wire(&[v(330.0, 260.0), v(372.0, 246.0), v(376.0, 206.0), v(356.0, 182.0), v(344.0, 164.0), v(352.0 + w, 142.0), v(372.0 + w * 1.6, 134.0)], 12), v(24.0, 22.0), 3.5, Paw::Ink(0.66, dip));
    limb(pen, &at, &[v(300.0, 306.0), v(306.0, 350.0)], v(44.0, 38.0), 3.5, Paw::Claws);
    limb(pen, &at, &[v(206.0, 300.0), v(200.0, 350.0)], v(38.0, 34.0), 3.5, Paw::Claws);
    pen.part(5);
    pen.art("M 150 250 C 162 186, 214 150, 266 158 C 326 168, 356 222, 344 282 C 338 316, 320 330, 290 330 C 250 334, 214 332, 184 326 C 156 316, 144 284, 150 250 Z", &at, FUR, 3.5);
    limb(pen, &at, &[v(270.0, 312.0), v(274.0, 356.0)], v(46.0, 38.0), 3.5, Paw::Claws);
    limb(pen, &at, &[v(178.0, 300.0), v(168.0, 356.0)], v(38.0, 34.0), 3.5, Paw::Claws);
    let q = Pose { time, squeeze: 1.0, tilt: -0.23 + heave * 0.12, look: Vec2::ZERO, mouth: v(10.0 + 14.0 * spit, 4.0 + 34.0 * spit), ..Pose::default() };
    let s = head(pen, p, at(v(146.0 - heave * 7.0, 226.0 + heave * 5.0)), size * 0.78, &q);
    pen.flush(p);
    s
}

