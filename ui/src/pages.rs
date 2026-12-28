//! A window over the page with its pages down the side: Settings. The frame, the
//! list of pages, and the cards of rows each page is laid out in.

use egui::{Align2, Color32, Context, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::icons::{self, Icon, icon};
use crate::theme::{Theme, alpha, sans};
use crate::widgets::{self, IconBtn, Pill, SegOpt, card, cr, ease, galley, galley_lh, galley_ls, put, theme};

/// A page in the list: what it is, its name and its icon.
pub type Tab<T> = (T, &'static str, &'static str);

pub struct Window<T> {
    tab: T,
    opened: f64,
    /// When the exit animation started (NaN while open).
    closing: f64,
    /// When the page shown came up; its content fades in.
    turned: f64,
    /// Start scrolled to the foot of the page, for screenshots.
    pub foot: bool,
}

impl<T: Copy + PartialEq> Window<T> {
    pub fn at(tab: T) -> Self {
        Self { tab, opened: f64::NAN, closing: f64::NAN, turned: f64::NEG_INFINITY, foot: false }
    }

    /// By a page's name in lower case (the first for any other), for screenshots.
    pub fn named(tabs: &[Tab<T>], name: &str) -> Self {
        Self::at(tabs.iter().find(|t| t.1.to_lowercase() == name).unwrap_or(&tabs[0]).0)
    }

    /// Start the exit animation (`.closing { animation: exit 0.16s var(--ease) forwards }`).
    pub fn close(&mut self, ctx: &Context) {
        if self.closing.is_nan() {
            self.closing = ctx.input(|i| i.time);
        }
    }

    /// Not shown yet.
    pub fn is_new(&self) -> bool {
        self.opened.is_nan()
    }
}

const SIDE: f32 = 200.0;
const HEADER: f32 = 64.0;
const RADIUS: f32 = 24.0;
/// A page's side margins.
const PAD: f32 = 28.0;

/// Draw the window, `body` laying out the page picked. False once it has closed.
pub fn show<T: Copy + PartialEq>(ctx: &Context, st: &mut Window<T>, title: &str, tabs: &[Tab<T>], body: impl FnOnce(&mut Ui, T, &mut Page)) -> bool {
    let t = theme(ctx);
    let now = ctx.input(|i| i.time);
    if st.opened.is_nan() {
        st.opened = now;
    }
    // `animation: enter 0.26s var(--ease)` from opacity 0, `scale(0.97) translateY(8px)`;
    // closing plays `exit` 0.16s to opacity 0 and `scale(0.98)`, then the dialog
    // (and its backdrop, which never animates) goes.
    let (op, scale, dy) = if !st.closing.is_nan() {
        let k = widgets::play(ctx, st.closing, 0.0, 0.16, ease);
        if k >= 1.0 && widgets::freeze().is_none() {
            return false;
        }
        (1.0 - k, 1.0 - 0.02 * k, 0.0)
    } else {
        let k = widgets::play(ctx, st.opened, 0.0, 0.26, ease);
        (k, 0.97 + 0.03 * k, 8.0 * (1.0 - k))
    };
    let screen = ctx.content_rect();
    // With a menu open, Escape and a click outside close that and not the window.
    let menu = egui::Popup::is_any_open(ctx);
    let mut close = false;
    egui::Area::new(Id::NULL.with(("pages-modal", title))).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        // `::backdrop { background: var(--scrim); backdrop-filter: blur(6px) }`.
        let (_, back) = ui.allocate_exact_size(screen.size(), Sense::click());
        crate::backdrop::modal_backdrop(ui.painter(), screen, t.scrim);
        close |= back.clicked() && !menu;
        let rect = Rect::from_center_size(screen.center(), vec2(860.0f32.min(screen.width() - 48.0), 640.0f32.min(screen.height() - 48.0)));
        let c = rect.center().to_vec2();
        let tf = egui::emath::TSTransform::new(c * (1.0 - scale) + vec2(0.0, dy * scale), scale);
        ui.with_visual_transform(tf, |ui| {
            ui.set_opacity(op.clamp(0.0, 1.0));
            // Swallow clicks on the dialog itself.
            ui.interact(rect, Id::NULL.with(("pages-dialog", title)), Sense::click());
            let p = ui.painter().clone();
            card(&p, rect, RADIUS, t.bg1, None, &t.shadow_lg());
            let side = Rect::from_min_size(rect.min, vec2(SIDE, rect.height()));
            let picked = sidebar(ui, st, title, tabs, side, &t);
            let page = Rect::from_min_max(pos2(side.right(), rect.top()), rect.max);
            close |= content(ui, st, title, tabs, page, &t, body);
            p.rect_stroke(rect, cr(RADIUS), Stroke::new(1.0, t.line2), StrokeKind::Inside);
            // Turned after the page was drawn, so a field on it saw the click that left it.
            if let Some(tab) = picked {
                (st.tab, st.turned) = (tab, now);
            }
        });
    });
    close |= !menu && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if close {
        st.close(ctx);
    }
    true
}

