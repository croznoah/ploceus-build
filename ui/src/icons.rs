//! Lucide icons, rasterised with resvg at the exact device-pixel size they are
//! drawn at and tinted at paint time (white strokes multiplied by the tint).

use std::collections::HashMap;

use egui::{Color32, ColorImage, Context, Mesh, Pos2, Rect, TextureHandle, TextureOptions, Vec2, pos2};

pub use crate::lucide::*;

/// An icon to draw: the Lucide inner markup plus the stroke width (Lucide default 2).
#[derive(Clone, Copy)]
pub struct Icon {
    pub svg: &'static str,
    pub stroke: f32,
    pub filled: bool,
}

pub const fn icon(svg: &'static str) -> Icon {
    Icon { svg, stroke: 2.0, filled: false }
}

/// A filled company logo (`brands`): fill, no stroke.
pub const fn brand(svg: &'static str) -> Icon {
    Icon { svg, stroke: 0.0, filled: true }
}

impl Icon {
    pub const fn stroke(self, stroke: f32) -> Icon {
        Icon { stroke, ..self }
    }
    /// `fill="currentColor"` as Lucide's Star does when starred.
    pub const fn filled(self) -> Icon {
        Icon { filled: true, ..self }
    }
}

impl From<&'static str> for Icon {
    fn from(svg: &'static str) -> Self {
        icon(svg)
    }
}

#[derive(Default)]
pub struct IconCache {
    map: HashMap<(usize, u32, u32, bool), TextureHandle>,
}

fn rasterize(svg: &str, stroke: f32, filled: bool, px: u32) -> ColorImage {
    let fill = if filled { "#fff" } else { "none" };
    // Stroke 0: a filled logo with no outline.
    let stroke_c = if stroke > 0.0 { "#fff" } else { "none" };
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="{fill}" stroke="{stroke_c}" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round">{svg}</svg>"##
    );
    let tree = resvg::usvg::Tree::from_str(&doc, &resvg::usvg::Options::default(), &resvg::usvg::Resolvers::default()).expect("icon svg");
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px).unwrap();
    let s = px as f32 / 24.0;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(s, s), &mut pixmap.as_mut());
    ColorImage::from_rgba_premultiplied([px as usize, px as usize], pixmap.data())
}

impl IconCache {
    fn texture(&mut self, ctx: &Context, icon: Icon, size: f32) -> TextureHandle {
        let px = (size * ctx.pixels_per_point()).round().max(1.0) as u32;
        let key = (icon.svg.as_ptr() as usize, px, (icon.stroke * 100.0) as u32, icon.filled);
        self.map
            .entry(key)
            .or_insert_with(|| {
                let img = rasterize(icon.svg, icon.stroke, icon.filled, px);
                ctx.load_texture(format!("icon-{key:?}"), img, TextureOptions::LINEAR)
            })
            .clone()
    }
}

thread_local! {
    static CACHE: std::cell::RefCell<IconCache> = Default::default();
}

/// Paint `icon` at `size` points centred on `center`, tinted `color`.
pub fn paint(painter: &egui::Painter, icon: impl Into<Icon>, center: Pos2, size: f32, color: Color32) {
    paint_rotated(painter, icon, center, size, color, 0.0)
}

/// An icon out of its place, in parts of its size: moved, turned (radians) and stretched about a
/// point from its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moved {
    pub by: Vec2,
    pub turn: f32,
    pub size: Vec2,
    pub about: Vec2,
}

impl Default for Moved {
    fn default() -> Self {
        Moved { by: Vec2::ZERO, turn: 0.0, size: Vec2::splat(1.0), about: Vec2::ZERO }
    }
}

