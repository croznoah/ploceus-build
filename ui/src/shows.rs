//! What the agent has to show on the canvas (its tool `show`, `agent_tools.rs`): one of the views there
//! are, at a part, a joint, a check or a step. It opens as if picked by hand, once what was last
//! written is built, unless the user has used the canvas since they last asked for something. The
//! chat keeps each (`chat/shows.rs`), to open again or to move a joint there.

use serde_json::Value;

use crate::app::App;
use crate::model_view::deck::Mode;
use crate::simulation::Group;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    Parts,
    Sizes,
    Motion,
    Checks,
    Section,
    Exploded,
    Assembly,
    Files,
    History,
}

/// Every view by the name the tool has for it.
pub const VIEWS: [(&str, View); 9] = [
    ("parts", View::Parts),
    ("sizes", View::Sizes),
    ("motion", View::Motion),
    ("checks", View::Checks),
    ("section", View::Section),
    ("exploded", View::Exploded),
    ("assembly", View::Assembly),
    ("files", View::Files),
    ("history", View::History),
];

/// A number of the design, by its name there, and what to call it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Number {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// The most numbers a card has.
const NUMBERS: usize = 4;

/// A view, and what of it. (What another view would need is left out as it is read.)
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Show {
    pub view: View,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<String>,
    /// Where the joint is to be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub play: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
    /// What was asked about of that check: a load, a place, a figure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Across which axis it is cut (0 x, 1 y, 2 z), and where (none: in the middle).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
    /// A file of the design's folder (none: the design), and a line of the design.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// The canvas did not go there: the user was at something else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
}

const AXES: [&str; 3] = ["x", "y", "z"];

/// Two names for the same thing: "Front door" is `front_door`.
pub fn same(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    plain(a) == plain(b)
}

/// A check by its name in the tool: "heat_stress".
pub fn group(asked: &str) -> Option<Group> {
    Group::ALL.into_iter().find(|g| same(&format!("{g:?}"), asked) || same(g.name(), asked))
}

impl Show {
    pub fn of(view: View) -> Show {
        Show { view, part: None, feature: None, numbers: vec![], joint: None, value: None, play: false, check: None, about: None, axis: None, at: None, step: None, file: None, line: None, held: false }
    }

