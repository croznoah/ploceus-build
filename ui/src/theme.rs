//! Design tokens from the old app's `app.css`: monochrome, the accent is ink in
//! light mode and paper in dark mode. Colour is reserved for part swatches and status.

use egui::{Color32, FontFamily, FontId, Shadow};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color32,
    pub bg1: Color32,
    pub bg2: Color32,
    pub bg3: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub line2: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub accent_bg: Color32,
    pub ok: Color32,
    pub ok_bg: Color32,
    pub bad: Color32,
    pub bad_bg: Color32,
    pub warn: Color32,
    pub warn_bg: Color32,
    pub scrim: Color32,
    /// Viewer background: radial gradient from `viewer_a` (centre, 50% 30%) to `viewer_b` (80%).
    pub viewer_a: Color32,
    pub viewer_b: Color32,
    // Drive (home) palette, which follows the Panda Design hub.
    pub h_bg: Color32,
    pub h_soft: Color32,
    pub h_line: Color32,
    pub h_ink: Color32,
    pub h_muted: Color32,
}

pub const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// CSS `rgba(r, g, b, a)`.
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0).round() as u8)
}

/// Same colour with `alpha` (0..1) applied on top of its current alpha.
pub fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a)
}

/// CSS `color-mix(in srgb, a p, b)`: `p` of `a`, the rest `b` (unmultiplied sRGB, alpha mixed too).
pub fn mix(a: Color32, p: f32, b: Color32) -> Color32 {
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let l = |x: u8, y: u8| (x as f32 * p + y as f32 * (1.0 - p)).round() as u8;
    // Premultiplied mix, as CSS does, so mixing with transparent keeps the hue.
    let a_out = aa as f32 * p + ba as f32 * (1.0 - p);
    if a_out <= 0.0 {
        return Color32::TRANSPARENT;
    }
    let pm = |x: u8, xa: u8, y: u8, ya: u8| {
        ((x as f32 * xa as f32 * p + y as f32 * ya as f32 * (1.0 - p)) / a_out).round().clamp(0.0, 255.0) as u8
    };
    if aa == 255 && ba == 255 {
        return Color32::from_rgb(l(ar, br), l(ag, bg), l(ab, bb));
    }
    Color32::from_rgba_unmultiplied(pm(ar, aa, br, ba), pm(ag, aa, bg, ba), pm(ab, aa, bb, ba), a_out.round() as u8)
}

impl Theme {
    pub fn light() -> Self {
        Self {
            dark: false,
            bg: hex(0xffffff),
            bg1: hex(0xf7f7f8),
            bg2: hex(0xf0f0f2),
            bg3: hex(0xe7e7ea),
            surface: hex(0xffffff),
            raised: rgba(255, 255, 255, 0.86),
            line: hex(0xebebee),
            line2: hex(0xdcdce1),
            text: hex(0x111113),
            text2: hex(0x4a4b52),
            muted: hex(0x8b8c94),
            accent: hex(0x111113),
            accent_hover: hex(0x2c2c30),
            on_accent: hex(0xffffff),
            accent_bg: rgba(17, 17, 19, 0.06),
            ok: hex(0x1f9d5c),
            ok_bg: rgba(31, 157, 92, 0.09),
            bad: hex(0xd93a3a),
            bad_bg: rgba(217, 58, 58, 0.08),
            warn: hex(0xb7791f),
            warn_bg: rgba(183, 121, 31, 0.1),
            scrim: rgba(250, 250, 251, 0.7),
            viewer_a: hex(0xffffff),
            viewer_b: hex(0xeef0f3),
            h_bg: hex(0xffffff),
            h_soft: hex(0xf5f6f8),
            h_line: hex(0xe4e6eb),
            h_ink: hex(0x1c2027),
            h_muted: hex(0x656c78),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: hex(0x0e0e10),
            bg1: hex(0x141416),
            bg2: hex(0x1b1b1e),
            bg3: hex(0x252528),
            surface: hex(0x18181b),
            raised: rgba(28, 28, 31, 0.86),
            line: hex(0x232326),
            line2: hex(0x313135),
            text: hex(0xf4f4f5),
            text2: hex(0xb6b6bd),
            muted: hex(0x7d7d86),
            accent: hex(0xf4f4f5),
            accent_hover: hex(0xffffff),
            on_accent: hex(0x0e0e10),
            accent_bg: rgba(255, 255, 255, 0.08),
            ok: hex(0x4cc38a),
            ok_bg: rgba(76, 195, 138, 0.1),
            bad: hex(0xff6b6b),
            bad_bg: rgba(255, 107, 107, 0.1),
            warn: hex(0xe8b04a),
            warn_bg: rgba(232, 176, 74, 0.1),
            scrim: rgba(8, 8, 10, 0.6),
            viewer_a: hex(0x1c1c20),
            viewer_b: hex(0x0f0f11),
            h_bg: hex(0x1a1c20),
            h_soft: hex(0x25282d),
            h_line: hex(0x2e3137),
            h_ink: hex(0xf8f9fb),
            h_muted: hex(0xabb1bb),
        }
    }