/// Paint it as it moves.
pub fn paint_moved(painter: &egui::Painter, icon: impl Into<Icon>, center: Pos2, size: f32, color: Color32, m: Moved) {
    let tex = CACHE.with(|c| c.borrow_mut().texture(painter.ctx(), icon.into(), size));
    let about = center + m.about * size;
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    let place = |p: Pos2| about + (p - about) * m.size;
    let mut mesh = Mesh::with_texture(tex.id());
    mesh.add_rect_with_uv(Rect::from_min_max(place(rect.min), place(rect.max)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
    mesh.rotate(egui::emath::Rot2::from_angle(m.turn), about);
    mesh.translate(m.by * size);
    painter.add(mesh);
}

/// Paint rotated by `angle` radians about its centre (spinners, flipping chevrons).
pub fn paint_rotated(painter: &egui::Painter, icon: impl Into<Icon>, center: Pos2, size: f32, color: Color32, angle: f32) {
    let icon = icon.into();
    let ctx = painter.ctx();
    let tex = CACHE.with(|c| c.borrow_mut().texture(ctx, icon, size));
    // Snap to the pixel grid so 1:1 rasterised strokes stay crisp.
    let ppp = ctx.pixels_per_point();
    let half = Vec2::splat(size / 2.0);
    let min = ((center - half).to_vec2() * ppp).round() / ppp;
    let rect = Rect::from_min_size(min.to_pos2(), Vec2::splat(size));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if angle == 0.0 {
        painter.image(tex.id(), rect, uv, color);
    } else {
        let mut mesh = Mesh::with_texture(tex.id());
        mesh.add_rect_with_uv(rect, uv, color);
        mesh.rotate(egui::emath::Rot2::from_angle(angle), rect.center());
        painter.add(mesh);
    }
}

thread_local! {
    static SVGS: std::cell::RefCell<HashMap<(String, u32, u32), TextureHandle>> = Default::default();
}

/// Paint a whole SVG document (logo, glyphs) into `rect`, rasterised at device resolution.
/// `key` must change whenever the document does.
pub fn paint_svg(painter: &egui::Painter, key: &str, doc: &str, rect: Rect, tint: Color32) {
    paint_svg_turned(painter, key, doc, rect, tint, 0.0)
}

/// [`paint_svg`], turned by `angle` (radians) about its middle.
pub fn paint_svg_turned(painter: &egui::Painter, key: &str, doc: &str, rect: Rect, tint: Color32, angle: f32) {
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    let (w, h) = ((rect.width() * ppp).round().max(1.0) as u32, (rect.height() * ppp).round().max(1.0) as u32);
    let tex = SVGS.with(|m| {
        m.borrow_mut()
            .entry((key.to_string(), w, h))
            .or_insert_with(|| {
                let tree = resvg::usvg::Tree::from_str(doc, &resvg::usvg::Options::default(), &resvg::usvg::Resolvers::default()).expect("svg");
                let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).unwrap();
                let s = tree.size();
                let t = resvg::tiny_skia::Transform::from_scale(w as f32 / s.width(), h as f32 / s.height());
                resvg::render(&tree, t, &mut pixmap.as_mut());
                let img = ColorImage::from_rgba_premultiplied([w as usize, h as usize], pixmap.data());
                ctx.load_texture(format!("svg-{key}"), img, TextureOptions::LINEAR)
            })
            .clone()
    });
    let mut mesh = Mesh::with_texture(tex.id());
    mesh.add_rect_with_uv(rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
    if angle != 0.0 {
        mesh.rotate(egui::emath::Rot2::from_angle(angle), rect.center());
    }
    painter.add(mesh);
}

/// The Ploceus mark in `rect`: `assets/logo.svg`, the full-size drawing (`icon.svg` is the OS
/// app icon, padded per platform),
/// with a faint drop shadow that follows its outline (drawn by resvg, spilling past `rect`).
pub fn logo(painter: &egui::Painter, rect: Rect, dark: bool) {
    const ICON: &str = include_str!("../assets/logo.svg");
    // The icon's shapes, without its <svg> wrapper.
    let body = ICON.split_once('>').map_or("", |(_, rest)| rest).rsplit_once("</svg>").map_or("", |(b, _)| b);
    // Room round the 512-unit icon for the shadow to fade out in.
    const PAD: f32 = 64.0;
    let (color, opacity) = if dark { ("#000000", 0.45) } else { ("#101014", 0.12) };
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="{o} {o} {s} {s}"><defs><filter id="sh" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="10" stdDeviation="14" flood-color="{color}" flood-opacity="{opacity}"/></filter></defs><g filter="url(#sh)">{body}</g></svg>"##,
        s = 512.0 + 2.0 * PAD,
        o = -PAD,
    );
    let grow = rect.width() * PAD / 512.0;
    paint_svg(painter, if dark { "logo-dark" } else { "logo" }, &doc, rect.expand(grow), Color32::WHITE);
}

/// The placeholder for designs with no picture yet: a plain cube, which stands for any part.
pub fn object_glyph(painter: &egui::Painter, rect: Rect, top: Color32, left: Color32, right: Color32, line: Color32) {
    let c = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    let la = line.a() as f32 / 255.0;
    let doc = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120" viewBox="0 0 120 120" fill="none">
<path d="M60 8 L105 34 L60 60 L15 34 Z" fill="{t}"/><path d="M15 34 L60 60 L60 112 L15 86 Z" fill="{l}"/><path d="M60 60 L105 34 L105 86 L60 112 Z" fill="{r}"/>
<path d="M60 8 L105 34 L105 86 L60 112 L15 86 L15 34 Z M15 34 L60 60 L105 34 M60 60 L60 112" stroke="{ln}" stroke-opacity="{la}" stroke-width="3" stroke-linejoin="round" stroke-linecap="round"/></svg>"##,
        t = c(top),
        l = c(left),
        r = c(right),
        ln = c(line),
    );
    paint_svg(painter, &format!("glyph{}{}{}", c(top), c(left), c(line)), &doc, rect, Color32::WHITE);
}

