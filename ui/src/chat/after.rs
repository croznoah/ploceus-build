//! What can be done with a turn that is over, under its reply: copy it, see what it changed, take
//! that back. And after an error: try again.

use super::*;

/// What the last turn of a chat did to the design: the versions before and after it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Changed {
    /// Its `Item::Turn`.
    pub turn: u64,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub undone: bool,
}

/// Something to do with the design's versions, for the app (`history.rs`).
#[derive(Clone, Debug, PartialEq)]
pub enum Versions {
    /// Show what changed since this one.
    Compare(String),
    /// Bring back `to`, if the design is still as `is`.
    Back { design: u32, thread: u64, is: String, to: String },
}

const FOOT: f32 = 30.0;
/// What the agent is told to go on with what it was at.
pub(super) const GO_ON: &str = "Go on.";

impl ChatState {
    /// The app kept what a turn did: the design was at version `from`, and is at `to`.
    pub fn changed(&mut self, design: u32, thread: u64, turn: u64, from: String, to: String) {
        if let Some(th) = self.thread_mut((design, thread)) {
            th.changed = Some(Changed { turn, from, to, undone: false });
            self.dirty.insert(design);
        }
    }

    /// The last turn's changes were taken back, or made again.
    pub fn undid(&mut self, design: u32, thread: u64) {
        if let Some(c) = self.thread_mut((design, thread)).and_then(|t| t.changed.as_mut()) {
            c.undone = !c.undone;
            self.dirty.insert(design);
        }
    }
}

/// What the agent should know before the next message: that its last changes are gone.
pub(super) fn told_of_undo(th: &Thread) -> Option<&'static str> {
    let last = th.items.iter().rev().find_map(|i| if let Item::Turn { id, .. } = i { Some(*id) } else { None });
    th.changed.as_ref().filter(|c| c.undone && Some(c.turn) == last).map(|_| "(I undid the changes of your last turn: the design's files are as they were before it.)\n\n")
}

/// Whether the last turn was stopped, and nothing was asked since.
pub(super) fn stopped(items: &[Item]) -> bool {
    items.last().is_some_and(|i| matches!(i, Item::Turn { stopped: true, .. }))
}

/// The error that ended the last turn, while nothing was said since.
pub(super) fn trouble(items: &[Item]) -> Option<u64> {
    items.iter().rev().take_while(|i| !matches!(i, Item::User { .. })).find_map(|i| if let Item::Notice { id, error: true, .. } = i { Some(*id) } else { None })
}

/// An error, on a card with what can be done about it (`last`: it is what the chat ended on).
pub(super) fn error_card(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, text: &str, last: bool, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let p = ui.painter().clone();
    let (x, tw) = (pos.x + 38.0, w - 38.0 - 14.0);
    let th = md_measure(ui, tw, text, PROSE, PROSE_LH);
    let h = 12.0 + th + if last { 10.0 + 30.0 } else { 0.0 } + 12.0;
    p.rect(Rect::from_min_size(pos, vec2(w, h)), cr(around::ROUND), t.bg, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    paint(&p, icons::CIRCLE_ALERT, pos2(pos.x + 21.0, pos.y + 12.0 + (PROSE * PROSE_LH).round() / 2.0), 16.0, t.bad);
    md(ui, &p, pos2(x, pos.y + 12.0), tw, text, PROSE, PROSE_LH, t.text);
    if last {
        let low = text.to_lowercase();
        let signs_in = ["signed in", "sign in", "accept the key"].iter().any(|s| low.contains(s));
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt(("error-acts", id)));
        let at = pos2(x, pos.y + h - 12.0 - 15.0);
        let first = Pill::new(if signs_in { "Connect" } else { "Try again" }).height(30.0).show_at(&mut bui, at, Align2::LEFT_CENTER);
        if first.clicked() {
            if signs_in { st.open_settings = true } else { st.go_on = true }
        }
        if !signs_in && needs_user(text) && Pill::new("Switch model").height(30.0).show_at(&mut bui, pos2(first.rect.right() + 8.0, at.y), Align2::LEFT_CENTER).clicked() {
            st.picker = Some(Picker::new(ctx.now));
        }
    }
    h
}

