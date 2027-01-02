//! What a check found, in short, for the chat: what was asked about, or else what is wrong and what
//! comes nearest to its limit. Its rows are those of the check's own page (`parts.rs`).
use super::tested::{self, Found, How, Pick, Row};
use super::*;

/// How many rows say it in short.
const FEW: usize = 3;
/// And how many there are at most of what was asked about.
const ASKED: usize = 5;

pub(crate) struct Brief {
    rows: Vec<Row>,
    /// How all of them did, where there are more than it shows.
    counts: Vec<(String, How)>,
    /// Why it has nothing to show.
    nothing: String,
}

impl Brief {
    /// Of `part` (none: all of them), and of what is called `about`.
    pub fn of(b: &Build, group: Group, part: Option<&str>, about: Option<&str>) -> Brief {
        let all = found(b);
        let Some(f) = all.iter().find(|f| f.group == group) else { return Brief { rows: vec![], counts: vec![], nothing: "Not tested".into() } };
        short(f, part, about)
    }

    /// Its rows, and under them how the rest did. Where they end.
    pub fn show(&self, ui: &mut Ui, t: &Theme, salt: &str) -> f32 {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let line = |ui: &mut Ui| ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover()).0;
        if self.rows.is_empty() {
            let r = line(ui);
            widgets::put(ui.painter(), pos2(r.left() + 12., r.center().y), Align2::LEFT_CENTER, widgets::galley_elide(ui, &self.nothing, sans(13., 500), t.text2, r.width() - 24.));
            return r.bottom();
        }
        parts::spots(ui, t, &self.rows, salt, None, true);
        if !self.counts.is_empty() {
            let r = line(ui);
            widgets::hline(ui.painter(), r.left() + 1., r.right() - 1., r.top(), t.line);
            let mut x = r.left() + 12.;
            for (word, how) in &self.counts {
                x = widgets::put(ui.painter(), pos2(x, r.center().y), Align2::LEFT_CENTER, widgets::galley(ui, word, sans(13., 600), parts::said(t, *how))).right() + 10.;
            }
        }
        ui.min_rect().bottom()
    }
}

/// A name without what it can be written with or without.
fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn short(f: &Found, part: Option<&str>, about: Option<&str>) -> Brief {
    let named = part.and_then(|p| f.parts.iter().find(|x| crate::shows::same(x.part, p)));
    let of: Vec<_> = f.parts.iter().filter(|p| named.is_none_or(|n| n.part == p.part)).collect();
    let several = of.len() > 1;
    let mut rows: Vec<Row> = vec![];
    for p in &of {
        for r in p.blocks.iter().filter(|b| b.title != tested::SUGGESTION).flat_map(|b| &b.rows) {
            // (How much a load is stays beside its name, which has its part. Of the rest, whose it is.)
            let more = if matches!(r.pick, Pick::Load(_)) { r.more.clone() } else if several && !p.part.is_empty() { p.name() } else { String::new() };
            rows.push(Row { more, pick: Pick::None, ..r.clone() });
        }
    }
    let asked = about.map(plain).filter(|a| !a.is_empty());
    let is = |r: &Row| asked.as_ref().is_some_and(|a| [&r.name, &r.words].into_iter().map(|s| plain(s)).any(|n| !n.is_empty() && (n.contains(a.as_str()) || a.contains(&n))));
    let about = rows.iter().any(|r| is(r));
    let all: Vec<How> = rows.iter().map(|r| r.how).collect();
    if about {
        rows.retain(|r| is(r));
    } else {
        // (What is not solved has nothing to say but how many there are.)
        rows.retain(|r| r.how != How::Unsolved);
        // (Where something is wrong or near its limit, what is fine is only counted too; and where
        // nothing is, what has a limit says how near it is.)
        if rows.iter().any(|r| r.how < How::Passes) {
            rows.retain(|r| r.how < How::Passes);
        } else if rows.iter().any(|r| r.bar.is_some()) {
            rows.retain(|r| r.bar.is_some());
        }
    }
    let spare = |r: &Row| r.bar.map_or(f64::INFINITY, |b| b.spare());
    rows.sort_by(|a, b| a.how.cmp(&b.how).then(spare(a).total_cmp(&spare(b))));
    rows.truncate(if about { ASKED } else { FEW });
    // (Asked about one thing, the rest is not what is wanted, unless it fails.)
    let hidden = all.iter().filter(|h| h.trouble()).count() > rows.iter().filter(|r| r.how.trouble()).count();
    // (Its rows are counted, of however many parts they are.)
    let counts = if hidden || !about && all.len() > rows.len() { parts::counted(&tested::count(&of.iter().flat_map(|p| p.rows()).map(|r| r.how).collect::<Vec<_>>()), false) } else { vec![] };
    let counts = if rows.is_empty() { vec![] } else { counts };
    let nothing = if all.contains(&How::Unsolved) { "Not solved yet".into() } else if f.lacks.is_empty() { parts::untested(f).into() } else { f.lacks.to_string() };
    Brief { rows, counts, nothing }
}