/// Lucide's Printer.
pub const PRINTER: &str = r##"<path d="M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"/><path d="M6 9V3a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v6"/><rect x="6" y="14" width="12" height="8" rx="1"/>"##;
/// The ways of making in the Assembly tab: a sheet with cuts across it, one bent up, a milling
/// cutter over its table, two halves of a mould.
pub const SHEET_CUT: &str = r##"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 14 14 3"/><path d="M10 21 21 10"/>"##;
pub const SHEET_BENT: &str = r##"<path d="M4 3v15a2 2 0 0 0 2 2h15v-5H9V3z"/><path d="M14 4a7 7 0 0 1 6 6"/><path d="m17.4 8.4 2.8 2 1.6-3"/>"##;
pub const MILL: &str = r##"<path d="M8 2h8v5H8z"/><path d="M10 7v7l2 2 2-2V7"/><path d="m10 11.5 4-2"/><path d="M3 15v6h18v-6"/>"##;
pub const MOULD: &str = r##"<path d="M10 3H4a1 1 0 0 0-1 1v16a1 1 0 0 0 1 1h6v-5a4 4 0 0 1 0-8z"/><path d="M14 3h6a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1h-6v-5a4 4 0 0 0 0-8z"/>"##;
/// A print bed seen at an angle, and from above.
pub const BED_ANGLED: &str = r##"<path d="m12 5 10 5-10 5-10-5z"/><path d="M2 10v4l10 5 10-5v-4"/><path d="M12 15v4"/>"##;
pub const BED_TOP: &str = r##"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M8 3v18"/><path d="M16 3v18"/><path d="M3 8h18"/><path d="M3 16h18"/>"##;
/// `ScrewIcon.svelte`: a screw at 45° on Lucide's grid, for what is bought.
pub const SCREW: &str = r##"<g transform="translate(-1.94 1.94) rotate(45 12 12)"><rect x="7" y="1" width="10" height="5" rx="1.2"/><path d="M9.5 6v12.5l2.5 4 2.5-4V6"/><path d="M9.5 11.5l5-2.2"/><path d="M9.5 16l5-2.2"/></g>"##;

/// Lucide `import`: an arrow down into a tray.
pub const IMPORT: &str = r##"<path d="M12 3v12"/><path d="m8 11 4 4 4-4"/><path d="M8 5H4a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-4"/>"##;

