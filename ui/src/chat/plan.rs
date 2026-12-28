//! The agent's plan (its tool `plan`, `agent_tools.rs`): the step it is at and a bar with a piece
//! for each, on top of the composer for as long as it works. A click opens the list. The agent
//! sends the whole list anew whenever a step is done or the plan changes.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum State {
    Todo,
    Doing,
    Done,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Step {
    pub text: String,
    pub state: State,
}

const HEAD: f32 = 44.0;
const ROW: f32 = 27.0;
const BAR: f32 = 5.0;
const MOST: usize = 12;
const SIDE: f32 = 16.0;

/// The steps of a call of the tool. (Where none is said to be under way, the first that is left is.)
pub(super) fn read(input: &serde_json::Value) -> Vec<Step> {
    let mut steps: Vec<Step> = input["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let text = s["text"].as_str().or(s.as_str())?.split_whitespace().collect::<Vec<_>>().join(" ");
            let state = match s["state"].as_str() {
                Some("done") => State::Done,
                Some("doing") => State::Doing,
                _ => State::Todo,
            };
            (!text.is_empty()).then_some(Step { text, state })
        })
        .take(MOST)
        .collect();
    if !steps.iter().any(|s| s.state == State::Doing)
        && let Some(next) = steps.iter_mut().find(|s| s.state == State::Todo)
    {
        next.state = State::Doing;
    }
    steps
}

/// The step it is at (the last, once all are done), and how many are done.
fn at(steps: &[Step]) -> (Option<&Step>, usize) {
    let now = steps.iter().find(|s| s.state == State::Doing).or(steps.last());
    (now, steps.iter().filter(|s| s.state == State::Done).count())
}

/// The plan of the chat that is open, how far it is shown, and how far its list is open. (It goes
/// with what it last was.)
fn shown(st: &ChatState, ui: &Ui, design: u32) -> (Vec<Step>, f32, f32) {
    let th = st.designs.get(&design).and_then(|d| d.threads.iter().find(|t| Some(t.id) == d.current));
    let steps = th.map(|t| t.plan.clone()).unwrap_or_default();
    let id = gid(("plan", design, th.map(|t| t.id)));
    let k = tb(ui, id, !steps.is_empty(), 0.3, EASE).clamp(0.0, 1.0);
    let steps = if steps.is_empty() {
        ui.data(|d| d.get_temp(id)).unwrap_or_default()
    } else {
        ui.data_mut(|d| d.insert_temp(id, steps.clone()));
        steps
    };
    let open = tb(ui, id.with("open"), st.open.contains("plan"), 0.26, CUBIC_OUT).clamp(0.0, 1.0);
    if steps.is_empty() { (steps, 0.0, open) } else { (steps, k, open) }
}

fn tall(n: usize, open: f32) -> f32 {
    HEAD + (ROW * n as f32 + 6.0) * open
}

/// The room it takes on the composer.
pub(super) fn height(st: &ChatState, ui: &Ui, design: u32) -> f32 {
    let (steps, k, open) = shown(st, ui, design);
    tall(steps.len(), open) * k
}

