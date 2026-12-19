//! Design thumbnails rendered by the viewer, and CSS-filter helpers for the
//! template images (`hue-rotate`, `drop-shadow`) done once on the CPU.

use std::cell::RefCell;
use std::collections::HashMap;

use egui::{Color32, TextureId, Vec2};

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