    /// `--shadow-sm`
    pub fn shadow_sm(&self) -> Vec<Shadow> {
        if self.dark {
            vec![sh(0, 1, 2, 0, rgba(0, 0, 0, 0.4))]
        } else {
            vec![sh(0, 1, 2, 0, rgba(16, 16, 20, 0.06)), sh(0, 1, 1, 0, rgba(16, 16, 20, 0.04))]
        }
    }
    /// `--shadow`
    pub fn shadow(&self) -> Vec<Shadow> {
        if self.dark {
            vec![sh(0, 8, 28, 0, rgba(0, 0, 0, 0.45)), sh(0, 1, 3, 0, rgba(0, 0, 0, 0.3))]
        } else {
            vec![sh(0, 6, 24, 0, rgba(16, 16, 20, 0.08)), sh(0, 1, 3, 0, rgba(16, 16, 20, 0.06))]
        }
    }
    /// `--shadow-lg`
    pub fn shadow_lg(&self) -> Vec<Shadow> {
        if self.dark {
            vec![sh(0, 28, 70, 0, rgba(0, 0, 0, 0.6)), sh(0, 4, 14, 0, rgba(0, 0, 0, 0.35))]
        } else {
            vec![sh(0, 24, 64, 0, rgba(16, 16, 20, 0.16)), sh(0, 4, 12, 0, rgba(16, 16, 20, 0.08))]
        }
    }
    /// Drive's `--h-shadow`.
    pub fn h_shadow(&self) -> Vec<Shadow> {
        if self.dark {
            vec![sh(0, 8, 26, 0, Color32::from_rgba_unmultiplied(0, 0, 0, 0x4d))]
        } else {
            vec![
                sh(0, 4, 18, 0, Color32::from_rgba_unmultiplied(0x20, 0x26, 0x36, 0x0f)),
                sh(0, 1, 3, 0, Color32::from_rgba_unmultiplied(0x20, 0x26, 0x36, 0x0a)),
            ]
        }
    }
}

/// CSS box-shadow `x y blur spread color`.
pub fn sh(x: i8, y: i8, blur: u8, spread: u8, color: Color32) -> Shadow {
    Shadow { offset: [x, y], blur, spread, color }
}

// ---------------------------------------------------------------- fonts

pub const WEIGHTS: [u16; 6] = [400, 500, 560, 600, 650, 700];
pub const MONO_WEIGHTS: [u16; 3] = [400, 500, 600];

fn nearest(w: u16, set: &[u16]) -> u16 {
    *set.iter().min_by_key(|&&s| (s as i32 - w as i32).abs()).unwrap()
}

/// Figtree at a CSS font-weight (snapped to the nearest bundled instance).
pub fn sans(size: f32, weight: u16) -> FontId {
    FontId::new(size, FontFamily::Name(SANS_NAMES[WEIGHTS.iter().position(|&w| w == nearest(weight, &WEIGHTS)).unwrap()].into()))
}

/// JetBrains Mono at a CSS font-weight.
pub fn mono(size: f32, weight: u16) -> FontId {
    FontId::new(size, FontFamily::Name(MONO_NAMES[MONO_WEIGHTS.iter().position(|&w| w == nearest(weight, &MONO_WEIGHTS)).unwrap()].into()))
}