/// The list of pages. Returns the one clicked.
fn sidebar<T: Copy + PartialEq>(ui: &mut Ui, st: &Window<T>, title: &str, tabs: &[Tab<T>], r: Rect, t: &Theme) -> Option<T> {
    let p = ui.painter().clone();
    let round = RADIUS as u8;
    p.rect_filled(r, CornerRadius { nw: round, sw: round, ne: 0, se: 0 }, t.surface);
    p.vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0, t.line));
    put(&p, pos2(r.left() + 24.0, r.top() + HEADER / 2.0 + 2.0), Align2::LEFT_CENTER, galley_ls(ui, title, sans(17.0, 700), t.text, -0.015));
    let top = r.top() + HEADER + 2.0;
    let row = |i: f32| Rect::from_min_size(pos2(r.left() + 12.0, top + 40.0 * i), vec2(r.width() - 24.0, 36.0));
    // The picked page's highlight slides between them.
    let at = tabs.iter().position(|x| x.0 == st.tab).unwrap_or(0) as f32;
    let slide_id = Id::NULL.with(("pages-tab", title));
    if st.opened == ui.input(|i| i.time) {
        widgets::tween_set(ui.ctx(), slide_id, at);
    }
    let slide = widgets::tween(ui.ctx(), slide_id, at, 0.28, ease);
    p.rect_filled(row(slide), cr(12.0), if t.dark { t.bg3 } else { t.bg2 });
    let mut picked = None;
    for (i, &(tab, label, ic)) in tabs.iter().enumerate() {
        let q = row(i as f32);
        let resp = widgets::click_area(ui, q, ("pages-tab", title, label));
        let on = st.tab == tab;
        let h = widgets::anim(ui, resp.id.with("hover"), resp.hovered() || on, 0.16);
        if !on {
            p.rect_filled(q, cr(12.0), alpha(t.accent_bg, h * 0.7));
        }
        let fg = widgets::lerp_color(t.text2, t.text, h);
        icons::paint(&p, icon(ic), pos2(q.left() + 12.0 + 8.5, q.center().y), 17.0, fg);
        put(&p, pos2(q.left() + 40.0, q.center().y), Align2::LEFT_CENTER, galley(ui, label, sans(14.0, if on { 600 } else { 520 }), fg));
        if resp.clicked() && !on {
            picked = Some(tab);
        }
    }
    picked
}

