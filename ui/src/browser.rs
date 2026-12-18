//! Browser stage tab (`BrowserPanel.svelte`): the bar (back, forward, reload,
//! address, ad blocker, open externally) over the page area. There is no web
//! engine here: an empty page shows the old panel's idle note, any other address
//! a placeholder page for the site.

use egui::{Align2, Color32, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::icons;
use crate::theme::{Theme, mono, sans};
use crate::files::motion;
use crate::widgets::{self, cr, lerp_color, theme};

const HOME: &str = "https://search.brave.com/";

#[derive(Default)]
pub struct BrowserState {
    started: bool,
    /// Visited addresses; `pos` is the current one.
    history: Vec<String>,
    pos: usize,
    address: String,
    focused: bool,
    loading_since: Option<f64>,
    adblock_off: bool,
    ads_blocked: u32,
    loads: u32,
}

impl BrowserState {
    fn url(&self) -> &str {
        self.history.get(self.pos).map(String::as_str).unwrap_or("")
    }
    fn blank(&self) -> bool {
        let u = self.url();
        u.is_empty() || u == "about:blank"
    }
    fn go(&mut self, url: String, now: f64) {
        self.history.truncate(self.pos + 1);
        if self.history.is_empty() {
            self.pos = 0;
        } else {
            self.pos += 1;
        }
        self.history.push(url);
        self.load(now);
    }
    fn load(&mut self, now: f64) {
        self.loads += 1;
        self.loading_since = Some(now);
        self.ads_blocked = 0;
        if !self.focused {
            self.address = self.shown_address();
        }
    }
    fn shown_address(&self) -> String {
        if self.blank() { String::new() } else { self.url().to_string() }
    }
}

/// What the address bar turns typed text into: a URL, or a search.
fn resolve(text: &str) -> String {
    let t = text.trim();
    if t == "about:blank" || t.contains("://") {
        return t.to_string();
    }
    if !t.contains(' ') && t.contains('.') && !t.starts_with('.') && !t.ends_with('.') {
        return if t.contains('/') { format!("https://{t}") } else { format!("https://{t}/") };
    }
    let q: String = t
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("https://search.brave.com/search?q={q}")
}

fn host(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let h = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    h.strip_prefix("www.").unwrap_or(h).to_string()
}

/// A steady, made-up count of blocked ads and trackers for a page.
fn fake_blocked(url: &str) -> u32 {
    if host(url) == "search.brave.com" {
        return 0;
    }
    let h = url.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    3 + h % 38
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let now = widgets::now(ui);
    let st = &mut app.editor.browser;
    if !st.started {
        st.started = true;
        st.history = vec![HOME.to_string()];
        st.pos = 0;
        st.address = HOME.to_string();
        // Test hook: start mid-load, to check the loading bar (with PANDA_ANIM_FREEZE).
        if std::env::var("PANDA_BROWSER_LOADING").is_ok() {
            st.load(now);
        }
    }
    // A page "loads" for a moment, then reports what the blocker caught.
    if let Some(since) = st.loading_since {
        if now - since > 0.9 && motion::freeze().is_none() {
            st.loading_since = None;
            st.ads_blocked = fake_blocked(st.url());
        } else {
            ui.ctx().request_repaint();
        }
    }
    let loading = st.loading_since.is_some();
    let p = ui.painter().clone();

    // ------------------------------------------------ bar
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 8.0 + 36.0 + 8.0 + 1.0));
    widgets::hline(&p, bar.left(), bar.right(), bar.bottom() - 0.5, t.line);
    let cy = bar.top() + 8.0 + 18.0;
    let mut x = bar.left() + 10.0;
    let can_back = st.pos > 0;
    let can_fwd = st.pos + 1 < st.history.len();
    if motion::icon_btn(ui, icons::ARROW_LEFT, 16.0, can_back, pos2(x + 17.0, cy), "br-back").on_hover_text("Back").clicked() {
        st.pos -= 1;
        st.load(now);
    }
    x += 34.0 + 2.0;
    if motion::icon_btn(ui, icons::ARROW_RIGHT, 16.0, can_fwd, pos2(x + 17.0, cy), "br-fwd").on_hover_text("Forward").clicked() {
        st.pos += 1;
        st.load(now);
    }
    x += 34.0 + 2.0;
    if loading {
        if motion::icon_btn(ui, icons::X, 16.0, true, pos2(x + 17.0, cy), "br-stop").on_hover_text("Stop").clicked() {
            st.loading_since = None;
        }
    } else if motion::icon_btn(ui, icons::ROTATE_CW, 15.0, true, pos2(x + 17.0, cy), "br-reload").on_hover_text("Reload").clicked() {
        st.load(now);
    }
    x += 34.0 + 2.0;

    // Right side: open externally, then the shield.
    let ext_c = pos2(bar.right() - 10.0 - 17.0, cy);
    let blank = st.blank();
    if motion::icon_btn(ui, icons::EXTERNAL_LINK, 15.0, !blank, ext_c, "br-ext").on_hover_text("Open in your browser").clicked() {
        let site = host(st.url());
        app.notify(format!("Opened {site} in your browser"));
    }
    let st = &mut app.editor.browser;
    let adblock = !st.adblock_off;
    let count = if adblock && st.ads_blocked > 0 {
        Some(if st.ads_blocked > 999 { "999+".to_string() } else { st.ads_blocked.to_string() })
    } else {
        None
    };
    let count_w = count.as_ref().map(|c| 5.0 + widgets::text_width(ui, c, mono(11.5, 600))).unwrap_or(0.0);
    let shield_w = (9.0 + 15.0 + count_w + 9.0).max(32.0);
    let shield = Rect::from_min_size(pos2(ext_c.x - 17.0 - 2.0 - shield_w, cy - 16.0), vec2(shield_w, 32.0));
    let tip = if adblock {
        if st.ads_blocked > 0 {
            format!("Ad blocker on · {} ads and trackers blocked on this page. Click to turn off.", st.ads_blocked)
        } else {
            "Ad blocker on. Click to turn off.".to_string()
        }
    } else {
        "Ad blocker off. Click to turn on.".to_string()
    };
    let sresp = widgets::click_area(ui, shield, "br-shield").on_hover_text(tip);
    // `.shield { transition: background 0.18s var(--ease), color 0.18s var(--ease) }`
    let hovered = sresp.hovered();
    let bg = motion::color(ui.ctx(), sresp.id.with("bg"), if hovered { t.bg2 } else { Color32::TRANSPARENT }, 0.18, motion::EASE);
    p.rect_filled(shield, cr(16.0), bg);
    let base = if adblock { t.text2 } else { t.muted };
    let fg = motion::color(ui.ctx(), sresp.id.with("fg"), if hovered { t.text } else { base }, 0.18, motion::EASE);
    icons::paint(&p, if adblock { icons::SHIELD_CHECK } else { icons::SHIELD_OFF }, pos2(shield.left() + 9.0 + 7.5, cy), 15.0, fg);
    if let Some(c) = &count {
        widgets::text(ui, &p, pos2(shield.left() + 9.0 + 15.0 + 5.0, cy), Align2::LEFT_CENTER, c, mono(11.5, 600), fg);
    }
    if sresp.clicked() {
        st.adblock_off = !st.adblock_off;
    }

    // The address field.
    let addr = Rect::from_min_max(pos2(x + 6.0, cy - 18.0), pos2(shield.left() - 2.0 - 6.0, cy + 18.0));
    address_bar(st, ui, addr, &t, now);

    // ------------------------------------------------ page
    let view = Rect::from_min_max(pos2(rect.left() + 6.0, bar.bottom() + 6.0), pos2(rect.right() - 6.0, rect.bottom() - 6.0));
    p.rect_filled(view, cr(13.0), t.bg1);
    let st = &app.editor.browser;
    if st.blank() {
        idle(ui, view, &t);
    } else if !loading {
        placeholder(ui, view, st.url(), st.loads, &t);
    }
}

