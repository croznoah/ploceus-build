//! CSS `backdrop-filter: blur()` for translucent surfaces.
//!
//! - Cards over a 3D view: `viewer::View` keeps blurred copies of its rendered
//!   scene (one per blur radius asked for in the last frames) and publishes them
//!   here each frame; `paint` draws the part under a card, clipped to its
//!   rounded rect, before the card's own translucent fill.
//! - Full-page modals (Settings, Rename, Tutorial): `PageBlur` re-renders the
//!   page's own shapes (every layer below the modals) offscreen at half size and
//!   blurs that, only when those shapes change; `modal_backdrop` draws it under
//!   the scrim. The page keeps updating behind the modal (a theme switch made
//!   inside Settings shows through at once), as a live `backdrop-filter` does.

use egui::epaint::{ClippedShape, RectShape};
use egui::{Color32, Context, CornerRadius, Id, LayerId, Order, Painter, Rect, Vec2, pos2};
use egui_wgpu::wgpu;

use crate::blur::{Blur, Blurred};

/// The blurred copies of the 3D view drawn this frame: where it sits on screen,
/// and (blur in CSS px × 10, texture, uv extent).
#[derive(Clone)]
struct ViewerBackdrop {
    rect: Rect,
    pass: u64,
    list: Vec<(u32, egui::TextureId, Vec2)>,
}

/// Blur radii (CSS px × 10) that surfaces asked for, and the pass they last did.
#[derive(Clone, Default)]
struct Wanted(Vec<(u32, u64)>);

fn viewer_id() -> Id {
    Id::NULL.with("backdrop-viewer")
}

fn wanted_id() -> Id {
    Id::NULL.with("backdrop-wanted")
}

fn key(blur: f32) -> u32 {
    (blur * 10.0).round() as u32
}

/// The blur radii (CSS px) surfaces over a 3D view asked for in the last two passes.
pub fn wanted(ctx: &Context) -> Vec<f32> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Wanted>(wanted_id())).unwrap_or_default().0.iter().filter(|(_, p)| p + 2 >= pass).map(|(k, _)| *k as f32 / 10.0).collect()
}

/// A 3D view publishes its blurred copies for this frame (`list`: blur in CSS px, blurred).
pub fn publish_viewer(ctx: &Context, rect: Rect, list: &[(f32, &Blurred)]) {
    let b = ViewerBackdrop { rect, pass: ctx.cumulative_pass_nr(), list: list.iter().map(|(css, b)| (key(*css), b.tex, b.uv)).collect() };
    ctx.data_mut(|d| d.insert_temp(viewer_id(), b));
}

/// Paint the blurred 3D view under a surface at `rect` (`backdrop-filter: blur(blur px)`),
/// clipped to its rounded corners. Paint the surface's translucent fill after it.
/// The first frame a radius is asked for it isn't ready yet: nothing is drawn and
/// the view makes it for the next frame.
pub fn paint(painter: &Painter, rect: Rect, radius: impl Into<CornerRadius>, blur: f32) {
    let ctx = painter.ctx();
    let pass = ctx.cumulative_pass_nr();
    let k = key(blur);
    let fresh = ctx.data_mut(|d| {
        let w = d.get_temp_mut_or_default::<Wanted>(wanted_id());
        match w.0.iter_mut().find(|e| e.0 == k) {
            Some(e) => {
                e.1 = pass;
                true
            }
            None => {
                w.0.push((k, pass));
                false
            }
        }
    });
    let Some(b) = ctx.data(|d| d.get_temp::<ViewerBackdrop>(viewer_id())).filter(|b| b.pass == pass) else { return };
    let Some(&(_, tex, uv)) = b.list.iter().find(|e| e.0 == k) else {
        if !fresh {
            ctx.request_repaint();
        }
        return;
    };
    let src = b.rect;
    let to_uv = |p: egui::Pos2| pos2((p.x - src.left()) / src.width() * uv.x, (p.y - src.top()) / src.height() * uv.y);
    let uv_rect = Rect::from_min_max(to_uv(rect.min), to_uv(rect.max));
    painter.add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(tex, uv_rect));
}

// ---------------------------------------------------------------- the page behind a modal

fn page_id() -> Id {
    Id::NULL.with("backdrop-page")
}

/// CSS blur of the modals' `::backdrop`.
const MODAL_BLUR: f32 = 6.0;

/// Draw a modal's `::backdrop`: the page behind, blurred 6px, under `scrim`.
pub fn modal_backdrop(painter: &Painter, screen: Rect, scrim: Color32) {
    let ctx = painter.ctx();
    let pass = ctx.cumulative_pass_nr();
    if let Some((tex, uv, at)) = ctx.data(|d| d.get_temp::<(egui::TextureId, Vec2, u64)>(page_id())) {
        if at == pass {
            painter.image(tex, screen, Rect::from_min_max(pos2(0.0, 0.0), pos2(uv.x, uv.y)), Color32::WHITE);
        }
    }
    painter.rect_filled(screen, crate::widgets::cr(crate::widgets::page_radius(ctx)), scrim);
}