/// Lucide `scan` with its bottom-right corner swapped for a plus: capture an area of the viewport.
pub const SCREENSHOT: &str = r##"<path d="M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z"/><circle cx="12" cy="13" r="3"/>"##;

/// Lucide `redo-2`: the mirror of `UNDO2`.
pub const ARROW_DOWN_LEFT: &str = r##"<path d="M17 7 7 17"/><path d="M17 17H7V7"/>"##;
pub const ARROW_DOWN_RIGHT: &str = r##"<path d="m7 7 10 10"/><path d="M17 7v10H7"/>"##;
/// Lucide `move`: every way at once.
pub const ARROWS_OUT: &str = r##"<path d="M12 2v20"/><path d="m15 19-3 3-3-3"/><path d="m19 9 3 3-3 3"/><path d="M2 12h20"/><path d="m5 9-3 3 3 3"/><path d="m9 5 3-3 3 3"/>"##;
pub const ARROW_UP_LEFT: &str = r##"<path d="M7 17V7h10"/><path d="M17 17 7 7"/>"##;
pub const REDO2: &str = r##"<path d="m15 14 5-5-5-5"/><path d="M20 9H9.5A5.5 5.5 0 0 0 4 14.5 5.5 5.5 0 0 0 9.5 20H13"/>"##;

/// Lucide `panel-right`: the mirror of `PANEL_LEFT`.
pub const PANEL_RIGHT: &str = r##"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>"##;

/// A 3D printer: its frame, and the gantry with the nozzle on it.
pub const PRINTER_3D: &str = r##"<path d="M2 21h20"/><path d="M5 21V3h14v18"/><path d="M5 8h14"/><path d="M9.5 8v4l2.5 3 2.5-3V8"/>"##;

