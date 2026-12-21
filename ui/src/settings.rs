//! Settings dialog: appearance, the agent's model and effort, the keys it signs in
//! with (`access.rs`), and About (this build's version and commit, and where Ploceus
//! keeps designs and settings).

use egui::{Align2, Color32, Context, Id, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::access;
use crate::app::{App, ThemeMode};
use crate::icons::{self, icon};
use crate::theme::{alpha, mono, sans};
use crate::widgets::{self, IconBtn, Pill, SegOpt, card, cr, ease, galley, galley_ls, put, theme};

pub struct SettingsState {
    /// Keys typed in (saved on Save; never shown again once saved).
    claude: String,
    openrouter: String,
    /// The model and effort picked (`chat::model_choices`, `effort_choices`).
    model: usize,
    effort: usize,
    /// Where each sign-in comes from now (`access::claude_source`), read when it opens.
    claude_source: Option<&'static str>,
    openrouter_source: Option<&'static str>,
    pub opened: f64,
    /// When the exit animation started (NaN while open).
    pub closing: f64,
    /// The theme when the dialog opened: closing without saving restores it.
    original: Option<ThemeMode>,
    saved: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            claude: String::new(),
            openrouter: String::new(),
            model: 0,
            effort: 1,
            claude_source: None,
            openrouter_source: None,
            opened: f64::NAN,
            closing: f64::NAN,
            original: None,
            saved: false,
        }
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
        (st.model, st.effort) = app.editor.chat.choice();
        st.claude_source = access::claude_source();
        st.openrouter_source = access::openrouter_source();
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
    let mut forget = None;
    egui::Area::new(Id::NULL.with("settings-modal")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        // `::backdrop { background: var(--scrim); backdrop-filter: blur(6px) }`.
        let (_, back) = ui.allocate_exact_size(screen.size(), Sense::click());
        crate::backdrop::modal_backdrop(ui.painter(), screen, t.scrim);
        if back.clicked() {
            close = true;
        }
        let w = 570.0f32.min(screen.width() * 0.94);
        let h = 14.0 + 36.0 + 12.0 + 98.0 + 12.0 + AGENT_H + 12.0 + ACCESS_H + 12.0 + ABOUT_H + 12.0 + 58.0;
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

        // Agent: the model and effort new messages run on.
        let fx_pad = 18.0;
        let s2 = Rect::from_min_size(pos2(sx, y), vec2(sw, AGENT_H));
        card(&p, s2, 16.0, t.surface, Some(t.line), &t.shadow_sm());
        section_title(ui, &p, s2, icons::CPU, "Agent", t.text);
        let fx = s2.left() + fx_pad;
        let fw = sw - 2.0 * fx_pad;
        let mut yy = s2.top() + 15.0 + 21.0 + 12.0;
        put(&p, pos2(fx, yy), Align2::LEFT_TOP, galley(ui, "Model", sans(13.0, 600), t.text));
        yy += 19.5 + 6.0;
        let models = crate::chat::model_choices();
        let opts: Vec<SegOpt> = models.iter().map(|(l, _)| SegOpt::label(l)).collect();
        widgets::segmented(ui, pos2(fx, yy), Align2::LEFT_TOP, "settings-model", &opts, &mut st.model, true);
        yy += 26.0 + 20.0;
        put(&p, pos2(fx, yy + 13.0), Align2::LEFT_CENTER, galley(ui, "Effort", sans(13.0, 600), t.text));
        let efforts = crate::chat::effort_choices();
        let opts: Vec<SegOpt> = efforts.iter().map(|(l, _)| SegOpt::label(l)).collect();
        widgets::segmented(ui, pos2(fx + fw, yy + 13.0), Align2::RIGHT_CENTER, "settings-effort", &opts, &mut st.effort, true);
        yy += 26.0 + 10.0;
        let open_router = models.get(st.model).is_some_and(|(_, id)| id.starts_with("openrouter:"));
        let note = if open_router {
            "New messages run on this model, through OpenRouter (it needs an OpenRouter key below)."
        } else {
            "New messages run on this model, signed in to Claude as shown below."
        };
        put(&p, pos2(fx, yy), Align2::LEFT_TOP, galley(ui, note, sans(12.0, 440), t.text2));
        y = s2.bottom() + 12.0;

        // Model access: the keys the agent signs in with (`access.rs`).
        let s3 = Rect::from_min_size(pos2(sx, y), vec2(sw, ACCESS_H));
        card(&p, s3, 16.0, t.surface, Some(t.line), &t.shadow_sm());
        section_title(ui, &p, s3, icons::KEY_ROUND, "Model access", t.text);
        let mut yy = s3.top() + 15.0 + 21.0 + 12.0;
        for (k, label, source, link) in [
            (access::Key::Claude, "Claude token or API key", st.claude_source, None),
            (access::Key::OpenRouter, "OpenRouter API key", st.openrouter_source, Some(("Get a key", "https://openrouter.ai/keys"))),
        ] {
            put(&p, pos2(fx, yy), Align2::LEFT_TOP, galley(ui, label, sans(13.0, 600), t.text));
            let mut rx = fx + fw;
            if let Some((text, url)) = link {
                let g = galley(ui, text, sans(12.5, 560), t.text2);
                let r = put(&p, pos2(rx, yy + 1.0), Align2::RIGHT_TOP, g);
                if widgets::click_area(ui, r.expand(3.0), ("settings-link", label)).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                rx = r.left() - 14.0;
            }
            if source == Some(SAVED) {
                let g = galley(ui, "Forget saved key", sans(12.5, 560), t.text2);
                let r = put(&p, pos2(rx, yy + 1.0), Align2::RIGHT_TOP, g);
                if widgets::click_area(ui, r.expand(3.0), ("settings-forget", label)).clicked() {
                    forget = Some(k);
                }
            }
            yy += 19.5 + 5.0;
            let hint = match (k, source) {
                (_, Some(s)) => format!("Signed in with {s}. Paste a key to replace it."),
                (access::Key::Claude, None) => "Not signed in. Paste a token from `claude setup-token` or an API key.".to_string(),
                (access::Key::OpenRouter, None) => "None yet. Needed only for the OpenRouter models.".to_string(),
            };
            let value = if k == access::Key::Claude { &mut st.claude } else { &mut st.openrouter };
            small_field(ui, Rect::from_min_size(pos2(fx, yy), vec2(fw, 36.0)), value, &hint, true);
            yy += 36.0 + 14.0;
        }
        put(&p, pos2(fx, yy - 4.0), Align2::LEFT_TOP, galley(ui, "Keys are saved in Ploceus's settings folder, readable only by you.", sans(12.0, 440), t.text2));
        y = s3.bottom() + 12.0;

        // About: this build, and where Ploceus keeps things.
        let s4 = Rect::from_min_size(pos2(sx, y), vec2(sw, ABOUT_H));
        card(&p, s4, 16.0, t.surface, Some(t.line), &t.shadow_sm());
        let hy3 = s4.top() + 15.0 + 10.5;
        icons::paint(&p, icons::INFO, pos2(s4.left() + 18.0 + 8.5, hy3), 17.0, t.text);
        let name = galley(ui, "Ploceus", sans(14.0, 680), t.text);
        let name_w = name.size().x;
        put(&p, pos2(s4.left() + 18.0 + 25.0, hy3), Align2::LEFT_CENTER, name);
        put(&p, pos2(s4.left() + 18.0 + 25.0 + name_w + 8.0, hy3 + 0.5), Align2::LEFT_CENTER, galley(ui, &version(), mono(12.0, 500), t.text2));
        let mut y3 = hy3 + 10.5 + 8.0;
        let designs = crate::agent::new_design_folder().parent().map(|d| d.display().to_string()).unwrap_or_default();
        let config = crate::app::config_dir().map(|d| d.display().to_string()).unwrap_or_default();
        let ploceus = crate::agent::ploceus().map(|d| d.display().to_string()).unwrap_or_else(|| "not found (build it, or set PLOCEUS_BIN)".into());
        for (k, v) in [("New designs", designs), ("Settings", config), ("Agent's ploceus", ploceus)] {
            let g = galley(ui, k, sans(12.0, 560), t.text2);
            put(&p, pos2(s4.left() + 18.0, y3), Align2::LEFT_TOP, g);
            let vg = crate::widgets::galley_elide(ui, &v, mono(11.0, 400), t.text2, sw - 36.0 - 110.0);
            put(&p, pos2(s4.left() + 18.0 + 110.0, y3 + 1.5), Align2::LEFT_TOP, vg);
            y3 += 18.0;
        }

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
    if let Some(k) = forget {
        match access::forget(k) {
            Ok(()) => {
                app.editor.chat.restart_idle();
                app.notify("Forgot the saved key.".into());
            }
            Err(e) => app.notify(e),
        }
        let st = app.settings.as_mut().unwrap();
        st.claude_source = access::claude_source();
        st.openrouter_source = access::openrouter_source();
    }
    let st = app.settings.as_mut().unwrap();
    if save {
        let mut keys = false;
        let mut err = None;
        for (k, v) in [(access::Key::Claude, &mut st.claude), (access::Key::OpenRouter, &mut st.openrouter)] {
            if v.trim().is_empty() {
                continue;
            }
            match access::save(k, v) {
                Ok(()) => {
                    v.clear();
                    keys = true;
                }
                Err(e) => err = Some(e),
            }
        }
        let (models, efforts) = (crate::chat::model_choices(), crate::chat::effort_choices());
        let (m, e) = (st.model.min(models.len() - 1), st.effort.min(efforts.len() - 1));
        if let Err(e) = access::save_choice(models[m].1, efforts[e].1) {
            err = Some(e);
        }
        st.claude_source = access::claude_source();
        st.openrouter_source = access::openrouter_source();
        app.editor.chat.set_choice(m, e);
        if keys {
            app.editor.chat.restart_idle();
        }
        if let Some(e) = err {
            // Stay open so the key can be fixed.
            app.notify(e);
            return;
        }
        let st = app.settings.as_mut().unwrap();
        st.saved = true;
        st.close(ctx);
        app.notify("Settings saved.".into());
    } else if close {
        st.close(ctx);
    }
}

const AGENT_H: f32 = 15.0 + 21.0 + 12.0 + 19.5 + 6.0 + 26.0 + 20.0 + 26.0 + 10.0 + 18.0 + 14.0;
const ACCESS_H: f32 = 15.0 + 21.0 + 12.0 + 2.0 * (19.5 + 5.0 + 36.0 + 14.0) + 18.0 + 10.0;
const ABOUT_H: f32 = 15.0 + 21.0 + 8.0 + 3.0 * 18.0 + 12.0;

/// Where saved keys come from, as `access::claude_source` says it.
const SAVED: &str = "the key saved here";

/// "v0.1.0 · 1a2b3c4d5e (2026-12-21) · debug".
fn version() -> String {
    let mut v = format!("v{}", env!("CARGO_PKG_VERSION"));
    let (commit, date) = (env!("PLOCEUS_COMMIT"), env!("PLOCEUS_COMMIT_DATE"));
    if !commit.is_empty() {
        v += &format!(" · {commit}");
        if !date.is_empty() {
            v += &format!(" ({date})");
        }
    }
    if cfg!(debug_assertions) {
        v += " · debug build";
    }
    v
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