/// The page rendered offscreen and blurred, for `modal_backdrop`.
#[derive(Default)]
pub struct PageBlur {
    target: Option<(wgpu::TextureView, wgpu::TextureView, [u32; 2])>,
    blurred: Option<Blurred>,
    last: Vec<ClippedShape>,
    /// Render once more next frame: textures and glyphs new this frame are
    /// uploaded only after it, so the first render may miss them.
    again: bool,
}

impl PageBlur {
    /// Call after the page is painted and before any modal, while one is open.
    /// Re-renders and re-blurs only when the page's shapes changed.
    pub fn update(&mut self, ctx: &Context, rs: &egui_wgpu::RenderState, blur: &Blur, root: LayerId) {
        let mut layers: Vec<LayerId> = ctx
            .memory(|m| m.areas().visible_layer_ids())
            .into_iter()
            .filter(|l| *l != root && matches!(l.order, Order::Background | Order::Middle))
            .collect();
        layers.sort_by_key(|l| (l.order, l.id.value()));
        layers.insert(0, root);
        let tfs: Vec<_> = layers.iter().map(|l| ctx.layer_transform_to_global(*l)).collect();
        let shapes: Vec<ClippedShape> = ctx.graphics(|g| {
            let mut out = vec![];
            for (l, tf) in layers.iter().zip(&tfs) {
                let tf = *tf;
                if let Some(list) = g.get(*l) {
                    out.extend(list.all_entries().cloned().map(|mut s| {
                        if let Some(tf) = tf {
                            s.transform(tf);
                        }
                        s
                    }));
                }
            }
            out
        });
        let changed = shapes != self.last;
        if changed || self.again || self.blurred.is_none() {
            self.again = changed;
            if changed {
                ctx.request_repaint();
            }
            self.render(ctx, rs, blur, shapes.clone());
            self.last = shapes;
        }
        if let Some(b) = &self.blurred {
            let entry = (b.tex, b.uv, ctx.cumulative_pass_nr());
            ctx.data_mut(|d| d.insert_temp(page_id(), entry));
        }
    }

    /// Forget the last page (the modal closed), keeping the GPU buffers.
    pub fn idle(&mut self) {
        self.last.clear();
        self.again = false;
    }

    fn render(&mut self, ctx: &Context, rs: &egui_wgpu::RenderState, blur: &Blur, shapes: Vec<ClippedShape>) {
        let device = &rs.device;
        let ppp = ctx.pixels_per_point();
        let screen = ctx.content_rect();
        // Half resolution: the 6px blur hides it.
        let scale = 0.5;
        let size = [((screen.width() * ppp * scale).ceil() as u32).max(1), ((screen.height() * ppp * scale).ceil() as u32).max(1)];
        if self.target.as_ref().is_none_or(|t| t.2 != size) {
            let format = rs.target_format;
            let plain = format.remove_srgb_suffix();
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("page backdrop"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: if plain != format { std::slice::from_ref(&plain) } else { &[] },
            });
            let draw = tex.create_view(&Default::default());
            let sample = tex.create_view(&wgpu::TextureViewDescriptor { format: Some(plain), ..Default::default() });
            self.target = Some((draw, sample, size));
        }
        let (draw, sample, _) = self.target.as_ref().unwrap();
        let format = rs.target_format;
        // The page may sit inset in the window (its drawn frame): render it from its corner.
        let shapes: Vec<ClippedShape> = shapes
            .into_iter()
            .map(|mut c| {
                let d = -screen.min.to_vec2();
                c.clip_rect = c.clip_rect.translate(d);
                c.shape.translate(d);
                c
            })
            .collect();
        let jobs = ctx.tessellate(shapes, ppp * scale);
        let desc = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: ppp * scale };
        // The page's own background, so its anti-aliased outer edge has nothing darker to blend with.
        let bg = crate::widgets::theme(ctx).bg.to_normalized_gamma_f32();
        let lin = |c: f32| if format.is_srgb() { ((c + 0.055) / 1.055).powf(2.4) as f64 } else { c as f64 };
        let clear = wgpu::Color { r: lin(bg[0]), g: lin(bg[1]), b: lin(bg[2]), a: 1.0 };
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("page backdrop") });
        {
            let mut r = rs.renderer.write();
            let extra = r.update_buffers(device, &rs.queue, &mut enc, &jobs, &desc);
            let pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("page backdrop"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: draw,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            r.render(&mut pass.forget_lifetime(), &jobs, &desc);
            rs.queue.submit(extra.into_iter().chain([enc.finish()]));
        }
        blur.run(rs, sample, size, MODAL_BLUR * ppp * scale, &mut self.blurred);
    }
}
