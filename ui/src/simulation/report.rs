//! Export report: what the checks say, on paper, with a picture of the design as it was turned to.
//! It goes with the other exports (`exports::record`), and is made again only from here: it says what
//! was solved, not only what the design is.
use super::*;
use answers::Status;
use ploceus_drawing::{Anchor, Mark, Picture};

use crate::exports::record::{self, Kind, Record};

/// A4, upright, and what is left free at its sides.
const PAGE: (f64, f64) = (210., 297.);
const SIDE: f64 = 18.;
const FOOT: f64 = PAGE.1 - 20.;

const INK: [u8; 3] = [0x1b, 0x1d, 0x22];
const SOFT: [u8; 3] = [0x62, 0x67, 0x70];
const RULE: [u8; 3] = [0xe2, 0xe4, 0xe8];
const GROUND: [u8; 3] = [0xf5, 0xf6, 0xf8];

/// The colour of an answer, and of what is under it.
fn tint(s: Status) -> ([u8; 3], [u8; 3]) {
    match s {
        Status::Fail | Status::Error => ([0xb4, 0x2b, 0x25], [0xfb, 0xe6, 0xe4]),
        Status::Warning => ([0x8a, 0x5a, 0x00], [0xfb, 0xef, 0xd4]),
        Status::Pass => ([0x1c, 0x73, 0x42], [0xdf, 0xf3, 0xe6]),
        Status::Measured | Status::NotTested => (SOFT, GROUND),
    }
}

/// Pages as they fill up.
struct Sheet {
    pages: Vec<Vec<Mark>>,
    y: f64,
}

impl Sheet {
    /// Room for `h` more, on another page if there is none on this one.
    fn room(&mut self, h: f64) {
        if self.y + h > FOOT {
            self.pages.push(vec![]);
            self.y = 24.;
        }
    }

    fn add(&mut self, m: Mark) {
        self.pages.last_mut().expect("a page").push(m);
    }

    fn text(&mut self, x: f64, y: f64, s: &str, size: f64, bold: bool, color: [u8; 3]) {
        self.add(Mark::Text { x, y, s: s.into(), size, anchor: Anchor::Start, bold, color });
    }

    fn rule(&mut self) {
        let y = self.y;
        self.add(Mark::Line { from: (SIDE, y), to: (PAGE.0 - SIDE, y), width: 0.2, color: RULE });
    }

    /// Text over as many lines as it takes.
    fn words(&mut self, x: f64, wide: f64, s: &str, size: f64, bold: bool, color: [u8; 3]) {
        for l in lines(s, size, bold, wide) {
            self.room(size * 1.4);
            self.y += size * 1.4;
            let y = self.y - size * 0.3;
            self.text(x, y, &l, size, bold, color);
        }
    }

    fn heading(&mut self, s: &str) {
        self.room(34.);
        self.y += 15.;
        let y = self.y;
        self.text(SIDE, y, s, 5., true, INK);
        self.y += 4.;
    }

    /// A line of a list: how it went, what it is, and what there is to say of it.
    fn row(&mut self, chip: &str, of: Status, title: &str, says: &str) {
        const CHIP: f64 = 27.;
        let (x, wide) = (SIDE + CHIP, PAGE.0 - 2. * SIDE - CHIP);
        let (a, b) = (lines(title, 3.6, true, wide), lines(says, 3.3, false, wide));
        self.room(6. + 5. * a.len() as f64 + 4.6 * b.len() as f64);
        self.rule();
        let (ink, under) = tint(of);
        let (y, w) = (self.y, ploceus_drawing::text_width(chip, 2.9, true) + 5.);
        self.add(Mark::Fill { x: SIDE, y: y + 2.6, w, h: 5.2, round: 2.6, color: under });
        self.text(SIDE + 2.5, y + 6.25, chip, 2.9, true, ink);
        self.y += 1.4;
        self.words(x, wide, title, 3.6, true, INK);
        self.words(x, wide, says, 3.3, false, SOFT);
        self.y += 2.6;
    }
}

/// `s` in lines no wider than `wide`.
fn lines(s: &str, size: f64, bold: bool, wide: f64) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let fits = |s: &str| ploceus_drawing::text_width(s, size, bold) <= wide;
    for w in s.split_whitespace() {
        match out.last_mut() {
            Some(l) if fits(&format!("{l} {w}")) => *l = format!("{l} {w}"),
            _ => out.push(w.into()),
        }
        // (A word longer than a line is cut.)
        while let Some(l) = out.last().filter(|l| !fits(l)).cloned() {
            let n = (1..l.chars().count()).rev().find(|n| fits(&l.chars().take(*n).collect::<String>())).unwrap_or(1);
            out.pop();
            out.push(l.chars().take(n).collect());
            out.push(l.chars().skip(n).collect());
        }
    }
    out
}

