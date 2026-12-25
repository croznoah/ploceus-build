//! The rename dialog (`RenameDialog.svelte`): one field, Cancel and Rename.
//! It enters over 0.26s (fade, scale 0.97 → 1, 8px rise) and leaves over 0.16s
//! (fade, scale 1 → 0.98); the scrim behind shows and goes at once, as `::backdrop` did.

use egui::emath::TSTransform;
use egui::{Align2, Context, Id, LayerId, Order, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::icons;
use crate::theme::{Theme, alpha, sans};
use crate::widgets::{self, IconBtn, Pill, cr, ease, galley, galley_ls, put};

pub struct RenameState {
    /// The design being renamed (the caller's id).
    pub project: u32,
    /// The chat of that design being renamed, if it is not the design itself.
    pub chat: Option<u64>,
    /// Its title when the dialog opened.
    pub title: String,
    draft: String,
    opened: f64,
    closing: Option<f64>,
    frame: u32,
    /// Screenshot scene: start closing on this frame.
    close_on: Option<u32>,
}

impl RenameState {
    pub fn new(project: u32, title: &str) -> Self {
        Self { project, chat: None, title: title.to_string(), draft: title.to_string(), opened: f64::NAN, closing: None, frame: 0, close_on: None }
    }

    pub fn chat(project: u32, chat: u64, title: &str) -> Self {
        Self { chat: Some(chat), ..Self::new(project, title) }
    }

    /// `PLOCEUS_SCENE=rename` (open) or `rename-exit` (closing after a few frames).
    pub fn for_scene(scene: &str, project: u32, title: &str) -> Option<Self> {
        let mut st = Self::new(project, title);
        match scene {
            "rename" => {}
            "rename-exit" => {
                st.draft = "Sensor box v2".into();
                st.close_on = Some(20);
            }
            _ => return None,
        }
        Some(st)
    }

    fn close(&mut self, now: f64) {
        if self.closing.is_none() {
            self.closing = Some(now);
        }
    }
}

pub enum RenameResult {
    /// Rename pressed with a new title: set it now. The dialog keeps animating out
    /// and reports `Close` when it is gone.
    Save(String),
    /// The exit animation finished: drop the state.
    Close,
}

/// `designTitle`: trim, capitalise the first letter, at most 80 characters.
fn design_title(value: &str) -> String {
    let mut done = false;
    let s: String = value
        .trim()
        .chars()
        .map(|c| {
            if !done && c.is_alphabetic() {
                done = true;
                c.to_uppercase().next().unwrap_or(c)
            } else {
                c
            }
        })
        .collect();
    s.chars().take(80).collect::<String>().trim_end().to_string()
}

/// `PLOCEUS_ANIM_FREEZE=<seconds>`: show the running animation that long after it started.
fn freeze() -> Option<f32> {
    std::env::var("PLOCEUS_ANIM_FREEZE").ok().and_then(|v| v.parse().ok())
}

pub fn show(ctx: &Context, st: &mut RenameState, t: &Theme) -> Option<RenameResult> {
    let now = ctx.input(|i| i.time);
    st.frame += 1;
    if st.opened.is_nan() {
        st.opened = now;
    }
    if st.close_on == Some(st.frame) {
        st.close(now);
    }
    let field_id = Id::NULL.with("rename-field");

    // Enter: opacity 0 → 1, scale .97 → 1, translateY 8 → 0. Exit: opacity → 0, scale → .98.
    let (op, scale, dy) = match st.closing {
        Some(at) => {
            let age = freeze().unwrap_or((now - at) as f32);
            if age >= 0.16 && freeze().is_none() {
                return Some(RenameResult::Close);
            }
            let k = ease((age / 0.16).clamp(0.0, 1.0));
            (1.0 - k, 1.0 - 0.02 * k, 0.0)
        }
        None => {
            let age = freeze().unwrap_or((now - st.opened) as f32);
            let k = ease((age / 0.26).clamp(0.0, 1.0));
            (k, 0.97 + 0.03 * k, 8.0 * (1.0 - k))
        }
    };
    if freeze().is_none() {
        ctx.request_repaint();
    }

    let screen = ctx.content_rect();
    // `::backdrop { background: var(--scrim); backdrop-filter: blur(6px) }`.
    egui::Area::new(Id::NULL.with("rename-backdrop")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        ui.allocate_exact_size(screen.size(), Sense::click());
        crate::backdrop::modal_backdrop(ui.painter(), screen, t.scrim);
    });

    let w = 440f32.min(screen.width() * 0.94);
    let h = 1.0 + 54.0 + 89.5 + 59.0 + 1.0;
    let rect = Rect::from_center_size(screen.center(), vec2(w, h));
    let layer = LayerId::new(Order::Foreground, Id::NULL.with("rename-dialog"));
    // transform-origin: centre.
    let c = rect.center().to_vec2();
    ctx.set_transform_layer(layer, TSTransform::new(c - c * scale + vec2(0.0, dy), scale));
    ctx.move_to_top(layer);

    let closing = st.closing.is_some();
    let mut save = false;
    let mut close = false;
    egui::Area::new(Id::NULL.with("rename-dialog")).order(Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        ui.set_opacity(op);
        let (_, _) = ui.allocate_exact_size(rect.size(), Sense::click());
        let p = ui.painter().clone();
        widgets::card(&p, rect, 24.0, t.bg1, Some(t.line2), &t.shadow_lg());
        let l = rect.left() + 1.0;
        let r = rect.right() - 1.0;
        // Header.
        let hy = rect.top() + 1.0 + 14.0 + 17.0;
        put(&p, pos2(l + 24.0, hy), Align2::LEFT_CENTER, galley_ls(ui, if st.chat.is_some() { "Rename chat" } else { "Rename design" }, sans(20.0, 700), t.text, -0.4 / 20.0));
        if IconBtn::new(icons::X).icon_size(17.0).show(ui, pos2(r - 16.0 - 17.0, hy), "rename-close").on_hover_text("Close").clicked() {
            close = true;
        }
        // Content.
        let ct = rect.top() + 1.0 + 54.0;
        put(&p, pos2(l + 24.0, ct + 6.0 + 9.75), Align2::LEFT_CENTER, galley(ui, "Name", sans(13.0, 600), t.text));
        let field = Rect::from_min_max(pos2(l + 24.0, ct + 6.0 + 19.5 + 6.0), pos2(r - 24.0, ct + 6.0 + 19.5 + 6.0 + 40.0));
        let focused = ui.ctx().memory(|m| m.has_focus(field_id));
        let mut f = ui.ctx().animate_bool_with_time_and_easing(field_id.with("focus"), focused, 0.18, ease);
        if let (Some(fz), true, None) = (freeze(), focused, st.closing) {
            // Frozen enter: the focus ring started with the dialog.
            f = ease((fz / 0.18).clamp(0.0, 1.0));
        }
        if f > 0.0 {
            p.rect_filled(field.expand(3.0), cr(13.0), alpha(t.accent_bg, f));
        }
        p.rect(field, cr(10.0), t.surface, Stroke::new(1.0, widgets::lerp_color(t.line2, t.muted, f)), StrokeKind::Inside);
        let inner = Rect::from_min_max(pos2(field.left() + 12.0, field.top()), pos2(field.right() - 16.0, field.bottom()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt("rename-edit"));
        // Chromium hides the caret while text is selected.
        let selecting = st.frame <= 2
            || egui::text_edit::TextEditState::load(ui.ctx(), field_id)
                .and_then(|te| te.cursor.char_range())
                .is_some_and(|r| !r.is_empty());
        if selecting {
            child.visuals_mut().text_cursor.stroke.width = 0.0;
        }
        let edit = egui::TextEdit::singleline(&mut st.draft)
            .id(field_id)
            .char_limit(80)
            .frame(egui::Frame::NONE)
            .font(sans(14.0, 480))
            .text_color(t.text)
            .align(egui::Align2::LEFT_CENTER)
            .margin(egui::Margin::ZERO);
        let resp = child.put(inner, edit);
        if st.frame <= 2 {
            // input.select() after showModal(): focus the field, all text selected.
            resp.request_focus();
            if let Some(mut te) = egui::text_edit::TextEditState::load(ui.ctx(), field_id) {
                let n = st.draft.chars().count();
                te.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                te.store(ui.ctx(), field_id);
            }
            ui.ctx().request_repaint();
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            save = true;
        }
        // Footer.
        let ft = ct + 89.5;
        widgets::hline(&p, rect.left(), rect.right(), ft + 0.5, t.line);
        let fy = ft + 1.0 + 12.0 + 17.0;
        let next = design_title(&st.draft);
        let ok = Pill::new("Rename").primary().enabled(!next.is_empty()).show_at(ui, pos2(r - 24.0, fy), Align2::RIGHT_CENTER);
        if ok.clicked() {
            save = true;
        }
        if Pill::new("Cancel").ghost().show_at(ui, pos2(ok.rect.left() - 8.0, fy), Align2::RIGHT_CENTER).clicked() {
            close = true;
        }
    });

    if closing {
        return None;
    }
    // closedby="any": Esc or a click on the backdrop closes.
    let outside = ctx.input(|i| i.pointer.primary_clicked())
        && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pp| !rect.contains(pp));
    if close || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.close(now);
        return None;
    }
    if save {
        let next = design_title(&st.draft);
        if next.is_empty() {
            return None;
        }
        st.close(now);
        if next != st.title {
            return Some(RenameResult::Save(next));
        }
    }
    None
}
