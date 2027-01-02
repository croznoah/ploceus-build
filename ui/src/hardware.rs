//! What the design buys (its `hardware` lines, and its reference parts from the catalogue), as the
//! parts menu and the Assembly tab show it: a picture and a name each. A click opens it as it does a
//! part that is made, on a page of the menu or in Assembly's window (`assemble/dialog.rs`); `detail`
//! tells them what there is to say.
//! The pictures are the catalogue's own designs, built and drawn off the UI thread (`shelf`).

use std::collections::HashMap;
use std::sync::{Arc, mpsc};

use egui::{Color32, ColorImage, Rect, TextureHandle, TextureId, TextureOptions, Ui, Vec2, pos2};
use glam::{Mat3, Vec3, vec3};

use crate::american::american;
use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::theme::Theme;
use crate::viewer::FieldSurface;
use crate::widgets;

pub mod detail;
pub mod shelf;
use shelf::{Load, Model};

/// The pictures of bought parts, here and in the parts menu.
#[derive(Default)]
pub struct HardwareState {
    pictures: HashMap<String, Kept>,
}

#[derive(Default)]
struct Kept {
    tex: Option<TextureHandle>,
    drawn: Option<Drawn>,
    /// One being drawn.
    wait: Option<(Drawn, mpsc::Receiver<ColorImage>)>,
    /// The pass it was last asked for.
    seen: u64,
}

/// What a picture was drawn for: device px, background and design.
type Drawn = ([usize; 2], Color32, String);

/// Pictures kept: those out of sight longest go first.
const PICTURES: usize = 120;

#[derive(Clone, Copy, PartialEq)]
pub enum Picture {
    Ready(TextureId),
    Waiting,
    /// A thing known by its name only.
    Nothing,
}

impl HardwareState {
    /// The picture of `row` at `size` points on `bg`, its shadow `shadow` times a card's.
    pub fn picture(&mut self, ctx: &egui::Context, row: &Row, size: Vec2, shadow: f32, bg: Color32) -> Picture {
        let Some(design) = &row.design else { return Picture::Nothing };
        let ppp = ctx.pixels_per_point();
        let px = [(size.x * ppp).round().max(1.0) as usize, (size.y * ppp).round().max(1.0) as usize];
        let now = ctx.cumulative_pass_nr();
        let key = format!("{}:{}", row.words, px[1]);
        if self.pictures.len() >= PICTURES && !self.pictures.contains_key(&key) {
            let mut seen: Vec<u64> = self.pictures.values().map(|p| p.seen).collect();
            seen.sort_unstable();
            let old = seen[PICTURES / 4].min(now.saturating_sub(2));
            self.pictures.retain(|_, p| p.seen > old);
        }
        let k = self.pictures.entry(key).or_default();
        k.seen = now;
        let model = match shelf::model(ctx, design, &row.look) {
            Load::Ready(m) => m,
            Load::Building => return k.tex.as_ref().map_or(Picture::Waiting, |t| Picture::Ready(t.id())),
            Load::Nothing => return Picture::Nothing,
        };
        let want: Drawn = (px, bg, design.clone());
        if let Some((what, rx)) = &k.wait
            && let Ok(img) = rx.try_recv()
        {
            match &mut k.tex {
                Some(tex) => tex.set(img, TextureOptions::LINEAR),
                None => k.tex = Some(ctx.load_texture("hardware", img, TextureOptions::LINEAR)),
            }
            k.drawn = Some(what.clone());
            k.wait = None;
        }
        if k.drawn.as_ref() != Some(&want) && k.wait.as_ref().is_none_or(|w| w.0 != want) {
            let (tx, rx) = mpsc::channel();
            let c = ctx.clone();
            shelf::later(move || {
                // (Dropped when another was asked for since.)
                let _ = tx.send(shelf::render(px, ppp * shadow, Some(&model), shelf::pose(&model), bg));
                c.request_repaint();
            });
            k.wait = Some((want, rx));
        }
        k.tex.as_ref().map_or(Picture::Waiting, |t| Picture::Ready(t.id()))
    }
}

