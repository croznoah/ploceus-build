//! What a design was found to hold, in its chat: a card of its load cases after a turn that built
//! it, each opening the Checks tab there; what to ask next when one fails; and what a message is
//! about, on the composer and over the message.
use super::*;
use crate::simulation::Held;

const HEAD: f32 = 44.0;
const ROW: f32 = 37.0;
/// One offer over the composer.
const OFFER: f32 = 38.0;

/// A turn that built its design, whose load cases are to be read once the last build is in.
pub(super) struct Due {
    design: u32,
    thread: u64,
    turn: u64,
    at: f64,
}

pub(super) fn save(cases: &[Held]) -> serde_json::Value {
    cases.iter().map(|c| serde_json::json!([c.part, c.case, c.name, c.amount, c.safety, c.good, c.place])).collect()
}

pub(super) fn load(v: &serde_json::Value) -> Vec<Held> {
    let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    let read = |c: &serde_json::Value| Held { part: text(&c[0]), case: text(&c[1]), name: text(&c[2]), amount: text(&c[3]), safety: c[4].as_f64(), good: c[5].as_bool().unwrap_or(false), place: c[6].as_str().map(String::from) };
    v.as_array().into_iter().flatten().map(read).collect()
}

impl ChatState {
    /// `turn` of a chat built its design: say what it holds.
    pub(super) fn strength_due(&mut self, (design, thread): (u32, u64), turn: u64, now: f64) {
        self.due.push(Due { design, thread, turn, at: now });
    }

    /// Read what is due. `held`: the load cases of a design, none while it builds.
    pub fn strengths(&mut self, now: f64, held: impl Fn(u32) -> Option<Vec<Held>>) {
        // (A file just written is seen, and starts building, within half a second.)
        for d in std::mem::take(&mut self.due) {
            let cases = if now - d.at < 0.9 { None } else { held(d.design) };
            match cases {
                Some(cases) => self.add_strength(d, cases),
                None if now - d.at < 120.0 => self.due.push(d),
                None => {}
            }
        }
    }

    fn add_strength(&mut self, d: Due, cases: Vec<Held>) {
        if !cases.iter().any(|c| c.safety.is_some()) {
            return;
        }
        let id = self.id();
        let Some(th) = self.thread_mut((d.design, d.thread)) else { return };
        // The same answers as last time are not news.
        let last = th.items.iter().rev().find_map(|i| if let Item::Strength { cases, .. } = i { Some(cases) } else { None });
        if last == Some(&cases) {
            return;
        }
        if let Some(i) = th.items.iter().position(|i| item_id(i) == d.turn) {
            th.items.insert(i, Item::Strength { id, cases });
            self.dirty.insert(d.design);
        }
    }

    pub fn waits_for_strength(&self) -> bool {
        !self.due.is_empty()
    }

    /// `PLOCEUS_ACT=chat:strength` (or `chat:again`, once it was made to hold): a chat about what
    /// the open design holds, with its own load cases, for screenshots.
    pub fn strength_scene(&mut self, design: u32, state: &str, cases: Vec<Held>, now: f64) {
        let mut ids = (0..9).map(|_| self.id()).collect::<Vec<_>>().into_iter();
        let mut id = move || ids.next().unwrap_or_default();
        let user = |id: u64, text: &str| Item::User { id, text: text.into(), attachments: vec![].into(), steer: None };
        let said = |id: u64, text: String| Item::Assistant { id, text };
        let turn = |id: u64| Item::Turn { id, seconds: 14, time: "10:24".into(), model: "Sonnet", cost: None, others: String::new(), stopped: false };
        let bad = cases.iter().find(|c| !c.good).cloned();
        let thread = id();
        let mut items = vec![];
        if state == "again" {
            items.push(user(id(), "Reinforce this so it holds."));
            items.push(said(id(), "The arm is thicker where it meets the plate now, with a wider round. Every load case has the margin you asked for.".into()));
            items.push(Item::Strength { id: id(), cases });
        } else {
            items.push(user(id(), "Can you check how much weight this hook can hold?"));
            items.push(said(id(), match &bad {
                Some(c) => format!("{} of {} load cases hold. The **{} pull** puts too much stress where the arm meets the plate.", cases.iter().filter(|c| c.good).count(), cases.len(), c.amount),
                None => "It holds every load case with the margin you asked for.".into(),
            }));
            items.push(Item::Strength { id: id(), cases });
            if bad.is_some() {
                items.push(said(id(), "I’d widen the round at the base to spread the load.".into()));
            }
        }
        items.push(turn(id()));
        let d = self.design(design);
        d.threads.push(Thread { id: thread, title: "How much it holds".into(), items, session: None, used: None, ..Default::default() });
        d.current = Some(thread);
        self.list = false;
        self.seen.clear();
        let _ = now;
    }
}

