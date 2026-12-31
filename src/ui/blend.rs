//! Mezcla de capas en la placa de video, con las mismas cuentas que un lector de PDF, y la lupa del cuentagotas.
//!
//! egui dibuja la capa en una textura aparte y después se mezcla con lo que ya estaba pintado.
use crate::core::model::Blend;
use eframe::egui::{Painter, Pos2, Rect, Shape, Vec2, epaint::PaintCallback, pos2};
use eframe::egui_glow::{self, CallbackFn, glow};
use glow::HasContext;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Sin esto (placa muy vieja) se cae a transparencia común.
static BROKEN: AtomicBool = AtomicBool::new(false);
static PICKED: AtomicU32 = AtomicU32::new(0xFFFFFF);

const VERTEX: &str = "
#if NEW
#define attribute in
#endif
attribute vec2 a_pos;
void main() { gl_Position = vec4(a_pos, 0.0, 1.0); }";

const FRAGMENT: &str = "
#ifdef GL_ES
precision highp float;
#endif
#if NEW
out vec4 f_color;
#define TEX texture
#else
#define TEX texture2D
#define f_color gl_FragColor
#endif
uniform sampler2D u_layer;
uniform sampler2D u_back;
uniform vec2 u_size;
uniform vec4 u_lens; // centro, radio y aumento, en píxeles
uniform float u_alpha;
uniform int u_mode;

float lum(vec3 c) { return dot(c, vec3(0.3, 0.59, 0.11)); }
float lo(vec3 c) { return min(min(c.r, c.g), c.b); }
float hi(vec3 c) { return max(max(c.r, c.g), c.b); }
vec3 withLum(vec3 c, float l) {
    c += l - lum(c);
    float n = lo(c), x = hi(c);
    if (n < 0.0) c = l + (c - l) * l / max(l - n, 1e-5);
    if (x > 1.0) c = l + (c - l) * (1.0 - l) / max(x - l, 1e-5);
    return c;
}
vec3 withSat(vec3 c, float s) {
    float n = lo(c), x = hi(c);
    return x > n ? (c - n) * s / (x - n) : vec3(0.0);
}
float soft(float b, float s) {
    if (s <= 0.5) return b - (1.0 - 2.0 * s) * b * (1.0 - b);
    float d = b <= 0.25 ? ((16.0 * b - 12.0) * b + 4.0) * b : sqrt(b);
    return b + (2.0 * s - 1.0) * (d - b);
}
// Un canal; b es el fondo y s la capa.
float one(float b, float s) {
    if (u_mode == 1) return b * s;
    if (u_mode == 2) return b + s - b * s;
    if (u_mode == 3) return b <= 0.5 ? 2.0 * b * s : 1.0 - 2.0 * (1.0 - b) * (1.0 - s);
    if (u_mode == 4) return min(b, s);
    if (u_mode == 5) return max(b, s);
    if (u_mode == 6) return b <= 0.0 ? 0.0 : (s >= 1.0 ? 1.0 : min(1.0, b / (1.0 - s)));
    if (u_mode == 7) return b >= 1.0 ? 1.0 : (s <= 0.0 ? 0.0 : 1.0 - min(1.0, (1.0 - b) / s));
    if (u_mode == 8) return s <= 0.5 ? 2.0 * b * s : 1.0 - 2.0 * (1.0 - b) * (1.0 - s);
    if (u_mode == 9) return soft(b, s);
    if (u_mode == 10) return abs(b - s);
    if (u_mode == 11) return b + s - 2.0 * b * s;
    return s;
}
vec3 mixed(vec3 b, vec3 s) {
    if (u_mode == 12) return withLum(withSat(s, hi(b) - lo(b)), lum(b));
    if (u_mode == 13) return withLum(withSat(b, hi(s) - lo(s)), lum(b));
    if (u_mode == 14) return withLum(s, lum(b));
    if (u_mode == 15) return withLum(b, lum(s));
    return vec3(one(b.r, s.r), one(b.g, s.g), one(b.b, s.b));
}
void main() {
    if (u_mode == 100) {
        vec2 d = gl_FragCoord.xy - u_lens.xy;
        float r = length(d);
        vec2 q = d / u_lens.w;
        vec3 c = TEX(u_back, (floor(u_lens.xy + q) + 0.5) / u_size).rgb;
        vec2 g = abs(fract(u_lens.xy + q) - 0.5);
        c = mix(c, vec3(lum(c) > 0.5 ? 0.0 : 1.0), max(g.x, g.y) > 0.5 - 0.6 / u_lens.w ? 0.10 : 0.0);
        float a = clamp(u_lens.z - r + 0.5, 0.0, 1.0);
        f_color = vec4(c, 1.0) * a;
        return;
    }
    vec2 uv = gl_FragCoord.xy / u_size;
    vec4 b = TEX(u_back, uv);
    vec4 s = TEX(u_layer, uv);
    vec3 c = s.a > 0.0 ? clamp(s.rgb / s.a, 0.0, 1.0) : vec3(0.0);
    f_color = vec4(mix(b.rgb, clamp(mixed(b.rgb, c), 0.0, 1.0), s.a * u_alpha), b.a);
}";

