//! Design tokens: cool greys in light mode, near-blacks a touch warm in dark mode, and ink (or
//! paper, in dark mode) for the accent. Colour is kept for part swatches and status.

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
    /// The 3D viewer's background, a solid fill as near to plain gray as the cards beside it.
    pub viewer: Color32,
    /// Behind a picture of a bought part, on a card.
    pub tile: Color32,
    // Drive (home) palette, which follows the Ploceus Design hub.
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
            bg1: hex(0xf5f7f9),
            bg2: hex(0xeff1f3),
            bg3: hex(0xe6e8ec),
            surface: hex(0xffffff),
            raised: rgba(255, 255, 255, 0.9),
            line: hex(0xe7e8eb),
            line2: hex(0xdcdfe4),
            text: hex(0x161718),
            text2: hex(0x494d54),
            muted: hex(0x6d7178),
            accent: hex(0x161718),
            accent_hover: hex(0x2f3237),
            on_accent: hex(0xffffff),
            accent_bg: rgba(22, 23, 24, 0.06),
            ok: hex(0x1f9d5c),
            ok_bg: rgba(31, 157, 92, 0.09),
            bad: hex(0xd93a3a),
            bad_bg: rgba(217, 58, 58, 0.08),
            warn: hex(0x8a5a12),
            warn_bg: rgba(255, 170, 40, 0.17),
            scrim: rgba(241, 243, 244, 0.7),
            viewer: hex(0xf9f9fa),
            tile: hex(0xf5f7f9),
            h_bg: hex(0xffffff),
            h_soft: hex(0xf5f7f9),
            h_line: hex(0xe3e5e9),
            h_ink: hex(0x161718),
            h_muted: hex(0x646870),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: hex(0x232325),
            bg1: hex(0x28282a),
            bg2: hex(0x353438),
            bg3: hex(0x403f44),
            surface: hex(0x2e2d30),
            raised: rgba(42, 42, 44, 0.9),
            line: hex(0x353538),
            line2: hex(0x464649),
            text: hex(0xf7f7f9),
            text2: hex(0xbfbec3),
            muted: hex(0x95949a),
            accent: hex(0xf7f7f9),
            accent_hover: hex(0xffffff),
            on_accent: hex(0x1b1a1d),
            accent_bg: rgba(255, 255, 255, 0.08),
            ok: hex(0x4cc38a),
            ok_bg: rgba(76, 195, 138, 0.1),
            bad: hex(0xff6b6b),
            bad_bg: rgba(255, 107, 107, 0.1),
            warn: hex(0xebb357),
            warn_bg: rgba(235, 179, 87, 0.1),
            scrim: rgba(27, 26, 29, 0.7),
            viewer: hex(0x1f1e21),
            tile: hex(0x2a2a2c),
            h_bg: hex(0x1b1a1d),
            h_soft: hex(0x232325),
            h_line: hex(0x363639),
            h_ink: hex(0xf7f7f9),
            h_muted: hex(0xa2a1a5),
        }
    }

    /// The editor's page, behind the cards: a step darker than they are in both themes.
    pub fn page(&self) -> Color32 {
        hex(if self.dark { 0x1b1a1d } else { 0xf1f3f4 })
    }

    /// What the chat is on, `wide` of the way from its card at the side to being alone in the window:
    /// there it is the page's color in the dark, in its outline (a light page is the gray one, so there it stays white).
    pub fn chat_ground(&self, wide: f32) -> Color32 {
        if self.dark { crate::widgets::lerp_color(self.bg, self.page(), wide) } else { self.bg }
    }

    /// A segmented control's track.
    pub fn track(&self) -> Color32 {
        if self.dark { self.page() } else { self.bg2 }
    }

    /// The thumb on it, over the option in use: lighter than the track in both themes.
    pub fn thumb(&self) -> Color32 {
        if self.dark { self.bg3 } else { self.surface }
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

/// The colour emoji font alone, for symbols written as emoji (`⚠️`).
pub const EMOJI: &str = "NotoColorEmoji";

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
    // Symbols Figtree and JetBrains Mono lack (arrows, maths, Greek, check
    // marks, warning signs): subsets of Noto Sans Math and Symbols 2 (OFL,
    // assets/fonts/NotoSans-OFL.txt); and the Command sign (assets/fonts/make-keys.py).
    const SYMBOLS: [(&str, &[u8]); 3] = [
        ("NotoSansMath", include_bytes!("../assets/fonts/NotoSansMath-subset.ttf")),
        ("NotoSansSymbols2", include_bytes!("../assets/fonts/NotoSansSymbols2-subset.ttf")),
        ("Keys", include_bytes!("../assets/fonts/Keys.ttf")),
    ];
    for (name, bytes) in SYMBOLS {
        defs.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    // Every emoji, in colour, last: Noto Color Emoji (COLRv1, OFL,
    // assets/fonts/NotoColorEmoji-OFL.txt), drawn by epaint's `color_fonts`.
    defs.font_data.insert(EMOJI.into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/NotoColorEmoji-COLRv1.ttf"))));
    defs.families.insert(FontFamily::Name(EMOJI.into()), vec![EMOJI.into(), "Figtree-500".into()]);
    let fallback = |first: &[&str]| -> Vec<String> { first.iter().copied().chain(SYMBOLS.iter().map(|s| s.0)).chain([EMOJI]).map(String::from).collect() };
    // Every family falls back to the others so a glyph Figtree lacks still shows.
    for name in SANS_NAMES.iter().chain(MONO_NAMES.iter()) {
        defs.families.insert(FontFamily::Name((*name).into()), fallback(&[name, "JetBrainsMono-400", "Figtree-500"]));
    }
    defs.families.insert(FontFamily::Proportional, fallback(&["Figtree-500", "JetBrainsMono-400"]));
    defs.families.insert(FontFamily::Monospace, fallback(&["JetBrainsMono-400", "Figtree-500"]));
    ctx.set_fonts(defs);
}

/// Per-design accent colours (`theme-color.js` SWATCHES): the tint of a design's card. Parts
/// are drawn in the colours their design gives them.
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


/// A design's colour, from its file: the same swatch every time it is pictured,
/// open or not.
pub fn design_theme(path: &std::path::Path) -> Color32 {
    let h = path.to_string_lossy().bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    hex(SWATCHES[(h % SWATCHES.len() as u32) as usize].1)
}
