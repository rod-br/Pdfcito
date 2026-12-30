//! Colores y tipografías. La paleta sale de la cartuchera: rojo de corregir, azul de birome, amarillo resaltador.
use crate::core::fonts;
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, TextStyle};
use egui::epaint::text::VariationCoords;
use std::cell::Cell;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Pal {
    /// 0 claro, 1 oscuro. Los valores intermedios animan el cambio.
    pub t: f32,
    pub desk: Color32,
    pub surface: Color32,
    pub sunken: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub red: Color32,
    pub red_soft: Color32,
    pub blue: Color32,
    pub blue_soft: Color32,
    pub yellow: Color32,
    pub green: Color32,
    /// El papel cálido donde vive Cito.
    pub cream: Color32,
}

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

fn at(t: f32) -> Pal {
    let m = |l: u32, d: u32| mix(c(l), c(d), t);
    Pal {
        t,
        desk: m(0xE8EBF1, 0x11141B),
        surface: m(0xFFFFFF, 0x1C212C),
        sunken: m(0xF2F4F8, 0x151922),
        hover: m(0xE9EDF5, 0x272E3C),
        line: m(0xD9DEE8, 0x2E3645),
        ink: m(0x18213A, 0xEDF0F7),
        muted: m(0x5C6780, 0x98A3BA),
        red: m(0xE8402F, 0xFF6352),
        red_soft: m(0xFDE7E4, 0x3A2226),
        blue: m(0x2A55E5, 0x7C9BFF),
        blue_soft: m(0xE4EAFD, 0x232D4D),
        yellow: m(0xFFD23F, 0xFFD23F),
        green: m(0x168A55, 0x4CCB8C),
        cream: m(0xFCF0DD, 0x2B2620),
    }
}

thread_local! {
    static NOW: Cell<Pal> = Cell::new(at(0.0));
    static CALM: Cell<bool> = const { Cell::new(false) };
}
pub fn pal() -> Pal {
    NOW.get()
}
/// Con «menos movimiento» las animaciones llegan de una.
pub fn calm() -> bool {
    CALM.get()
}

/// Tamaño que se puede dibujar: nunca cero, y de a cuartos de punto para no llenar la textura de letras al animar.
fn px(size: f32) -> f32 {
    (size.max(1.0) * 4.0).round() / 4.0
}
pub fn display(size: f32) -> FontId {
    FontId::new(px(size), FontFamily::Name("titulo".into()))
}
pub fn body(size: f32) -> FontId {
    FontId::new(px(size), FontFamily::Proportional)
}
pub fn strong(size: f32) -> FontId {
    FontId::new(px(size), FontFamily::Name("fuerte".into()))
}
pub fn filled(size: f32) -> FontId {
    FontId::new(px(size), FontFamily::Name("relleno".into()))
}

pub struct Fonts {
    defs: FontDefinitions,
}

