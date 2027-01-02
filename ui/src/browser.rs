//! Browser stage tab (`BrowserPanel.svelte`): the bar (back, forward, reload,
//! address, ad blocker, open externally) over the live page. The page is the
//! agent's research browser (`browser_engine`), drawn here from its frames;
//! mouse, wheel and keys go to it while the pointer or focus is on it, so the
//! user can take over at any time, for example to sign in or pass a bot check.
//! Unlike the old native view, menus and dialogs draw over it normally.

use egui::{Align2, Color32, CursorIcon, Event, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::browser_engine::engine;
use crate::browser_proto::{self as proto, Cmd, KeyKind, MouseKind, Nav, PageState};
use crate::browser_setup::{self, Status};
use crate::files::motion;
use crate::icons;
use crate::theme::{Theme, mono, sans};
use crate::widgets::{self, cr, lerp_color, theme};

#[derive(Default)]
pub struct BrowserState {
    address: String,
    focused: bool,
    /// Keyboard focus is on the page.
    page_focus: bool,
    hovering: bool,
    tex: Option<egui::TextureHandle>,
    tex_seq: u64,
    last_press: Option<(f64, egui::Pos2, i32)>,
    buttons: u32,
    /// The page shown when the browser is not running (after an idle stop).
    resumed: bool,
}

fn shown_address(url: &str) -> String {
    if url.is_empty() || url == "about:blank" { String::new() } else { url.to_string() }
}

/// What the address bar turns typed text into: a URL, or a search.
pub fn resolve(text: &str) -> String {
    let t = text.trim();
    if t == "about:blank" || t.contains("://") {
        return t.to_string();
    }
    if !t.contains(' ') && t.contains('.') && !t.starts_with('.') && !t.ends_with('.') {
        return if t.contains('/') { format!("https://{t}") } else { format!("https://{t}/") };
    }
    search(t)
}

/// The page that looks for these words on the web.
pub fn search(words: &str) -> String {
    let q: String = words
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("https://search.brave.com/search?q={q}")
}

/// The browser beside something else, for one thing.
pub struct Side<'a> {
    /// The page this thing has already: any other can be made its page.
    pub page: Option<&'a str>,
    /// What to open first.
    pub url: &'a str,
}

/// What was pressed on it there.
pub enum Pressed {
    Close,
    /// This page is the thing's.
    Use(String),
    /// There is no browser in this build: the page is for the person's own.
    Outside,
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    show_for(app, ui, rect, None);
}

/// Whether a page can be that of a thing to buy: not a search for one.
fn is_page(url: &str) -> bool {
    url.starts_with("http") && !["/search?", "/search/?", "google.com/", "bing.com/", "duckduckgo.com/", "search.brave.com/"].iter().any(|s| url.contains(s))
}

