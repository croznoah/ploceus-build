//! The pill over the tools that the numbers of a feature are changed on.

use egui::{Align2, CursorIcon, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::scrub::Scrub;
use super::{Stage, Typed, Typing, far, field};
use crate::theme::{alpha, sans};
use crate::widgets::{self, cr, galley, put};

/// One thing on it.
#[derive(Clone)]
pub enum Bit {
    /// A number, with a word for what it is before it: typed over when it is clicked, and it goes up
    /// and down when it is dragged.
    Num(&'static str, String),
    /// Something to do.
    Go(&'static str),
    /// What to do on the model.
    Say(String),
}

/// What was done with it: the bit that was clicked, and what became of the typing.
#[derive(Default)]
pub struct Did {
    pub clicked: Option<usize>,
    pub typed: Option<Typed>,
}

/// It comes up with a tool and goes with it, and is as wide as what is on it.
#[derive(Default)]
pub struct Bar {
    /// How far it is there.
    pub k: f32,
    /// What was on it, for it to go with.
    was: Vec<Bit>,
    /// The number on it that is dragged.
    scrub: Option<Scrub>,
}

const TALL: f32 = 40.0;
const PAD: f32 = 5.0;
/// Between two of them, with the line.
const GAP: f32 = 9.0;

impl Bar {
    /// Draw `bits` of the tool `salt`. `typing`: the bit that is being typed in, and what.
    pub fn show(&mut self, ui: &mut Ui, s: &Stage, salt: &str, bits: Vec<Bit>, typing: Option<(usize, &mut Typing)>) -> Did {
        self.was = bits;
        self.draw(ui, s, salt, true, typing)
    }

    pub fn scrubs(&self) -> bool {
        self.scrub.is_some()
    }

    /// No tool has it: it goes as it was.
    pub fn leave(&mut self, ui: &mut Ui, s: &Stage) {
        if !self.was.is_empty() {
            self.draw(ui, s, "", false, None);
            if self.k <= 0.0 {
                self.was.clear();
            }
        }
    }

    fn draw(&mut self, ui: &mut Ui, s: &Stage, salt: &str, live: bool, typing: Option<(usize, &mut Typing)>) -> Did {
        let ctx = ui.ctx().clone();
        let id = Id::NULL.with("hand-bar");
        let mut scrub = self.scrub.take().filter(|_| live);
        let bits = &self.was;
        let mut did = Did::default();
        let font = || sans(13.0, 540);
        let up = widgets::tween(&ctx, id.with("up"), if live { 1.0 } else { 0.0 }, if live { 0.28 } else { 0.18 }, widgets::ease);
        self.k = up;
        let wide = |ui: &Ui, b: &Bit| match b {
            Bit::Num(l, w) => widgets::text_width(ui, l, sans(13.0, 480)) + widgets::text_width(ui, w, font()) + 26.0,
            Bit::Go(w) => widgets::text_width(ui, w, font()) + 28.0,
            Bit::Say(w) => widgets::text_width(ui, w, sans(13.0, 480)) + 24.0,
        };
        // (One that is typed in has its arrows too.)
        let own = typing.as_ref().map(|t| t.0).filter(|_| scrub.is_none());
        let widths: Vec<f32> = bits.iter().enumerate().map(|(i, b)| wide(ui, b) + if own != Some(i) { 0.0 } else { super::ARROWS + if matches!(b, Bit::Num(..)) { 26.0 } else { 0.0 } }).collect();
        // (More than there is room for goes on in a line of its own.)
        let most = s.ws.width() - 20.0;
        let mut lines: Vec<(std::ops::Range<usize>, f32)> = vec![];
        for (i, w) in widths.iter().enumerate() {
            match lines.last_mut() {
                Some((r, sum)) if *sum + GAP + w <= most => (r.end, *sum) = (i + 1, *sum + GAP + w),
                _ => lines.push((i..i + 1, w + 2.0 * PAD)),
            }
        }
        let want = lines.iter().map(|l| l.1).fold(0.0, f32::max);
        if up < 0.05 {
            widgets::tween_set(&ctx, id.with("w"), want);
        }
        let w = widgets::tween(&ctx, id.with("w"), want, 0.26, widgets::ease);
        let half = w / 2.0;
        let x = s.free.center().x.clamp(s.ws.left() + 10.0 + half, (s.ws.right() - 10.0 - half).max(s.ws.left() + 10.0 + half));
        let r = Rect::from_center_size(pos2(x, s.foot - 12.0 - TALL / 2.0), vec2(w, TALL));
        let more = (lines.len().max(1) - 1) as f32 * TALL;
        let r = r.with_min_y(r.top() - more);
        let mut typing = typing;
        ui.scope(|ui| {
            ui.multiply_opacity(up);
            ui.with_visual_transform(egui::emath::TSTransform::from_translation(vec2(0.0, 12.0 * (1.0 - up))), |ui| {
                if !live {
                    ui.disable();
                    ui.set_opacity(up);
                }
                let _ = ui.interact(r, id.with("cover"), Sense::click_and_drag());
                if more > 0.0 {
                    widgets::card_blur(ui.painter(), r, TALL / 2.0, s.t.raised, None, &s.t.shadow_sm(), 12.0);
                } else {
                    widgets::tools_ground(ui.painter(), s.t, r);
                }
                let mut ui = super::super::menu::within(ui, r, "bits", 1.0);
                let ui = &mut ui;
                let mut x = r.left() + PAD;
                let mut line = 0;
                for (i, (b, w)) in bits.iter().zip(&widths).enumerate() {
                    if lines.get(line).is_some_and(|l| i >= l.0.end) {
                        line += 1;
                    }
                    let first = lines.get(line).is_some_and(|l| i == l.0.start);
                    let row = Rect::from_min_size(r.min + vec2(0.0, line as f32 * TALL), vec2(r.width(), TALL));
                    if first {
                        x = if lines.len() > 1 { row.center().x - lines[line].1 / 2.0 + PAD } else { r.left() + PAD };
                    } else {
                        let at = x + GAP / 2.0;
                        ui.painter().line_segment([pos2(at, row.center().y - 9.0), pos2(at, row.center().y + 9.0)], Stroke::new(1.0, s.t.line2));
                        x += GAP;
                    }
                    let br = Rect::from_min_size(pos2(x, row.top() + PAD), vec2(*w, TALL - 2.0 * PAD));
                    x += w;
                    let dragged = scrub.as_ref().is_some_and(|d| d.bit == i);
                    if let Some((_, t)) = typing.as_mut().filter(|t| t.0 == i && dragged) {
                        let of = if t.raw.is_some() { 0 } else { s.unit };
                        let by = far(ui, s, t);
                        did.typed = scrub.as_mut().map(|d| d.go(ui, t, by, of));
                    } else if let Some((_, t)) = typing.as_mut().filter(|t| t.0 == i) {
                        let br = match b {
                            Bit::Num(l, _) => {
                                let g = put(ui.painter(), pos2(br.left() + 8.0, br.center().y), Align2::LEFT_CENTER, galley(ui, *l, sans(13.0, 480), s.t.text2));
                                br.with_min_x(g.right() + 3.0)
                            }
                            _ => br,
                        };
                        did.typed = Some(field(ui, s, br.shrink2(vec2(4.0, 2.0)), t, ""));
                        continue;
                    }
                    match b {
                        Bit::Say(text) => {
                            // (One is gone before the next is there.)
                            let (said, k) = widgets::swapped(&ctx, id.with(("say", i, bits.len())), text);
                            put(ui.painter(), pos2(br.left() + 12.0, br.center().y), Align2::LEFT_CENTER, galley(ui, said, sans(13.0, 480), alpha(s.t.text2, k)));
                        }
                        Bit::Num(l, w) => {
                            let resp = ui.interact(br, id.with(("bit", salt, i)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{l} {w}")));
                            let h = if dragged { 1.0 } else { widgets::hover_css(ui, &resp) };
                            ui.painter().rect_filled(br, cr(br.height() / 2.0), alpha(s.t.bg2, h));
                            let g = put(ui.painter(), pos2(br.left() + 10.0, br.center().y), Align2::LEFT_CENTER, galley(ui, *l, sans(13.0, 480), s.t.text2));
                            put(ui.painter(), pos2(g.right() + 6.0, br.center().y), Align2::LEFT_CENTER, galley(ui, w, font(), s.t.text));
                            widgets::ring(ui.painter(), &resp, br, br.height() / 2.0, s.t.accent);
                            if resp.clicked() || resp.drag_started() {
                                did.clicked = Some(i);
                                scrub = taken(ui, &resp, i);
                            }
                        }
                        Bit::Go(word) => {
                            let resp = ui.interact(br, id.with(("bit", salt, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *word));
                            let h = widgets::hover_css(ui, &resp);
                            ui.painter().rect_filled(br, cr(br.height() / 2.0), widgets::lerp_color(s.t.accent, s.t.accent_hover, h));
                            put(ui.painter(), br.center(), Align2::CENTER_CENTER, galley(ui, *word, font(), s.t.on_accent));
                            widgets::ring(ui.painter(), &resp, br, br.height() / 2.0, s.t.accent);
                            if resp.clicked() {
                                did.clicked = Some(i);
                            }
                        }
                    }
                }
            });
        });
        // (Let go of, whatever became of it.)
        let gone = matches!(did.typed, Some(Typed::Let | Typed::Drop)) || !ui.input(|i| i.pointer.any_down());
        self.scrub = scrub.filter(|_| !gone);
        did
    }
}

/// The number at `bit` is dragged from here on, if it is that and no click.
fn taken(ui: &Ui, resp: &egui::Response, bit: usize) -> Option<Scrub> {
    let from = ui.input(|i| i.pointer.press_origin()).filter(|_| resp.drag_started())?;
    Some(Scrub { bit, x: from.x, from: None })
}
