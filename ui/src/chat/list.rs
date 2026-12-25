//! The list of a design's chats: what was asked in each and what came of it, by day, with a
//! search, and a menu on each to rename or delete it.
use super::*;

const ROW: f32 = 54.0;
/// The menu of a chat in the list.
pub(super) const MENU: &str = "chat-row";

/// What came of a chat.
#[derive(Debug, PartialEq)]
pub(super) struct Outcome {
    text: String,
    /// It stopped on a problem.
    bad: bool,
}

/// A chat as the list shows it.
struct Entry {
    id: u64,
    title: String,
    came: Outcome,
    commits: u32,
    unread: bool,
    used: Option<i64>,
}

/// The first sentence of `text`, without Markdown's marks. One of a word or two ("Done.") takes the
/// next one with it.
fn first_sentence(text: &str) -> String {
    let mut fence = false;
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| {
            if l.starts_with("```") {
                fence = !fence;
                return false;
            }
            !fence && !l.starts_with(['#', '|']) && l.chars().any(char::is_alphanumeric)
        })
        // (Nothing but headings and code: the first line there is.)
        .or_else(|| text.lines().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or_default();
    let line = line.trim_start_matches(['#', '>', '-', '*', ' ']);
    // A link is its words.
    let mut plain = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let link = rest[open..].find("](").and_then(|mid| rest[open + mid..].find(')').map(|end| (open + mid, open + mid + end)));
        let Some((mid, end)) = link else { break };
        plain += &rest[..open];
        plain += &rest[open + 1..mid];
        rest = &rest[end + 1..];
    }
    plain += rest;
    let plain = plain.replace("**", "").replace('`', "");
    let words: Vec<&str> = plain.split_whitespace().collect();
    let mut out = String::new();
    for w in words {
        if !out.is_empty() {
            out.push(' ');
        }
        out += w;
        let ends = w.ends_with(['.', '!', '?']) && !matches!(w, "e.g." | "i.e." | "approx." | "vs.");
        if ends && out.chars().count() >= 14 {
            break;
        }
    }
    out.trim_end_matches(['.', ':']).to_string()
}

/// What came of the chat `items`, or, while Ploceus works there, what it is doing.
pub(super) fn outcome(items: &[Item], working: bool) -> Outcome {
    let good = |text: String| Outcome { text, bad: false };
    let mut said = items.iter().rev().filter(|i| !queued(i));
    if working {
        return good(
            said.find_map(|i| match i {
                Item::Tool { label, detail, .. } => Some(format!("{label} {}", detail.lines().next().unwrap_or_default()).trim().to_string()),
                Item::Assistant { text, .. } if !text.trim().is_empty() => Some(first_sentence(text)),
                Item::Thinking { .. } | Item::User { .. } => Some("Thinking".into()),
                _ => None,
            })
            .unwrap_or_else(|| "Thinking".into()),
        );
    }
    said.find_map(|i| match i {
        Item::Turn { stopped: true, .. } | Item::User { .. } => Some(good("Stopped before it finished".into())),
        Item::Assistant { text, .. } if !text.trim().is_empty() => Some(good(first_sentence(text))),
        Item::Notice { text, error: true, .. } => Some(Outcome { text: first_sentence(text), bad: true }),
        _ => None,
    })
    .unwrap_or_else(|| good(String::new()))
}

/// How many commits were made in a chat: by the agent as it worked, and by the app after it.
pub(super) fn commits(th: &Thread) -> u32 {
    th.kept + agents_commits(&th.items)
}

pub(super) fn agents_commits(items: &[Item]) -> u32 {
    items.iter().filter(|i| matches!(i, Item::Tool { name: "commit", error: false, output: Some(o), .. } if o.contains("Committed "))).count() as u32
}

/// The heading a chat last used `days` ago goes under.
fn heading(days: i64) -> &'static str {
    match days {
        ..=0 => "Today",
        1 => "Yesterday",
        2..=6 => "Past week",
        _ => "Earlier",
    }
}