/// `PLOCEUS_ACT`: `part-details:1` opens that line's page, `locate:2` shows a line on the model.
pub fn act(app: &mut App, name: &str, arg: &str, now: f64) {
    match name {
        "part-details" => {
            open(app, arg.parse().unwrap_or(0), now);
        }
        _ => locate(app, arg.parse().unwrap_or(0)),
    }
}

// ---------------------------------------------------------------- in the 3D view

/// The design's bought parts as last put together for the 3D view.
#[derive(Default)]
pub struct Bought {
    kind: Option<ModelKind>,
    /// By line, and None until its model is there.
    lines: Vec<Option<Vec<(&'static str, FieldSurface)>>>,
    /// The lines that are lit, and each of them so.
    lit: (Vec<usize>, Vec<(usize, Vec<(&'static str, FieldSurface)>)>),
    /// What each line's is a copy of, to be pointed at.
    models: Vec<Option<Arc<Model>>>,
}

/// Whether anything bought has a place to be drawn at.
pub fn has_placed(b: &crate::real::Build) -> bool {
    b.hardware.iter().any(|h| h.line.design.is_some() && !h.line.placed.is_empty())
}

impl Bought {
    /// Each line's things where they go, by the part they are in; some lines' `lit`, some hidden.
    /// Those still being built join when they are ready.
    pub fn surfaces(&mut self, device: &egui_wgpu::wgpu::Device, ctx: &egui::Context, kind: ModelKind, b: &crate::real::Build, lit: (&[usize], Color32), hidden: impl Fn(usize) -> bool) -> Vec<(&'static str, FieldSurface)> {
        if self.kind != Some(kind) {
            *self = Bought { kind: Some(kind), lines: b.hardware.iter().map(|h| h.line.placed.is_empty().then(Vec::new)).collect(), lit: Default::default(), models: vec![None; b.hardware.len()] };
        }
        let model = |i: usize| b.hardware[i].line.design.as_deref().map_or(Load::Nothing, |d| shelf::model(ctx, d, &b.hardware[i].line.look));
        // (All there: the usual frame does no more than this.)
        for i in 0..self.lines.len() {
            if self.lines[i].is_none() {
                match model(i) {
                    Load::Ready(m) => {
                        self.lines[i] = Some(placed(device, &b.hardware[i].line, &m, None));
                        self.models[i] = Some(m);
                    }
                    Load::Building => {}
                    Load::Nothing => self.lines[i] = Some(vec![]),
                }
            }
        }
        let (lit, color) = lit;
        if self.lit.0 != lit {
            let mut all = vec![];
            for &i in lit {
                if let Load::Ready(m) = model(i) {
                    all.push((i, placed(device, &b.hardware[i].line, &m, Some(color))));
                }
            }
            self.lit = (lit.to_vec(), all);
        }
        let lines = self.lines.iter().enumerate().filter(|(i, _)| !hidden(*i) || lit.contains(i));
        lines
            .flat_map(|(i, s)| match self.lit.1.iter().find(|l| l.0 == i) {
                Some((_, s)) => s.as_slice(),
                _ => s.as_deref().unwrap_or_default(),
            })
            .cloned()
            .collect()
    }
}

impl Bought {
    /// The line whose thing a ray meets first, and how far off. `at`: how a part is turned and moved
    /// where what is in it is there to be met. What is past `clip` is cut away.
    pub fn hit(&self, b: &crate::real::Build, at: impl Fn(&str) -> Option<(glam::Quat, Vec3)>, hidden: impl Fn(usize) -> bool, clip: Option<(Vec3, f32)>, (o, d): (Vec3, Vec3)) -> Option<(usize, f32)> {
        let v = |p: ploceus_geom::Vec3| vec3(p.x as f32, p.y as f32, p.z as f32);
        let mut best: Option<(usize, f32)> = None;
        for (i, m) in self.models.iter().enumerate().filter(|(i, _)| !hidden(*i)) {
            let (Some(m), Some(h)) = (m, b.hardware.get(i)) else { continue };
            let (mid, reach) = ((m.lo + m.hi) / 2.0, (m.hi - m.lo).length() / 2.0);
            for (part, f) in &h.line.placed {
                let Some((rot, off)) = at(part) else { continue };
                // (The ray as the thing itself has it. Most are nowhere near it.)
                let (turn, from) = (Mat3::from_quat(rot) * Mat3::from_cols(v(f.x), v(f.y), v(f.z)), rot * v(f.origin) + off);
                let (o, d) = (turn.transpose() * (o - from), turn.transpose() * d);
                if (mid - o).cross(d).length() > reach * d.length() {
                    continue;
                }
                for t in &m.tris {
                    let (e1, e2) = (t.p[1] - t.p[0], t.p[2] - t.p[0]);
                    let p = d.cross(e2);
                    let det = e1.dot(p);
                    if det.abs() < 1e-9 {
                        continue;
                    }
                    let s = o - t.p[0];
                    let u = s.dot(p) / det;
                    let q = s.cross(e1);
                    let w = d.dot(q) / det;
                    let dist = e2.dot(q) / det;
                    if u < 0.0 || w < 0.0 || u + w > 1.0 || dist <= 0.0 || best.is_some_and(|b| b.1 <= dist) {
                        continue;
                    }
                    if clip.is_none_or(|(n, k)| (turn * (o + d * dist) + from).dot(n) <= k) {
                        best = Some((i, dist));
                    }
                }
            }
        }
        best
    }
}

/// A line's things in place, all of them in `color` if there is one.
fn placed(device: &egui_wgpu::wgpu::Device, l: &ploceus_eval::hardware::Line, m: &Arc<Model>, color: Option<Color32>) -> Vec<(&'static str, FieldSurface)> {
    let v = |p: ploceus_geom::Vec3| vec3(p.x as f32, p.y as f32, p.z as f32);
    let mut by_part: Vec<(&'static str, Vec<(Vec3, Vec3, Color32)>)> = vec![];
    for (part, f) in &l.placed {
        let name = crate::real::intern(part);
        let at = by_part.iter().position(|p| p.0 == name).unwrap_or_else(|| {
            by_part.push((name, vec![]));
            by_part.len() - 1
        });
        let (o, r) = (v(f.origin), Mat3::from_cols(v(f.x), v(f.y), v(f.z)));
        for t in &m.tris {
            by_part[at].1.extend((0..3).map(|k| (o + r * t.p[k], r * t.n[k], color.unwrap_or(m.mats[t.m].srgb))));
        }
    }
    by_part.into_iter().map(|(n, v)| (n, FieldSurface::new(device, v.into_iter()))).collect()
}

/// Where these lines' things are, as a box: their places, and how far each reaches.
pub fn bounds(b: &crate::real::Build, lines: &[usize]) -> Option<(Vec3, Vec3)> {
    lines.iter().filter_map(|&l| reach(&b.hardware.get(l)?.line)).reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
}

fn reach(l: &ploceus_eval::hardware::Line) -> Option<(Vec3, Vec3)> {
    let reach = l.dims.iter().filter(|d| ploceus_eval::catalog::unit(&d.0) == "mm").map(|d| d.1 as f32).fold(4.0, f32::max).min(200.0);
    l.placed.iter().map(|(_, f)| vec3(f.origin.x as f32, f.origin.y as f32, f.origin.z as f32)).map(|p| (p - reach, p + reach)).reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
}

/// Open what a `hardware` line buys, in the parts menu.
pub fn open(app: &mut App, line: usize, now: f64) {
    let rows = app.current().map(|p| p.model).and_then(crate::real::get).map(|b| bought(&b)).unwrap_or_default();
    if let Some(r) = rows.iter().find(|r| !r.nut && r.lines.contains(&line)) {
        app.editor.tab = "model";
        app.editor.model.open_bought(r, now);
    }
}

/// Show a line's things in the 3D view, the parts round them faint.
pub fn locate(app: &mut App, line: usize) {
    app.editor.tab = "model";
    app.editor.model.spot(Some(line));
}

// ---------------------------------------------------------------- rows

/// A bought thing of the design, as the Assembly tab, the parts menu and its details show it.
#[derive(Clone)]
pub struct Row {
    /// Which `hardware` line it is.
    pub line: usize,
    /// The same from one build to the next, as far as the line is.
    pub key: &'static str,
    pub words: String,
    pub name: String,
    /// The name without its size, and the size: "Hex head bolt" and "M4 × 70 mm".
    pub short: String,
    pub spec: String,
    /// Screw, nut, motor, …
    pub kind: String,
    /// The nuts its line's screws need, which no line buys.
    pub nut: bool,
    /// Every line that buys the same, and the reference parts that stand for them (`bought`).
    pub lines: Vec<usize>,
    pub parts: Vec<&'static str>,
    /// Those of them its line says are the thing (`as [body, shaft]`).
    pub drawn: Vec<&'static str>,
    /// What to picture of those: the pieces of one, or one of several alike (four wheels in their
    /// places round a car are four dots).
    pub one: Vec<&'static str>,
    pub qty: u32,
    design: Option<String>,
    look: Vec<(String, String)>,
    dims: Vec<(String, f64)>,
    /// The reference part that stands for it, and the holes it goes in.
    pub part: Option<&'static str>,
    pub at: Vec<(String, String)>,
    pub note: Option<String>,
    /// Its words did not say which kind.
    assumed: bool,
    /// What the build says of it, once each.
    found: Vec<String>,
    source: Option<String>,
    /// Its page on the web, where the design gives one.
    pub page: Option<String>,
    /// What else the design says of it: voltage, 12 V.
    pub specs: Vec<(String, String)>,
    /// Problems on its line: error, message and fix.
    problems: Vec<(bool, String, Option<String>)>,
    /// It can be shown where it goes.
    pub placed: bool,
}

impl Row {
    /// How many of it these parts have: those that stand for it, or that it goes in.
    pub fn among(&self, b: Option<&crate::real::Build>, parts: &[&str]) -> usize {
        let drawn = self.parts.iter().filter(|p| parts.contains(*p)).count();
        if drawn > 0 || self.nut {
            return drawn.div_ceil(self.one.len().max(1));
        }
        let placed = |i: &usize| b.and_then(|b| b.hardware.get(*i)).map_or(0, |h| h.line.placed.iter().filter(|(p, _)| parts.contains(&p.as_str())).count());
        self.lines.iter().map(placed).sum()
    }
}

pub fn rows(b: &crate::real::Build) -> Vec<Row> {
    let mut nth: HashMap<&str, usize> = HashMap::new();
    b.hardware
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let l = &h.line;
            let n = nth.entry(&l.words).or_default();
            *n += 1;
            let name = l.title.as_deref().map_or_else(|| crate::model_view::pretty(&l.words), |t| american(t).into_owned());
            let own = l.title.is_none() || l.named;
            let (short, spec) = if own { own_name(&name) } else { name_and_size(&name) };
            let drawn: Vec<&'static str> = l.drawn.iter().map(|p| crate::real::intern(p)).collect();
            let one = drawn[..if l.each { drawn.len().min(1) } else { drawn.len() }].to_vec();
            Row {
                line: i,
                key: crate::real::intern(&format!("hardware:{}:{n}", l.words)),
                words: l.words.clone(),
                name,
                short,
                spec,
                kind: l.kind.clone(),
                nut: false,
                lines: vec![i],
                parts: l.part.iter().map(|p| crate::real::intern(p)).chain(drawn.iter().copied()).collect(),
                qty: l.count,
                design: if drawn.is_empty() { l.design.clone() } else { Some(shelf::drawn(b, &one)) },
                look: l.look.clone(),
                dims: l.dims.clone(),
                part: l.part.as_deref().map(crate::real::intern).or(drawn.first().copied()),
                drawn,
                one,
                at: l.at.clone(),
                note: l.note.as_deref().map(|n| american(n).into_owned()),
                assumed: l.title.is_some() && l.assumed,
                found: l.found.iter().map(|f| american(f).into_owned()).collect(),
                source: l.source.clone(),
                page: l.page.clone(),
                specs: l.specs.iter().map(|(k, v)| (american(k).into_owned(), v.clone())).collect(),
                problems: h.diags.iter().filter_map(|&k| b.diags.get(k)).map(|d| (d.error, d.message.clone(), d.fix.clone())).collect(),
                placed: l.design.is_some() && !l.placed.is_empty(),
            }
        })
        .collect()
}

/// What there is to buy: the lines that buy the same thing as one, and the nuts that go with
/// screws and have no line.
pub fn bought(b: &crate::real::Build) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    let mut add = |r: Row| match out.iter_mut().find(|o| o.name == r.name) {
        Some(o) => {
            o.qty += r.qty;
            o.lines.extend(r.lines);
            o.parts.extend(r.parts);
            o.drawn.extend(r.drawn);
            o.problems.extend(r.problems);
            o.at.extend(r.at);
            for f in r.found {
                if !o.found.contains(&f) {
                    o.found.push(f);
                }
            }
            o.source = o.source.take().or(r.source);
            o.page = o.page.take().or(r.page);
            for s in r.specs {
                if !o.specs.iter().any(|t| t.0.eq_ignore_ascii_case(&s.0)) {
                    o.specs.push(s);
                }
            }
            o.placed |= r.placed;
        }
        None => out.push(r),
    };
    for (r, h) in rows(b).into_iter().zip(&b.hardware) {
        let nuts = h.line.nuts.as_ref().map(|(design, at)| {
            let d = h.line.dims.iter().find(|d| d.0 == "diameter").map_or(String::new(), |d| format!("M{}", crate::assemble::plan::num(d.1)));
            Row {
                key: crate::real::intern(&format!("nut:{d}")),
                words: format!("{d} nut"),
                name: format!("Nut {d}"),
                short: "Nut".into(),
                spec: d,
                kind: "nut".into(),
                nut: true,
                parts: vec![],
                drawn: vec![],
                one: vec![],
                part: None,
                qty: at.len() as u32,
                design: Some(design.clone()),
                look: vec![],
                dims: vec![],
                note: None,
                assumed: false,
                found: vec![],
                source: None,
                page: None,
                specs: vec![],
                problems: vec![],
                placed: false,
                ..r.clone()
            }
        });
        add(r);
        nuts.into_iter().for_each(&mut add);
    }
    out
}

/// A name the design gives a thing in two, its words kept in their order: "V-slot 2040, cut to
/// 500 mm" is a "V-slot 2040", "cut to 500 mm", and "Bearing spacer 8 x 10 x 7 mm" a "Bearing
/// spacer".
fn own_name(name: &str) -> (String, String) {
    let mut deep = 0;
    let comma = name.char_indices().find(|(_, c)| {
        deep += (*c == '(') as i32 - (*c == ')') as i32;
        *c == ',' && deep == 0
    });
    if let Some((i, _)) = comma {
        return (name[..i].trim().into(), name[i + 1..].trim().into());
    }
    let words: Vec<&str> = name.split_whitespace().collect();
    let size = |w: &str| matches!(w, "mm" | "in" | "x" | "×") || w.starts_with(|c: char| c.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_digit() || ".x×/m".contains(c));
    let from = words.iter().rposition(|w| !size(w)).map_or(0, |i| i + 1);
    let sized = words[from..].iter().any(|w| w.contains("mm") || matches!(*w, "in" | "x" | "×"));
    let digit = words.get(from).is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit()));
    match from > 0 && sized && digit {
        true => (words[..from].join(" "), words[from..].join(" ")),
        // (A comma in brackets is no place to part it.)
        false if name.contains(',') => (name.into(), String::new()),
        false => name_and_size(name),
    }
}