/// The Checks tab's (Lucide, but for `STRENGTH`, `CLEARANCE`, `FATIGUE` and `FLEX`, drawn in its manner).
pub const FOCUS: &str = r##"<circle cx="12" cy="12" r="3"/><path d="M3 7V5a2 2 0 0 1 2-2h2"/><path d="M17 3h2a2 2 0 0 1 2 2v2"/><path d="M21 17v2a2 2 0 0 1-2 2h-2"/><path d="M7 21H5a2 2 0 0 1-2-2v-2"/>"##;
/// What the ruler measures, drawn in Lucide's manner.
pub const AREA: &str = r##"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 13 13 3"/><path d="M4 20 20 4"/><path d="M11 21 21 11"/>"##;
pub const PERIMETER: &str = r##"<path d="M5 3a2 2 0 0 0-2 2"/><path d="M19 3a2 2 0 0 1 2 2"/><path d="M21 19a2 2 0 0 1-2 2"/><path d="M5 21a2 2 0 0 1-2-2"/><path d="M9 3h1"/><path d="M9 21h1"/><path d="M14 3h1"/><path d="M14 21h1"/><path d="M3 9v1"/><path d="M21 9v1"/><path d="M3 14v1"/><path d="M21 14v1"/>"##;
pub const AROUND: &str = r##"<circle cx="12" cy="12" r="9.5" stroke-dasharray="3.4 4.06"/>"##;
pub const THICKNESS: &str = r##"<path d="M4 3h16"/><path d="M4 21h16"/><path d="M12 7.5v9"/><path d="m9.5 10 2.5-2.5 2.5 2.5"/><path d="m9.5 14 2.5 2.5 2.5-2.5"/>"##;
pub const RADIUS: &str = r##"<circle cx="12" cy="12" r="9.5"/><path d="M12 12h9.5"/><circle cx="12" cy="12" r="1"/>"##;
pub const CENTERS: &str = r##"<circle cx="5" cy="12" r="3"/><circle cx="19" cy="12" r="3"/><path d="M8 12h8"/>"##;
pub const ENDS: &str = r##"<circle cx="5" cy="19" r="2.5"/><circle cx="19" cy="5" r="2.5"/><path d="M6.8 17.2 17.2 6.8"/>"##;
pub const MOVE_DIAGONAL: &str = r##"<path d="M12 5h7v7"/><path d="M12 19H5v-7"/><path d="M5 19 19 5"/>"##;
/// A box with its lid lifted off.
pub const EXPLODED: &str = r##"<path d="m12 1.5 6.5 3-6.5 3-6.5-3z"/><path d="m12 10.5 6.5 3v6l-6.5 3-6.5-3v-6z"/><path d="m5.5 13.5 6.5 3 6.5-3"/><path d="M12 16.5v6"/>"##;
/// A part cut in two: the half that stays, hatched as a drawing has what is cut, and where the other was.
pub const SECTION: &str = r##"<path d="M12 4H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h6"/><path d="M12 2v20"/><path d="m4 13 8-8"/><path d="m5 19.5 7-7"/><path d="M16 4h2a2 2 0 0 1 2 2v2"/><path d="M20 11v2"/><path d="M20 16v2a2 2 0 0 1-2 2h-2"/>"##;
/// (Lucide's spline.)
pub const PATH: &str = r##"<circle cx="19" cy="5" r="2"/><circle cx="5" cy="19" r="2"/><path d="M5 17A12 12 0 0 1 17 5"/>"##;
pub const POINTER: &str = r##"<path d="M4.037 4.688a.495.495 0 0 1 .651-.651l16 6.5a.5.5 0 0 1-.063.947l-6.124 1.58a2 2 0 0 0-1.438 1.435l-1.579 6.126a.5.5 0 0 1-.947.063z"/>"##;
pub const CROSSHAIR: &str = r##"<circle cx="12" cy="12" r="8"/><path d="M22 12h-6"/><path d="M8 12H2"/><path d="M12 8V2"/><path d="M12 22v-6"/>"##;
pub const ZAP: &str = r##"<path d="M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z"/>"##;
pub const THERMOMETER: &str = r##"<path d="M14 4v10.54a4 4 0 1 1-4 0V4a2 2 0 0 1 4 0Z"/>"##;
pub const DROPLET: &str = r##"<path d="M12 22a7 7 0 0 0 7-7c0-2-1-3.9-3-5.5s-3.5-4-4-6.5c-.5 2.5-2 4.9-4 6.5C6 11.1 5 13 5 15a7 7 0 0 0 7 7z"/>"##;
/// The lines inside a print.
pub const INFILL: &str = r##"<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 14 14 3"/><path d="M10 21 21 10"/><path d="m3 10 11 11"/><path d="m10 3 11 11"/>"##;
pub const STRENGTH: &str = r##"<path d="M8 12h8"/><path d="M8 6v12"/><path d="M16 6v12"/><path d="M4 9v6"/><path d="M20 9v6"/>"##;
pub const CLEARANCE: &str = r##"<path d="M3 5v14"/><path d="M21 5v14"/><path d="M7 12h10"/><path d="m10 9-3 3 3 3"/><path d="m14 9 3 3-3 3"/>"##;
pub const VIBRATION: &str = r##"<path d="m2 8 2 2-2 2 2 2-2 2"/><path d="m22 8-2 2 2 2-2 2 2 2"/><rect width="8" height="14" x="8" y="5" rx="1"/>"##;
pub const FLAME: &str = r##"<path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z"/>"##;
// Two plates and the bead in the corner between them.
pub const WELD: &str = r##"<path d="M3 21h18v-5H3z"/><path d="M4 16V3h5v13"/><path d="M9 9c0 4 3 7 7 7"/>"##;
pub const COMBINE: &str = r##"<path d="M10 18H5a3 3 0 0 1-3-3v-1"/><path d="M14 2a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2"/><path d="M20 2a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2"/><path d="m7 21 3-3-3-3"/><rect x="14" y="14" width="8" height="8" rx="2"/><rect x="2" y="2" width="8" height="8" rx="2"/>"##;
pub const FLEX: &str = r##"<path d="M3 21h11"/><path d="M6 21V4" stroke-dasharray="2 3.4"/><path d="M10 21c0-8 2-12 9.5-14"/><path d="m15.6 4.6 4.4 2.2-2.2 4.4"/>"##;
pub const FEATHER: &str = r##"<path d="M12.67 19a2 2 0 0 0 1.416-.588l6.154-6.172a6 6 0 0 0-8.49-8.49L5.586 9.914A2 2 0 0 0 5 11.328V18a1 1 0 0 0 1 1z"/><path d="M16 8 2 22"/><path d="M17.5 15H9"/>"##;
pub const FATIGUE: &str = r##"<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M7.5 12.5h2l1.6-3.6 2.2 6 1.3-2.4h1.9"/>"##;