pub fn show_for(app: &mut App, ui: &mut Ui, rect: Rect, side: Option<Side>) -> Option<Pressed> {
    let mut pressed = None;
    let t = theme(ui.ctx());
    let now = widgets::now(ui);
    let eng = engine();
    eng.touch_panel();
    let setup = browser_setup::status();
    let running = eng.running();
    let page: PageState = if running { eng.state() } else { PageState { adblock: eng.adblock(), ..Default::default() } };
    let st = &mut app.editor.browser;
    // Back after an idle stop: bring the page back.
    if !running && !st.resumed && setup == Status::Ready && eng.error().is_none() {
        let url = eng.resume_url();
        if !url.is_empty() {
            let _ = eng.open(&url);
        }
    }
    st.resumed = true;
    // (Asked for before the browser was there, or while it was still being fetched.)
    if let Some(side) = side.as_ref().filter(|_| !running && eng.error().is_none())
        && (!browser_setup::included() || setup == Status::Ready && eng.open(side.url).is_err())
    {
        return Some(Pressed::Outside);
    }
    let url = if running { page.url.clone() } else { eng.resume_url() };
    let blank = shown_address(&url).is_empty();
    let loading = running && page.loading;
    let p = ui.painter().clone();

    // ------------------------------------------------ bar
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 8.0 + 36.0 + 8.0 + 1.0));
    widgets::hline(&p, bar.left(), bar.right(), bar.bottom() - 0.5, t.line);
    let cy = bar.top() + 8.0 + 18.0;
    let mut x = bar.left() + 10.0;
    if motion::icon_btn(ui, icons::ARROW_LEFT, 16.0, running && page.can_back, pos2(x + 17.0, cy), "br-back").on_hover_text("Back").clicked() {
        eng.send(Cmd::Nav { action: Nav::Back });
    }
    x += 34.0 + 2.0;
    if motion::icon_btn(ui, icons::ARROW_RIGHT, 16.0, running && page.can_forward, pos2(x + 17.0, cy), "br-fwd").on_hover_text("Forward").clicked() {
        eng.send(Cmd::Nav { action: Nav::Forward });
    }
    x += 34.0 + 2.0;
    if loading {
        if motion::icon_btn(ui, icons::X, 16.0, true, pos2(x + 17.0, cy), "br-stop").on_hover_text("Stop").clicked() {
            eng.send(Cmd::Nav { action: Nav::Stop });
        }
    } else if motion::icon_btn(ui, icons::ROTATE_CW, 15.0, !blank, pos2(x + 17.0, cy), "br-reload").on_hover_text("Reload").clicked() {
        if running {
            eng.send(Cmd::Nav { action: Nav::Reload });
        } else {
            let _ = eng.open(&url);
        }
    }
    x += 34.0 + 2.0;

    // Right side: open externally, then the shield.
    let ext_c = pos2(bar.right() - 10.0 - 17.0, cy);
    if side.is_some() {
        if motion::icon_btn(ui, icons::X, 16.0, true, ext_c, "br-close").on_hover_text("Close").clicked() {
            pressed = Some(Pressed::Close);
        }
    } else if motion::icon_btn(ui, icons::EXTERNAL_LINK, 15.0, !blank, ext_c, "br-ext").on_hover_text("Open in your browser").clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
    }
    let right = if let Some(side) = &side {
        // (The page may have been left for another one.)
        let same = |a: &str| a.trim_end_matches('/') == url.trim_end_matches('/');
        let mut right = ext_c.x - 17.0 - 2.0;
        if running && is_page(&url) && !side.page.is_some_and(same) {
            let b = widgets::Pill::new("Use this page").height(32.0).pad(13.0);
            let w = b.width(ui);
            if b.show_at(ui, pos2(right - 4.0, cy), Align2::RIGHT_CENTER).on_hover_text("Keep this page as its link").clicked() {
                pressed = Some(Pressed::Use(url.clone()));
            }
            right -= w + 6.0;
        }
        right
    } else {
        let adblock = page.adblock;
        let blocked = if running { page.blocked } else { 0 };
        let count = if adblock && blocked > 0 { Some(if blocked > 999 { "999+".to_string() } else { blocked.to_string() }) } else { None };
        let count_w = count.as_ref().map(|c| 5.0 + widgets::text_width(ui, c, mono(11.5, 600))).unwrap_or(0.0);
        let shield_w = (9.0 + 15.0 + count_w + 9.0).max(32.0);
        let shield = Rect::from_min_size(pos2(ext_c.x - 17.0 - 2.0 - shield_w, cy - 16.0), vec2(shield_w, 32.0));
        let tip = if adblock {
            if blocked > 0 { format!("Ad blocker on · {blocked} ads and trackers blocked on this page. Click to turn off.") } else { "Ad blocker on. Click to turn off.".to_string() }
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
        widgets::ring(&p, &sresp, shield, 16.0, t.accent);
        if let Some(c) = &count {
            widgets::text(ui, &p, pos2(shield.left() + 9.0 + 15.0 + 5.0, cy), Align2::LEFT_CENTER, c, mono(11.5, 600), fg);
        }
        if sresp.clicked() {
            eng.set_adblock(!adblock);
        }

        shield.left() - 2.0
    };

    // The address field.
    let addr = Rect::from_min_max(pos2(x + 6.0, cy - 18.0), pos2(right - 6.0, cy + 18.0));
    if let Some(go) = address_bar(st, ui, addr, &t, &url, loading) {
        st.page_focus = false;
        if let Err(e) = eng.open(&go) {
            app.notify(e);
        }
    }

    // ------------------------------------------------ page
    let view = Rect::from_min_max(pos2(rect.left() + 6.0, bar.bottom() + 6.0), pos2(rect.right() - 6.0, rect.bottom() - 6.0));
    p.rect_filled(view, cr(13.0), t.bg1);
    let ppp = ui.ctx().pixels_per_point();
    eng.resize(view.width().round().max(1.0) as u32, view.height().round().max(1.0) as u32, ppp);
    let st = &mut app.editor.browser;
    match &setup {
        Status::Installing { done, total, unpacking } if !running => {
            setting_up(ui, view, &t, *done, *total, *unpacking);
            return pressed;
        }
        Status::Failed(err) if !running => {
            setup_failed(ui, view, &t, err);
            return pressed;
        }
        Status::Missing if !running => {
            not_installed(ui, view, &t);
            return pressed;
        }
        _ => {}
    }
    if !running {
        st.tex = None;
        st.page_focus = false;
        if let Some(err) = eng.error() {
            stopped(ui, view, &t, &err, &url);
            return pressed;
        }
        idle(ui, view, &t);
        return pressed;
    }
    // The newest frame.
    let seq = eng.frame_seq();
    if seq != st.tex_seq
        && let Some(f) = eng.frame()
    {
        st.tex_seq = seq;
        let img = egui::ColorImage::from_rgba_premultiplied([f.w, f.h], &f.rgba);
        match &mut st.tex {
            Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
            None => st.tex = Some(ui.ctx().load_texture("browser-page", img, egui::TextureOptions::LINEAR)),
        }
    }
    if blank && st.tex.is_none() {
        idle(ui, view, &t);
        return pressed;
    }
    if let Some(tex) = &st.tex {
        // The frame is drawn at its own size in points (it may lag a resize by a frame).
        let size = tex.resolution_vec2() / ppp;
        let shown = Rect::from_min_size(view.min, size).intersect(view);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(shown.width() / size.x, shown.height() / size.y));
        egui::Image::from_texture((tex.id(), size)).uv(uv).corner_radius(cr(13.0)).paint_at(ui, shown);
    }
    page_input(st, ui, view, now);
    pressed
}

