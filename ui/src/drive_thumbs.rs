//! Design thumbnails rendered by the viewer, and CSS-filter helpers for the
//! template images (`hue-rotate`, `drop-shadow`) done once on the CPU.

use std::cell::RefCell;
use std::collections::HashMap;

use egui::{Color32, TextureId, Vec2};

use crate::data::{ModelKind, Project};

thread_local! {
    /// (The last: it is of the build before, until there is one of this.)
    static THUMBS: RefCell<HashMap<(ModelKind, u32), (TextureId, Vec2, bool)>> = Default::default();
}

fn key(kind: ModelKind, theme: Color32) -> (ModelKind, u32) {
    (kind, u32::from_be_bytes(theme.to_array()))
}

pub fn get(p: &Project) -> Option<(TextureId, Vec2)> {
    THUMBS.with(|t| t.borrow().get(&key(p.model, p.theme)).map(|t| (t.0, t.1)))
}

pub fn set(kind: ModelKind, theme: Color32, tex: TextureId, size: Vec2) {
    THUMBS.with(|t| t.borrow_mut().insert(key(kind, theme), (tex, size, false)));
}

/// A design was built anew: it is shown as it was until there is a picture of how it is.
pub fn pass_on(old: ModelKind, new: ModelKind) {
    THUMBS.with(|t| {
        let mut t = t.borrow_mut();
        for k in t.keys().filter(|k| k.0 == old).copied().collect::<Vec<_>>() {
            if let Some((tex, size, _)) = t.remove(&k) {
                t.entry((new, k.1)).or_insert((tex, size, true));
            }
        }
    });
}

/// Forget every thumbnail of a model (an old build of a file).
pub fn remove(kind: ModelKind) {
    THUMBS.with(|t| t.borrow_mut().retain(|k, _| k.0 != kind));
}

pub fn has(kind: ModelKind, theme: Color32) -> bool {
    THUMBS.with(|t| t.borrow().get(&key(kind, theme)).is_some_and(|t| !t.2))
}
