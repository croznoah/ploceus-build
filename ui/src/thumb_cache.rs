//! Rendered design previews kept on disk, so a recent design or an old version
//! is pictured at once on the next run instead of after its build.
//!
//! A preview is stored under a key made of everything that decides how it looks
//! (the file and its change time, or the commit; the design's colour; the size
//! in pixels) and the look's own revision, so a stale picture is never shown.

use std::path::PathBuf;
use std::sync::Arc;

use egui::{TextureHandle, TextureId, Vec2};

/// Bump when the renderer's look changes, so older pictures are not reused.
const LOOK: &str = "3";

/// What keeps a preview's texture alive: the render target it was drawn into,
/// or the texture it was loaded into from disk.
#[derive(Clone)]
pub enum Keep {
    Target(#[allow(dead_code)] Arc<crate::viewer::Target>),
    Handle(#[allow(dead_code)] TextureHandle),
}

/// A preview ready to draw: its texture, the design's size in points (the texture has room for the
/// shadow around it, see `viewer::thumb_rect`), and what keeps it.
#[derive(Clone)]
pub struct Pic {
    pub tex: TextureId,
    pub size: Vec2,
    #[allow(dead_code)]
    pub keep: Keep,
}

impl Pic {
    pub fn from_target(target: crate::viewer::Target, size: Vec2) -> Option<Self> {
        let tex = target.tex?;
        Some(Self { tex, size, keep: Keep::Target(Arc::new(target)) })
    }
}

pub fn dir() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        env("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Caches"))
    } else {
        env("XDG_CACHE_HOME").or_else(|| env("HOME").map(|h| h.join(".cache")))
    }
    .unwrap_or_else(std::env::temp_dir);
    base.join("ploceus-build").join("thumbs")
}

/// A key from the parts that decide a preview's look.
pub fn key(parts: &[&[u8]]) -> String {
    let mut h = 0xcbf29ce484222325u64;
    for part in std::iter::once(LOOK.as_bytes()).chain(parts.iter().copied()) {
        for b in part.iter().chain(&[0xff]) {
            h = (h ^ *b as u64).wrapping_mul(0x100000001b3);
        }
    }
    format!("{h:016x}")
}

/// The preview stored under `key`, rendered with its longer side `size_pt` points.
pub fn load(ctx: &egui::Context, key: &str, size_pt: f32) -> Option<Pic> {
    let img = image::open(dir().join(format!("{key}.png"))).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    // The bytes are exactly what the render target held, which egui samples as is.
    let ci = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], img.as_raw());
    let handle = ctx.load_texture(format!("thumb-{key}"), ci, egui::TextureOptions::LINEAR);
    let pad = 2.0 * crate::viewer::THUMB_PAD;
    let size = egui::vec2(w as f32, h as f32) * ((size_pt + pad) / w.max(h) as f32) - Vec2::splat(pad);
    Some(Pic { tex: handle.id(), size, keep: Keep::Handle(handle) })
}

/// Keep the preview in `target` under `key` (written off the UI thread).
pub fn store(rs: &egui_wgpu::RenderState, target: &crate::viewer::Target, key: &str) {
    let Some(img) = target.snapshot(rs) else { return };
    let key = key.to_string();
    std::thread::spawn(move || {
        let dir = dir();
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let tmp = dir.join(format!("{key}.{}.tmp", std::process::id()));
        if img.save_with_format(&tmp, image::ImageFormat::Png).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join(format!("{key}.png")));
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    });
}

/// Pixels per point thumbnails are rendered at (a little over the screen's, so
/// they stay sharp when drawn a bit larger).
pub fn ppp(ctx: &egui::Context) -> f32 {
    ctx.pixels_per_point().max(1.0) * 1.5
}