const SANS_NAMES: [&str; 6] = ["Figtree-400", "Figtree-500", "Figtree-560", "Figtree-600", "Figtree-650", "Figtree-700"];
const MONO_NAMES: [&str; 3] = ["JetBrainsMono-400", "JetBrainsMono-500", "JetBrainsMono-600"];

pub fn install_fonts(ctx: &egui::Context) {
    use egui::{FontData, FontDefinitions};
    use std::sync::Arc;
    let mut defs = FontDefinitions::empty();
    let sans_bytes: [&'static [u8]; 6] = [
        include_bytes!("../assets/fonts/Figtree-400.ttf"),
        include_bytes!("../assets/fonts/Figtree-500.ttf"),
        include_bytes!("../assets/fonts/Figtree-560.ttf"),
        include_bytes!("../assets/fonts/Figtree-600.ttf"),
        include_bytes!("../assets/fonts/Figtree-650.ttf"),
        include_bytes!("../assets/fonts/Figtree-700.ttf"),
    ];
    let mono_bytes: [&'static [u8]; 3] = [
        include_bytes!("../assets/fonts/JetBrainsMono-400.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-500.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-600.ttf"),
    ];
    for (name, bytes) in SANS_NAMES.iter().zip(sans_bytes) {
        defs.font_data.insert((*name).into(), Arc::new(FontData::from_static(bytes)));
    }
    for (name, bytes) in MONO_NAMES.iter().zip(mono_bytes) {
        defs.font_data.insert((*name).into(), Arc::new(FontData::from_static(bytes)));
    }
    // Every family falls back to the others so a glyph Figtree lacks still shows.
    for name in SANS_NAMES.iter().chain(MONO_NAMES.iter()) {
        let mut chain = vec![(*name).to_string()];
        chain.push("JetBrainsMono-400".into());
        chain.push("Figtree-500".into());
        defs.families.insert(FontFamily::Name((*name).into()), chain);
    }
    defs.families.insert(FontFamily::Proportional, vec!["Figtree-500".into(), "JetBrainsMono-400".into()]);
    defs.families.insert(FontFamily::Monospace, vec!["JetBrainsMono-400".into(), "Figtree-500".into()]);
    ctx.set_fonts(defs);
}

/// Per-design theme colours (`theme-color.js` SWATCHES). Every part is drawn in a shade of one.
pub const SWATCHES: [(&str, u32); 8] = [
    ("Orange", 0xe8823a),
    ("Blue", 0x4f7fe0),
    ("Green", 0x33a36b),
    ("Purple", 0x8b62d9),
    ("Rose", 0xe0607e),
    ("Teal", 0x2aa5a0),
    ("Gold", 0xd4a22b),
    ("Slate", 0x6b7a90),
];

fn to_hsl(c: Color32) -> [f32; 3] {
    let (r, g, b) = (c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max == min {
        return [0.0, 0.0, l];
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, s, l]
}

fn from_hsl(h: f32, s: f32, l: f32) -> Color32 {
    let f = |n: f32| {
        let k = (n + h * 12.0) % 12.0;
        let a = s * l.min(1.0 - l);
        (255.0 * (l - a * (-1.0f32).max((k - 3.0).min(9.0 - k).min(1.0)))).round() as u8
    };
    Color32::from_rgb(f(0.0), f(8.0), f(4.0))
}

const STEPS: [f32; 12] = [0.0, 0.15, -0.14, 0.27, -0.24, 0.07, -0.07, 0.21, -0.19, 0.33, -0.29, 0.11];

/// `n` distinct shades of one colour, the first the colour itself (`theme-color.js` shades()).
pub fn shades(theme: Color32, n: usize) -> Vec<Color32> {
    let [h, s, l] = to_hsl(theme);
    let center = l.clamp(0.32, 0.68);
    (0..n)
        .map(|i| {
            if i == 0 && center == l {
                return theme;
            }
            let step = STEPS[i % STEPS.len()] + (i / STEPS.len()) as f32 * 0.03;
            from_hsl(h, s, (center + step).clamp(0.18, 0.86))
        })
        .collect()
}