#[cfg(test)]
mod tests {
    use super::tested::{Bar, Block, Tested};
    use super::*;

    fn row(name: &str, has: f64, how: How) -> Row {
        Row { bar: Some(Bar::against(has, 2.0, false, true)), more: "40 N".into(), pick: Pick::Load(0), ..Row::plain(name, format!("{has}×"), how) }
    }

    fn strength(rows: Vec<Row>) -> Found {
        let part = Tested { part: "arm", how: How::Fails, value: String::new(), words: String::new(), bar: None, blocks: vec![Block { title: tested::LOADS.into(), rows }] };
        Found { group: Group::Strength, parts: vec![part], line: String::new(), note: String::new(), untested: false, lacks: "" }
    }

    fn names(b: &Brief) -> Vec<&str> {
        b.rows.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn it_says_what_is_wrong_or_else_what_is_nearest() {
        let f = strength(vec![row("Light pull", 9.0, How::Passes), row("Heavy pull", 2.2, How::Passes), row("Twist", 5.0, How::Passes), row("Side push", 1.1, How::Fails)]);
        let b = short(&f, None, None);
        assert_eq!(names(&b), ["Side push"]);
        assert_eq!(b.counts, [("1 failed".to_string(), How::Fails), ("3 passed".to_string(), How::Passes)]);
        // What was asked about is what it has; that another fails is still said.
        let b = short(&f, Some("Arm"), Some("heavy_pull"));
        assert_eq!((names(&b), b.counts.len()), (vec!["Heavy pull"], 2));
        let b = short(&f, None, Some("side push"));
        assert_eq!((names(&b), b.counts.len()), (vec!["Side push"], 0));
        // Of several parts it is what was asked of them that is counted.
        let mut two = strength(vec![row("Pull", 1.1, How::Fails), row("Twist", 0.4, How::Fails)]);
        two.parts.push(strength(vec![row("Pull", 1.2, How::Fails), row("Twist", 1.3, How::Fails)]).parts.remove(0));
        assert_eq!(short(&two, None, None).counts, [("4 failed".to_string(), How::Fails)]);
        // What is not there leaves it as it is.
        assert_eq!(names(&short(&f, Some("leg"), Some("wind"))), ["Side push"]);
        let f = strength(vec![row("Light pull", 9.0, How::Passes), Row::plain("Upright", "Stands".into(), How::Passes), row("Heavy pull", 2.2, How::Passes)]);
        assert_eq!(names(&short(&f, None, None)), ["Heavy pull", "Light pull"]);
    }

    #[test]
    fn what_is_not_solved_is_only_counted() {
        let late = || Row::plain("Cycle", "Not solved".into(), How::Unsolved);
        let b = short(&strength(vec![late(), row("Twist", 5.0, How::Passes), late()]), None, None);
        assert_eq!((names(&b), b.counts.len()), (vec!["Twist"], 2));
        let b = short(&strength(vec![late(), late()]), None, None);
        assert_eq!((b.rows.len(), b.counts.len(), b.nothing.as_str()), (0, 0, "Not solved yet"));
        assert_eq!(short(&strength(vec![late()]), None, Some("cycle")).rows.len(), 1);
    }

    #[test]
    fn a_check_with_nothing_to_go_on_says_why() {
        let f = Found { group: Group::Welds, parts: vec![], line: String::new(), note: String::new(), untested: true, lacks: "No weld here carries a load." };
        let b = short(&f, None, None);
        assert_eq!((b.rows.len(), b.nothing.as_str()), (0, "No weld here carries a load."));
    }
}