struct Target {
    tex: glow::Texture,
    fbo: Option<glow::Framebuffer>,
}
struct Mixer {
    program: glow::Program,
    vao: Option<glow::VertexArray>,
    vbo: glow::Buffer,
    size: [i32; 2],
    back: Option<Target>,
    /// Una por nivel: una capa puede tener otra adentro.
    layers: Vec<Target>,
    open: Vec<Option<glow::Framebuffer>>,
}
thread_local! {
    static MIXER: RefCell<Option<Mixer>> = const { RefCell::new(None) };
}

impl Mixer {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let v = egui_glow::ShaderVersion::get(gl);
            let new = v.is_new_shader_interface();
            let program = gl.create_program()?;
            for (kind, src) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
                let s = gl.create_shader(kind)?;
                gl.shader_source(s, &format!("{}#define NEW {}\n{src}", v.version_declaration(), new as u8));
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) { return Err(gl.get_shader_info_log(s)) }
                gl.attach_shader(program, s);
                gl.delete_shader(s);
            }
            gl.bind_attrib_location(program, 0, "a_pos");
            gl.link_program(program);
            if !gl.get_program_link_status(program) { return Err(gl.get_program_info_log(program)) }
            let vbo = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            // Un triángulo que cubre todo.
            let data: Vec<u8> = [-1.0f32, -1.0, 3.0, -1.0, -1.0, 3.0].iter().flat_map(|v| v.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &data, glow::STATIC_DRAW);
            let vao = if new { Some(gl.create_vertex_array()?) } else { None };
            Ok(Self { program, vao, vbo, size: [0; 2], back: None, layers: vec![], open: vec![] })
        }
    }
    unsafe fn target(&self, gl: &glow::Context, fbo: bool) -> Result<Target, String> {
        unsafe {
            let tex = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::NEAREST), (glow::TEXTURE_MAG_FILTER, glow::NEAREST), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            let none = glow::PixelUnpackData::Slice(None);
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA as i32, self.size[0], self.size[1], 0, glow::RGBA, glow::UNSIGNED_BYTE, none);
            let fbo = if fbo {
                let was = gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING);
                let f = gl.create_framebuffer()?;
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(f));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
                let ok = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
                gl.bind_framebuffer(glow::FRAMEBUFFER, was);
                if !ok { return Err("textura de dibujo".into()) }
                Some(f)
            } else {
                None
            };
            Ok(Target { tex, fbo })
        }
    }
    unsafe fn fit(&mut self, gl: &glow::Context, size: [u32; 2]) -> Result<(), String> {
        unsafe {
            let size = size.map(|v| v as i32);
            if self.size != size {
                for t in self.layers.drain(..).chain(self.back.take()) {
                    gl.delete_texture(t.tex);
                    if let Some(f) = t.fbo { gl.delete_framebuffer(f) }
                }
                self.size = size;
            }
            if self.back.is_none() { self.back = Some(self.target(gl, false)?) }
            Ok(())
        }
    }
    unsafe fn begin(&mut self, gl: &glow::Context, r: [i32; 4], size: [u32; 2]) -> Result<(), String> {
        unsafe {
            if self.open.is_empty() { self.fit(gl, size)? }
            let k = self.open.len();
            if self.layers.len() <= k {
                let t = self.target(gl, true)?;
                self.layers.push(t);
            }
            self.open.push(gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING));
            gl.bind_framebuffer(glow::FRAMEBUFFER, self.layers[k].fbo);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(r[0], r[1], r[2], r[3]);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            Ok(())
        }
    }
    unsafe fn end(&mut self, gl: &glow::Context, r: [i32; 4], mode: i32, alpha: f32) {
        unsafe {
            let Some(below) = self.open.pop() else { return };
            gl.bind_framebuffer(glow::FRAMEBUFFER, below);
            let layer = self.layers[self.open.len()].tex;
            self.pass(gl, r, r, Some(layer), mode, alpha, [0.0; 4]);
        }
    }
    /// Copia lo pintado en `from` y dibuja `to` combinándolo.
    #[allow(clippy::too_many_arguments)]
    unsafe fn pass(&self, gl: &glow::Context, from: [i32; 4], to: [i32; 4], layer: Option<glow::Texture>, mode: i32, alpha: f32, lens: [f32; 4]) {
        unsafe {
            let Some(back) = &self.back else { return };
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(back.tex));
            let (x0, y0) = (from[0].max(0), from[1].max(0));
            let (x1, y1) = ((from[0] + from[2]).min(self.size[0]), (from[1] + from[3]).min(self.size[1]));
            if layer.is_some() {
                if x1 <= x0 || y1 <= y0 { return gl.active_texture(glow::TEXTURE0) }
                gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, x0, y0, x0, y0, x1 - x0, y1 - y0);
            }
            gl.active_texture(glow::TEXTURE0);
            if layer.is_some() {
                gl.bind_texture(glow::TEXTURE_2D, layer);
                gl.disable(glow::BLEND);
            }
            gl.viewport(to[0], to[1], to[2], to[3]);
            gl.use_program(Some(self.program));
            let at = |n: &str| gl.get_uniform_location(self.program, n);
            gl.uniform_1_i32(at("u_layer").as_ref(), 0);
            gl.uniform_1_i32(at("u_back").as_ref(), 1);
            gl.uniform_1_i32(at("u_mode").as_ref(), mode);
            gl.uniform_1_f32(at("u_alpha").as_ref(), alpha);
            gl.uniform_2_f32(at("u_size").as_ref(), self.size[0] as f32, self.size[1] as f32);
            gl.uniform_4_f32(at("u_lens").as_ref(), lens[0], lens[1], lens[2], lens[3]);
            if self.vao.is_some() { gl.bind_vertex_array(self.vao) }
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
            gl.enable_vertex_attrib_array(0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            if self.vao.is_some() { gl.bind_vertex_array(None) }
            gl.enable(glow::BLEND);
        }
    }
}