/// Pointer, wheel and keys over the page go to it.
fn page_input(st: &mut BrowserState, ui: &mut Ui, view: Rect, now: f64) {
    let eng = engine();
    let id = ui.scope_id().with("br-page");
    let resp = ui.interact(view, id, egui::Sense::click_and_drag().union(egui::Sense::focusable_noninteractive()));
    let inside = |p: egui::Pos2| ((p.x - view.left()).round() as i32, (p.y - view.top()).round() as i32);
    let (events, hover_pos, mods) = ui.input(|i| (i.events.clone(), i.pointer.hover_pos(), i.modifiers));
    let flags = cef_mods(mods) | st.buttons;
    let over = hover_pos.is_some_and(|p| view.contains(p)) && ui.ctx().layer_id_at(hover_pos.unwrap()) == Some(ui.layer_id());
    if over {
        ui.ctx().set_cursor_icon(cursor(&eng.cursor()));
    }
    let mut used = Vec::new();
    for (n, ev) in events.iter().enumerate() {
        match ev {
            Event::PointerMoved(pos) if over || st.buttons != 0 => {
                let (x, y) = inside(*pos);
                eng.send(Cmd::Mouse { kind: MouseKind::Move, x, y, button: Default::default(), clicks: 0, mods: flags, dx: 0, dy: 0 });
            }
            Event::PointerButton { pos, button, pressed, .. } if (over && *pressed) || (!*pressed && st.buttons != 0) => {
                let (x, y) = inside(*pos);
                let (b, bit) = match button {
                    egui::PointerButton::Secondary => (proto::Button::Right, proto::mods::RIGHT_BUTTON),
                    egui::PointerButton::Middle => (proto::Button::Middle, proto::mods::MIDDLE_BUTTON),
                    _ => (proto::Button::Left, proto::mods::LEFT_BUTTON),
                };
                let clicks = if *pressed {
                    // Double and triple clicks: presses close in time and place.
                    let c = match st.last_press {
                        Some((t0, p0, c)) if now - t0 < 0.5 && p0.distance(*pos) < 5.0 => (c % 3) + 1,
                        _ => 1,
                    };
                    st.last_press = Some((now, *pos, c));
                    st.buttons |= bit;
                    if !st.page_focus {
                        st.page_focus = true;
                        ui.memory_mut(|m| m.request_focus(id));
                        eng.send(Cmd::Focus { on: true });
                    }
                    c
                } else {
                    st.buttons &= !bit;
                    st.last_press.map(|l| l.2).unwrap_or(1)
                };
                eng.send(Cmd::Mouse { kind: if *pressed { MouseKind::Down } else { MouseKind::Up }, x, y, button: b, clicks, mods: cef_mods(mods), dx: 0, dy: 0 });
            }
            Event::MouseWheel { unit, delta, .. } if over => {
                let k = match unit {
                    egui::MouseWheelUnit::Point => 1.0,
                    egui::MouseWheelUnit::Line => 40.0,
                    egui::MouseWheelUnit::Page => view.height(),
                };
                let (x, y) = hover_pos.map(inside).unwrap_or((0, 0));
                eng.send(Cmd::Mouse { kind: MouseKind::Wheel, x, y, button: Default::default(), clicks: 0, mods: flags, dx: (delta.x * k) as i32, dy: (delta.y * k) as i32 });
                used.push(n);
            }
            Event::PointerGone if st.hovering => {
                eng.send(Cmd::Mouse { kind: MouseKind::Leave, x: 0, y: 0, button: Default::default(), clicks: 0, mods: 0, dx: 0, dy: 0 });
            }
            _ => {}
        }
    }
    if st.hovering && !over && st.buttons == 0 {
        eng.send(Cmd::Mouse { kind: MouseKind::Leave, x: 0, y: 0, button: Default::default(), clicks: 0, mods: 0, dx: 0, dy: 0 });
    }
    st.hovering = over;

    // Keyboard focus leaves the page when something else in the app takes it.
    let has_focus = ui.memory(|m| m.has_focus(id));
    if st.page_focus && !has_focus {
        st.page_focus = false;
        eng.send(Cmd::Focus { on: false });
    }
    if st.page_focus {
        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
        for (n, ev) in events.iter().enumerate() {
            match ev {
                Event::Key { key, pressed, repeat, modifiers, .. } => {
                    if let Some(k) = key_code(*key) {
                        let kind = if *pressed { KeyKind::Down } else { KeyKind::Up };
                        let _ = repeat;
                        eng.send(Cmd::Key { kind, vk: k.vk, native: k.native, ch: 0, mods: cef_mods(*modifiers) });
                        // Keys with no text still produce a character event for these.
                        if *pressed && matches!(key, egui::Key::Enter | egui::Key::Tab | egui::Key::Backspace | egui::Key::Escape) {
                            let ch = match key {
                                egui::Key::Enter => 13,
                                egui::Key::Tab => 9,
                                egui::Key::Backspace => 8,
                                _ => 27,
                            };
                            eng.send(Cmd::Key { kind: KeyKind::Char, vk: k.vk, native: k.native, ch, mods: cef_mods(*modifiers) });
                        }
                        used.push(n);
                    }
                }
                Event::Text(text) => {
                    for c in text.chars() {
                        let k = proto::key_for_char(c).map(|(k, _)| k);
                        let mut buf = [0u16; 2];
                        for u in c.encode_utf16(&mut buf).iter() {
                            eng.send(Cmd::Key { kind: KeyKind::Char, vk: k.map(|k| k.vk).unwrap_or(0), native: k.map(|k| k.native).unwrap_or(0), ch: *u, mods: cef_mods(mods) });
                        }
                    }
                    used.push(n);
                }
                // egui turns these shortcuts into clipboard events; the page does
                // its own clipboard work from the keys.
                Event::Copy | Event::Cut | Event::Paste(_) => {
                    let c = match ev {
                        Event::Copy => 'c',
                        Event::Cut => 'x',
                        _ => 'v',
                    };
                    if let Some((k, _)) = proto::key_for_char(c) {
                        let m = if cfg!(target_os = "macos") { proto::mods::COMMAND } else { proto::mods::CTRL };
                        eng.send(Cmd::Key { kind: KeyKind::Down, vk: k.vk, native: k.native, ch: 0, mods: m });
                        eng.send(Cmd::Key { kind: KeyKind::Up, vk: k.vk, native: k.native, ch: 0, mods: m });
                    }
                    used.push(n);
                }
                _ => {}
            }
        }
    }
    if !used.is_empty() {
        // Taken by the page: nothing else in the app acts on them.
        ui.input_mut(|i| {
            let mut n = 0;
            i.events.retain(|_| {
                let keep = !used.contains(&n);
                n += 1;
                keep
            });
        });
    }
    let _ = resp;
}

