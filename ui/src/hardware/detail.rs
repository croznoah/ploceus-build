//! What a bought part's window says of it: its sizes, where it goes in the design, what the build
//! found and where the numbers are from. And the part itself, to turn there.

use std::sync::{Arc, mpsc};

use glam::Vec3;

use super::{Row, shelf};
use crate::app::App;
use crate::cells::Cell;
use crate::data::ModelKind;
use crate::icons;
use crate::model_view::{UNITS, length_text, pretty, trimmed};
use crate::real::Build;

/// A bought part in 3D, once it is built.
pub struct Solid {
    pub key: &'static str,
    job: Option<mpsc::Receiver<Option<Build>>>,
    pub made: Option<(ModelKind, Arc<Build>)>,
    /// When it was asked for, then when it was there.
    pub since: f64,
}

impl Solid {
    pub fn start(ctx: &egui::Context, row: &Row, b: Option<&Build>) -> Solid {
        // (One that is parts of the design is there already.)
        if let Some(p) = b.and_then(|b| crate::real::Part::joined(row.drawn.iter().filter_map(|p| b.part(p)))) {
            let kind = crate::real::register(Build { parts: vec![p], ..Build::empty() });
            return Solid { key: row.key, job: None, made: crate::real::get(kind).map(|b| (kind, b)), since: ctx.input(|i| i.time) };
        }
        let job = row.design.clone().map(|design| {
            let (tx, rx) = mpsc::channel();
            let (look, c) = (row.look.clone(), ctx.clone());
            shelf::later(move || {
                let made = std::panic::catch_unwind(|| crate::real::bought(&design, &look)).ok().flatten();
                let _ = tx.send(made);
                c.request_repaint();
            });
            rx
        });
        Solid { key: row.key, job, made: None, since: ctx.input(|i| i.time) }
    }

    pub fn poll(&mut self, now: f64) {
        match self.job.as_ref().map(|rx| rx.try_recv()) {
            None | Some(Err(mpsc::TryRecvError::Empty)) => return,
            Some(Ok(Some(b))) => {
                let kind = crate::real::register(b);
                self.made = crate::real::get(kind).map(|b| (kind, b));
            }
            Some(_) => {}
        }
        (self.job, self.since) = (None, now);
    }

    /// There is something to turn, or there will be.
    pub fn any(&self) -> bool {
        self.job.is_some() || self.made.is_some()
    }

    /// Let go of it, and of what it had on the GPU.
    pub fn forget(self, app: &mut App) {
        if let Some((kind, _)) = self.made {
            app.forget_model(kind);
        }
    }
}

/// Where it is seen from: the side its picture is.
pub fn side(p: &crate::real::Part) -> Vec3 {
    shelf::side(p.hi - p.lo).transpose() * Vec3::Z
}

/// Its name as its card has it, in one.
pub fn title(row: &Row) -> String {
    if row.spec.is_empty() { row.short.clone() } else { format!("{} {}", row.short, row.spec) }
}

/// How many, where they go, and what the build says of them.
pub fn facts(row: &Row) -> Vec<Cell> {
    let mut out = vec![Cell::new(format!("{} {}", row.qty, if row.qty == 1 { "piece" } else { "pieces" })).icon(icons::BOXES).sub("Quantity")];
    let mut places: Vec<String> = vec![];
    for p in row.at.iter().map(|(part, f)| if f.is_empty() { pretty(part) } else { format!("{} › {}", pretty(part), pretty(f)) }).chain(row.parts.iter().filter(|p| !row.drawn.contains(p)).map(|p| pretty(p))) {
        if !places.contains(&p) {
            places.push(p);
        }
    }
    if !row.drawn.is_empty() {
        out.push(Cell::new(row.drawn.iter().map(|p| pretty(p)).collect::<Vec<_>>().join(", ")).icon(icons::BOXES).sub("Drawn as"));
    }
    if row.drawn.is_empty() || !places.is_empty() {
        out.push(Cell::new(if places.is_empty() { "Not placed on a part".into() } else { places.join(", ") }).icon(icons::LOCATE_FIXED).sub("Goes in"));
    }
    // (Of one not placed it says only that.)
    for f in row.found.iter().filter(|f| !f.starts_with('(')) {
        out.push(Cell::new(plain(f)).icon(icons::CIRCLE_CHECK).sub("The build found"));
    }
    if row.assumed {
        out.push(Cell::new(format!("Taken as the usual one for “{}”", row.words)).icon(icons::CIRCLE_HELP).sub("Kind"));
    }
    if let Some(n) = &row.note {
        out.push(Cell::new(plain(n)).icon(icons::MESSAGE_SQUARE_TEXT).sub("Note"));
    }
    out
}