/// Where `find` is in `text`, whatever its case: the first character of each and the one after it.
fn found(text: &str, find: &str) -> Vec<(usize, usize)> {
    let low = |s: &str| s.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect::<Vec<_>>();
    let (text, find) = (low(text), low(find.trim()));
    let (mut out, mut i) = (vec![], 0);
    while !find.is_empty() && i + find.len() <= text.len() {
        if text[i..].starts_with(&find) {
            out.push((i, i + find.len()));
            i += find.len();
        } else {
            i += 1;
        }
    }
    out
}

/// `text` on one line from `left`, with what was searched for marked behind it.
#[allow(clippy::too_many_arguments)]
fn line(ui: &Ui, p: &Painter, t: &Theme, left: Pos2, text: &str, font: FontId, color: Color32, width: f32, find: &str) {
    let g = galley_elide(ui, text, font, color, width.max(20.0));
    let min = Align2::LEFT_CENTER.anchor_size(left, g.size()).min;
    for (a, b) in found(text, find) {
        let x = |i: usize| min.x + g.pos_from_cursor(egui::text::CCursor::new(i)).min.x.min(g.size().x);
        if x(b) - x(a) > 1.0 {
            p.rect_filled(Rect::from_min_max(pos2(x(a) - 1.0, left.y - 9.0), pos2(x(b) + 1.0, left.y + 9.0)), cr(4.0), t.warn_bg);
        }
    }
    p.galley(min, g, Color32::PLACEHOLDER);
}

/// The list's header: back to the chat, and a search that opens over it.
pub(super) fn bar(st: &mut ChatState, ui: &mut Ui, bar: Rect, design: u32) {
    let t = theme(ui.ctx());
    let cy = bar.center().y;
    let id = gid(("chat-find", design));
    let button = |ui: &mut Ui, x: f32, icon: &'static str, salt: &str, tip: &str| {
        widgets::IconBtn::new(ic(icon, 17.0)).ghost().size(32.0).icon_size(17.0).show(ui, pos2(x, cy), salt).on_hover_text(tip).clicked()
    };
    // (egui drops focus at the start of the frame that sees Esc.)
    let esc = st.find_focus && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if esc {
        st.find = None;
    }
    let k = widgets::anim(ui, id.with("k"), st.find.is_some(), 0.2);
    if st.find.is_none() {
        let mut head = ui.new_child(egui::UiBuilder::new().max_rect(bar).id_salt("chats-head"));
        head.multiply_opacity(1.0 - k);
        let ui = &mut head;
        if button(ui, bar.left() + 14.0 + 16.0, icons::CHEVRON_LEFT, "chats-back", "Back to the chat") {
            st.list = false;
        }
        put(ui.painter(), pos2(bar.left() + 52.0, cy), Align2::LEFT_CENTER, galley(ui, "Chats", sans(14.5, 620), t.text));
        let x = bar.right() - 14.0 - 16.0;
        let some = st.design(design).threads.iter().filter(|t| !t.items.is_empty()).count() > 1;
        if some && button(ui, x - 36.0, icons::SEARCH, "chats-find", "Search chats") {
            st.find = Some(String::new());
        }
    }
    let mut close = false;
    if let Some(text) = &mut st.find {
        let full = Rect::from_min_max(pos2(bar.left() + 14.0, cy - 18.0), pos2(bar.right() - 14.0, cy + 18.0));
        // It opens to the left from where its button was.
        let field = Rect::from_min_max(pos2(full.left() + (full.width() - 72.0) * (1.0 - k), full.top()), full.max);
        let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(field).id_salt("chats-find"));
        fui.set_clip_rect(field.intersect(ui.clip_rect()));
        fui.multiply_opacity(k);
        fui.painter().rect_filled(field, cr(18.0), t.bg2);
        paint(fui.painter(), icons::SEARCH, pos2(field.left() + 19.0, cy), 15.0, t.muted);
        let edit = egui::TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(sans(13.5, 500))
            .text_color(t.text)
            .hint_text(egui::RichText::new("Search chats").color(t.muted).font(sans(13.5, 500)))
            .align(Align2::LEFT_CENTER)
            .margin(egui::Margin::ZERO);
        let edit = fui.put(Rect::from_min_max(pos2(field.left() + 35.0, field.top() + 4.0), pos2(field.right() - 36.0, field.bottom() - 4.0)), edit);
        // (As it opens: a field that was not there yet when its button was clicked loses focus to that click.)
        if k < 1.0 {
            edit.request_focus();
        }
        close = widgets::IconBtn::new(ic(icons::X, 14.0)).ghost().size(28.0).icon_size(14.0).show(&mut fui, pos2(field.right() - 18.0, cy), "chats-find-x").on_hover_text("Close (Esc)").clicked();
    }
    if close {
        st.find = None;
    }
    st.find_focus = st.find.is_some() && ui.memory(|m| m.has_focus(id));
}