fn cef_mods(m: egui::Modifiers) -> u32 {
    let mut f = 0;
    if m.shift {
        f |= proto::mods::SHIFT;
    }
    if m.ctrl {
        f |= proto::mods::CTRL;
    }
    if m.alt {
        f |= proto::mods::ALT;
    }
    if m.mac_cmd {
        f |= proto::mods::COMMAND;
    }
    f
}

fn key_code(key: egui::Key) -> Option<proto::KeyCode> {
    use egui::Key as K;
    use proto::keys;
    Some(match key {
        K::Enter => keys::enter(),
        K::Tab => keys::tab(),
        K::Backspace => keys::backspace(),
        K::Escape => keys::escape(),
        K::Delete => keys::delete(),
        K::ArrowLeft => keys::left(),
        K::ArrowRight => keys::right(),
        K::ArrowUp => keys::up(),
        K::ArrowDown => keys::down(),
        K::Home => keys::home(),
        K::End => keys::end(),
        K::PageUp => keys::page_up(),
        K::PageDown => keys::page_down(),
        K::Space => proto::key_for_char(' ')?.0,
        _ => {
            let name = key.symbol_or_name();
            let mut chars = name.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            proto::key_for_char(c.to_ascii_lowercase())?.0
        }
    })
}

fn cursor(kind: &str) -> CursorIcon {
    match kind {
        "pointer" => CursorIcon::PointingHand,
        "text" => CursorIcon::Text,
        "crosshair" => CursorIcon::Crosshair,
        "wait" => CursorIcon::Wait,
        "progress" => CursorIcon::Progress,
        "help" => CursorIcon::Help,
        "move" => CursorIcon::Move,
        "grab" => CursorIcon::Grab,
        "grabbing" => CursorIcon::Grabbing,
        "not-allowed" => CursorIcon::NotAllowed,
        "ew-resize" => CursorIcon::ResizeHorizontal,
        "ns-resize" => CursorIcon::ResizeVertical,
        "nesw-resize" => CursorIcon::ResizeNeSw,
        "nwse-resize" => CursorIcon::ResizeNwSe,
        "zoom-in" => CursorIcon::ZoomIn,
        "zoom-out" => CursorIcon::ZoomOut,
        "none" => CursorIcon::None,
        _ => CursorIcon::Default,
    }
}