/// Its sizes from the catalogue, lengths in the unit picked.
pub fn sizes(row: &Row, unit: usize) -> Vec<Cell> {
    let one = |(name, v): &(String, f64)| {
        let (text, (number, sign)) = (label(name), value(name, *v, unit));
        Cell::new(number).unit(sign).icon(icon_for(&text, ploceus_eval::catalog::unit(name))).tip(if text.len() > 16 { text.as_str() } else { "" }).sub(text)
    };
    row.dims.iter().map(one).collect()
}

/// Where those are from, and its page on the web.
pub fn from(row: &Row) -> Option<(Cell, Option<String>)> {
    let (url, text) = source(row.source.as_ref()?);
    let site = url.map(|u| u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u).trim_start_matches("www.")).unwrap_or("Source");
    Some((Cell::new(plain(&text)).icon(if url.is_some() { icons::GLOBE } else { icons::FILE_TEXT }).sub(site), url.map(String::from)))
}

/// Problems on its line: whether an error, what is wrong, and what to do.
pub fn problems(row: &Row) -> Vec<(bool, String, String)> {
    row.problems.iter().map(|(error, msg, fix)| (*error, plain(msg), fix.as_deref().map(plain).unwrap_or_default())).collect()
}

/// A size's name in full: `head d` → "Head diameter".
fn label(name: &str) -> String {
    let name = name.strip_suffix(" n").or(name.strip_suffix(" kg")).unwrap_or(name);
    let words: Vec<&str> = name
        .split(' ')
        .map(|w| match w {
            "d" => "diameter",
            "l" => "length",
            "h" | "z" => "height",
            "w" => "width",
            "t" => "thickness",
            "r" => "radius",
            "c" => "chamfer",
            "x" | "dx" => "X",
            "y" | "dy" => "Y",
            "min" => "minimum",
            "max" => "maximum",
            "cbore" => "counterbore",
            "csk" => "countersink",
            "cs" => "cross-section",
            "od" => "outside",
            "id" => "inside",
            "tpi" => "threads per inch",
            "nx" => "slots across",
            "ny" => "slots up",
            "pcb" => "PCB",
            "usb" => "USB",
            "gpio" => "GPIO",
            w => w,
        })
        .collect();
    pretty(&words.join(" "))
}

fn icon_for(label: &str, unit: &str) -> &'static str {
    let l = label.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| l.contains(w));
    match unit {
        "N" | "kg" | "N/mm" | "N mm" => return icons::WEIGHT,
        "deg" => return icons::DRAFTING_COMPASS,
        "" => return if has(&["teeth"]) { icons::COG } else { icons::HASH },
        _ => {}
    }
    if has(&["diameter", "outside", "inside", "bore", "circle", "radius"]) {
        icons::DIAMETER
    } else if has(&["height", "thickness", "depth"]) {
        icons::MOVE_VERTICAL
    } else if l == "pitch" || has(&["thread", "lead"]) {
        icons::SCREW
    } else if has(&["length", "width", "pitch", "span", "spacing", "travel", "stroke"]) {
        icons::MOVE_HORIZONTAL
    } else if has(&["drive", "torx"]) {
        icons::WRENCH
    } else {
        icons::RULER
    }
}

/// A value in the unit picked: lengths in it, the rest in their own.
fn value(name: &str, v: f64, unit: usize) -> (String, &'static str) {
    match ploceus_eval::catalog::unit(name) {
        // (A size from a sheet can have a third decimal; what is measured is cut to two.)
        "mm" if unit == 0 => (trimmed(format!("{v:.3}")), "mm"),
        "mm" => (length_text(v as f32, unit), UNITS[unit].0),
        "deg" => (trimmed(format!("{v:.2}")), "°"),
        u => (trimmed(format!("{v:.2}")), u),
    }
}

/// Web address and what it is of, from a source as the catalogue has it.
fn source(s: &str) -> (Option<&str>, String) {
    let url = s.split_whitespace().find(|w| w.starts_with("https://") || w.starts_with("http://")).map(|u| u.trim_end_matches([',', ';', ')', '.']));
    let text = url.map_or(s, |u| s.split(u).next().unwrap_or(s)).trim().trim_end_matches([',', ';', '(', ':']).trim();
    (url, if text.is_empty() { "Open the source page".into() } else { text.to_string() })
}

/// The build's words without the marks round code.
fn plain(s: &str) -> String {
    let s = s.replace('`', "");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_named_in_full() {
        assert_eq!(label("head d"), "Head diameter");
        assert_eq!(label("static load n"), "Static load");
        assert_eq!(value("outside", 22.0, 0), ("22".into(), "mm"));
        assert_eq!(value("outside", 25.4, 3), ("1".into(), "in"));
        assert_eq!(value("load n", 3650.0, 3), ("3650".into(), "N"));
        assert_eq!(source("ISO 4762:2004 Table 1, https://www.iso.org/a.pdf"), (Some("https://www.iso.org/a.pdf"), "ISO 4762:2004 Table 1".into()));
    }
}