/// De puntos de egui a píxeles de OpenGL, con el origen abajo.
fn pixels(r: Rect, ppp: f32, screen: [u32; 2]) -> [i32; 4] {
    let (w, h) = (screen[0] as i32, screen[1] as i32);
    let f = |v: f32, m: i32| ((v * ppp).round() as i32).clamp(0, m);
    let (x0, x1, y0, y1) = (f(r.left(), w), f(r.right(), w), f(r.top(), h), f(r.bottom(), h));
    [x0, h - y1, x1 - x0, y1 - y0]
}

fn on_gpu(painter: &Painter, rect: Rect, f: impl Fn(&mut Mixer, &glow::Context, [i32; 4], [u32; 2]) -> Result<(), String> + Send + Sync + 'static) {
    let call = CallbackFn::new(move |info, p| {
        if BROKEN.load(Ordering::Relaxed) { return }
        let gl = p.gl();
        MIXER.with_borrow_mut(|m| {
            let r = (|| {
                if m.is_none() { *m = Some(unsafe { Mixer::new(gl)? }) }
                f(m.as_mut().unwrap(), gl, pixels(rect, info.pixels_per_point, info.screen_size_px), info.screen_size_px)
            })();
            if let Err(e) = r {
                eprintln!("Sin fusión de capas en la placa de video: {e}");
                BROKEN.store(true, Ordering::Relaxed);
            }
        });
    });
    painter.add(Shape::Callback(PaintCallback { rect, callback: Arc::new(call) }));
}