fn address_bar(st: &mut BrowserState, ui: &mut Ui, addr: Rect, t: &Theme, now: f64) {
    let p = ui.painter().clone();
    let id = ui.scope_id().with("br-address");
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    // `.addr { transition: background, border-color, box-shadow 0.2s var(--ease) }` on focus-within.
    let f = motion::value(ui.ctx(), id.with("focus"), if focused { 1.0 } else { 0.0 }, 0.2, motion::EASE);
    if f > 0.0 {
        let sh: Vec<egui::Shadow> = t
            .shadow_sm()
            .into_iter()
            .map(|mut s| {
                s.color = s.color.gamma_multiply(f);
                s
            })
            .collect();
        widgets::shadows(&p, addr, cr(18.0), &sh);
    }
    p.rect(addr, cr(18.0), lerp_color(t.bg2, t.surface, f), Stroke::new(1.0, lerp_color(Color32::TRANSPARENT, t.line2, f)), StrokeKind::Inside);
    icons::paint(&p, icons::GLOBE, pos2(addr.left() + 16.0 + 6.5, addr.center().y), 13.0, t.muted);
    // The input's own 1px 2px padding.
    let input = Rect::from_min_max(pos2(addr.left() + 16.0 + 13.0 + 8.0 + 2.0, addr.top()), pos2(addr.right() - 16.0 - 2.0, addr.bottom()));
    if !focused && !st.focused {
        st.address = st.shown_address();
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(input).id_salt("br-address-ui"));
    child.set_clip_rect(input.intersect(ui.clip_rect()));
    let edit = egui::TextEdit::singleline(&mut st.address)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(sans(13.0, 400))
        .text_color(t.text)
        .hint_text(egui::RichText::new("Search or enter address").color(t.muted).font(sans(13.0, 400)))
        .vertical_align(egui::Align::Center)
        .margin(egui::Margin::ZERO)
        .desired_width(input.width());
    let resp = child.put(input, edit);
    // Clicking into the field selects the whole address, as the old input did.
    if resp.gained_focus()
        && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id)
    {
        let n = st.address.chars().count();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
        state.store(ui.ctx(), id);
    }
    st.focused = resp.has_focus();
    if resp.lost_focus() {
        st.focused = false;
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !st.address.trim().is_empty() {
            let url = resolve(&st.address);
            st.go(url, now);
        }
        st.address = st.shown_address();
    }
    // `.addr.loading::after`: a 2px bar, 40% wide, sweeping `left: -40% → 100%`
    // with `load 1.1s ease-in-out infinite`, clipped by the pill (overflow: hidden).
    if let Some(since) = st.loading_since {
        let el = motion::since(ui.ctx(), id.with(("load", since.to_bits())));
        ui.ctx().request_repaint();
        let k = motion::bezier(motion::EASE_IN_OUT, el.rem_euclid(1.1) / 1.1) as f32;
        // Positioned against the padding box (inside the 1px border).
        let pad = addr.shrink(1.0);
        let w = pad.width() * 0.4;
        let left = pad.left() + pad.width() * (-0.4 + 1.4 * k);
        loading_bar(&p, pad, left, (left + w).min(pad.right()), t.text);
    }
}