/// The view as it is, without what is over it: on white, for paper.
pub(super) fn picture(app: &mut App, view: &View, free: Rect, rect: Rect) -> Option<Picture> {
    let rs = app.rs.clone()?;
    let scene = view.last.clone()?.bare();
    let k = scene.size[0] as f32 / rect.width();
    let crop = Rect::from_min_max(((free.min - rect.min) * k).to_pos2(), ((free.max - rect.min) * k).to_pos2());
    // (All of what is in the view, whatever the window is, and more at its sides.)
    let (w, h) = (PAGE.0 - 2. * SIDE, 96.);
    let fit = (crop.width() / w as f32).max(crop.height() / h as f32);
    let crop = Rect::from_center_size(crop.center(), vec2(w as f32, h as f32) * fit);
    let size = [1740, (1740. * h / w).round() as u32];
    let img = app.renderer.as_mut()?.capture(&rs, &scene, crop, size)?;
    // (What is seen through is premultiplied.)
    let rgb = img.pixels().flat_map(|p| [0, 1, 2].map(|i| (p[i] as u32 + 255 - p[3] as u32).min(255) as u8)).collect();
    Some(Picture { w: size[0] as usize, h: size[1] as usize, rgb })
}

/// What it has to say, for a thread to write down.
pub(super) struct Report {
    sheet: Sheet,
    picture: Option<Picture>,
    rec: Record,
}

impl Report {
    pub fn new(path: &std::path::Path, b: &Build, sim: &Sim, picture: Option<Picture>) -> Report {
        let design = crate::export::name(b.design.as_ref(), path);
        let made = crate::agent::unix_now();
        let mut s = Sheet { pages: vec![vec![]], y: 30. };
        s.text(SIDE, 24., "Checks report", 3.6, true, SOFT);
        s.words(SIDE, PAGE.0 - 2. * SIDE, &design, 8.5, true, INK);
        s.y += 5.;
        let y = s.y;
        s.text(SIDE, y, &crate::history::date(made), 3.4, false, SOFT);
        s.y += 7.;

        let reads: Vec<_> = b.checks.iter().map(|c| read(c, b)).collect();
        let sum = answers::summary(b, &reads);
        if picture.is_some() {
            let y = s.y;
            s.add(Mark::Picture { n: 0, x: SIDE, y, w: PAGE.0 - 2. * SIDE, h: 96. });
            s.y += 100.;
        }
        // What it all comes to.
        let worst = sum.groups.iter().map(|g| g.status).min().unwrap_or(Status::NotTested);
        let (ink, under) = tint(worst);
        let said = lines(&sum.sub, 3.6, false, PAGE.0 - 2. * SIDE - 14.);
        let (y, h) = (s.y, 13. + 5. * said.len() as f64);
        s.add(Mark::Fill { x: SIDE, y, w: PAGE.0 - 2. * SIDE, h, round: 3., color: under });
        s.text(SIDE + 7., y + 8.6, &sum.title, 5., true, ink);
        for (i, l) in said.iter().enumerate() {
            s.text(SIDE + 7., y + 14.4 + 5. * i as f64, l, 3.6, false, INK);
        }
        s.y += h;

        s.heading("What was looked at");
        for a in &sum.groups {
            s.row(a.status.word(), a.status, a.group.name(), &a.line);
        }
        study(&mut s, sim);
        if !b.checks.is_empty() {
            s.heading("Each check in the design");
        }
        for c in &b.checks {
            let (word, of) = match c.pass {
                Some(true) => ("Passed", Status::Pass),
                Some(false) => ("Failed", Status::Fail),
                None if c.waits => ("Not solved", Status::NotTested),
                None if answers::estimate(c) => ("Estimate", Status::Measured),
                None if answers::unproven(c) => ("Not proven", Status::Warning),
                None => ("Not measured", Status::NotTested),
            };
            s.row(word, of, &c.text, &c.detail.replace('`', ""));
        }
        s.heading("How it was printed for these");
        s.words(SIDE, PAGE.0 - 2. * SIDE, &answers::print_line(b), 3.5, false, SOFT);
        let n = s.pages.len();
        for (i, p) in s.pages.iter_mut().enumerate() {
            let foot = |x: f64, s: String, anchor: Anchor| Mark::Text { x, y: PAGE.1 - 10., s, size: 2.9, anchor, bold: false, color: SOFT };
            p.push(foot(SIDE, format!("{design}, checks report"), Anchor::Start));
            p.push(foot(PAGE.0 - SIDE, format!("{} of {n}", i + 1), Anchor::End));
        }

        let fact = |k: &str, v: String| (k.to_string(), v);
        let rec = Record {
            kind: Kind::Simulations,
            key: REPORT.into(),
            title: "Checks report".into(),
            note: sum.title.clone(),
            facts: vec![fact("Paper", format!("A4, {n} page{}", if n == 1 { "" } else { "s" }))],
            design,
            version: crate::assemble::files::version(path),
            stamp: crate::assemble::files::report_stamp(b),
            made,
            ..Default::default()
        };
        Report { sheet: s, picture, rec }
    }