/// "Checked 4 load cases", and the card: each with its safety factor, opening it in Checks. When
/// all of them hold and an earlier card is above it, one button does.
pub(super) fn row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, cases: &[Held], short: bool, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let born = appear(&mut st.seen, format!("s-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.4, 6.0, ("strength", id));
    let ui = &mut rui;
    let p = ui.painter().clone();
    let cy = pos.y + LINE / 2.0;
    paint(&p, icons::LIST_CHECKS, pos2(pos.x + 8.0, cy), 15.0, t.text2);
    let n = cases.iter().filter(|c| c.safety.is_some()).count();
    put(&p, pos2(pos.x + 25.0, cy), Align2::LEFT_CENTER, galley(ui, format!("Checked {n} load case{}", if n == 1 { "" } else { "s" }), sans(13.5, 500), t.text2));
    let y = pos.y + LINE + 8.0;
    if short {
        let g = galley(ui, "View strength", sans(13.5, 560), t.text);
        let r = Rect::from_min_size(pos2(pos.x, y), vec2(g.size().x + 47.0, 36.0));
        let resp = widgets::click_area(ui, r, ("strength-all", id));
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
        p.rect(r, cr(18.0), alpha(t.bg2, h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
        paint(&p, icons::ARROW_UP_RIGHT, pos2(r.left() + 20.0 + h, r.center().y - h), 15.0, t.text);
        put(&p, pos2(r.left() + 33.0, r.center().y), Align2::LEFT_CENTER, g);
        if resp.clicked() {
            st.open_case = Some(None);
        }
        return LINE + 8.0 + 36.0;
    }
    let card = Rect::from_min_size(pos2(pos.x, y), vec2(w, HEAD + ROW * cases.len() as f32 + 8.0));
    p.rect(card, cr(18.0), alpha(t.bg2, 0.35), Stroke::new(1.0, t.line), StrokeKind::Inside);
    let hy = card.top() + HEAD / 2.0 + 2.0;
    put(&p, pos2(card.left() + 17.0, hy), Align2::LEFT_CENTER, galley(ui, "Strength", sans(14.0, 600), t.text));
    put(&p, pos2(card.right() - 17.0, hy), Align2::RIGHT_CENTER, galley(ui, "Safety factor", sans(12.5, 500), t.text2));
    for (i, c) in cases.iter().enumerate() {
        // Each comes in after the one above it.
        let q = played(ui.ctx(), born + 0.1 + 0.05 * i as f64, 0.4, EASE).clamp(0.0, 1.0);
        let r = Rect::from_min_size(pos2(card.left() + 6.0, card.top() + HEAD + ROW * i as f32), vec2(w - 12.0, ROW));
        let resp = widgets::click_area(ui, r, ("strength-case", id, i));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &c.name));
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
        let mut rp = p.clone();
        rp.multiply_opacity(q);
        rp.rect_filled(r.shrink2(vec2(0.0, 1.0)), cr(12.0), alpha(t.bg3, 0.7 * h));
        let y = r.center().y + 4.0 * (1.0 - q);
        let (icon, col) = match c {
            Held { safety: None, .. } => (icons::MINUS, t.muted),
            Held { good: true, .. } => (icons::CIRCLE_CHECK, t.ok),
            _ => (icons::CIRCLE_X, t.bad),
        };
        paint(&rp, icon, pos2(r.left() + 19.0, y), 15.0, col);
        paint(&rp, icons::ARROW_UP_RIGHT, pos2(r.right() - 18.0 + h, y - h), 14.0, lerp_color(t.muted, t.text, h));
        let v = c.safety.map_or("–".into(), |s| format!("{}×", crate::simulation::factor(s)));
        let v = put(&rp, pos2(r.right() - 33.0, y), Align2::RIGHT_CENTER, galley(ui, v, sans(13.5, 600), t.text));
        put(&rp, pos2(r.left() + 36.0, y), Align2::LEFT_CENTER, galley_elide(ui, &c.name, sans(13.5, 520), t.text, v.left() - r.left() - 46.0));
        if resp.clicked() {
            st.open_case = Some(Some(c.case.clone()));
        }
    }
    LINE + 8.0 + card.height()
}

/// The load case the last card shows failing, while nothing was said since.
fn failing(items: &[Item]) -> Option<&Held> {
    let after = items.iter().rposition(|i| matches!(i, Item::Strength { .. } | Item::User { .. }))?;
    let Item::Strength { cases, .. } = &items[after] else { return None };
    let worst = cases.iter().filter(|c| !c.good && c.safety.is_some());
    worst.min_by(|a, b| a.safety.unwrap_or(0.0).total_cmp(&b.safety.unwrap_or(0.0)))
}

/// What to ask next, over the composer, when a load case fails: how much of the chat's foot they
/// take. A click writes it in the composer.
pub(super) fn offers(st: &mut ChatState, ui: &mut Ui, body: Rect, items: &[Item], running: bool) -> f32 {
    let t = theme(ui.ctx());
    let now = failing(items).filter(|_| !running && st.text.is_empty() && body.height() > 260.0).cloned();
    let key = gid("strength-offers");
    if let Some(c) = &now {
        ui.data_mut(|d| d.insert_temp(key, c.clone()));
    }
    let k = tb(ui, key.with("k"), now.is_some(), 0.32, EASE).clamp(0.0, 1.0);
    let Some(c) = ui.data(|d| d.get_temp::<Held>(key)).filter(|_| k > 0.0) else { return 0.0 };
    let place = c.place.as_deref().map(|p| p.to_lowercase());
    let asks = [
        (match &place { Some(p) => format!("Reinforce the {p}"), None => "Reinforce the part".into() }, format!("Reinforce {} so it holds {} with the safety factor the design asks for, without changing what it fits.", place.as_ref().map_or("this".into(), |p| format!("the {p}")), format!("the {} ({})", c.name.to_lowercase(), c.amount))),
        ("Explain the failure".into(), format!("Explain why {} fails: where the stress comes from, and what would lower it.", c.name)),
    ];
    let tall = 8.0 + OFFER * asks.len() as f32;
    let top = body.bottom() - tall * k;
    let mut p = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
    p.multiply_opacity(k);
    for (i, (label, prompt)) in asks.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(body.left() + 10.0, top + OFFER * i as f32), vec2(body.width() - 20.0, OFFER));
        let resp = widgets::click_area(ui, r, ("strength-offer", i));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
        p.rect_filled(r.shrink2(vec2(0.0, 1.0)), cr(12.0), alpha(t.bg2, h));
        put(&p, pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, galley_elide(ui, &label, sans(14.0, 500), lerp_color(t.text2, t.text, 0.6 + 0.4 * h), r.width() - 56.0));
        paint(&p, icons::ARROW_UP_RIGHT, pos2(r.right() - 22.0 + h, r.center().y - h), 15.0, lerp_color(t.muted, t.text, h));
        if resp.clicked() && now.is_some() {
            st.suggest(&prompt);
            ui.ctx().memory_mut(|m| m.request_focus(gid("composer-text")));
        }
    }
    tall * k
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(case: &str, safety: f64, good: bool) -> Held {
        Held { part: "hook".into(), case: case.into(), name: case.into(), amount: "220 N".into(), safety: Some(safety), good, place: Some("Arm".into()) }
    }

    fn turn(id: u64) -> Item {
        Item::Turn { id, seconds: 1, time: String::new(), model: "", cost: None, others: String::new(), stopped: false }
    }

    #[test]
    fn a_turn_that_built_says_once_what_the_design_holds() {
        let mut st = ChatState::default();
        st.design(1).threads.push(Thread { id: 5, title: String::new(), items: vec![Item::Assistant { id: 2, text: "Done.".into() }, turn(3)], session: None, used: None, ..Default::default() });
        st.strength_due((1, 5), 3, 0.0);
        let cases = vec![held("light", 3.0, true), held("heavy", 0.8, false)];
        st.strengths(0.2, |_| Some(cases.clone()));
        assert!(st.waits_for_strength(), "its last build may not have started");
        st.strengths(1.0, |_| None);
        assert!(st.waits_for_strength(), "it still builds");
        st.strengths(2.0, |_| Some(cases.clone()));
        let items = st.thread_mut((1, 5)).unwrap().items.clone();
        assert!(matches!(items.as_slice(), [Item::Assistant { .. }, Item::Strength { .. }, Item::Turn { .. }]));
        assert_eq!(failing(&items).map(|c| c.case.as_str()), Some("heavy"));
        // The next turn finds the same: nothing to add.
        st.thread_mut((1, 5)).unwrap().items.push(turn(4));
        st.strength_due((1, 5), 4, 2.0);
        st.strengths(4.0, |_| Some(cases.clone()));
        assert_eq!(st.thread_mut((1, 5)).unwrap().items.len(), 4);
        assert!(!st.waits_for_strength());
        // And it is kept with the chat.
        assert_eq!(load(&save(&cases)), cases);
    }
}
