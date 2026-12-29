//! Replies to pick from, as pills over the composer: they come in one after another, the one that
//! is picked lifts into the chat as the rest go, and they make way for what is typed.

use egui::{Align2, Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::theme::{alpha, sans};
use crate::widgets::{self, cr, ease, galley, galley_elide, lerp_color, put, theme};

const TALL: f32 = 32.0;
const PAD: f32 = 13.0;
const GAP: f32 = 7.0;
/// Under the last row, to the composer.
const FOOT: f32 = 10.0;
/// How long one takes to come, how far apart they do, and how long they take to go.
const IN: f32 = 0.34;
const APART: f32 = 0.05;
const OUT: f32 = 0.16;
const PICKED: f32 = 0.3;

#[derive(Default)]
pub(crate) struct Replies {
    /// What they answer, by its number.
    of: usize,
    list: Vec<String>,
    since: f64,
    /// When they went, and which was picked.
    gone: Option<(f64, Option<usize>)>,
    tall: f32,
}

impl Replies {
    /// What is offered now, to what is asked `of`th (nothing: they go). `soon`: more come in a
    /// moment, so their place is kept. Returns the room they take over the composer, and whether
    /// that is still growing.
    pub fn offer(&mut self, ui: &Ui, id: Id, w: f32, of: usize, list: &[String], soon: bool) -> (f32, bool) {
        let now = ui.input(|i| i.time);
        if list.is_empty() {
            if !self.list.is_empty() && self.gone.is_none() {
                self.gone = Some((now, None));
            }
        } else if self.gone.is_some() || self.of != of || self.list != list {
            *self = Replies { of, list: list.to_vec(), since: now, gone: None, tall: 0.0 };
        }
        if !list.is_empty() {
            self.tall = self.lay(ui, w).last().map_or(0.0, |r| r.bottom() + FOOT);
        }
        let to = if !list.is_empty() || soon { self.tall } else { 0.0 };
        let tall = widgets::tween(ui.ctx(), id.with("tall"), to, 0.28, ease);
        (tall, to - tall > 0.5)
    }

    /// Where each is, from the top left of them all.
    fn lay(&self, ui: &Ui, w: f32) -> Vec<Rect> {
        let mut at = Pos2::ZERO;
        self.list.iter().map(|s| {
            let wide = (galley(ui, s.as_str(), sans(13.5, 500), Color32::WHITE).size().x.ceil() + PAD * 2.0).min(w);
            if at.x > 0.0 && at.x + wide > w {
                at = pos2(0.0, at.y + TALL + GAP);
            }
            let r = Rect::from_min_size(at, vec2(wide, TALL));
            at.x += wide + GAP;
            r
        }).collect()
    }

    /// Draws them over a composer whose top left corner is `at`. Returns the one that was clicked.
    pub fn show(&mut self, ui: &mut Ui, id: Id, at: Pos2, w: f32) -> Option<String> {
        let (t, ctx) = (theme(ui.ctx()), ui.ctx().clone());
        let since = |when: f64, delay: f32, dur: f32| widgets::play(&ctx, when, delay, dur, ease);
        let top = at - vec2(0.0, self.tall);
        let mut clicked = None;
        for (i, r) in self.lay(ui, w).into_iter().enumerate() {
            let r = r.translate(top.to_vec2());
            let come = since(self.since, i as f32 * APART, IN);
            let picked = self.gone.is_some_and(|g| g.1 == Some(i));
            let go = self.gone.map_or(0.0, |g| since(g.0, 0.0, if picked { PICKED } else { OUT }));
            let seen = come * (1.0 - go);
            if seen <= 0.0 {
                continue;
            }
            let id = id.with((self.of, i));
            let live = self.gone.is_none() && come > 0.3;
            let resp = ui.interact(r, id, if live { Sense::click() } else { Sense::hover() });
            let resp = if live { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, live, &self.list[i]));
            let over = widgets::anim(ui, id.with("over"), live && (resp.hovered() || resp.has_focus()), 0.18);
            let press = widgets::anim(ui, id.with("press"), live && resp.is_pointer_button_down_on(), 0.12);
            let set = if picked { since(self.gone.map_or(0.0, |g| g.0), 0.0, 0.1) } else { 0.0 };
            // (It rises into its place; the one picked goes on up, to the message it becomes.)
            let dy = 8.0 * (1.0 - come) - if picked { 16.0 * go } else { 0.0 };
            let scale = (0.94 + 0.06 * come) * if picked { 1.0 } else { 1.0 - 0.05 * go };
            let at = r.translate(Vec2::new(0.0, dy));
            widgets::scaled(ui, r.center(), scale * (1.0 - 0.04 * press), |ui| {
                let r = at;
                let p = ui.painter();
                let fill = lerp_color(lerp_color(t.surface, t.bg3, over), t.accent, set);
                let line = lerp_color(lerp_color(t.line2, t.muted, over * 0.5), t.accent, set);
                let ink = lerp_color(lerp_color(t.text2, t.text, over), t.on_accent, set);
                p.rect(r, cr(TALL / 2.0), alpha(fill, seen), Stroke::new(1.0, alpha(line, seen)), StrokeKind::Inside);
                put(p, r.center(), Align2::CENTER_CENTER, galley_elide(ui, &self.list[i], sans(13.5, 500), alpha(ink, seen), r.width() - PAD * 2.0 + 1.0));
            });
            widgets::scaled(ui, r.center(), scale, |ui| widgets::ring(ui.painter(), &resp, at, TALL / 2.0, alpha(t.accent, seen)));
            if resp.clicked() {
                clicked = Some(i);
            }
        }
        let i = clicked?;
        self.gone = Some((ctx.input(|i| i.time), Some(i)));
        ctx.request_repaint();
        Some(self.list[i].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    #[test]
    fn one_that_is_clicked_is_sent_once_and_the_rest_go() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let list = ["It turns".to_string(), "It slides".into(), "It doesn’t move".into()];
        let mut st = Replies::default();
        let mut frame = |time: f64, list: &[String], soon: bool, events: Vec<Event>| {
            let mut got = (0.0, None);
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))), time: Some(time), events, ..Default::default() };
            ctx.run_ui(input, |ui| {
                let id = Id::NULL.with("replies");
                let (tall, _) = st.offer(ui, id, 300.0, 1, list, soon);
                got = (tall, st.show(ui, id, pos2(50.0, 250.0), 300.0));
            }).textures_delta.clear();
            got
        };
        // Nothing asked: no room is taken. Then they come, and their place opens.
        assert_eq!(frame(0.0, &[], false, vec![]).0, 0.0);
        assert!(frame(0.01, &list, false, vec![]).0 < 5.0);
        let tall = frame(1.0, &list, false, vec![]).0;
        assert_eq!(tall, TALL + FOOT);
        let at = pos2(70.0, 250.0 - tall + TALL / 2.0);
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(1.1, &list, false, vec![Event::PointerMoved(at)]);
        frame(1.2, &list, false, vec![press(true)]);
        assert_eq!(frame(1.3, &list, false, vec![press(false)]).1.as_deref(), Some("It turns"));
        // On its way out it is not to be clicked again; its place is kept while more are to come.
        frame(1.35, &[], true, vec![press(true)]);
        assert_eq!(frame(1.4, &[], true, vec![press(false)]), (tall, None));
        frame(1.5, &[], false, vec![]);
        assert_eq!(frame(2.5, &[], false, vec![]).0, 0.0);
    }
}