/// The address field. Returns the address to go to when one is submitted.
fn address_bar(st: &mut BrowserState, ui: &mut Ui, addr: Rect, t: &Theme, url: &str, loading: bool) -> Option<String> {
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
        st.address = shown_address(url);
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(input).id_salt("br-address-ui"));
    child.set_clip_rect(input.intersect(ui.clip_rect()));
    let edit = egui::TextEdit::singleline(&mut st.address)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(sans(13.0, 400))
        .text_color(t.text)
        .hint_text(egui::RichText::new("Search or enter address").color(t.muted).font(sans(13.0, 400)))
        .align(egui::Align2::LEFT_CENTER)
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
    let mut go = None;
    if resp.lost_focus() {
        st.focused = false;
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !st.address.trim().is_empty() {
            go = Some(resolve(&st.address));
        }
        st.address = shown_address(url);
    }
    // `.addr.loading::after`: a 2px bar, 40% wide, sweeping `left: -40% → 100%`
    // with `load 1.1s ease-in-out infinite`, clipped by the pill (overflow: hidden).
    if loading {
        let el = motion::since(ui.ctx(), id.with("load"));
        ui.ctx().request_repaint();
        let k = motion::bezier(motion::EASE_IN_OUT, el.rem_euclid(1.1) / 1.1) as f32;
        // Positioned against the padding box (inside the 1px border).
        let pad = addr.shrink(1.0);
        let w = pad.width() * 0.4;
        let left = pad.left() + pad.width() * (-0.4 + 1.4 * k);
        loading_bar(&p, pad, left, (left + w).min(pad.right()), t.text);
    } else {
        motion::since_reset(ui.ctx(), id.with("load"));
    }
    go
}

/// `.blank`: the browser before any page has loaded.
fn idle(ui: &Ui, view: Rect, t: &Theme) {
    let p = ui.painter();
    let text = "Ploceus's browser. Pages the agent visits show up here, and you can take over at any time, for example to sign in or pass a bot check.";
    let g = centered(ui, text, 14.0, 14.0 * 1.6, 360.0, t.muted);
    let total = 34.0 + 12.0 + g.size().y;
    let top = view.center().y - total / 2.0;
    icons::paint(p, icons::icon(icons::COMPASS).stroke(1.4), pos2(view.center().x, top + 17.0), 34.0, t.muted);
    p.galley(pos2(view.center().x, top + 34.0 + 12.0), g, t.muted);
}

