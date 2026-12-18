//! Settings dialog (`Settings.svelte`): appearance, model access, and an About card
//! (version, built in Rust) in place of the old sandbox status.

use egui::{Align2, Color32, Context, Id, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::app::{App, ThemeMode};
use crate::icons::{self, icon};
use crate::theme::{alpha, mono, sans};
use crate::widgets::{self, IconBtn, Pill, SegOpt, card, cr, ease, galley, galley_ls, put, theme};

pub struct SettingsState {
    pub key: String,
    pub base: String,
    pub budget: String,
    pub opened: f64,
    /// When the exit animation started (NaN while open).
    pub closing: f64,
    /// The theme when the dialog opened: closing without saving restores it.
    original: Option<ThemeMode>,
    saved: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self { key: String::new(), base: String::new(), budget: "8".into(), opened: f64::NAN, closing: f64::NAN, original: None, saved: false }
    }
}

impl SettingsState {
    /// Start the exit animation (`.closing { animation: exit 0.16s var(--ease) forwards }`).
    pub fn close(&mut self, ctx: &Context) {
        if self.closing.is_nan() {
            self.closing = ctx.input(|i| i.time);
        }
    }
}

pub fn show(app: &mut App, ctx: &Context) {
    let t = theme(ctx);
    let now = ctx.input(|i| i.time);
    let st = app.settings.as_mut().unwrap();
    if st.opened.is_nan() {
        st.opened = now;
        st.original = Some(app.mode);
    }
    // `animation: enter 0.26s var(--ease)` from opacity 0, `scale(0.97) translateY(8px)`;
    // closing plays `exit` 0.16s to opacity 0 and `scale(0.98)`, then the dialog
    // (and its backdrop, which never animates) goes.
    let closing = !st.closing.is_nan();
    let (op, scale, dy) = if closing {
        let k = widgets::play(ctx, st.closing, 0.0, 0.16, ease);
        if k >= 1.0 && widgets::freeze().is_none() {
            let st = app.settings.take().unwrap();
            if !st.saved {
                if let Some(m) = st.original.filter(|m| *m != app.mode) {
                    app.set_theme(ctx, m);
                }
            }
            return;
        }
        (1.0 - k, 1.0 - 0.02 * k, 0.0)
    } else {
        let k = widgets::play(ctx, st.opened, 0.0, 0.26, ease);
        (k, 0.97 + 0.03 * k, 8.0 * (1.0 - k))
    };
    let screen = ctx.content_rect();
    let mut close = false;
    let mut save = false;
    egui::Area::new(Id::NULL.with("settings-modal")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        // `::backdrop { background: var(--scrim); backdrop-filter: blur(6px) }`.
        let (_, back) = ui.allocate_exact_size(screen.size(), Sense::click());
        crate::backdrop::modal_backdrop(ui.painter(), screen, t.scrim);
        if back.clicked() {
            close = true;
        }
        let w = 570.0f32.min(screen.width() * 0.94);
        let h = 652.0;
        let rect = Rect::from_center_size(screen.center(), vec2(w, h));
        let c = rect.center().to_vec2();
        let tf = egui::emath::TSTransform::new(c * (1.0 - scale) + vec2(0.0, dy * scale), scale);
        ui.with_visual_transform(tf, |ui| {
        ui.set_opacity(op.clamp(0.0, 1.0));
        let p = ui.painter().clone();
        // Swallow clicks on the dialog itself.
        ui.interact(rect, Id::NULL.with("settings-dialog"), Sense::click());
        card(&p, rect, 24.0, t.bg1, Some(t.line2), &t.shadow_lg());
        let l = rect.left();
        let r = rect.right();
        // Header.
        let hy = rect.top() + 14.0 + 18.0;
        put(&p, pos2(l + 24.0, hy), Align2::LEFT_CENTER, galley_ls(ui, "Settings", sans(20.0, 700), t.text, -0.02));
        if IconBtn::new(icons::X).icon_size(17.0).show(ui, pos2(r - 16.0 - 17.0, hy), "settings-close").clicked() {
            close = true;
        }
        let mut y = rect.top() + 14.0 + 36.0 + 10.0 + 2.0;
        let sx = l + 16.0;
        let sw = w - 32.0;

        // Workspace.
        let s1 = Rect::from_min_size(pos2(sx, y), vec2(sw, 98.0));
        card(&p, s1, 16.0, t.surface, Some(t.line), &t.shadow_sm());
        section_title(ui, &p, s1, icons::SLIDERS_HORIZONTAL, "Workspace", t.text);
        let ry = s1.top() + 15.0 + 21.0 + 12.0 + 16.0;
        put(&p, pos2(s1.left() + 18.0, ry), Align2::LEFT_CENTER, galley(ui, "Appearance", sans(13.0, 600), t.text));
        let mut sel = match app.target_mode() {
            ThemeMode::Light => 0,
            ThemeMode::Dark => 1,
            ThemeMode::System => 2,
        };
        widgets::segmented(
            ui,
            pos2(s1.right() - 18.0, ry),
            Align2::RIGHT_CENTER,
            "appearance",
            &[SegOpt::both(icons::SUN, "Light"), SegOpt::both(icons::MOON, "Dark"), SegOpt::both(icons::MONITOR, "System")],
            &mut sel,
            true,
        );
        let mode = [ThemeMode::Light, ThemeMode::Dark, ThemeMode::System][sel];
        // `setTheme` runs in a view transition (a cross-fade of the whole window).
        app.set_theme(ui.ctx(), mode);
        let st = app.settings.as_mut().unwrap();
        y = s1.bottom() + 12.0;

        // Model access.
        let s2 = Rect::from_min_size(pos2(sx, y), vec2(sw, 300.0));
        card(&p, s2, 16.0, t.surface, Some(t.line), &t.shadow_sm());
        section_title(ui, &p, s2, icons::CPU, "Model access", t.text);
        let fx = s2.left() + 18.0;
        let fw = sw - 36.0;
        let mut yy = s2.top() + 15.0 + 21.0 + 12.0;
        put(&p, pos2(fx, yy), Align2::LEFT_TOP, galley(ui, "API key or gateway token", sans(13.0, 600), t.text));
        yy += 19.5 + 5.0;
        small_field(ui, Rect::from_min_size(pos2(fx, yy), vec2(fw, 36.0)), &mut st.key, "Using the key from the environment", true);
        yy += 36.0 + 12.0;
        put(&p, pos2(fx, yy), Align2::LEFT_TOP, galley(ui, "Gateway URL", sans(13.0, 600), t.text));
        yy += 22.5;
        let hint = crate::widgets::galley_lh(
            ui,
            "Leave empty for OpenRouter. A class, club or lab can run an OpenAI-compatible gateway so members don’t need their own key.",
            sans(12.0, 440),
            t.text2,
            fw,
            18.0,
            usize::MAX,
        );
        let hh = hint.size().y;
        put(&p, pos2(fx, yy), Align2::LEFT_TOP, hint);
        yy += hh + 5.0;
        small_field(ui, Rect::from_min_size(pos2(fx, yy), vec2(fw, 36.0)), &mut st.base, "https://openrouter.ai/api/v1", false);
        yy += 36.0 + 12.0;
        widgets::hline(&p, fx, fx + fw, yy, t.line);
        yy += 12.0;
        let row_c = yy + 18.0;
        put(&p, pos2(fx, row_c + 1.0), Align2::LEFT_BOTTOM, galley(ui, "Spending limit per message", sans(13.0, 600), t.text));
        put(&p, pos2(fx, row_c + 1.0), Align2::LEFT_TOP, galley(ui, "The agent pauses at this limit and asks to continue.", sans(12.0, 440), t.text2));
        let ar = Rect::from_min_size(pos2(fx + fw - 112.0, row_c - 18.0), vec2(112.0, 36.0));
        small_field(ui, Rect::from_min_max(ar.min, ar.max), &mut st.budget, "", false);
        put(&p, pos2(ar.right() - 11.0, row_c), Align2::RIGHT_CENTER, galley(ui, "USD", sans(11.0, 500), t.text2));
        y = s2.bottom() + 12.0;

        // About: version and how the app is built.
        let s3 = Rect::from_min_size(pos2(sx, y), vec2(sw, 98.0));
        card(&p, s3, 16.0, t.surface, Some(t.line), &t.shadow_sm());
        let hy3 = s3.top() + 15.0 + 10.5;
        icons::paint(&p, icons::INFO, pos2(s3.left() + 18.0 + 8.5, hy3), 17.0, t.text);
        let name = galley(ui, "Panda Build", sans(14.0, 680), t.text);
        let name_w = name.size().x;
        put(&p, pos2(s3.left() + 18.0 + 25.0, hy3), Align2::LEFT_CENTER, name);
        put(&p, pos2(s3.left() + 18.0 + 25.0 + name_w + 8.0, hy3 + 0.5), Align2::LEFT_CENTER, galley(ui, concat!("v", env!("CARGO_PKG_VERSION")), mono(12.0, 500), t.text2));
        // A "Rust" tag at the right.
        let tag = galley(ui, "Built in Rust", sans(11.5, 600), t.text2);
        let tag_r = Rect::from_min_size(pos2(s3.right() - 16.0 - tag.size().x - 20.0, hy3 - 11.0), vec2(tag.size().x + 20.0, 22.0));
        p.rect_filled(tag_r, cr(11.0), t.bg2);
        put(&p, tag_r.center(), Align2::CENTER_CENTER, tag);
        let mut y3 = hy3 + 10.5 + 5.0;
        put(&p, pos2(s3.left() + 18.0, y3), Align2::LEFT_TOP, galley(ui, "A native app written in Rust, drawn on the GPU with wgpu. No browser engine inside.", sans(12.0, 440), t.text2));
        y3 += 18.0 + 5.0;
        let gs = galley(ui, "Designs are saved in ", sans(12.0, 440), t.text2);
        let gw = gs.size().x;
        put(&p, pos2(s3.left() + 18.0, y3), Align2::LEFT_TOP, gs);
        put(&p, pos2(s3.left() + 18.0 + gw, y3 + 1.5), Align2::LEFT_TOP, galley(ui, "~/Documents/Panda Build", mono(11.0, 400), t.text2));

        // Footer.
        let fy = rect.bottom() - 46.0 / 2.0 - 0.0;
        widgets::hline(&p, l, r, rect.bottom() - 58.0, t.line);
        let save_r = Pill::new("Save changes").primary().show_at(ui, pos2(r - 18.0, fy - 6.0), Align2::RIGHT_CENTER);
        let cancel = Pill::new("Cancel").ghost().show_at(ui, pos2(save_r.rect.left() - 8.0, fy - 6.0), Align2::RIGHT_CENTER);
        if cancel.clicked() {
            close = true;
        }
        if save_r.clicked() {
            save = true;
        }
        });
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if closing {
        return;
    }
    let st = app.settings.as_mut().unwrap();
    if save {
        st.saved = true;
        st.close(ctx);
        app.notify("Settings saved.".into());
    } else if close {
        st.close(ctx);
    }
}

fn section_title(ui: &egui::Ui, p: &egui::Painter, s: Rect, ic: &'static str, title: &str, color: Color32) {
    let y = s.top() + 15.0 + 10.5;
    icons::paint(p, icon(ic), pos2(s.left() + 18.0 + 8.0, y), 16.0, color);
    put(p, pos2(s.left() + 18.0 + 24.0, y), Align2::LEFT_CENTER, galley(ui, title, sans(14.0, 680), color));
}

/// The dialog's 36px, 10px-radius fields on `--bg-1`.
fn small_field(ui: &mut egui::Ui, rect: Rect, value: &mut String, hint: &str, password: bool) {
    let t = theme(ui.ctx());
    let id = Id::NULL.with(("sfield", rect.min.x as i32, rect.min.y as i32));
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let f = widgets::anim(ui, id.with("f"), focused, 0.18);
    let p = ui.painter();
    if f > 0.0 {
        p.rect_filled(rect.expand(3.0), cr(13.0), alpha(t.accent_bg, f));
    }
    p.rect(rect, cr(10.0), t.bg1, Stroke::new(1.0, widgets::lerp_color(t.line2, t.muted, f)), StrokeKind::Inside);
    let inner = Rect::from_min_max(pos2(rect.left() + 12.0, rect.top()), pos2(rect.right() - 12.0, rect.bottom()));
    let edit = egui::TextEdit::singleline(value)
        .id(id)
        .password(password)
        .frame(egui::Frame::NONE)
        .font(sans(13.0, 480))
        .text_color(t.text)
        .hint_text(egui::RichText::new(hint).color(t.muted).font(sans(13.0, 480)))
        .align(egui::Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO);
    ui.put(inner, edit);
}