    /// A call of the tool, or what is wrong with it.
    pub fn read(a: &Value) -> Result<Show, String> {
        let text = |k: &str| a[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let number = |k: &str| a[k].as_f64().filter(|v| v.is_finite()).map(|v| v as f32);
        let count = |k: &str| a[k].as_f64().filter(|v| *v >= 1.0).map(|v| v as usize);
        let named = text("view").unwrap_or_default();
        let Some(&(_, view)) = VIEWS.iter().find(|v| v.0 == named) else {
            return Err(format!("show needs a view: one of {}.", VIEWS.map(|v| v.0).join(", ")));
        };
        let mut s = Show::of(view);
        match view {
            View::Parts => {
                (s.part, s.feature) = (text("part"), text("feature"));
                if s.feature.is_some() && s.part.is_none() {
                    return Err("A feature needs the part it is of.".into());
                }
            }
            View::Sizes => {
                let of = |n: &Value| {
                    let text = |k: &str| n[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
                    Some(Number { name: text("name").or_else(|| n.as_str().map(|s| s.trim().into())).filter(|s| !s.is_empty())?, label: text("label"), unit: text("unit") })
                };
                s.numbers = a["numbers"].as_array().into_iter().flatten().filter_map(of).take(NUMBERS).collect();
                if s.numbers.is_empty() {
                    return Err("sizes needs numbers: the params to have a slider for, each with its name.".into());
                }
            }
            View::Motion => {
                (s.joint, s.value, s.play) = (text("joint"), number("value"), a["play"].as_bool() == Some(true));
                if s.joint.is_none() && (s.value.is_some() || s.play) {
                    return Err("value and play need the joint they are for.".into());
                }
            }
            View::Checks => {
                (s.check, s.part, s.about) = (text("check"), text("part"), text("about"));
                match s.check.as_deref() {
                    None => return Err("checks needs the check to show: the one your answer is about.".into()),
                    Some(c) if group(c).is_none() => return Err(format!("There is no check {c:?}.")),
                    _ => {}
                }
            }
            View::Section | View::Exploded => {
                s.at = number("at").filter(|_| view == View::Section);
                s.axis = match text("axis") {
                    None => None,
                    Some(x) => Some(AXES.iter().position(|n| *n == x.to_lowercase()).ok_or("axis is x, y or z.")?),
                };
                if s.at.is_some() && s.axis.is_none() {
                    return Err("at needs the axis it is along.".into());
                }
            }
            View::Assembly => s.step = count("step"),
            View::Files => {
                (s.file, s.line) = (text("file"), count("line"));
                let inside = |f: &str| std::path::Path::new(f).components().all(|c| matches!(c, std::path::Component::Normal(_)));
                if s.file.as_deref().is_some_and(|f| !inside(f)) {
                    return Err("file is a path inside the design's folder.".into());
                }
            }
            View::History => {}
        }
        Ok(s)
    }

    /// The stage tab it is on.
    fn tab(&self) -> &'static str {
        match self.view {
            View::Assembly => "assembly",
            View::Files => "files",
            View::History => "history",
            _ => "model",
        }
    }

    /// Where it is cut: "X at 12 mm", or "across X" in the middle.
    pub fn cut(&self) -> Option<String> {
        let axis = AXES.get(self.axis?)?.to_uppercase();
        Some(self.at.map_or(format!("across {axis}"), |v| format!("{axis} at {} mm", crate::model_view::trimmed(format!("{v:.2}")))))
    }
}

/// Open what the agent has shown since, where the user may be taken there.
pub fn step(app: &mut App, ctx: &egui::Context, now: f64) {
    if !app.editor.chat.has_shows() {
        return;
    }
    let (docs, drafts) = (&app.docs, &app.drafts);
    let ready = app.editor.chat.to_show(now, |design| docs.get(&design).is_some_and(|d| d.building().is_none() && d.builds_done > 0) && !drafts.contains_key(&design));
    for (key, asked, show) in ready {
        let e = &app.editor;
        let free = e.touched <= asked && !e.chat.capturing() && app.menu.is_none() && !e.hidden.contains(show.tab());
        if app.active == Some(key.0) && e.chat.is_on(key.0, key.1) && free {
            open(app, ctx, &show, now);
        } else {
            app.editor.chat.hold(key, &show);
        }
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(200));
}

/// Go to it.
pub fn open(app: &mut App, ctx: &egui::Context, s: &Show, now: f64) {
    let Some((design, kind)) = app.current().map(|p| (p.id, p.model)) else { return };
    let text = app.docs.get(&design).map_or(String::new(), |d| d.text.clone());
    let e = &mut app.editor;
    // (A tab that was turned off is back once it is asked for.)
    e.hidden.remove(s.tab());
    // (Numbers go with the model as it is now, unless a check has it.)
    if s.view == View::Sizes && e.tab == "model" && e.model.deck.mode != Mode::Checks {
        return;
    }
    e.go(match s.view {
        View::Motion => "motion",
        View::Checks => "checks",
        View::Parts | View::Sizes | View::Section | View::Exploded => "model",
        _ => s.tab(),
    });
    match s.view {
        View::Parts | View::Section | View::Exploded => e.model.open_show(kind, s, design, now),
        View::Motion => {
            e.model.deck.unfold();
            crate::assembly::show_joint(&mut e.model.assembly, kind, s.joint.as_deref(), s.value, s.play, now);
        }
        View::Checks => {
            e.model.deck.unfold();
            e.simulation.open_page(design, s.check.as_deref().and_then(group), s.part.as_deref(), now);
        }
        View::Assembly => {
            if let Some(n) = s.step {
                crate::assemble::act(app, ctx, &format!("step={n}"));
            }
        }
        View::Files => {
            if let Some(f) = &s.file {
                e.explorer.go(f.clone());
            }
            if let Some(n) = s.line {
                e.explorer.act(&text, &format!("line={n}"));
            }
        }
        View::Sizes | View::History => {}
    }
    debug_assert!(s.view != View::Motion || app.editor.model.deck.mode == Mode::Motion);
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_call_says_which_view_and_what_of_it() {
        let s = Show::read(&json!({"view": "motion", "joint": "lid", "value": 90, "part": "box"})).unwrap();
        assert_eq!(s, Show { joint: Some("lid".into()), value: Some(90.0), ..Show::of(View::Motion) });
        // It is kept with the chat as it was.
        assert_eq!(serde_json::from_value::<Show>(serde_json::to_value(&s).unwrap()).unwrap(), s);
        let s = Show::read(&json!({"view": "section", "axis": "X", "at": 12.5})).unwrap();
        assert_eq!((s.axis, s.cut().as_deref()), (Some(0), Some("X at 12.5 mm")));
        assert_eq!(Show::read(&json!({"view": "section", "axis": "y"})).unwrap().cut().as_deref(), Some("across Y"));
        let s = Show::read(&json!({"view": "exploded", "axis": "z", "at": 3})).unwrap();
        assert_eq!((s.axis, s.at), (Some(2), None));
        let s = Show::read(&json!({"view": "sizes", "numbers": ["wall", {"name": "lid_t", "label": "Lid", "unit": "mm"}]})).unwrap();
        assert_eq!((s.numbers[0].name.as_str(), s.numbers[1].label.as_deref()), ("wall", Some("Lid")));
        assert_eq!(serde_json::from_value::<Show>(serde_json::to_value(&s).unwrap()).unwrap(), s);
        let s = Show::read(&json!({"view": "checks", "check": "strength", "about": "heavy pull"})).unwrap();
        assert_eq!((s.check.as_deref(), s.about.as_deref()), (Some("strength"), Some("heavy pull")));
        for (name, view) in VIEWS.into_iter().filter(|v| !matches!(v.1, View::Checks | View::Sizes)) {
            assert_eq!(Show::read(&json!({"view": name})), Ok(Show::of(view)));
        }
    }

    #[test]
    fn a_call_that_cannot_be_shown_says_why() {
        for a in [
            json!({}),
            json!({"view": "kitchen"}),
            json!({"view": "motion", "value": 90}),
            json!({"view": "parts", "feature": "screws"}),
            json!({"view": "checks"}),
            json!({"view": "checks", "check": "luck"}),
            json!({"view": "section", "axis": "w"}),
            json!({"view": "sizes"}),
            json!({"view": "sizes", "numbers": [{"label": "Wall"}]}),
            json!({"view": "files", "file": "../secrets.txt"}),
            json!({"view": "files", "file": "/etc/hosts"}),
        ] {
            assert!(Show::read(&a).is_err(), "{a}");
        }
    }

    #[test]
    fn checks_go_by_the_tools_names_and_the_apps() {
        assert_eq!(group("heat_stress"), Some(Group::HeatStress));
        assert_eq!(group("Size & weight"), Some(Group::Size));
        assert!(Group::ALL.into_iter().all(|g| group(&format!("{g:?}")) == Some(g)));
        assert!(same("Front door", "front_door") && !same("door", "front_door"));
    }
}