/// The line under the last reply.
pub(super) fn foot(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], turn: &Item, pos: Pos2, w: f32) -> f32 {
    let Item::Turn { id, .. } = turn else { return 0.0 };
    let t = &ctx.t;
    let key = gid(("foot-copied", *id));
    let born = appear(&mut st.seen, format!("foot-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born + 0.15, 0.35, 4.0, ("foot", id));
    let ui = &mut rui;
    let cy = pos.y + FOOT / 2.0;
    let mut x = pos.x - 7.0;
    // A quiet button: its icon and word light up under the pointer.
    let button = |ui: &mut Ui, x: &mut f32, icon: &'static str, word: &str, tip: &str| {
        let font = sans(13.0, 500);
        let ww = if word.is_empty() { 0.0 } else { 6.0 + widgets::text_width(ui, word, font.clone()) };
        let r = Rect::from_min_size(pos2(*x, cy - 14.0), vec2(7.0 + 15.0 + ww + 8.0, 28.0));
        let resp = widgets::click_area(ui, r, ("foot-act", id, tip));
        let named = if word.is_empty() { tip } else { word };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, named));
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
        let p = ui.painter();
        p.rect_filled(r, cr(9.0), alpha(t.bg2, h));
        let c = lerp_color(t.text2, t.text, h);
        paint(p, icon, pos2(r.left() + 14.5, cy), 15.0, c);
        if !word.is_empty() {
            put(p, pos2(r.left() + 28.0, cy), Align2::LEFT_CENTER, galley(ui, word, font, c));
        }
        widgets::ring(p, &resp, r, 9.0, t.accent);
        *x = r.right() + 2.0;
        resp.on_hover_text(tip).clicked()
    };
    if ctx.trouble.is_none()
        && let Some(reply) = items.iter().rev().take_while(|i| !matches!(i, Item::User { .. })).find_map(|i| if let Item::Assistant { text, .. } = i { Some(text).filter(|t| !t.trim().is_empty()) } else { None }) {
        let done = ui.data(|d| d.get_temp::<f64>(key)).is_some_and(|at| ctx.now - at < 1.5);
        if done {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        if button(ui, &mut x, if done { icons::CHECK } else { icons::COPY }, "", "Copy the reply") {
            ui.ctx().copy_text(reply.clone());
            ui.data_mut(|d| d.insert_temp(key, ctx.now));
        }
    }
    let Some((design, _)) = st.mount else { return FOOT };
    let Some((thread, c)) = st.designs.get(&design).and_then(|d| d.threads.iter().find(|t| Some(t.id) == d.current)).and_then(|t| Some((t.id, t.changed.clone()?))).filter(|c| c.1.turn == *id) else { return FOOT };
    let back = |is: &str, to: &str| Some(Versions::Back { design, thread, is: is.into(), to: to.into() });
    if c.undone {
        if button(ui, &mut x, icons::REDO2, "Redo", "Bring this turn's changes back") {
            st.versions = back(&c.from, &c.to);
        }
        put(ui.painter(), pos2(x + 6.0, cy), Align2::LEFT_CENTER, galley(ui, "Changes undone", sans(13.0, 450), t.muted));
        return FOOT;
    }
    if button(ui, &mut x, icons::GIT_COMPARE, "See changes", "Compare the design with how it was before") {
        st.versions = Some(Versions::Compare(c.from.clone()));
    }
    if button(ui, &mut x, icons::UNDO2, "Undo", "Put the design back as it was before this turn") {
        st.versions = back(&c.to, &c.from);
    }
    FOOT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: u64, steer: Option<&'static str>) -> Item {
        Item::User { id, text: format!("m{id}"), attachments: vec![].into(), steer }
    }
    fn turn(id: u64) -> Item {
        Item::Turn { id, seconds: 1, time: String::new(), model: "", cost: None, others: String::new(), stopped: false }
    }

    #[test]
    fn an_undone_turn_is_kept_and_told_to_the_agent_once() {
        let mut st = ChatState::default();
        st.design(1).threads.push(Thread { id: 5, items: vec![user(1, None), turn(2)], used: Some(1), ..Default::default() });
        st.changed(1, 5, 2, "a".into(), "b".into());
        assert!(told_of_undo(st.thread_mut((1, 5)).unwrap()).is_none());
        st.undid(1, 5);
        let th = load_json(&save_json(&st.designs[&1].threads)).remove(0);
        assert_eq!(th.changed, Some(Changed { turn: 2, from: "a".into(), to: "b".into(), undone: true }));
        assert!(told_of_undo(&th).is_some());
        // Once another turn was had, it knows.
        let mut later = th.clone();
        later.items.extend([user(3, None), turn(4)]);
        assert!(told_of_undo(&later).is_none());
        // Made again, there is nothing to tell.
        st.undid(1, 5);
        assert!(told_of_undo(st.thread_mut((1, 5)).unwrap()).is_none());
    }

    #[test]
    fn an_error_can_be_acted_on_until_something_is_said() {
        let oops = Item::Notice { id: 3, text: "It broke.".into(), error: true };
        assert_eq!(trouble(&[user(1, None), oops.clone(), turn(4)]), Some(3));
        assert_eq!(trouble(&[user(1, None), oops, turn(4), user(5, None)]), None);
        assert_eq!(trouble(&[user(1, None), turn(4)]), None);
    }

    #[test]
    fn a_stopped_turn_can_go_on_until_something_is_asked() {
        let cut = Item::Turn { id: 2, seconds: 1, time: String::new(), model: "", cost: None, others: String::new(), stopped: true };
        assert!(stopped(&[user(1, None), cut.clone()]));
        assert!(!stopped(&[user(1, None), cut.clone(), user(3, None)]) && !stopped(&[user(1, None), cut, user(3, None), turn(4)]) && !stopped(&[]));
    }
}