impl Fonts {
    pub fn install(ctx: &egui::Context) -> Self {
        let mut d = FontDefinitions::empty();
        let mut var = |name: &str, bytes: &'static [u8], coords: &[(&[u8; 4], f32)]| {
            let mut f = FontData::from_static(bytes);
            f.tweak.coords = VariationCoords::new(coords.iter().map(|(t, v)| (**t, *v)));
            d.font_data.insert(name.into(), Arc::new(f));
        };
        static FIGTREE: &[u8] = include_bytes!("../../assets/fonts/Figtree.ttf");
        static BRICOLAGE: &[u8] = include_bytes!("../../assets/fonts/Bricolage.ttf");
        var("figtree", FIGTREE, &[(b"wght", 450.0)]);
        var("figtree-fuerte", FIGTREE, &[(b"wght", 650.0)]);
        var("bricolage", BRICOLAGE, &[(b"wght", 720.0), (b"opsz", 40.0)]);
        d.font_data.insert("iconos".into(), Arc::new(egui_phosphor::Variant::Regular.font_data()));
        d.font_data.insert("iconos-llenos".into(), Arc::new(egui_phosphor::Variant::Fill.font_data()));
        // Liberation cubre griego y cirílico, que Figtree no trae.
        d.font_data.insert("reserva".into(), Arc::new(FontData::from_owned(fonts::face("Liberation Sans").data.to_vec())));
        let fam = |n: &str| vec![n.to_string(), "iconos".into(), "reserva".into()];
        d.families.insert(FontFamily::Proportional, fam("figtree"));
        d.families.insert(FontFamily::Monospace, vec!["reserva".into()]);
        d.families.insert(FontFamily::Name("fuerte".into()), fam("figtree-fuerte"));
        d.families.insert(FontFamily::Name("titulo".into()), fam("bricolage"));
        d.families.insert(FontFamily::Name("relleno".into()), vec!["iconos-llenos".into(), "reserva".into()]);
        let mut s = Self { defs: d };
        for f in fonts::SCRIPTS {
            s.add(f);
        }
        ctx.set_fonts(s.defs.clone());
        s
    }
    /// Sin fuentes propias, para dibujar cosas que no llevan texto.
    pub fn none() -> Self {
        Self { defs: FontDefinitions::empty() }
    }
    fn add(&mut self, key: &str) {
        let face = fonts::face(key);
        let mut f = FontData::from_owned(face.data.to_vec());
        f.index = face.index;
        self.defs.font_data.insert(key.into(), Arc::new(f));
        self.defs.families.insert(FontFamily::Name(key.into()), vec![key.into(), "reserva".into()]);
    }
    /// Familia de egui para una fuente de documento. Las nuevas quedan listas en el cuadro siguiente.
    pub fn family(&mut self, ctx: &egui::Context, key: &str) -> FontFamily {
        let fam = FontFamily::Name(key.into());
        if !self.defs.families.contains_key(&fam) {
            self.add(key);
            ctx.set_fonts(self.defs.clone());
            ctx.request_repaint();
        }
        if ctx.fonts(|f| f.definitions().families.contains_key(&fam)) { fam } else { FontFamily::Proportional }
    }
}

/// Pone los colores. Con `now` cambian de golpe, sin fundirse.
pub fn apply(ctx: &egui::Context, dark: bool, calm: bool, now: bool) {
    CALM.set(calm);
    let t = ctx.animate_bool_with_time(egui::Id::unique("tema"), dark, if calm || now { 0.0 } else { 0.35 });
    let p = at(t);
    let first = ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("tema-puesto")));
    if first == Some(t) {
        return;
    }
    NOW.set(p);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("tema-puesto"), t));
    ctx.options_mut(|o| o.fallback_theme = egui::Theme::Light);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, body(12.0)),
            (TextStyle::Body, body(14.0)),
            (TextStyle::Button, body(14.0)),
            (TextStyle::Heading, display(22.0)),
            (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 7.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_width = 150.0;
        s.spacing.scroll = egui::style::ScrollStyle { floating_allocated_width: 6.0, ..egui::style::ScrollStyle::floating() };
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.35;
        let v = &mut s.visuals;
        v.panel_fill = p.desk;
        v.window_fill = p.surface;
        v.extreme_bg_color = p.sunken;
        v.faint_bg_color = p.sunken;
        v.override_text_color = Some(p.ink);
        v.weak_text_color = Some(p.muted);
        v.hyperlink_color = p.blue;
        v.selection.bg_fill = mix(p.blue_soft, p.blue, 0.25);
        v.selection.stroke = Stroke::new(1.5, p.blue);
        v.window_stroke = Stroke::new(1.0, p.line);
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(12);
        v.popup_shadow = shadow(18, 8, 0.16);
        v.window_shadow = shadow(48, 20, 0.22);
        let r = CornerRadius::same(9);
        for (w, bg, line) in [
            (&mut v.widgets.noninteractive, p.surface, p.line),
            (&mut v.widgets.inactive, p.sunken, p.line),
            (&mut v.widgets.hovered, p.hover, mix(p.line, p.ink, 0.25)),
            (&mut v.widgets.active, p.hover, p.blue),
            (&mut v.widgets.open, p.hover, p.line),
        ] {
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.5, p.ink);
            w.corner_radius = r;
            w.expansion = 0.0;
        }
        v.slider_trailing_fill = true;
    });
}

pub fn shadow(blur: u8, y: i8, a: f32) -> Shadow {
    let k = if pal().t > 0.5 { 2.0 } else { 1.0 };
    Shadow { offset: [0, y], blur, spread: 0, color: Color32::from_rgba_unmultiplied(12, 20, 44, (a * k * 255.0).min(200.0) as u8) }
}
