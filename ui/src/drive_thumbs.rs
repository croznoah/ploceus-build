//! Design thumbnails rendered by the viewer, and CSS-filter helpers for the
//! template images (`hue-rotate`, `drop-shadow`) done once on the CPU.

use std::cell::RefCell;
use std::collections::HashMap;

use egui::{Color32, ColorImage, TextureId, Vec2};

use crate::data::{ModelKind, Project};

thread_local! {
    static THUMBS: RefCell<HashMap<(ModelKind, u32), (TextureId, Vec2)>> = Default::default();
}

fn key(kind: ModelKind, theme: Color32) -> (ModelKind, u32) {
    (kind, u32::from_be_bytes(theme.to_array()))
}

pub fn get(p: &Project) -> Option<(TextureId, Vec2)> {
    THUMBS.with(|t| t.borrow().get(&key(p.model, p.theme)).copied())
}

pub fn set(kind: ModelKind, theme: Color32, tex: TextureId, size: Vec2) {
    THUMBS.with(|t| t.borrow_mut().insert(key(kind, theme), (tex, size)));
}

/// Forget every thumbnail of a model (an old build of a file).
pub fn remove(kind: ModelKind) {
    THUMBS.with(|t| t.borrow_mut().retain(|k, _| k.0 != kind));
}

pub fn has(kind: ModelKind, theme: Color32) -> bool {
    THUMBS.with(|t| t.borrow().contains_key(&key(kind, theme)))
}

/// CSS `filter: hue-rotate(deg)` (the feColorMatrix definition), on straight RGBA.
pub fn hue_rotate(img: &mut image::RgbaImage, deg: f32) {
    if deg == 0.0 {
        return;
    }
    let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
    let m = [
        [0.213 + c * 0.787 - s * 0.213, 0.715 - c * 0.715 - s * 0.715, 0.072 - c * 0.072 + s * 0.928],
        [0.213 - c * 0.213 + s * 0.143, 0.715 + c * 0.285 + s * 0.140, 0.072 - c * 0.072 - s * 0.283],
        [0.213 - c * 0.213 - s * 0.787, 0.715 - c * 0.715 + s * 0.715, 0.072 + c * 0.928 + s * 0.072],
    ];
    for p in img.pixels_mut() {
        let [r, g, b, a] = p.0;
        let v = [r as f32, g as f32, b as f32];
        let o = |row: [f32; 3]| (row[0] * v[0] + row[1] * v[1] + row[2] * v[2]).round().clamp(0.0, 255.0) as u8;
        p.0 = [o(m[0]), o(m[1]), o(m[2]), a];
    }
}

/// CSS `filter: drop-shadow(0 dy blur color)` baked in. Returns the image padded by
/// `pad` px on every side (draw it expanded by the same fraction).
pub fn drop_shadow(img: &image::RgbaImage, dy: f32, blur: f32, color: Color32, pad: u32) -> ColorImage {
    let (w, h) = (img.width() + pad * 2, img.height() + pad * 2);
    let mut alpha = vec![0f32; (w * h) as usize];
    let off = dy.round() as i64;
    for (x, y, p) in img.enumerate_pixels() {
        let (xx, yy) = (x as i64 + pad as i64, y as i64 + pad as i64 + off);
        if yy >= 0 && yy < h as i64 {
            alpha[(yy as u32 * w + xx as u32) as usize] = p.0[3] as f32 / 255.0;
        }
    }
    // Three box blurs approximate a gaussian with sigma = blur / 2.
    let sigma = blur / 2.0;
    let r = ((sigma * sigma * 4.0 + 1.0).sqrt() / 2.0).round().max(1.0) as i64;
    for _ in 0..3 {
        alpha = box_blur(&alpha, w as i64, h as i64, r, true);
        alpha = box_blur(&alpha, w as i64, h as i64, r, false);
    }
    let [cr, cg, cb, ca] = color.to_srgba_unmultiplied();
    let ca = ca as f32 / 255.0;
    let mut out = ColorImage::filled([w as usize, h as usize], Color32::TRANSPARENT);
    for y in 0..h {
        for x in 0..w {
            let sa = alpha[(y * w + x) as usize] * ca;
            let (ix, iy) = (x as i64 - pad as i64, y as i64 - pad as i64);
            let src = if ix >= 0 && iy >= 0 && (ix as u32) < img.width() && (iy as u32) < img.height() {
                img.get_pixel(ix as u32, iy as u32).0
            } else {
                [0, 0, 0, 0]
            };
            let a = src[3] as f32 / 255.0;
            // Source over shadow, straight alpha.
            let oa = a + sa * (1.0 - a);
            let mixc = |s: u8, c: u8| if oa > 0.0 { ((s as f32 * a + c as f32 * sa * (1.0 - a)) / oa).round() as u8 } else { 0 };
            out[(x as usize, y as usize)] = Color32::from_rgba_unmultiplied(mixc(src[0], cr), mixc(src[1], cg), mixc(src[2], cb), (oa * 255.0).round() as u8);
        }
    }
    out
}

fn box_blur(src: &[f32], w: i64, h: i64, r: i64, horizontal: bool) -> Vec<f32> {
    let mut out = vec![0f32; src.len()];
    let (outer, inner) = if horizontal { (h, w) } else { (w, h) };
    let idx = |o: i64, i: i64| if horizontal { (o * w + i) as usize } else { (i * w + o) as usize };
    let norm = 1.0 / (2 * r + 1) as f32;
    for o in 0..outer {
        let mut acc = 0.0;
        for i in -r..=r {
            if (0..inner).contains(&i) {
                acc += src[idx(o, i)];
            }
        }
        for i in 0..inner {
            out[idx(o, i)] = acc * norm;
            let (add, sub) = (i + r + 1, i - r);
            if add < inner {
                acc += src[idx(o, add)];
            }
            if sub >= 0 {
                acc -= src[idx(o, sub)];
            }
        }
    }
    out
}
