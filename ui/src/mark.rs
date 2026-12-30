//! Ploceus's own mark, a design as any other (`assets/tour/logo.weave`), as the tour
//! shows it: it comes together from the ground up, each part onto the one before, and then
//! turns a little to and fro.

use egui::{Rect, Ui};

use crate::data::ModelKind;
use crate::viewer::{Camera, RenderOpts, Renderer, View};
use crate::widgets;

pub const TEXT: &str = include_str!("../assets/tour/logo.weave");

/// How long it takes to come together, in seconds, its turn into place with it.
const WHOLE: f32 = 2.0;

/// The mark `s` seconds after it began to come together, in the middle of the part `foot` of
/// `area`, seen from `pitch` degrees up.
#[allow(clippy::too_many_arguments)]
pub fn paint(ui: &mut Ui, view: &mut View, renderer: &mut Renderer, rs: &egui_wgpu::RenderState, area: Rect, foot: Rect, pitch: f32, kind: ModelKind, s: f32, o: RenderOpts) {
    const PARTS: [(&str, f32); 6] = [("plate", 0.0), ("ground", 0.16), ("bird", 0.34), ("tip", 0.52), ("under", 0.6), ("dot", 0.74)];
    let k = |from: f32| widgets::cubic_out(((s - 0.15 - from) / 0.85).clamp(0.0, 1.0));
    let o = RenderOpts {
        offsets: PARTS.iter().map(|(n, d)| (*n, glam::Vec3::Z * (1.0 - k(*d)) * (40.0 + 150.0 * d))).collect(),
        opacity: PARTS.iter().map(|(n, d)| (*n, (k(*d) * 2.5).min(1.0))).collect(),
        // (Under it once it is down.)
        shadow_dark: o.shadow_dark * k(0.0).powi(3),
        ..o
    };
    let turn = 7.0 * (s * 0.55).sin() - 26.0 * (1.0 - widgets::cubic_out((s / WHOLE).min(1.0)));
    let mut cam = Camera { yaw: (-106.0 + turn).to_radians(), pitch: pitch.to_radians(), ..Camera::iso() };
    cam.fit_in(glam::vec3(-52.0, -52.0, 0.0), glam::vec3(52.0, 52.0, 24.0), area.size(), foot.translate(-area.min.to_vec2()), 0.98);
    (view.cam, view.fitted) = (cam, true);
    let none = ui.interact(Rect::NOTHING, ui.scope_id().with("mark"), egui::Sense::hover());
    view.show(ui, renderer, rs, area, &none, kind, crate::theme::design_theme(std::path::Path::new("design.weave")), o);
}