/// `.blank`: the browser before any page has loaded.
fn idle(ui: &Ui, view: Rect, t: &Theme) {
    let p = ui.painter();
    let text = "Panda's browser. Pages the agent visits show up here, and you can take over at any time, for example to sign in or pass a bot check.";
    let g = centered(ui, text, 14.0, 14.0 * 1.6, 360.0, t.muted);
    let total = 34.0 + 12.0 + g.size().y;
    let top = view.center().y - total / 2.0;
    icons::paint(p, icons::icon(icons::GLOBE).stroke(1.4), pos2(view.center().x, top + 17.0), 34.0, t.muted);
    p.galley(pos2(view.center().x, top + 34.0 + 12.0), g, t.muted);
}

/// A stand-in page for a site: there is no web engine in this build.
fn placeholder(ui: &mut Ui, view: Rect, url: &str, loads: u32, t: &Theme) {
    let p = ui.painter().clone();
    let site = host(url);
    // Not in the old panel (the live page drew itself): fades in like `.held`, 0.15s --ease.
    let k = motion::once(ui.ctx(), ui.scope_id().with(("br-page", url, loads)), 0.15, 0.0, motion::EASE);
    let a = |c: Color32| c.gamma_multiply(k);
    let title = widgets::galley_elide(ui, if site.is_empty() { "This page" } else { &site }, sans(14.0, 600), a(t.text2), 420.0);
    let note = "Web pages aren't shown in this build. The address, history and controls above work as usual.";
    let g = centered(ui, note, 12.0, 12.0 * 1.45, 340.0, a(t.muted));
    let total = 30.0 + 6.0 + 4.0 + title.size().y + 6.0 + g.size().y;
    let top = view.center().y - total / 2.0;
    icons::paint(&p, icons::icon(icons::GLOBE).stroke(1.4), pos2(view.center().x, top + 15.0), 30.0, a(t.muted));
    let y = top + 30.0 + 6.0 + 4.0;
    let h = title.size().y;
    widgets::put(&p, pos2(view.center().x, y), Align2::CENTER_TOP, title);
    p.galley(pos2(view.center().x, y + h + 6.0), g, a(t.muted));
}

fn centered(ui: &Ui, text: &str, size: f32, line_h: f32, width: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, egui::TextFormat { font_id: sans(size, 400), color, line_height: Some(line_h), ..Default::default() });
    job.wrap = egui::text::TextWrapping { max_width: width, ..Default::default() };
    job.halign = egui::Align::Center;
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The part of a horizontal bar from `x0` to `x1` along the bottom 2px of `pill`
/// that lies inside its rounded outline.
fn loading_bar(p: &egui::Painter, pill: Rect, x0: f32, x1: f32, color: Color32) {
    let x0 = x0.max(pill.left());
    let x1 = x1.min(pill.right());
    if x1 <= x0 {
        return;
    }
    let r = pill.height() / 2.0;
    let cy = pill.center().y;
    // Bottom of the outline at x.
    let edge = |x: f32| {
        let cx = x.clamp(pill.left() + r, pill.right() - r);
        let dx = x - cx;
        cy + (r * r - dx * dx).max(0.0).sqrt()
    };
    let top = pill.bottom() - 2.0;
    let mut mesh = egui::Mesh::default();
    let steps = ((x1 - x0) / 0.5).ceil().max(1.0) as usize;
    for i in 0..=steps {
        let x = x0 + (x1 - x0) * i as f32 / steps as f32;
        let b = edge(x).max(top);
        mesh.colored_vertex(pos2(x, top), color);
        mesh.colored_vertex(pos2(x, b), color);
        if i > 0 {
            let k = (i * 2) as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    p.add(mesh);
}