    pub fn write(self, path: &std::path::Path) -> Result<crate::export::Done, String> {
        let Report { sheet, picture, mut rec } = self;
        let data = ploceus_drawing::report_pdf(&sheet.pages, PAGE, picture.as_slice(), &format!("{}, checks report", rec.design), Some(&rec.note()));
        let dir = record::folder(path);
        (rec.file, rec.bytes) = (format!("{}/Checks report.pdf", Kind::Simulations.title()), data.len() as u64);
        record::write(&dir, &rec.file, &data)?;
        record::keep(&dir, std::slice::from_ref(&rec), "")?;
        Ok(crate::export::Done { said: "The checks report is exported".into(), files: vec![rec] })
    }
}

/// What makes it again: nothing but Checks.
pub(crate) const REPORT: &str = "report";

/// What was last solved, in figures.
fn study(s: &mut Sheet, sim: &Sim) {
    let (Some(f), Some(run)) = (&sim.study.result, &sim.study.current) else { return };
    let wide = PAGE.0 - 2. * SIDE;
    let of = if run.part.is_empty() { run.case.clone() } else { format!("{}, {}", part_title(&run.part), run.case) };
    s.heading(&format!("Solved: {of}"));
    let mut facts: Vec<(String, String)> = vec![];
    if let Some(t) = &f.told {
        s.words(SIDE, wide, &t.title, 3.8, true, INK);
        facts.extend(t.stats.iter().map(|x| (x.label.clone(), [format!("{} {}", answers::figures(x.value as f64), x.unit), answers::lower(&x.sub)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "))));
        facts.extend(t.facts.iter().cloned());
        facts.extend(t.spots.iter().map(|x| (x.name.clone(), x.value.clone())));
        facts.extend(t.lines.iter().map(|l| ("Line to add".into(), l.clone())));
    } else if !f.parts.is_empty() {
        facts.push(("Temperature".into(), format!("{} to {} °C", number(f.range[0].0), number(f.range[0].1))));
    } else {
        facts.extend(field::METRICS.iter().zip(&f.range).map(|((name, unit), r)| (name.to_string(), format!("{} to {} {unit}", number(r.0), number(r.1)))));
        facts.extend(f.forces.iter().map(|(label, v)| (format!("{label} force"), format!("X {}, Y {}, Z {} N", trim(v[0]), trim(v[1]), trim(v[2])))));
    }
    facts.push(("Solved with".into(), f.stats.clone()));
    s.y += 2.;
    for (k, v) in facts {
        let (a, b) = (lines(&k, 3.4, false, 52.), lines(&v, 3.4, true, wide - 58.));
        let n = a.len().max(b.len()) as f64;
        s.room(4. + 4.8 * n);
        s.rule();
        let y = s.y + 5.;
        for (x, all, bold, color) in [(SIDE, a, false, SOFT), (SIDE + 58., b, true, INK)] {
            all.iter().enumerate().for_each(|(i, l)| s.text(x, y + 4.8 * i as f64, l, 3.4, bold, color));
        }
        s.y += 2.6 + 4.8 * n;
    }
    for n in &f.notes {
        s.y += 1.;
        s.words(SIDE, wide, n, 3.3, false, SOFT);
    }
    if let Some(e) = &sim.study.error {
        s.words(SIDE, wide, &format!("Not solved: {e}"), 3.3, false, tint(Status::Fail).0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_goes_over_lines() {
        let l = lines("the quick brown fox jumps over it, and aVeryLongWordThatDoesNotFitOnAnyLineAtAll", 4., false, 30.);
        assert!(l.len() > 3 && l.iter().all(|l| ploceus_drawing::text_width(l, 4., false) <= 30.), "{l:?}");
        assert_eq!(l.concat().replace(' ', ""), "thequickbrownfoxjumpsoverit,andaVeryLongWordThatDoesNotFitOnAnyLineAtAll");
        assert!(lines("", 4., false, 30.).is_empty());
    }

    #[test]
    fn the_report_is_a_pdf_that_says_what_it_is() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("shelf.weave");
        let b = crate::real::build("design shelf \"A shelf\"\npart arm material PLA {\n  b = box(60, 10, h: 5)\n}\ncheck mass(arm) <= 1 g\n", &path);
        let done = Report::new(&path, &b, &Sim::default(), Some(Picture { w: 2, h: 1, rgb: vec![9; 6] })).write(&path).unwrap();
        let file = record::folder(&path).join("Simulations/Checks report.pdf");
        let got = record::get("pdf", &std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(got.kind, Kind::Simulations);
        assert!(got.note.starts_with("Too heavy"), "{}", got.note);
        assert_eq!(done.files[0].stamp.against(&crate::assemble::files::report_stamp(&b)), record::Stand::Fresh);
        // Again, it takes the place of the last.
        Report::new(&path, &b, &Sim::default(), None).write(&path).unwrap();
        assert_eq!(record::scan(&record::folder(&path), &[]).len(), 1);
    }
}