/// A note in the middle of the page area: icon, title, text.
fn note(ui: &mut Ui, view: Rect, t: &Theme, icon: icons::Icon, title: &str, text: &str) -> f32 {
    let p = ui.painter().clone();
    let title = widgets::galley_elide(ui, title, sans(14.0, 600), t.text2, 420.0);
    let g = centered(ui, text, 12.0, 12.0 * 1.45, 360.0, t.muted);
    let total = 30.0 + 6.0 + 4.0 + title.size().y + 6.0 + g.size().y;
    let top = view.center().y - total / 2.0 - 20.0;
    icons::paint(&p, icon.stroke(1.4), pos2(view.center().x, top + 15.0), 30.0, t.muted);
    let y = top + 30.0 + 6.0 + 4.0;
    let h = title.size().y;
    widgets::put(&p, pos2(view.center().x, y), Align2::CENTER_TOP, title);
    p.galley(pos2(view.center().x, y + h + 6.0), g.clone(), t.muted);
    y + h + 6.0 + g.size().y
}

/// Chromium is not here yet: it comes when an agent first needs it, or from here.
fn not_installed(ui: &mut Ui, view: Rect, t: &Theme) {
    if !browser_setup::included() {
        note(ui, view, t, icons::icon(icons::COMPASS), "No browser", browser_setup::NOT_INCLUDED);
        return;
    }
    let size = browser_setup::download_mb().map(|mb| format!(" It is a {mb} MB download.")).unwrap_or_default();
    let bottom = note(ui, view, t, icons::icon(icons::COMPASS), "The browser isn't installed", &format!("The agent asks for it when it needs the web.{size}"));
    if widgets::Pill::new("Install").show_at(ui, pos2(view.center().x, bottom + 16.0), Align2::CENTER_TOP).clicked() {
        browser_setup::install();
    }
}

/// Chromium is still downloading.
fn setting_up(ui: &mut Ui, view: Rect, t: &Theme, done: u64, total: u64, _unpacking: bool) {
    let mb = |b: u64| (b as f64 / 1e6).round() as u64;
    let text = if total > 0 {
        format!("Downloading Chromium for the agent's research: {} of {} MB. This happens once; the rest of the app works meanwhile.", mb(done), mb(total))
    } else {
        "Downloading Chromium for the agent's research. This happens once; the rest of the app works meanwhile.".to_string()
    };
    let bottom = note(ui, view, t, icons::icon(icons::COMPASS), "Installing the browser", &text);
    let w = 240.0;
    let bar = Rect::from_min_size(pos2(view.center().x - w / 2.0, bottom + 16.0), vec2(w, 4.0));
    let p = ui.painter();
    p.rect_filled(bar, cr(2.0), t.text.gamma_multiply(0.12));
    let k = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
    let shown = motion::value(ui.ctx(), ui.scope_id().with("br-setup-bar"), k, 0.3, motion::EASE);
    p.rect_filled(Rect::from_min_size(bar.min, vec2(w * shown, 4.0)), cr(2.0), t.text2);
}

fn setup_failed(ui: &mut Ui, view: Rect, t: &Theme, err: &str) {
    let bottom = note(ui, view, t, icons::icon(icons::COMPASS), "The browser didn't install", &format!("{err} Check your internet connection and try again."));
    let pill = widgets::Pill::new("Try again").icon(icons::ROTATE_CW);
    if pill.show_at(ui, pos2(view.center().x, bottom + 16.0), Align2::CENTER_TOP).clicked() {
        browser_setup::install();
    }
}

/// The browser process died (or would not start).
fn stopped(ui: &mut Ui, view: Rect, t: &Theme, err: &str, url: &str) {
    let bottom = note(ui, view, t, icons::icon(icons::COMPASS), "The browser stopped", err);
    let pill = widgets::Pill::new("Start again").icon(icons::ROTATE_CW);
    if pill.show_at(ui, pos2(view.center().x, bottom + 16.0), Align2::CENTER_TOP).clicked() {
        let eng = engine();
        let _ = if url.is_empty() { eng.start() } else { eng.open(url) };
    }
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