// Lucide's `diameter`, `move-horizontal`, `move-vertical`, `hash` and `weight` (ISC).
pub const DIAMETER: &str = r##"<circle cx="19" cy="19" r="2"/><circle cx="5" cy="5" r="2"/><path d="M6.48 3.66a10 10 0 0 1 13.86 13.86"/><path d="m6.41 6.41 11.18 11.18"/><path d="M3.66 6.48a10 10 0 0 0 13.86 13.86"/>"##;
pub const MOVE_HORIZONTAL: &str = r##"<path d="m18 8 4 4-4 4"/><path d="M2 12h20"/><path d="m6 8-4 4 4 4"/>"##;
pub const MOVE_VERTICAL: &str = r##"<path d="M12 2v20"/><path d="m8 18 4 4 4-4"/><path d="m8 6 4-4 4 4"/>"##;
pub const HASH: &str = r##"<path d="M4 9h16"/><path d="M4 15h16"/><path d="M10 3 8 21"/><path d="m16 3-2 18"/>"##;
/// A USB stick.
pub const USB: &str = r##"<rect width="10" height="13" x="7" y="9" rx="2.5"/><path d="M9 9V3.5A1.5 1.5 0 0 1 10.5 2h3A1.5 1.5 0 0 1 15 3.5V9"/><path d="M11 5.5h.01"/><path d="M13 5.5h.01"/>"##;
pub const WEIGHT: &str = r##"<circle cx="12" cy="5" r="3"/><path d="M6.5 8a2 2 0 0 0-1.905 1.46L2.1 18.5A2 2 0 0 0 4 21h16a2 2 0 0 0 1.925-2.54L19.4 9.5A2 2 0 0 0 17.48 8Z"/>"##;

// Lucide's `square-split-horizontal` and `chevrons-left-right` (ISC).
/// All of it in view: a full screen's corners, and what is in the middle of them. (The dot is
/// solid, by a line as wide as it is: a ring in them goes to a place.)
pub const FIT: &str = r##"<path d="M8 3H5a2 2 0 0 0-2 2v3"/><path d="M21 8V5a2 2 0 0 0-2-2h-3"/><path d="M3 16v3a2 2 0 0 0 2 2h3"/><path d="M16 21h3a2 2 0 0 0 2-2v-3"/><circle cx="12" cy="12" r="1.3" stroke-width="2.6"/>"##;
pub const SQUARE_SPLIT: &str = r##"<path d="M8 19H5c-1 0-2-1-2-2V7c0-1 1-2 2-2h3"/><path d="M16 5h3c1 0 2 1 2 2v10c0 1-1 2-2 2h-3"/><path d="M12 4v16"/>"##;
pub const CHEVRONS_LEFT_RIGHT: &str = r##"<path d="m9 7-5 5 5 5"/><path d="m15 7 5 5-5 5"/>"##;

// Lucide's `git-commit-horizontal` (ISC).
pub const GIT_COMMIT: &str = r##"<circle cx="12" cy="12" r="3"/><line x1="3" x2="9" y1="12" y2="12"/><line x1="15" x2="21" y1="12" y2="12"/>"##;

// Lucide's `move`, `circle-dot` and `redo-2` (ISC).
pub const MOVE: &str = r##"<path d="M12 2v20"/><path d="m15 19-3 3-3-3"/><path d="m19 9 3 3-3 3"/><path d="M2 12h20"/><path d="m5 9-3 3 3 3"/><path d="m9 5 3-3 3 3"/>"##;