/// The page beside the list. True when its X, or something on it, closes the window.
fn content<T: Copy + PartialEq>(ui: &mut Ui, st: &mut Window<T>, title: &str, tabs: &[Tab<T>], r: Rect, t: &Theme, body: impl FnOnce(&mut Ui, T, &mut Page)) -> bool {
    let label = tabs.iter().find(|x| x.0 == st.tab).map_or("", |x| x.1);
    let hy = r.top() + HEADER / 2.0 + 2.0;
    let k = widgets::play(ui.ctx(), st.turned, 0.0, 0.24, ease);
    let mut p = ui.painter().clone();
    p.multiply_opacity(k);
    put(&p, pos2(r.left() + PAD, hy), Align2::LEFT_CENTER, galley_ls(ui, label, sans(19.0, 700), t.text, -0.02));

    // The page scrolls under its title when the window is short.
    let view = Rect::from_min_max(pos2(r.left(), r.top() + HEADER), pos2(r.right(), r.bottom() - 1.0));
    let mut cui = widgets::child(ui, view, ("pages-page", title, label));
    cui.multiply_opacity(k);
    let mut page = Page { x: r.left() + PAD, w: r.width() - 2.0 * PAD, y: 0.0, t: *t, born: if st.turned.is_finite() { st.turned } else { st.opened }, close: false };
    let area = egui::ScrollArea::vertical().id_salt(("pages-scroll", title, label)).auto_shrink([false, false]);
    let out = area.show(&mut cui, |ui| {
        let top = ui.max_rect().top();
        page.y = top + 4.0 + 6.0 * (1.0 - k);
        body(ui, st.tab, &mut page);
        ui.allocate_rect(Rect::from_min_max(pos2(r.left(), top), pos2(r.right() - 1.0, page.y + 24.0)), Sense::hover());
        if st.foot {
            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
        }
    });
    // More below: the page fades out at the window's foot.
    let more = (out.content_size.y - view.height() - out.state.unclamped_offset().y).clamp(0.0, 32.0) / 32.0;
    if more > 0.0 {
        let foot = Rect::from_min_max(pos2(r.left() + 1.0, view.bottom() - 40.0), pos2(r.right() - RADIUS * 0.5, view.bottom()));
        let mut m = egui::Mesh::default();
        for (at, a) in [(foot.left_top(), 0.0), (foot.right_top(), 0.0), (foot.left_bottom(), 1.0), (foot.right_bottom(), 1.0)] {
            m.colored_vertex(at, alpha(t.bg1, a * more * k));
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        ui.painter().add(m);
    }
    let x = IconBtn::new(icons::X).icon_size(17.0).show(ui, pos2(r.right() - 20.0 - 13.0, hy), ("pages-close", title)).clicked();
    x || page.close
}

// ------------------------------------------------------------------ laying out a page

/// What a row has on its right.
pub enum Control<'a> {
    Pick(&'a [SegOpt<'a>], &'a mut usize),
    /// A switch, with a button before it when there is something to try.
    Switch(&'a mut bool, Option<(&'a str, &'a mut bool)>),
    Button(&'a str, &'a mut bool),
    /// The same for what takes something away.
    Danger(&'a str, &'a mut bool),
    /// A button for what cannot be undone: pressed (the first), it asks again with the other label.
    Sure([&'a str; 2], &'a mut bool, &'a mut bool),
    /// Words only.
    Text(&'a str),
    /// A button that opens a menu of these.
    Menu(&'a [String], &'a mut usize),
}

/// How wide a menu's button is.
const FIELD: f32 = 200.0;

pub struct Row<'a> {
    /// Before the title, for a thing rather than a setting.
    pub icon: Option<Icon>,
    pub title: &'a str,
    pub note: &'a str,
    pub control: Control<'a>,
}

pub struct Page {
    pub x: f32,
    pub w: f32,
    pub y: f32,
    pub t: Theme,
    /// When the page came up.
    pub born: f64,
    /// Set to close the window.
    pub close: bool,
}

impl Page {
    pub fn section(&mut self, ui: &Ui, title: &str) {
        put(ui.painter(), pos2(self.x + 2.0, self.y + 9.0), Align2::LEFT_CENTER, galley(ui, title, sans(12.5, 560), self.t.text2));
        self.y += 18.0 + 8.0;
    }

    pub fn card(&mut self, ui: &Ui, h: f32) -> Rect {
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, h));
        card(ui.painter(), r, 16.0, self.t.surface, Some(self.t.line), &self.t.shadow_sm());
        self.y += h + 24.0;
        r
    }

    /// Words under the card above, with an icon before them when given.
    pub fn caption(&mut self, ui: &Ui, mark: Option<Icon>, color: Color32, text: &str) {
        self.y -= 24.0 - 10.0;
        let inset = if mark.is_some() { 22.0 } else { 0.0 };
        let g = galley_lh(ui, text, sans(12.5, 440), color, self.w - 4.0 - inset, 18.0, 6);
        if let Some(ic) = mark {
            icons::paint(ui.painter(), ic, pos2(self.x + 2.0 + 7.0, self.y + 9.0), 14.0, color);
        }
        let h = g.size().y;
        put(ui.painter(), pos2(self.x + 2.0 + inset, self.y), Align2::LEFT_TOP, g);
        self.y += h + 24.0;
    }

    /// A card of rows: a title, a note under it, and a control on the right.
    pub fn rows(&mut self, ui: &mut Ui, rows: Vec<Row>) {
        const SIDE: f32 = 18.0;
        // (As wide as the agents' marks in `providers::rows`.)
        const MARK: f32 = 34.0;
        let indent = |r: &Row| if r.icon.is_some() { MARK } else { 0.0 };
        let t = self.t;
        let measured: Vec<_> = rows
            .iter()
            .map(|r| {
                let control = match &r.control {
                    Control::Pick(opts, _) => widgets::segmented_width(ui, opts, true),
                    Control::Switch(_, extra) => widgets::TOGGLE.x + extra.as_ref().map_or(0.0, |(l, _)| preview(l).width(ui) + 10.0),
                    Control::Button(l, _) | Control::Danger(l, _) => Pill::new(l).height(32.0).width(ui),
                    Control::Sure([l, _], false, _) => Pill::new(l).height(32.0).width(ui),
                    Control::Sure([_, l], ..) => Pill::new(l).height(32.0).width(ui) + 8.0 + Pill::new("Cancel").ghost().height(32.0).width(ui),
                    Control::Text(l) => galley(ui, *l, sans(13.0, 500), t.text2).size().x,
                    Control::Menu(..) => FIELD,
                };
                let note = (!r.note.is_empty()).then(|| galley_lh(ui, r.note, sans(12.5, 440), t.text2, (self.w - 2.0 * SIDE - indent(r) - control - 28.0).max(120.0), 18.0, 6));
                let h = 14.0 + 20.0 + note.as_ref().map_or(0.0, |g| 3.0 + g.size().y) + 14.0;
                (note, h.max(56.0))
            })
            .collect();
        let r = self.card(ui, measured.iter().map(|m| m.1).sum::<f32>());
        let p = ui.painter().clone();
        let mut y = r.top();
        for (i, (row, (note, h))) in rows.into_iter().zip(measured).enumerate() {
            if i > 0 {
                widgets::hline(&p, r.left() + 1.0, r.right() - 1.0, y, t.line);
            }
            let cy = y + h / 2.0;
            let words = 20.0 + note.as_ref().map_or(0.0, |g| 3.0 + g.size().y);
            let ty = cy - words / 2.0;
            let left = r.left() + SIDE + indent(&row);
            if let Some(ic) = row.icon {
                icons::paint(&p, ic, pos2(r.left() + SIDE + 10.0, cy), 20.0, t.text);
            }
            put(&p, pos2(left, ty + 10.0), Align2::LEFT_CENTER, galley(ui, row.title, sans(14.0, 580), t.text));
            if let Some(g) = note {
                put(&p, pos2(left, ty + 23.0), Align2::LEFT_TOP, g);
            }
            let right = pos2(r.right() - SIDE, cy);
            match row.control {
                Control::Pick(opts, sel) => {
                    widgets::segmented(ui, right, Align2::RIGHT_CENTER, row.title, opts, sel, true);
                }
                Control::Switch(on, extra) => {
                    widgets::toggle(ui, right, row.title, on);
                    if let Some((label, pressed)) = extra {
                        *pressed = preview(label).show_at(ui, right - vec2(widgets::TOGGLE.x + 10.0, 0.0), Align2::RIGHT_CENTER).clicked();
                    }
                }
                Control::Button(label, pressed) => *pressed = Pill::new(label).height(32.0).show_at(ui, right, Align2::RIGHT_CENTER).clicked(),
                Control::Danger(label, pressed) => *pressed = Pill::new(label).danger().height(32.0).show_at(ui, right, Align2::RIGHT_CENTER).clicked(),
                Control::Sure([l, _], asked @ false, _) => *asked = Pill::new(l).danger().height(32.0).show_at(ui, right, Align2::RIGHT_CENTER).clicked(),
                Control::Sure([_, l], asked, pressed) => {
                    // (Cancel is where the first was, so that a double click does nothing.)
                    let no = Pill::new("Cancel").ghost().height(32.0).show_at(ui, right, Align2::RIGHT_CENTER);
                    *pressed = Pill::new(l).danger().height(32.0).show_at(ui, no.rect.left_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER).clicked();
                    *asked = !no.clicked();
                }
                Control::Text(l) => {
                    put(&p, right, Align2::RIGHT_CENTER, galley(ui, l, sans(13.0, 500), t.text2));
                }
                Control::Menu(opts, sel) => {
                    let mut c = widgets::child(ui, Align2::RIGHT_CENTER.anchor_size(right, vec2(FIELD, 34.0)), ("menu", row.title));
                    let shown = opts.get(*sel).map_or("", |s| s.as_str());
                    widgets::combo(&mut c, &t, row.title, shown, FIELD, |ui| {
                        for (k, name) in opts.iter().enumerate() {
                            if widgets::menu_item(ui, &t, name, k == *sel) {
                                *sel = k;
                            }
                        }
                    });
                }
            }
            y += h;
        }
    }
}

fn preview(label: &str) -> Pill<'_> {
    Pill::new(label).ghost().height(30.0).pad(11.0).icon(icons::PLAY).icon_size(13.0)
}

/// `of` as an index into `all`, and back after the control had it.
pub fn index<T: PartialEq + Copy>(all: &[T], of: T) -> usize {
    all.iter().position(|x| *x == of).unwrap_or(0)
}
