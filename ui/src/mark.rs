//! Ploceus's own mark, a design as any other (`assets/tour/logo.weave`), as the tour and the start
//! page show it: it comes together from the ground up, each part onto the one before, and then
//! turns a little to and fro.

use std::sync::mpsc;

use egui::{Rect, Ui};

use crate::data::ModelKind;
use crate::theme::Theme;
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

/// The start page's: it comes together once, as the app starts.
#[derive(Default)]
pub struct Mark {
    building: Option<mpsc::Receiver<crate::real::Build>>,
    kind: Option<ModelKind>,
    view: View,
    /// How long it has been at it. (Not when it was last looked at: it waits while it is not.)
    s: f32,
}

impl Mark {
    /// `size` big round `mid`. `seen`: nothing is over the page.
    pub fn show(&mut self, ui: &mut Ui, renderer: &mut Renderer, rs: &egui_wgpu::RenderState, mid: egui::Pos2, size: f32, t: &Theme, seen: bool) {
        let Some(kind) = self.kind else {
            let rx = self.building.get_or_insert_with(|| {
                let (tx, rx) = mpsc::channel();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    _ = tx.send(crate::real::sketch(TEXT, None));
                    ctx.request_repaint();
                });
                rx
            });
            if let Ok(b) = rx.try_recv() {
                self.kind = Some(crate::real::register(b));
                self.building = None;
                ui.ctx().request_repaint();
            }
            return;
        };
        // It keeps still behind another window, once it is whole.
        if seen && (self.s < WHOLE || ui.input(|i| i.viewport().focused.unwrap_or(true))) {
            self.s += ui.input(|i| i.stable_dt).min(0.05);
            ui.ctx().request_repaint();
        }
        let foot = Rect::from_center_size(mid, egui::Vec2::splat(size));
        // (Room over it for its parts to come down through, and round it for its shadow.)
        let area = Rect::from_min_max(foot.min - egui::vec2(24.0, size * 0.5), foot.max + egui::Vec2::splat(24.0));
        let ppp = ui.ctx().pixels_per_point();
        let o = RenderOpts { dark: t.dark, shadow: Some((6.0 * ppp, 12.0 * ppp)), shadow_dark: 0.2, shadow_ink: [0.0; 3], ..Default::default() };
        paint(ui, &mut self.view, renderer, rs, area, foot, 60.0, kind, self.s, o);
    }
}