/// Dibuja `add` como una sola pieza y la mezcla con lo que ya está pintado. `bounds` tiene que contenerla entera.
pub fn group(painter: &Painter, bounds: Rect, opacity: f32, mode: Blend, add: impl FnOnce(&Painter)) {
    if opacity >= 0.999 && mode == Blend::Normal { return add(painter) }
    let r = bounds.intersect(painter.clip_rect()).intersect(painter.ctx().content_rect());
    if !r.is_positive() || opacity <= 0.0 { return }
    if BROKEN.load(Ordering::Relaxed) {
        let mut p = painter.clone();
        p.multiply_opacity(opacity * if mode == Blend::Normal { 1.0 } else { 0.6 });
        return add(&p);
    }
    let r = Rect::from_min_max(r.min.floor(), r.max.ceil());
    // La opacidad heredada (transiciones de pantalla) se aplica una sola vez, al mezclar.
    let mut inner = painter.with_clip_rect(r);
    let all = opacity * inner.opacity();
    inner.set_opacity(1.0);
    on_gpu(painter, r, |m, gl, px, size| unsafe { m.begin(gl, px, size) });
    add(&inner);
    on_gpu(painter, r, move |m, gl, px, _| { unsafe { m.end(gl, px, mode as i32, all) } Ok(()) });
}

/// Si esta placa no pudo mezclar.
pub fn broken() -> bool {
    BROKEN.load(Ordering::Relaxed)
}

/// Lupa redonda sobre lo que hay en `at`. Devuelve el color de ese punto, medido en el cuadro anterior.
pub fn loupe(painter: &Painter, at: Pos2, center: Pos2, radius: f32, zoom: f32) -> [u8; 3] {
    let to = Rect::from_center_size(center, Vec2::splat(radius * 2.0 + 2.0));
    on_gpu(painter, to, move |m, gl, px, size| unsafe {
        m.fit(gl, size)?;
        let k = px[2] as f32 / to.width();
        let h = size[1] as f32;
        let (x, y) = ((at.x * k).floor(), (h - at.y * k).floor());
        let mut c = [0u8; 4];
        gl.read_pixels(x as i32, y as i32, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut c)));
        PICKED.store(u32::from_be_bytes([0, c[0], c[1], c[2]]), Ordering::Relaxed);
        // El dibujo se centra en la lupa y lee alrededor del puntero: para eso la copia va corrida.
        let half = (radius * k / zoom).ceil() as i32 + 2;
        m.lens(gl, [x as i32, y as i32], half, px, radius * k, zoom);
        Ok(())
    });
    picked()
}
pub fn picked() -> [u8; 3] {
    let [_, r, g, b] = PICKED.load(Ordering::Relaxed).to_be_bytes();
    [r, g, b]
}

impl Mixer {
    unsafe fn lens(&self, gl: &glow::Context, at: [i32; 2], half: i32, to: [i32; 4], radius: f32, zoom: f32) {
        // Como el sombreador lee en el mismo punto donde dibuja, se copia el pedacito bajo el centro de la lupa.
        let c = [to[0] + to[2] / 2, to[1] + to[3] / 2];
        unsafe {
            let Some(back) = &self.back else { return };
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(back.tex));
            let n = 2 * half + 1;
            // Recorta la copia para no salirse de la pantalla ni de la textura.
            let (dx0, dy0) = ((half - at[0]).max(half - c[0]).max(0), (half - at[1]).max(half - c[1]).max(0));
            let over = |p: i32, m: i32| (p + half + 1 - m).max(0);
            let w = n - dx0 - over(at[0], self.size[0]).max(over(c[0], self.size[0]));
            let h = n - dy0 - over(at[1], self.size[1]).max(over(c[1], self.size[1]));
            if w <= 0 || h <= 0 { return }
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, c[0] - half + dx0, c[1] - half + dy0, at[0] - half + dx0, at[1] - half + dy0, w, h);
            self.pass(gl, [0, 0, 0, 0], to, None, 100, 1.0, [c[0] as f32 + 0.5, c[1] as f32 + 0.5, radius, zoom]);
        }
    }
}

/// Caja derecha que contiene un cuadrilátero.
pub fn around(q: &[Pos2]) -> Rect {
    q.iter().fold(Rect::NOTHING, |r, p| r.union(Rect::from_min_max(*p, pos2(p.x, p.y))))
}