/// Draw it in `r`.
pub(super) fn show(st: &mut ChatState, ui: &mut Ui, design: u32, r: Rect) {
    let (steps, k, open) = shown(st, ui, design);
    if k <= 0.0 {
        return;
    }
    let t = theme(ui.ctx());
    let mut p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    p.multiply_opacity(k);
    let (now, done) = at(&steps);
    let head = Rect::from_min_size(r.min, vec2(r.width(), HEAD.min(r.height())));
    let resp = widgets::click_area(ui, head, "plan");
    let said = now.map(|s| s.text.clone()).unwrap_or_default();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Plan: {said}, {done} of {} done", steps.len())));
    if resp.clicked() {
        toggle(&mut st.open, "plan");
    }
    let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
    let (left, right) = (r.left() + SIDE, r.right() - SIDE);
    let cy = r.top() + 18.0;
    let col = lerp_color(t.text2, t.text, h);
    chevron(&p, right - 13.0, cy, open, col);
    let count = put(&p, pos2(right - 18.0, cy), Align2::RIGHT_CENTER, galley(ui, format!("{done}/{}", steps.len()), sans(12.5, 500), col));
    let room = count.left() - 12.0 - left;
    // The step it is at; the list under it says that itself.
    for (words, q) in [(said.as_str(), 1.0 - open), ("Plan", open)] {
        if q > 0.0 {
            let mut wp = p.clone();
            wp.multiply_opacity(q);
            put(&wp, pos2(left, cy), Align2::LEFT_CENTER, galley_elide(ui, words, sans(13.5, 560), t.text, room));
        }
    }
    // A piece for each step: done ones are full, and the one it is at is between.
    let (y, gap) = (r.top() + 31.5, 3.0);
    let each = (right - left - gap * (steps.len() - 1) as f32) / steps.len() as f32;
    for (i, s) in steps.iter().enumerate() {
        let b = Rect::from_min_size(pos2(left + (each + gap) * i as f32, y), vec2(each, BAR));
        let at = tb(ui, gid(("plan-at", design, i)), s.state == State::Doing, 0.35, EASE).clamp(0.0, 1.0);
        p.rect_filled(b, BAR / 2.0, lerp_color(t.bg3, mix(t.text, 0.35, t.bg3), at));
        let full = tb(ui, gid(("plan-bar", design, i)), s.state == State::Done, 0.35, EASE).clamp(0.0, 1.0);
        if full > 0.0 {
            p.rect_filled(Rect::from_min_size(b.min, vec2(each * full, BAR)), BAR / 2.0, t.text);
        }
    }
    if open > 0.0 {
        let mut lp = p.clone();
        lp.multiply_opacity(slide_opacity(open));
        for (i, s) in steps.iter().enumerate() {
            let c = pos2(left + 7.0, r.top() + HEAD + ROW * (i as f32 + 0.5) - 4.0 * (1.0 - open));
            match s.state {
                State::Done => paint(&lp, icons::CHECK, c, 14.0, t.text),
                State::Doing => _ = lp.circle_filled(c, 3.5, t.text),
                State::Todo => _ = lp.circle_stroke(c, 3.5, Stroke::new(1.5, t.line2)),
            }
            let (weight, color) = match s.state {
                State::Done => (450, t.muted),
                State::Doing => (560, t.text),
                State::Todo => (450, t.text2),
            };
            put(&lp, pos2(left + TEXT_AT, c.y), Align2::LEFT_CENTER, galley_elide(ui, &s.text, sans(13.5, weight), color, right - left - TEXT_AT));
        }
    }
    widgets::hline(&p, r.left(), r.right(), r.bottom() - 0.5, t.line);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_plan_is_read_changed_and_put_away() {
        let mut st = ChatState { providers: Providers::new(true), ..Default::default() };
        let key = (1, 7);
        st.design(1).threads.push(Thread { id: 7, used: Some(1), ..Default::default() });
        st.live.insert(key, Default::default());
        let plan = |steps: serde_json::Value| json!({"type": "tool_use", "id": "p", "name": "mcp__app__plan", "input": {"steps": steps}});
        let marks = |st: &mut ChatState| st.thread_mut(key).unwrap().plan.iter().map(|s| format!("{} {:?}", s.text, s.state)).collect::<Vec<_>>();
        // Half written it is not shown; it makes no line of its own.
        let mut part = plan(json!([{"text": "Wid"}]));
        part["partial"] = json!(true);
        st.apply(key, part, 0.0);
        assert!(marks(&mut st).is_empty());
        st.apply(key, plan(json!([{"text": "Widen the arm", "state": "todo"}, "Round  it"])), 0.0);
        st.apply(key, json!({"type": "tool_result", "id": "p", "text": "ok"}), 0.0);
        assert_eq!(marks(&mut st), ["Widen the arm Doing", "Round it Todo"]);
        assert!(st.thread_mut(key).unwrap().items.is_empty() && st.run.is_some());
        st.thread_mut(key).unwrap().items.push(Item::User { id: 99, text: "Widen it".into(), attachments: vec![].into(), steer: None });
        st.apply(key, plan(json!([{"text": "Widen the arm", "state": "done"}, {"text": "Round it", "state": "doing"}, {"text": "Test it", "state": "todo"}])), 1.0);
        assert_eq!(marks(&mut st), ["Widen the arm Done", "Round it Doing", "Test it Todo"]);
        assert_eq!(at(&st.thread_mut(key).unwrap().plan).1, 1);
        // Kept with the chat, and where the turn was stopped; put away when one ends well.
        assert_eq!(load_json(&save_json(&st.designs[&1].threads))[0].plan.len(), 3);
        st.stop(2.0);
        assert_eq!(marks(&mut st).len(), 3);
        st.live.get_mut(&key).unwrap().stopping = false;
        st.apply(key, plan(json!([{"text": "Test it", "state": "done"}])), 3.0);
        st.end_run(key, 4.0, None);
        assert!(marks(&mut st).is_empty());
    }
}