/// A thing's title in two: "Hex head bolt, part threaded M4x70" is a "Hex head bolt" of
/// "M4 × 70 mm, part threaded".
fn name_and_size(title: &str) -> (String, String) {
    let words: Vec<&str> = title.split_whitespace().collect();
    let sized = |w: &str| w == "mm" || w.chars().any(|c| c.is_ascii_digit());
    let mut from = words.len();
    while from > 1 && sized(words[from - 1]) {
        from -= 1;
    }
    let mut size = words[from..].to_vec();
    // (The motor N20 N20-HPCB is an N20-HPCB.)
    if size.len() > 1 && size[size.len() - 1].starts_with(size[size.len() - 2]) {
        size.remove(size.len() - 2);
    }
    let size = size
        .iter()
        .map(|w| match w.strip_prefix('M').and_then(|r| r.split_once('x')) {
            Some((d, l)) if d.parse::<f64>().is_ok() && l.parse::<f64>().is_ok() => format!("M{d} × {l} mm"),
            _ => w.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ");
    let name = words[..from].join(" ");
    let (name, more) = name.split_once(',').map_or((name.as_str(), ""), |(a, b)| (a, b.trim()));
    (name.to_string(), [size.as_str(), more].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(", "))
}

/// A picture in `r`, or what stands for it.
pub(crate) fn paint_picture(ui: &Ui, pic: Picture, r: Rect, t: &Theme) {
    let p = ui.painter();
    match pic {
        Picture::Ready(tex) => {
            p.image(tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        Picture::Waiting => widgets::spinner(ui, r.center(), 20.0, t.muted),
        Picture::Nothing => icons::paint(p, icons::icon(icons::PACKAGE).stroke(1.2), r.center(), 40f32.min(r.height() * 0.7), t.muted),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_eval::catalog::{self, Item};

    #[test]
    fn a_screw_is_pointed_at_where_its_line_puts_it_and_has_its_own_page() {
        use crate::model_view::menu::Place;
        let b = crate::real::build("printer { material: PETG }\npart plate { body = box(40, 20, h: 5)\n holes = cut hole(M3 clearance) on body.top at [{x: -10}, {x: 10}] through }\nhardware M3x12 pan x2 at plate.holes\n", std::path::Path::new("h.weave"));
        let placed: Vec<Vec3> = b.hardware[0].line.placed.iter().map(|(_, f)| vec3(f.origin.x as f32, f.origin.y as f32, f.origin.z as f32)).collect();
        assert_eq!(placed.len(), 2, "{}", b.digest);
        // (A flat square of 4 mm stands for its head.)
        let p = [vec3(-2.0, -2.0, 0.0), vec3(2.0, -2.0, 0.0), vec3(2.0, 2.0, 0.0), vec3(-2.0, 2.0, 0.0)];
        let tri = |a: usize, b: usize, c: usize| shelf::Tri { p: [p[a], p[b], p[c]], n: [Vec3::Z; 3], m: 0 };
        let model = Model { tris: vec![tri(0, 1, 2), tri(0, 2, 3)], mats: vec![], lo: p[0], hi: p[2] };
        let all = Bought { models: vec![Some(Arc::new(model))], ..Default::default() };
        let down = |x: f32| (vec3(x, placed[0].y + 0.3, 100.0), vec3(0.0, 0.0, -1.0));
        let there = |_: &str| Some((glam::Quat::IDENTITY, Vec3::ZERO));
        for at in &placed {
            let (line, far) = all.hit(&b, there, |_| false, None, down(at.x + 0.5)).unwrap();
            assert!(line == 0 && (far - (100.0 - at.z)).abs() < 0.01, "{far}");
        }
        assert!(all.hit(&b, there, |_| false, None, down(0.0)).is_none());
        // Moved with its part, gone with it, hidden, and cut away.
        assert!(all.hit(&b, |_| Some((glam::Quat::IDENTITY, Vec3::X * 50.0)), |_| false, None, down(placed[0].x + 50.0)).is_some());
        assert!(all.hit(&b, |_| None, |_| false, None, down(placed[0].x)).is_none());
        assert!(all.hit(&b, there, |_| true, None, down(placed[0].x)).is_none());
        assert!(all.hit(&b, there, |_| false, Some((Vec3::Z, placed[0].z - 1.0)), down(placed[0].x)).is_none());
        let rows = bought(&b);
        let at = Place::bought(&rows[0]);
        assert_eq!((at.item, at.part), (Some(rows[0].key), None));
        assert_eq!(at.back(), Place::default());
        assert_eq!((rows[0].among(Some(&b), &["plate"]), rows[0].among(Some(&b), &["lid"])), (2, 0));
    }

    #[test]
    fn a_title_is_a_name_and_a_size() {
        for (title, name, size) in [
            ("Hex head bolt, part threaded M4x70", "Hex head bolt", "M4 × 70 mm, part threaded"),
            ("Micro metal gear motor, N20 N20-HPCB", "Micro metal gear motor", "N20-HPCB"),
            ("Nylon insert lock nut M4", "Nylon insert lock nut", "M4"),
            ("Safety eye 6 mm", "Safety eye", "6 mm"),
            ("Rubber feet", "Rubber feet", ""),
            ("608", "608", ""),
        ] {
            assert_eq!(name_and_size(title), (name.to_string(), size.to_string()));
        }
    }

    #[test]
    fn a_name_the_design_gives_keeps_its_order() {
        for (title, name, size) in [
            ("V-slot extrusion 2040, cut to 500 mm", "V-slot extrusion 2040", "cut to 500 mm"),
            ("Bearing spacer 8 x 10 x 10 mm", "Bearing spacer", "8 x 10 x 10 mm"),
            ("40 x 24 mm skate wheel, 608 seats", "40 x 24 mm skate wheel", "608 seats"),
            ("M2 x 8 screw (servo ears, in the bags)", "M2 x 8 screw (servo ears, in the bags)", ""),
            ("Rubber wheel 80mm", "Rubber wheel", "80mm"),
            ("Rotary encoder PEC11R-1N", "Rotary encoder", "PEC11R-1N"),
            ("Display board OLED-1.3-128x64-938", "Display board", "OLED-1.3-128x64-938"),
            ("Coil-over shock", "Coil-over shock", ""),
        ] {
            assert_eq!(own_name(title), (name.to_string(), size.to_string()));
        }
    }

    #[test]
    fn wheels_that_are_alike_are_pictured_as_one_and_a_shock_in_all_its_pieces() {
        let src = "part deck material PETG { b = box(200, 80, h: 10) }\nfor i in 1..4 { part wheel[i] bought \"Wheel, 40 mm\" { t = cylinder(d: 40, h: 10) at {x: 60*i, y: 100} } }\npart body bought \"Shock\" { b = cylinder(d: 10, h: 30) at {x: 0, y: -80} }\npart rod bought \"Shock\" { b = cylinder(d: 4, h: 20) at {x: 0, y: -80, z: 30} }\n";
        let b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        let of = |name: &str| bought(&b).into_iter().find(|r| r.short == name).map(|r| (r.qty, r.drawn.len(), r.one)).unwrap();
        assert_eq!(of("Wheel"), (4, 4, vec!["wheel1"]));
        assert_eq!(of("Shock"), (1, 2, vec!["body", "rod"]));
    }

    #[test]
    fn a_model_is_coloured_by_what_it_is_made_of() {
        let ctx = egui::Context::default();
        let e = catalog::named("lock_nut").unwrap();
        let it = Item::shown(e, None).unwrap();
        let m = loop {
            match shelf::model(&ctx, &it.design(), &e.look()) {
                Load::Ready(m) => break m,
                Load::Building => std::thread::sleep(std::time::Duration::from_millis(5)),
                Load::Nothing => panic!("no model"),
            }
        };
        assert_eq!(m.mats.len(), 2, "steel and nylon");
        let img = shelf::render([200, 120], 1.0, Some(&m), shelf::pose(&m), Color32::TRANSPARENT);
        assert!(img.pixels().iter().any(|p| p.a() == 255) && img.pixels()[0] == Color32::TRANSPARENT, "the part, on nothing");
    }
}
