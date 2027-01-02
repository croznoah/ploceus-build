//! What the chat has of the model while it is drawn, for its cards: a part's page and the numbers of
//! the design. What is done there is done as on the model's own card, by the same code.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::{Align2, Color32, Pos2, Rect, Ui, pos2, vec2};

use super::hand::scrub::Hold;
use super::hand::sizes::{self, Size};
use super::menu::{self, Ask, Place};
use super::{Mode, PartRow, pretty, tools};
use crate::app::App;
use crate::data::{self, ModelKind, Project};
use crate::icons;
use crate::real::{Build, Part};
use crate::shows::{Number, same};
use crate::theme::{Theme, sans};
use crate::widgets::{self, galley_elide, put};

type Previews = HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>;

/// The parts' pages.
pub(crate) struct Pages {
    project: Project,
    build: Option<Arc<Build>>,
    bought: Vec<(crate::hardware::Row, crate::hardware::Picture)>,
    hidden: HashSet<&'static str>,
    /// Nothing is in the way of changing them.
    free: bool,
    paint: Option<(&'static str, Color32)>,
    sizes: Vec<(&'static str, [Option<bool>; 3])>,
    full: Option<f64>,
    unit: usize,
    asks: Vec<(&'static str, Ask)>,
}

impl PartRow {
    /// A part by itself.
    fn of(p: &Part, kind: ModelKind) -> PartRow {
        let dims = data::parts(kind).iter().find(|d| d.name == p.name).map_or((p.hi - p.lo).to_array(), |d| d.dims);
        PartRow { name: p.name, label: pretty(p.name), reference: p.reference, bought: p.bought, lo: p.lo, hi: p.hi, dims, features: vec![], lot: pretty(p.name), same: vec![p.name], group: None }
    }
}

impl Pages {
    /// `parts`: those the chat has a card of.
    pub fn take(app: &App, parts: &[&str]) -> Option<Pages> {
        let project = app.current()?.clone();
        let build = crate::real::get(project.model);
        let st = &app.editor.model;
        let named: Vec<&'static str> = build.iter().flat_map(|b| &b.parts).filter(|p| parts.iter().any(|a| same(a, p.name))).map(|p| p.name).collect();
        let bought = build.as_deref().filter(|b| named.iter().any(|n| b.part(n).is_some_and(|p| p.bought))).map(crate::hardware::bought).unwrap_or_default();
        Some(Pages {
            free: !st.deck.locked && !app.editor.tour && !app.editor.chat.at_work(project.id),
            bought: bought.into_iter().map(|r| (r, crate::hardware::Picture::Nothing)).collect(),
            hidden: st.hidden.get(&project.id).cloned().unwrap_or_default(),
            paint: named.iter().find_map(|n| Some((*n, st.hand.painting(n)?))),
            sizes: build.as_deref().map_or(vec![], |b| named.iter().map(|n| (*n, st.hand.card_sizes(b, n))).collect()),
            full: st.hand.filling(),
            unit: st.unit,
            asks: vec![],
            build,
            project,
        })
    }

    /// The part called `asked`.
    pub fn named(&self, asked: &str) -> Option<&'static str> {
        self.build.as_deref()?.parts.iter().find(|p| same(p.name, asked)).map(|p| p.name)
    }

    /// The top of its page at `at`. How tall that is.
    pub fn show(&mut self, ui: &mut Ui, t: &Theme, previews: &Previews, part: &'static str, at: Pos2, w: f32) -> f32 {
        let Some(p) = self.build.as_deref().and_then(|b| b.part(part)) else { return 0.0 };
        let shown = menu::Shown {
            t,
            project: &self.project,
            rows: &[PartRow::of(p, self.project.model)],
            groups: &[],
            hardware: &self.bought,
            build: self.build.as_deref(),
            previews,
            hidden: &self.hidden,
            lit: None,
            lit_line: None,
            edits: self.free && p.ours,
            paint: self.paint.filter(|x| x.0 == part).map(|x| x.1),
            sizes: self.sizes.iter().find(|s| s.0 == part).map_or([None; 3], |s| s.1),
            full: self.full,
            unit: self.unit,
            chat: None,
        };
        let (tall, asks) = menu::one(ui, &shown, part, at, w);
        self.asks.extend(asks.into_iter().map(|a| (part, a)));
        tall
    }

    /// Do what was asked for, on the part's own page. Whether anything was.
    pub fn give_back(self, app: &mut App, ctx: &egui::Context, now: f64) -> bool {
        let mut did = false;
        for (part, a) in self.asks {
            let e = &mut app.editor;
            let there = e.tab == "model" && e.model.deck.mode == Mode::Parts && e.model.menu.at.part == Some(part) && e.model.kit.out.is_none();
            match a {
                // (Only pointing at it goes nowhere.)
                Ask::Size(_, Hold::Over) if !there => continue,
                Ask::Size(_, Hold::Over) => {}
                _ => did = true,
            }
            if !there && !matches!(a, Ask::Eye(_)) {
                e.go("model");
                e.model.to_page();
                e.model.deck.unfold();
                e.model.menu.go(Place::part(part), now);
            }
            super::asked(app, ctx, (self.project.id, self.build.as_deref()), a, now);
        }
        did
    }
}

/// The design's numbers.
pub(crate) struct Sliders {
    design: u32,
    text: String,
    free: bool,
    unit: usize,
    /// Why what was changed cannot be, or what no longer holds since.
    says: Option<String>,
    to: Option<(Size, f64)>,
}

impl Sliders {
    pub fn take(app: &App, now: f64) -> Option<Sliders> {
        let p = app.current()?;
        let doc = app.docs.get(&p.id)?;
        let st = &app.editor.model;
        let free = !st.deck.locked && !app.editor.tour && !app.editor.chat.at_work(p.id);
        Some(Sliders { design: p.id, text: doc.text.clone(), free, unit: st.unit, says: st.hand.says(doc, now), to: None })
    }

    /// Those of `asked` there are now. `was`: what was read last, and from what.
    pub fn read(&self, asked: &[Number], was: &mut (String, Vec<Size>)) -> Vec<Size> {
        if was.0 != self.text {
            *was = (self.text.clone(), sizes::read(&self.text, asked).into_iter().flatten().collect());
        }
        was.1.clone()
    }

    /// Each with its slider, from `at` down. Where they end.
    pub fn show(&mut self, ui: &mut Ui, t: &Theme, all: &[Size], at: Pos2, w: f32) -> f32 {
        let mut y = at.y;
        for (i, s) in all.iter().enumerate() {
            let r = Rect::from_min_size(pos2(at.x, y), vec2(w, tools::DIAL));
            if i > 0 {
                widgets::hline(ui.painter(), r.left() + 16.0, r.right() - 16.0, y + 2.0, t.line);
            }
            let (lo, hi) = s.range;
            let mut f = ((s.value - lo) / (hi - lo).max(1e-9)) as f32;
            let mut rui = widgets::child(ui, r, ("size", &s.name));
            if tools::dial(&mut rui, t, r, self.free, (&s.label, &s.says(s.value, self.unit)), &mut f) {
                self.to = Some((s.clone(), s.near(lo + f as f64 * (hi - lo))));
            }
            y = r.bottom();
        }
        let k = widgets::anim(ui, ui.scope_id().with("sizes-say"), self.says.is_some(), 0.2);
        let id = ui.scope_id().with("sizes-said");
        if let Some(s) = &self.says {
            ui.data_mut(|d| d.insert_temp(id, s.clone()));
        }
        if k > 0.0 && let Some(s) = ui.data(|d| d.get_temp::<String>(id)) {
            let r = Rect::from_min_size(pos2(at.x, y), vec2(w, 30.0 * k));
            let mut sui = widgets::child(ui, r, "sizes-say");
            sui.multiply_opacity(k);
            let cy = y + 11.0;
            icons::paint(sui.painter(), icons::TRIANGLE_ALERT, pos2(at.x + 24.0, cy), 14.0, t.warn);
            let g = galley_elide(&sui, &s, sans(13.0, 540), t.warn, w - 38.0 - 16.0);
            put(sui.painter(), pos2(at.x + 38.0, cy), Align2::LEFT_CENTER, g);
            y += 30.0 * k;
        }
        y
    }

    /// The design with what was moved. Whether anything was.
    pub fn give_back(self, app: &mut App, now: f64) -> bool {
        let Some((size, to)) = self.to else { return false };
        // (It is to be seen: as the model is now, cut or moved, unless that is a check's.)
        if app.editor.tab != "model" || app.editor.model.deck.mode == Mode::Checks {
            app.editor.go("model");
        }
        let Some(doc) = app.docs.get_mut(&self.design) else { return false };
        app.editor.model.hand.turns(doc, &size, to, now);
        true
    }
}