/// The chats, the last used first, under the day that was: what each was about, what came of it,
/// how long ago, and its commits. The open one is highlighted. Returns the
/// chat whose menu was asked for, and where (`true`: that is its right end).
pub(super) fn show(st: &mut ChatState, ui: &mut Ui, rect: Rect, design: u32, now: f64) -> Option<(u64, Pos2, bool)> {
    let t = theme(ui.ctx());
    let running = st.run.as_ref().filter(|r| r.design == design).map(|r| r.thread);
    let find = st.find.clone().unwrap_or_default();
    let find = find.trim();
    let d = st.design(design);
    let current = d.current;
    let mut chats: Vec<Entry> = d
        .threads
        .iter()
        .filter(|t| !t.items.is_empty())
        .map(|t| Entry {
            id: t.id,
            title: t.title.replace('\n', " "),
            came: outcome(&t.items, running == Some(t.id)),
            commits: commits(t),
            unread: t.unread,
            used: t.used,
        })
        .collect();
    let none = chats.is_empty();
    chats.retain(|c| find.is_empty() || !found(&c.title, find).is_empty() || !found(&c.came.text, find).is_empty());
    chats.sort_by_key(|c| std::cmp::Reverse((c.used.unwrap_or(i64::MAX), c.id)));

    let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt("chat-list"));
    lui.set_clip_rect(rect.intersect(ui.clip_rect()));
    let menu_for = st.menu_for.filter(|k| k.0 == design).map(|k| k.1);
    let (mut pick, mut menu) = (None, None);
    let seen = &mut st.seen;
    let today = agent::unix_now();
    let days = |unix: i64| agent::Local::at(unix).days;
    // (The ages go on while the list is open.)
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(30));
    egui::ScrollArea::vertical().id_salt(("chat-list-scroll", design)).auto_shrink([false, false]).show(&mut lui, |ui| {
        let top = ui.max_rect().top();
        let (x0, w) = (rect.left() + 10.0, rect.width() - 20.0);
        let p = ui.painter().clone();
        let mut y = top + if find.is_empty() { 4.0 } else { 10.0 };
        if chats.is_empty() {
            let c = pos2(rect.center().x, top + rect.height() * 0.38);
            p.circle_filled(c - vec2(0.0, 34.0), 22.0, t.bg2);
            paint(&p, if none { icons::MESSAGE_SQUARE_TEXT } else { icons::SEARCH }, c - vec2(0.0, 34.0), 20.0, t.text2);
            let (head, sub) = if none { ("No chats yet", "Send a message to start one.") } else { ("No chats found", "Try another word.") };
            put(&p, c + vec2(0.0, 6.0), Align2::CENTER_CENTER, galley(ui, head, sans(14.0, 620), t.text));
            put(&p, c + vec2(0.0, 28.0), Align2::CENTER_CENTER, galley(ui, sub, sans(13.0, 450), t.text2));
        }
        let mut under = "";
        for c in &chats {
            let used = c.used.unwrap_or(today);
            let head = heading(days(today) - days(used));
            if find.is_empty() && head != under {
                under = head;
                put(&p, pos2(x0 + 12.0, y + 21.0), Align2::LEFT_CENTER, galley(ui, head, sans(12.5, 560), t.text2));
                y += 34.0;
            }
            let row = Rect::from_min_size(pos2(x0, y), vec2(w, ROW));
            y += ROW + 2.0;
            let resp = ui.interact(row, ui.scope_id().with(("thread", c.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let over = menu_for.map_or(resp.contains_pointer(), |id| id == c.id);
            let target = if current == Some(c.id) {
                t.bg2
            } else if over {
                t.bg1
            } else {
                alpha(t.bg1, 0.0)
            };
            let bg = tc(ui, resp.id.with("bg"), target, 0.2, EASE);
            let r = row;
            if bg.a() > 0 {
                p.rect_filled(r, cr(14.0), bg);
            }
            let (left, right) = (r.left() + 12.0, r.right() - 12.0);
            let (y1, y2) = (r.top() + 17.5, r.top() + 36.5);

            // The right end: its age, or that Ploceus works there; its menu's button under the pointer.
            let working = appear(seen, format!("dots-{}", c.id), running == Some(c.id), now);
            let side = if over {
                let mut more = widgets::IconBtn::new(ic(icons::ELLIPSIS, 16.0)).size(26.0).icon_size(16.0);
                more.active = menu_for == Some(c.id);
                let more = more.show(ui, pos2(right - 8.0, y1), ("chat-more", c.id));
                if more.clicked() {
                    menu = Some((c.id, pos2(more.rect.right(), more.rect.bottom() + 4.0), true));
                }
                21.0
            } else if let Some(born) = working {
                working_dots(ui, &p, pos2(right - 6.0, y1), 12.0, t.text, born);
                12.0
            } else {
                put(&p, pos2(right, y1), Align2::RIGHT_CENTER, galley(ui, age(today - used), sans(12.5, 480), t.muted)).width()
            };
            line(ui, &p, &t, pos2(left, y1), &c.title, sans(13.5, if c.unread { 700 } else { 560 }), t.text, right - side - 12.0 - left, find);

            // Under it: what came of it, and a dot while that is unread, or how many commits it made.
            let end = if c.unread {
                p.circle_filled(pos2(right - 5.0, y2), 3.5, t.text);
                20.0
            } else if c.commits > 0 {
                let g = put(&p, pos2(right, y2), Align2::RIGHT_CENTER, galley(ui, c.commits.to_string(), sans(12.0, 500), t.muted));
                paint(&p, icons::GIT_COMMIT, pos2(g.left() - 10.0, y2), 13.0, t.muted);
                let all = Rect::from_min_max(pos2(g.left() - 18.0, y2 - 9.0), pos2(right, y2 + 9.0));
                let tip = if c.commits == 1 { "1 commit".to_string() } else { format!("{} commits", c.commits) };
                ui.interact(all, resp.id.with("commits"), Sense::hover()).on_hover_text(tip);
                right - all.left() + 8.0
            } else {
                0.0
            };
            let (x, color) = if c.came.bad {
                paint(&p, icons::TRIANGLE_ALERT, pos2(left + 6.5, y2), 13.0, t.bad);
                (left + 18.0, t.bad)
            } else {
                (left, t.text2)
            };
            line(ui, &p, &t, pos2(x, y2), &c.came.text, sans(12.5, 450), color, right - end - x, find);

            if resp.secondary_clicked() {
                menu = Some((c.id, resp.interact_pointer_pos().unwrap_or(r.center()), false));
            }
            if resp.clicked() {
                pick = Some(c.id);
            }
        }
        y += 10.0;
        ui.allocate_rect(Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), y)), Sense::hover());
    });
    if let Some(id) = pick {
        st.design(design).current = Some(id);
        st.list = false;
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(id: u64, text: &str) -> Item {
        Item::Assistant { id, text: text.into() }
    }

    fn asked(id: u64, steer: Option<&'static str>) -> Item {
        Item::User { id, text: "Do it".into(), attachments: vec![].into(), steer }
    }

    fn turn(id: u64, stopped: bool) -> Item {
        Item::Turn { id, seconds: 1, time: String::new(), model: "Sonnet", cost: None, others: String::new(), stopped }
    }

    fn committed(id: u64, output: &str, error: bool) -> Item {
        Item::Tool { id, name: "commit", label: "Committing".into(), detail: "Widen the arm".into(), status: Status::Done, writing: false, args: None, output: Some(output.into()), error, built: None }
    }

    #[test]
    fn a_reply_is_told_by_its_first_sentence() {
        for (text, first) in [
            ("The arm is 1.5 mm thicker now. It holds 2 kg.", "The arm is 1.5 mm thicker now"),
            ("Done. The arm is 12 mm thick. More.", "Done. The arm is 12 mm thick"),
            ("## What changed\n\n- **Lip**: `10 mm`, see [the arm](arm.weave).", "Lip: 10 mm, see the arm"),
            ("```\nbox(1)\n```\nMade a box, e.g. for screws. Yes.", "Made a box, e.g. for screws"),
            ("Is it for a wall? Or a desk?", "Is it for a wall?"),
            ("Array [1, 2] is used here", "Array [1, 2] is used here"),
            ("# Plan", "Plan"),
            ("", ""),
        ] {
            assert_eq!(first_sentence(text), first);
        }
    }

    #[test]
    fn what_came_of_a_chat() {
        let of = |items: &[Item], working| {
            let o = outcome(items, working);
            (o.text, o.bad)
        };
        let error = |id| Item::Notice { id, text: "Your plan's usage limit is reached. Try later.".into(), error: true };
        assert_eq!(of(&[asked(1, None), said(2, "Made the arm wider."), turn(3, false), asked(4, Some("queued"))], false), ("Made the arm wider".into(), false));
        assert_eq!(of(&[asked(1, None), said(2, "Looking at it."), error(3), turn(4, false)], false), ("Your plan's usage limit is reached".into(), true));
        // A problem it got past is over.
        assert_eq!(of(&[asked(1, None), error(2), said(3, "Made the arm wider."), turn(4, false)], false), ("Made the arm wider".into(), false));
        assert_eq!(of(&[asked(1, None), said(2, "Looking at it."), turn(3, true)], false).0, "Stopped before it finished");
        assert_eq!(of(&[asked(1, None), committed(2, "", false)], true).0, "Committing Widen the arm");
        assert_eq!(of(&[said(1, "Made the arm wider."), turn(2, false), asked(3, None)], true).0, "Thinking");
    }

    #[test]
    fn commits_unread_and_names_are_kept_with_a_chat() {
        let items = vec![committed(2, "Committed 1234567: Widen the arm", false), committed(3, "Nothing to commit: no file has changed since the last commit.", false), committed(4, "Could not commit: no", true)];
        let mut st = ChatState::default();
        st.design(1).threads.push(Thread { id: 7, title: "arm".into(), items, used: Some(5), ..Default::default() });
        st.committed(1, 7);
        st.set_unread(1, 7, true);
        st.rename(1, 7, "The arm".into());
        let saved = save_json(&st.design(1).threads);
        let mut back = ChatState::default();
        back.load(1, &saved, || panic!("its commits are known"));
        let th = &back.design(1).threads[0];
        assert_eq!((commits(th), th.unread, th.title.as_str()), (2, true, "The arm"));

        // One saved before the app counted: git's log says, and the agent's own are not counted twice.
        let mut old = saved;
        old["threads"][0].as_object_mut().unwrap().remove("kept");
        back.load(1, &old, || vec![7, 7, 7, 8]);
        assert_eq!(commits(&back.design(1).threads[0]), 3);
    }

    #[test]
    fn a_chat_is_named_by_all_of_what_was_asked() {
        let asked = "Can the screw holes be moved further apart so they line up\nwith the studs in my wall, please?";
        assert_eq!(title_of(asked), "Can the screw holes be moved further apart so they line up with the studs in my…");
        assert_eq!(title_of("Round it"), "Round it");
        // One cut short before is whole again; one the user named is theirs.
        let of = |title: &str| {
            let v = serde_json::json!({"threads": [{"id": 1, "title": title, "used": 1, "items": [{"k": "user", "id": 2, "text": "Will it hold 2 kg if I print it in PLA instead of PETG?"}]}]});
            load_json(&v)[0].title.clone()
        };
        assert_eq!(of("Will it hold 2 kg if I print it in PLA inste…"), "Will it hold 2 kg if I print it in PLA instead of PETG?");
        assert_eq!(of("PLA or PETG…"), "PLA or PETG…");
    }

    #[test]
    fn finds_whatever_the_case() {
        assert_eq!(found("Arm and arm", " ARM"), [(0, 3), (8, 11)]);
        assert_eq!(found("Größe", "ÖSS"), []);
        assert_eq!(found("Größe", "ÖßE"), [(2, 5)]);
        assert!(found("arm", "").is_empty() && found("a", "arm").is_empty());
        assert_eq!([0, 1, 6, 7].map(heading), ["Today", "Yesterday", "Past week", "Earlier"]);
    }
}
