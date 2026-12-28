//! Import: files from other programs become a design. The window is a chat: CAD files, and
//! pictures, drawings and notes about them, are what the user sends, and Ploceus answers with what
//! the files leave open. Import makes the design, and the chat goes on in it, with the agent at work.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use egui::emath::TSTransform;
use egui::{Align2, Context, CursorIcon, Id, LayerId, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use ploceus_eval::incoming::{Incoming, Unknown, side_by_side, title_of};
use ploceus_kernel::read::{Asked, Format};
use ploceus_kernel::step_read::Imported;

use crate::american::american;
use crate::app::{App, Nav};
use crate::chat::found::{self, Card, Row};
use crate::chat::attachments::{Sent, sent_each};
use crate::chat::replies::Replies;
use crate::chat::{self, ImportBox, Imported as Chat, Said};
use crate::data::ModelKind;
use crate::icons;
use crate::theme::{Theme, alpha, sans};
use crate::viewer::{RenderOpts, View};
use crate::widgets::{self, IconBtn, Pill, SegOpt, cr, ease, galley, galley_elide, galley_ls, put};

/// Units, with their millimetres and their name.
const UNITS: [(&str, f64, &str); 4] = [("mm", 1.0, "millimeters"), ("cm", 10.0, "centimeters"), ("in", 25.4, "inches"), ("m", 1000.0, "meters")];
/// Files taken from a folder that was dropped, and how deep.
const FROM_FOLDER: usize = 200;
const DEEP: usize = 4;

enum What {
    Cad(Format),
    /// Something to go by: a picture, a data sheet, notes.
    About,
    /// It cannot come in: why, and what to do.
    No(String, String),
}

enum State {
    Reading(mpsc::Receiver<Result<Arc<Imported>, (String, String)>>),
    Read(Arc<Imported>),
    Failed(String, String),
    /// Not a file to read.
    Kept,
}

struct Taken {
    path: PathBuf,
    what: What,
    state: State,
    /// What the file leaves open: which of `UNITS`, and how thick an outline is.
    unit: usize,
    thick: String,
    /// As the chat shows it, with its picture once that is read.
    sent: Sent,
    picture: Option<mpsc::Receiver<Sent>>,
    /// How many answers there were when it was added: it comes after those.
    after: usize,
}

impl Taken {
    fn new(ctx: &Context, path: PathBuf, unit: usize, after: usize) -> Taken {
        let name = shown(&path);
        let what = match Format::of(&name) {
            Some(k) => What::Cad(k),
            None => match ploceus_eval::import::closed(&name) {
                Some((program, how)) => What::No(format!("Only {program} can read this kind of file"), format!("In {program}, export it as STEP ({how}) and add that")),
                None if name.to_lowercase().ends_with(".weave") => What::No("This is a Ploceus design already".into(), "Use Open for it".into()),
                None => What::About,
            },
        };
        let sent = Sent::file(&path);
        let picture = matches!(what, What::About).then(|| {
            let (tx, rx) = mpsc::channel();
            let (path, ctx) = (path.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Sent::pictured(&path));
                ctx.request_repaint();
            });
            rx
        });
        let mut t = Taken { path, what, state: State::Kept, unit, thick: "3".into(), sent, picture, after };
        t.read(ctx);
        t
    }

    fn asked(&self) -> Asked {
        let What::Cad(k) = self.what else { return Asked::default() };
        Asked { unit: (k.unitless() && self.unit > 0).then(|| UNITS[self.unit].1), thick: if k.is_flat() { self.thick.trim().replace(',', ".").parse().ok().filter(|x| *x > 0.0) } else { None } }
    }

    fn read(&mut self, ctx: &Context) {
        if !matches!(self.what, What::Cad(_)) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let (path, asked, ctx) = (self.path.clone(), self.asked(), ctx.clone());
        crate::hardware::shelf::later(move || {
            let read = std::panic::catch_unwind(|| ploceus_eval::import::read_as(&path, asked));
            let _ = tx.send(match read {
                Ok(Ok(r)) => Ok(r),
                Ok(Err(e)) => Err((sentence(&e.message), e.fix.map(|f| sentence(&f)).unwrap_or_default())),
                Err(_) => Err(("Something in it stopped the reader".into(), String::new())),
            });
            ctx.request_repaint();
        });
        self.state = State::Reading(rx);
    }
}

type Fits = Vec<Vec<(usize, usize)>>;

/// The parts of every file together, and what is not known of them.
struct Sorted {
    all: Incoming,
    open: Vec<Unknown>,
    left: Vec<(String, String, String)>,
    /// The parts that may turn or slide in one another, those that are the same together.
    fits: Fits,
    /// They are in the renderer as this.
    kind: ModelKind,
}

pub struct Import {
    opened: f64,
    closing: Option<f64>,
    files: Vec<Taken>,
    picking: Option<mpsc::Receiver<Result<Vec<PathBuf>, String>>>,
    sorting: Option<mpsc::Receiver<(Incoming, Vec<Unknown>, Fits, crate::real::Build)>>,
    /// The files changed since they were last put together.
    stale: bool,
    sorted: Option<Sorted>,
    /// What the user is writing.
    text: String,
    /// What was put there of an answer that was taken back.
    put: String,
    /// The replies over it to pick from.
    offers: Replies,
    /// What was answered, in the order it was.
    answers: Vec<(Q, String)>,
    /// Answers that were taken back, for when their question comes again.
    before: Vec<(Q, String)>,
    /// When the last one was given: the next question comes a moment after.
    answered: f64,
    /// What is said and asked, as it was before files were last changed.
    says: Vec<Say>,
    /// Answers to give as soon as they are asked for (screenshots).
    replies: std::collections::VecDeque<String>,
    /// The unit of the files that do not say theirs: which of `UNITS`.
    unit: usize,
    view: View,
    /// The parts of the sentence the pointer is on.
    hover: Vec<usize>,
    /// The cards all of whose rows are shown.
    shown: std::collections::HashSet<String>,
    /// Pictures of the parts on them, by their place among the parts.
    pics: std::collections::HashMap<usize, (crate::viewer::Target, egui::Vec2)>,
    /// What was shown last, by the answers there were and whether something was asked: down to
    /// what is new when that changes.
    end: (usize, bool),
    saving: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    problem: Option<String>,
    /// Asked for before there was anything to do it with (screenshots).
    go: bool,
}

/// A reader's words as a sentence of their own.
fn sentence(s: &str) -> String {
    let s = american(s).into_owned();
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn shown(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The files in what was dropped or picked: of a folder, those in it.
fn files_of(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    fn walk(p: PathBuf, deep: usize, out: &mut Vec<PathBuf>) {
        if out.len() >= FROM_FOLDER || (deep > 0 && shown(&p).starts_with('.')) {
            return;
        }
        if p.is_dir() {
            if deep < DEEP {
                let mut l: Vec<PathBuf> = std::fs::read_dir(&p).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
                l.sort();
                l.into_iter().for_each(|p| walk(p, deep + 1, out));
            }
        } else if p.is_file() {
            out.push(p);
        }
    }
    let mut out = vec![];
    paths.into_iter().for_each(|p| walk(p, 0, &mut out));
    out
}

/// Open the window, with `files` in it.
pub fn open(app: &mut App, ctx: &Context, files: Vec<PathBuf>) {
    let st = app.import.get_or_insert_with(|| {
        Box::new(Import {
            opened: f64::NAN,
            closing: None,
            files: vec![],
            picking: None,
            sorting: None,
            stale: false,
            sorted: None,
            text: String::new(),
            put: String::new(),
            offers: Replies::default(),
            answers: vec![],
            before: vec![],
            answered: f64::NEG_INFINITY,
            says: vec![],
            replies: Default::default(),
            unit: 0,
            view: View::default(),
            hover: vec![],
            shown: Default::default(),
            pics: Default::default(),
            end: (0, false),
            saving: None,
            problem: None,
            go: false,
        })
    });
    st.view.backdrop = false;
    st.add(ctx, files);
    // (To have the models there by the time it asks which one.)
    app.editor.chat.providers.want_one();
}

/// Answer what is asked, or what will be (screenshots).
pub fn reply(app: &mut App, text: &str) {
    if let Some(st) = &mut app.import {
        st.replies.push_back(text.into());
    }
}

/// Press Import as soon as it can be (screenshots).
pub fn press(app: &mut App) {
    if let Some(st) = &mut app.import {
        st.go = true;
    }
}

impl Import {
    fn add(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        for p in files_of(paths) {
            if !self.files.iter().any(|f| f.path == p) {
                self.files.push(Taken::new(ctx, p, self.unit, self.answers.len()));
                self.stale = true;
            }
        }
        ctx.request_repaint();
    }

    fn cad(&self) -> impl Iterator<Item = &Taken> {
        self.files.iter().filter(|f| matches!(f.what, What::Cad(_)))
    }

    /// All is read, and there are parts to import.
    fn ready(&self) -> bool {
        self.sorted.is_some() && !self.busy()
    }

    fn busy(&self) -> bool {
        self.stale || self.sorting.is_some() || self.reading()
    }

    fn reading(&self) -> bool {
        self.files.iter().any(|f| matches!(f.state, State::Reading(_)))
    }

    /// The files that were read, in the order they are shown.
    fn good(&self) -> Vec<&Taken> {
        self.files.iter().filter(|f| matches!(f.state, State::Read(_))).collect()
    }

    /// Take what came in from the threads, and put the parts together when all is read.
    fn poll(&mut self, ctx: &Context) -> Option<ModelKind> {
        if let Some(r) = self.picking.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.picking = None;
            match r {
                Ok(l) => self.add(ctx, l),
                Err(e) => self.problem = Some(e),
            }
        }
        for f in &mut self.files {
            if let Some(s) = f.picture.as_ref().and_then(|rx| rx.try_recv().ok()) {
                (f.sent, f.picture) = (s, None);
            }
            let State::Reading(rx) = &f.state else { continue };
            match rx.try_recv() {
                Ok(Ok(r)) => f.state = State::Read(r),
                Ok(Err((why, fix))) => f.state = State::Failed(why, fix),
                Err(mpsc::TryRecvError::Disconnected) => f.state = State::Failed("Something in it stopped the reader".into(), String::new()),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let mut old = None;
        if let Some((all, open, fits, build)) = self.sorting.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.sorting = None;
            old = self.sorted.take().map(|s| s.kind);
            self.view.fitted = false;
            self.hover.clear();
            if !all.parts.is_empty() {
                let left = all.skipped();
                self.sorted = Some(Sorted { open, left, fits, kind: crate::real::register(build), all });
            }
        }
        if self.stale && !self.reading() && self.sorting.is_none() {
            self.stale = false;
            let good = self.good();
            let names = side_by_side(&good.iter().map(|f| f.path.clone()).collect::<Vec<_>>());
            let read: Vec<(Arc<Imported>, String, Asked)> = good.iter().zip(names).filter_map(|(f, n)| if let State::Read(r) = &f.state { Some((r.clone(), n, f.asked())) } else { None }).collect();
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let mut all = Incoming::default();
                for (r, name, asked) in read {
                    let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    all.take(r, &name, &stem, asked);
                }
                let open = all.no_material();
                let mut pairs: Vec<(usize, usize)> = all.fits().iter().map(|f| (f.shaft, f.hole)).filter(|f| all.parts[f.0].bought.is_none() && all.parts[f.1].bought.is_none()).collect();
                pairs.sort_unstable();
                pairs.dedup();
                let (alike, mut fits) = (all.alike(), Fits::new());
                for f in pairs {
                    let same = |l: &Vec<(usize, usize)>| (alike[l[0].0], alike[l[0].1]) == (alike[f.0], alike[f.1]);
                    match fits.iter_mut().find(|l| same(l)) {
                        Some(l) => l.push(f),
                        None => fits.push(vec![f]),
                    }
                }
                let build = looks(&all);
                let _ = tx.send((all, open, fits, build));
                ctx.request_repaint();
            });
            self.sorting = Some(rx);
        }
        old
    }

    /// What the design is called: after its file; after their folder, when there are several.
    fn title(&self) -> String {
        let good = self.good();
        let Some(first) = good.first() else { return String::new() };
        let folder = first.path.parent().filter(|d| good.len() > 1 && good.iter().all(|f| f.path.parent() == Some(d))).map(shown);
        let own = folder.filter(|n| !n.is_empty() && !["Downloads", "Desktop", "Documents", "tmp"].contains(&n.as_str()));
        // (A folder's name has no ending to take off.)
        own.map(|n| title_of(&format!("{n}.x"))).unwrap_or_else(|| title_of(&shown(&first.path)))
    }

    /// Write the design into a new folder of `designs`.
    fn save(&mut self, ctx: &Context, designs: PathBuf) {
        let title = self.title();
        let files: Vec<PathBuf> = self.good().iter().map(|f| f.path.clone()).collect();
        let Some(s) = &self.sorted else { return };
        let folder = (1..).map(|n| designs.join(if n == 1 { title.clone() } else { format!("{title} {n}") })).find(|f| !f.exists()).unwrap_or_default();
        let all = Incoming { files: s.all.files.clone(), parts: s.all.parts.clone() };
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let made = all.save(&folder, &files, &title).map(|_| folder.clone()).map_err(|e| format!("Couldn't create {}: {e}", crate::home::short_path(&folder)));
            let _ = tx.send(made);
            ctx.request_repaint();
        });
        self.saving = Some(rx);
    }

    /// What Ploceus says of the files: a sentence or two, and a card with what they are about.
    /// The questions come last, each with its [`Q`]. `letters` puts a part's name in letters the
    /// font has.
    fn says(&self, letters: &dyn Fn(&str, &str) -> String) -> Vec<Say> {
        let done = |q: Q| self.answers.iter().any(|a| a.0 == q);
        let mut out = vec![];
        let row = |name: String| Row { name, ..Default::default() };
        let bad: Vec<Row> = self.files.iter().filter_map(|f| match (&f.what, &f.state) {
            (What::No(why, fix), _) | (_, State::Failed(why, fix)) => Some(Row { under: spoken(why, fix), warn: true, ..row(shown(&f.path)) }),
            _ => None,
        }).collect();
        if !bad.is_empty() {
            let text = match (bad.len(), self.files.len()) {
                (1, 1) => "I can’t open this file.".into(),
                (1, _) => "I can’t open one of these files.".into(),
                (k, n) if k == n => "I can’t open these files.".into(),
                (k, _) => format!("I can’t open {k} of these files."),
            };
            out.push(Say { of: vec![vec![]; bad.len()], card: Some(Card { title: "Not added".into(), count: bad.len(), rows: bad }), ..Say::new(text) });
        }
        let Some(s) = &self.sorted else {
            if self.cad().next().is_none() && self.files.iter().any(|f| matches!(f.what, What::About)) {
                out.push(Say::new("I’ll keep that in mind. Now I need the CAD files it goes with."));
            }
            return out;
        };
        let (n, good) = (s.all.parts.len(), self.good());
        let called = |i: usize| { let p = &s.all.parts[i]; sentence(&letters(&if p.said.is_empty() { &p.name } else { &p.said }.replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" "), &p.name)) };
        let bought: Vec<usize> = (0..n).filter(|&i| s.all.parts[i].bought.is_some()).collect();
        let mut first = match good.as_slice() {
            [_] => format!("I’ve read it. It has {}", count(n, "part")),
            l => format!("I’ve read {} files. Together they have {}", l.len(), count(n, "part")),
        };
        first += &match bought.len() {
            0 => ".".into(),
            k if k == n => ", all of it hardware you’d buy.".into(),
            1 => ", and one of them is something you’d buy.".into(),
            k => format!(", and {k} of them are {} you’d buy.", hardware(&bought.iter().filter_map(|&i| s.all.parts[i].bought.as_deref()).collect::<Vec<_>>())),
        };
        out.push(Say { parts: bought.clone(), ..Say::new(first) });
        if !s.left.is_empty() {
            let (what, them, are) = if s.left.len() == 1 { ("one of the parts".to_string(), "it", "it") } else { (format!("{} of the parts", s.left.len()), "them", "they") };
            let rows: Vec<Row> = s.left.iter().map(|(file, name, why)| Row { under: format!("{}{}", if good.len() > 1 { format!("In {file}. ") } else { String::new() }, spoken(&sentence(why), "")), warn: true, ..row(letters(name, name)) }).collect();
            out.push(Say { of: vec![vec![]; rows.len()], card: Some(Card { title: "Not read".into(), count: rows.len(), rows }), ..Say::new(format!("I couldn’t read {what}, so {are} will be missing. If you need {them}, export {them} again as a solid and add {them} here.")) });
        }
        let of_file = |i: usize| (0..n).filter(|&k| s.all.parts[k].file == i).collect::<Vec<_>>();
        let place = |f: &Taken| self.files.iter().position(|o| o.path == f.path).unwrap_or_default();
        // A flat outline, and how thick it is to be.
        let flat: Vec<usize> = (0..good.len()).filter(|&i| matches!(good[i].what, What::Cad(k) if k.is_flat())).collect();
        if !flat.is_empty() {
            let over = done(Q::Thick);
            let text = match (flat.len(), good.len()) {
                (1, 1) => "How thick is it? The file is only a flat outline.",
                (1, _) => "How thick is this one? It’s only a flat outline.",
                _ => "How thick are these? They’re only flat outlines.",
            };
            let rows = flat.iter().map(|&i| Row { value: if over { format!("{} mm", short(s.all.files[i].asked.thick.unwrap_or(3.0))) } else { String::new() }, ..row(shown(&good[i].path)) }).collect();
            out.push(Say { of: flat.iter().map(|&i| of_file(i)).collect(), card: Some(Card { title: "Thickness".into(), count: 0, rows }), ask: (!over).then(|| Ask::Thick(flat.iter().map(|&i| place(good[i])).collect())), q: Some(Q::Thick), ..Say::new(text) });
        }
        // Files with no unit of their own, asked about together.
        let bare: Vec<usize> = (0..good.len()).filter(|&i| matches!(good[i].what, What::Cad(k) if k.unitless())).collect();
        if !bare.is_empty() {
            let text = match (bare.len(), good.len()) {
                (1, 1) => "Is this the right size? The file doesn’t say its unit.",
                (1, _) => "Is this the right size? This file doesn’t say its unit.",
                _ => "Are these the right size? The files don’t say their unit.",
            };
            let rows = bare.iter().map(|&i| {
                let size = of_file(i).iter().filter_map(|&k| s.all.body(k).bounds()).reduce(|(a, b), (c, d)| (a.min(c), b.max(d))).map(|(lo, hi)| hi - lo);
                Row { under: size.map(|v| format!("{} × {} × {} mm", short(v.x), short(v.y), short(v.z))).unwrap_or_default(), ..row(shown(&good[i].path)) }
            }).collect();
            out.push(Say { of: bare.iter().map(|&i| of_file(i)).collect(), card: Some(Card { title: "Size".into(), count: 0, rows }), ask: (!done(Q::Unit)).then_some(Ask::Unit), q: Some(Q::Unit), ..Say::new(text) });
        }
        if !s.open.is_empty() {
            let rows = s.open.iter().map(|u| Row { n: u.parts.len(), ..row(sentence(&letters(&u.label, &s.all.parts[u.parts[0]].name))) }).collect();
            let of: Vec<Vec<usize>> = s.open.iter().map(|u| u.parts.clone()).collect();
            let total = of.iter().map(Vec::len).sum();
            let says = if good.len() == 1 { "The file doesn’t say" } else { "The files don’t say" };
            let text = if total == 1 { format!("What is this made of? {says}. If you’re not sure, skip it and I’ll choose something that suits it.") } else { format!("What are these made of? {says}. If you’re not sure, skip it and I’ll choose what suits each part.") };
            out.push(Say { of, card: Some(Card { title: "No material".into(), count: total, rows }), q: Some(Q::Material), ..Say::new(text) });
        }
        if s.fits.is_empty() && n > 1 {
            out.push(Say { q: Some(Q::Moves), ..Say::new("Does anything on it move? Tell me what turns or slides, and how far.") });
        } else if !s.fits.is_empty() {
            let rows = s.fits.iter().map(|l| Row { under: format!("in {}", called(l[0].1)), n: l.len(), ..row(called(l[0].0)) }).collect();
            let of: Vec<Vec<usize>> = s.fits.iter().map(|l| l.iter().flat_map(|f| [f.0, f.1]).collect()).collect();
            let total = s.fits.iter().map(Vec::len).sum();
            let text = if total == 1 { "Does this turn or slide? It looks like it could." } else { "Which of these turn or slide? They look like they could." };
            out.push(Say { of, card: Some(Card { title: "May move".into(), count: total, rows }), q: Some(Q::Moves), ..Say::new(text) });
        }
        out.push(Say { q: Some(Q::More), ..Say::new("Anything else I should know? Photos, data sheets and notes help too.") });
        out
    }

    /// What is asked now: the first question with no answer.
    fn asked(&self) -> Option<Q> {
        self.says.iter().filter_map(|s| s.q).find(|q| self.answers.iter().all(|a| a.0 != *q))
    }

    /// Replies to pick from for `q`: those that fit what is there. None for the last: sending that
    /// imports, and a click on a suggestion is no place for it.
    fn offers(&self, q: Q) -> Vec<String> {
        let parts = self.sorted.as_ref().map_or(0, |s| s.all.parts.len());
        let fits: usize = self.sorted.as_ref().map_or(0, |s| s.fits.iter().map(Vec::len).sum());
        let of = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        match q {
            Q::Unit => {
                let other = if self.unit == 2 { 0 } else { 2 };
                vec![format!("Yes, it’s in {}", UNITS[self.unit].2), format!("It’s in {}", UNITS[other].2)]
            }
            Q::Thick => of(&["1.5 mm", "3 mm", "5 mm", "10 mm"]),
            Q::Material if parts == 1 => of(&["PLA", "PETG", "Aluminum", "Steel"]),
            Q::Material => of(&["All PLA", "All PETG", "All aluminum", "All steel"]),
            Q::Moves if fits == 0 => of(&["Nothing moves"]),
            Q::Moves if fits == 1 => of(&["It turns", "It slides", "It doesn’t move"]),
            Q::Moves => of(&["They all turn", "Nothing moves"]),
            Q::More => vec![],
        }
    }

    /// The user answered `q`; with nothing written, what the card says, or that Ploceus is to
    /// decide. What was written about a size or a thickness is taken as that.
    fn answer(&mut self, ctx: &Context, q: Q, text: &str) {
        let text = text.trim();
        let mut again = vec![];
        let said = match q {
            Q::Unit => {
                if let Some(u) = unit_in(text).filter(|u| *u != self.unit) {
                    again = self.take_unit(u);
                }
                format!("Yes, it’s in {}.", UNITS[self.unit].2)
            }
            Q::Thick => {
                if let Some(mm) = number_in(text).map(|x| x * unit_in(text).map_or(1.0, |u| UNITS[u].1)) {
                    for (i, f) in self.files.iter_mut().enumerate() {
                        if matches!(f.what, What::Cad(k) if k.is_flat()) && f.asked().thick != Some(mm) {
                            f.thick = short(mm);
                            again.push(i);
                        }
                    }
                }
                let mut l: Vec<String> = self.files.iter().filter(|f| matches!(f.what, What::Cad(k) if k.is_flat())).map(|f| format!("{} mm", f.thick.trim())).collect();
                l.dedup();
                format!("{}.", named(&l.iter().map(String::as_str).collect::<Vec<_>>()))
            }
            Q::Material => "You choose.".into(),
            Q::Moves => "I’m not sure. Work it out.".into(),
            Q::More => "That’s everything.".into(),
        };
        for i in again {
            self.files[i].read(ctx);
            self.stale = true;
        }
        self.answers.push((q, if text.is_empty() { said } else { text.into() }));
        self.answered = ctx.input(|i| i.time);
        self.write();
    }

    /// The next question's answer from before it was taken back, if it had one.
    fn write(&mut self) {
        let was = self.asked().and_then(|q| self.before.iter().position(|b| b.0 == q)).map(|i| self.before.remove(i).1);
        self.text = was.unwrap_or_default();
        self.put = self.text.clone();
    }

    /// Back to the question of answer `i`, to answer it again.
    fn back(&mut self, i: usize) {
        let taken = self.answers.split_off(i);
        self.before.retain(|b| taken.iter().all(|t| t.0 != b.0));
        self.before.extend(taken);
        self.files.iter_mut().for_each(|f| f.after = f.after.min(i));
        self.write();
    }

    /// Files with no unit of their own are in this one. Those to read again come back.
    fn take_unit(&mut self, unit: usize) -> Vec<usize> {
        self.unit = unit;
        self.files.iter_mut().for_each(|f| f.unit = unit);
        self.files.iter().enumerate().filter(|(_, f)| matches!(f.what, What::Cad(k) if k.unitless())).map(|(i, _)| i).collect()
    }

    /// What the agent is told of the files, besides what was said to the user.
    fn about(&self) -> String {
        let names: Vec<String> = self.good().iter().map(|f| shown(&f.path)).collect();
        let mut open = vec!["what each part is, where its name says little".to_string()];
        if let Some(s) = &self.sorted {
            open.extend(s.all.of_nothing().map(|l| format!("what these are made of: {l}")));
            let pair = |l: &Vec<(usize, usize)>| format!("`{}` in `{}`{}", s.all.parts[l[0].0].name, s.all.parts[l[0].1].name, if l.len() > 1 { format!(" and {} like it", l.len() - 1) } else { String::new() });
            let fits: Vec<String> = s.fits.iter().take(12).map(pair).collect();
            open.push(if fits.is_empty() { "what moves, and how".into() } else { format!("what moves, and how; round in round: {}{}", fits.join(", "), if s.fits.len() > 12 { " and more" } else { "" }) });
            open.extend(s.left.iter().map(|(file, name, why)| format!("{name} in {file}, which could not be read ({why})")));
        }
        format!(
            "The user imported this design from {} with Import, which wrote design.weave from the files and changed nothing else. Read `ploceus docs import` before you change it. The files do not say:\n{}Import then asked the user the questions below, one at a time; what the user answered is what they want. Where they were not sure, decide, and say what you assumed; where they give another size or unit than the design has, change that. This is only to describe the design: good names for the parts, materials, colours, what is bought and what moves. Test nothing: write no loads and no `check` lines, and do not run `ploceus test`. Checks come later, if the user asks for them.",
            names.join(", "),
            open.iter().map(|l| format!("- {l}\n")).collect::<String>()
        )
    }

    /// The chat so far, for the design's own. `pic`: a part's picture, to stay on its card.
    fn hand_over(&mut self, letters: &dyn Fn(&str, &str) -> String, pic: &mut dyn FnMut(usize) -> Option<found::Pic>) -> Chat {
        self.says = self.says(letters);
        for s in &mut self.says {
            for (row, of) in s.card.iter_mut().flat_map(|c| &mut c.rows).zip(&s.of) {
                row.pic = of.first().and_then(|&p| pic(p));
            }
        }
        let mut said: Vec<Said> = self.says.iter().filter(|s| s.q.is_none()).map(|s| Said::Ploceus(s.text.clone(), s.card.clone())).collect();
        for (q, text) in &self.answers {
            said.extend(self.says.iter().find(|s| s.q == Some(*q)).map(|s| Said::Ploceus(s.text.clone(), s.card.clone())));
            said.push(Said::User(text.clone()));
        }
        // (The last answer is the message that is sent.)
        let text = match said.pop() {
            Some(Said::User(t)) => t,
            last => {
                said.extend(last);
                "Go ahead and fill in what’s missing.".into()
            }
        };
        let of = |about: bool| self.files.iter().filter(|f| if about { matches!(f.what, What::About) } else { matches!(f.state, State::Read(_)) }).map(|f| f.path.clone()).collect::<Vec<_>>();
        Chat {
            title: format!("Import {}", self.title()),
            cad: of(false),
            files: of(true),
            said,
            text,
            about: self.about(),
        }
    }
}

/// What is asked, one at a time.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Q {
    Thick,
    Unit,
    Material,
    Moves,
    More,
}

/// The one number in what was written, `1 1/8` too. (Of several, only the agent can tell which is
/// meant.)
fn number_in(s: &str) -> Option<f64> {
    let s = s.replace(',', ".");
    let l: Vec<&str> = s.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '/').map(|w| w.trim_matches(['.', '/'])).filter(|w| !w.is_empty()).collect();
    let part = |w: &str| w.split_once('/').and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?));
    let x = match l.as_slice() {
        [a] => a.parse().ok().or_else(|| part(a)),
        [a, b] => a.parse::<f64>().ok().zip(part(b)).map(|(a, b)| a + b),
        _ => None,
    };
    x.filter(|x| x.is_finite() && *x > 0.0)
}

/// The one unit named in what was written: which of `UNITS`.
fn unit_in(s: &str) -> Option<usize> {
    let s = s.to_lowercase().replace('"', " inch ");
    let mut l: Vec<usize> = s.split(|c: char| !c.is_alphabetic()).filter_map(|w| match w {
        "mm" => Some(0),
        "cm" => Some(1),
        "inch" | "inches" => Some(2),
        "m" | "meter" | "meters" | "metre" | "metres" => Some(3),
        w if w.starts_with("millim") => Some(0),
        w if w.starts_with("centim") => Some(1),
        _ => None,
    }).collect();
    l.dedup();
    match l.as_slice() {
        [u] => Some(*u),
        // ("in" is a word of its own: it is the unit when nothing else is.)
        [] if s.trim() == "in" || s.trim().strip_suffix("in").is_some_and(|n| n.trim_end().ends_with(|c: char| c.is_ascii_digit())) => Some(2),
        _ => None,
    }
}

/// Something Ploceus says in the window, and the card under it.
#[derive(Clone, Default)]
struct Say {
    q: Option<Q>,
    text: String,
    /// The parts it is about, and those of each row of the card.
    parts: Vec<usize>,
    of: Vec<Vec<usize>>,
    card: Option<Card>,
    /// What can be answered on the card.
    ask: Option<Ask>,
}

impl Say {
    fn new(text: impl Into<String>) -> Say {
        Say { text: text.into(), ..Default::default() }
    }
}

#[derive(Clone)]
enum Ask {
    Unit,
    /// Of these files, one a row.
    Thick(Vec<usize>),
}

/// Why, and what to do about it, as sentences.
fn spoken(why: &str, fix: &str) -> String {
    [why, fix].iter().map(|s| s.trim().trim_end_matches('.')).filter(|s| !s.is_empty()).map(|s| format!("{s}.")).collect::<Vec<_>>().join(" ")
}

/// What bought parts are, in a word or two.
fn hardware(bought: &[&str]) -> String {
    const KINDS: [(&str, &str); 5] = [("screw", "screws"), ("bolt", "bolts"), ("nut", "nuts"), ("washer", "washers"), ("bearing", "bearings")];
    let kind = |b: &str| KINDS.iter().find(|k| b.to_lowercase().contains(k.0)).map(|k| k.1);
    let kinds: std::collections::BTreeSet<&str> = bought.iter().filter_map(|b| kind(b)).collect();
    if kinds.is_empty() || bought.iter().any(|b| kind(b).is_none()) { "hardware".into() } else { named(&kinds.into_iter().collect::<Vec<_>>()) }
}

fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("one {what}") } else { format!("{n} {what}s") }
}

/// A length to one place, or none where that is all it has.
fn short(x: f64) -> String {
    let s = format!("{x:.1}");
    s.strip_suffix(".0").unwrap_or(&s).to_string()
}

/// "a, b and c".
fn named(l: &[&str]) -> String {
    match l {
        [] => String::new(),
        [a] => a.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// The parts as they look, for the picture of them.
fn looks(all: &Incoming) -> crate::real::Build {
    let n: Vec<usize> = (0..all.parts.len()).collect();
    let scene = n.iter().filter_map(|&i| all.body(i).bounds()).reduce(|(a, b), (c, d)| (a.min(c), b.max(d))).map_or(100.0, |(lo, hi)| (hi - lo).length());
    let parts = ploceus_kernel::par::map(&n, |&i| {
        let p = &all.parts[i];
        let c = all.files[p.file].read.parts[p.solid].colour.map(|c| c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8));
        crate::real::shape(&p.name, c.map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}")).as_deref(), all.body(i), scene)
    });
    crate::real::Build { parts, ..crate::real::Build::empty() }
}

/// The window's own color.
fn ground(t: &Theme) -> egui::Color32 {
    if t.dark { t.bg1 } else { t.surface }
}

const HEAD: f32 = 58.0;
/// The chat, beside the picture.
const ASKS: f32 = 440.0;
const PAD: f32 = 24.0;

/// The parts are other ones: their pictures go.
fn forget_pics(app: &App, st: &mut Import) {
    let Some(rs) = &app.rs else { return st.pics.clear() };
    let mut r = rs.renderer.write();
    st.pics.drain().filter_map(|p| p.1.0.tex).for_each(|t| r.free_texture(&t));
}

/// Free what the picture had, and let the window go.
fn gone(app: &mut App, mut st: Box<Import>) {
    app.editor.chat.import_closed();
    forget_pics(app, &mut st);
    if let (Some(rs), Some(tex)) = (&app.rs, st.view.target.take().and_then(|t| t.tex)) {
        rs.renderer.write().free_texture(&tex);
    }
    if let Some(s) = st.sorted {
        app.forget_model(s.kind);
    }
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut st) = app.import.take() else { return };
    let t = widgets::theme(ctx);
    let now = ctx.input(|i| i.time);
    if st.opened.is_nan() {
        st.opened = now;
    }
    if let Some(old) = st.poll(ctx) {
        forget_pics(app, &mut st);
        app.forget_model(old);
    }
    // It is written: open it, and hand over what is still open.
    if let Some(r) = st.saving.as_ref().and_then(|rx| rx.try_recv().ok()) {
        st.saving = None;
        match r {
            Ok(folder) => {
                if let Some(id) = crate::home::create_design(app, &folder) {
                    app.navigate(ctx, Nav::Open(id));
                    app.editor.side_open = true;
                    let (kind, names) = st.sorted.as_ref().map_or((crate::data::ModelKind::Empty, vec![]), |s| (s.kind, s.all.parts.iter().map(|p| p.name.clone()).collect()));
                    let mut made = std::collections::HashMap::new();
                    let mut pic = |part: usize| {
                        let (g, rs) = app.renderer.as_mut().zip(app.rs.as_ref())?;
                        made.entry(part).or_insert_with(|| found::Pic::of(g, rs, kind, crate::models::DEFAULT_COLOR, names.get(part)?)).clone()
                    };
                    let chat = st.hand_over(&|s, name| readable(ctx, s, name), &mut pic);
                    app.editor.chat.imported(ctx, id, chat);
                }
                gone(app, st);
                return;
            }
            Err(e) => {
                // (The last question is there again, to try once more.)
                st.problem = Some(e);
                if let Some(i) = st.answers.len().checked_sub(1) {
                    st.back(i);
                }
            }
        }
    }
    let (op, scale, dy) = match st.closing {
        Some(at) => {
            let k = widgets::play(ctx, at, 0.0, 0.16, ease);
            if k >= 1.0 {
                gone(app, st);
                return;
            }
            (1.0 - k, 1.0 - 0.02 * k, 0.0)
        }
        None => {
            let k = widgets::play(ctx, st.opened, 0.0, 0.26, ease);
            (k, 0.97 + 0.03 * k, 8.0 * (1.0 - k))
        }
    };
    let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
    if !dropped.is_empty() && st.saving.is_none() {
        st.add(ctx, dropped);
    }
    let over = ctx.input(|i| !i.raw.hovered_files.is_empty());

    let screen = ctx.content_rect();
    let mut close = false;
    egui::Area::new(Id::NULL.with("import-backdrop")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        ui.allocate_exact_size(screen.size(), Sense::click());
        crate::backdrop::modal_backdrop(ui.painter(), screen, t.scrim);
    });
    let (any, cad) = (!st.files.is_empty(), st.cad().next().is_some());
    let grow = widgets::tween(ctx, Id::NULL.with("import-grow"), if any { 1.0 } else { 0.0 }, 0.3, ease);
    let wide = widgets::tween(ctx, Id::NULL.with("import-wide"), if cad { 1.0 } else { 0.0 }, 0.3, ease);
    let w = (540.0 + 440.0 * wide).min(screen.width() * 0.94);
    let h = (466.0 + 254.0 * grow).min(screen.height() * 0.92);
    let rect = Rect::from_center_size(screen.center(), vec2(w, h));
    let layer = LayerId::new(Order::Foreground, Id::NULL.with("import-dialog"));
    let c = rect.center().to_vec2();
    ctx.set_transform_layer(layer, TSTransform::new(c - c * scale + vec2(0.0, dy), scale));
    // (The model picker, a menu or Settings opens over it.)
    let under = egui::Popup::is_any_open(ctx) || app.editor.chat.picking() || app.settings.is_some();
    if !under {
        ctx.move_to_top(layer);
    }
    let mut go = false;
    egui::Area::new(Id::NULL.with("import-dialog")).order(Order::Foreground).fixed_pos(rect.min).show(ctx, |ui: &mut Ui| {
        ui.set_opacity(op);
        ui.allocate_exact_size(rect.size(), Sense::click());
        widgets::card(ui.painter(), rect, 24.0, ground(&t), Some(t.line2), &t.shadow_lg());
        let y = rect.top() + 1.0 + HEAD / 2.0;
        put(ui.painter(), pos2(rect.left() + PAD, y), Align2::LEFT_CENTER, galley_ls(ui, "Import", sans(18.0, 680), t.text, -0.3 / 18.0));
        close |= IconBtn::new(icons::X).icon_size(17.0).show(ui, pos2(rect.right() - 34.0, y), "import-close").on_hover_text("Close").clicked();
        let body = Rect::from_min_max(pos2(rect.left() + PAD, rect.top() + HEAD), pos2(rect.right() - PAD, rect.bottom() - PAD));
        if !any {
            empty(ui, &mut st, body, over, &t);
        } else if cad && body.width() > ASKS + 200.0 {
            let pic = Rect::from_min_max(body.min, pos2(body.right() - ASKS - 20.0, body.bottom()));
            picture(ui, app, &mut st, pic, &t);
            go = talk(ui, app, &mut st, Rect::from_min_max(pos2(pic.right() + 20.0, body.top()), body.max), &t);
        } else {
            go = talk(ui, app, &mut st, body, &t);
        }
        if over && any {
            ui.painter().rect_stroke(rect.shrink(1.0), cr(23.0), Stroke::new(2.0, t.accent), StrokeKind::Inside);
        }
    });
    if st.ready() && st.saving.is_none() && (go || std::mem::take(&mut st.go)) {
        st.problem = None;
        st.save(ctx, crate::agent::new_design_folder().parent().map(Path::to_path_buf).unwrap_or_default());
    }
    let esc = !under && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if (close || esc) && st.closing.is_none() && st.saving.is_none() {
        st.closing = Some(now);
        ctx.request_repaint();
    }
    app.import = Some(st);
}

fn choose(ui: &Ui, st: &mut Import) {
    if st.picking.is_some() {
        return;
    }
    let (tx, rx) = mpsc::channel();
    let ctx = ui.ctx().clone();
    std::thread::spawn(move || {
        let _ = tx.send(crate::chat::attachments::choose_files());
        ctx.request_repaint();
    });
    st.picking = Some(rx);
}

/// Nothing in it yet: where to drop files.
fn empty(ui: &mut Ui, st: &mut Import, r: Rect, over: bool, t: &Theme) {
    let resp = ui.interact(r, ui.scope_id().with("import-drop"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let k = widgets::anim(ui, resp.id.with("over"), over, 0.2);
    let p = ui.painter().clone();
    // (Its edge shows only while there is something to drop.)
    if k > 0.0 {
        p.rect_filled(r, cr(16.0), alpha(t.accent_bg, 0.5 * k));
        chat::dashed(&p, r, 16.0, Stroke::new(2.0, alpha(t.accent, k)));
    }
    let (c, y) = (r.center().x, r.center().y + 20.0);
    fan(&p, pos2(c, y - 114.0), k, t);
    put(&p, pos2(c, y), Align2::CENTER_CENTER, galley(ui, if over { "Drop to import" } else { "Drop your files here" }, sans(19.0, 660), t.text));
    put(&p, pos2(c, y + 27.0), Align2::CENTER_CENTER, galley_elide(ui, "CAD models, with any photos, data sheets or notes", sans(14.0, 450), t.text2, r.width() - 24.0));
    let b = Pill::new("Choose files").icon(icons::FOLDER_OPEN).primary().show_at(ui, pos2(c, y + 90.0), Align2::CENTER_CENTER);
    let last = pos2(c, y + 132.0);
    if let Some(e) = &st.problem {
        put(&p, last, Align2::CENTER_CENTER, galley_elide(ui, e, sans(12.5, 520), t.bad, r.width() - 24.0));
    } else {
        let at = put(&p, last, Align2::CENTER_CENTER, galley(ui, format!("STEP, STL, 3MF and {} more", Format::ENDINGS.len() - 3), sans(12.5, 480), t.muted));
        ui.interact(at.expand(4.0), resp.id.with("formats"), Sense::hover()).on_hover_text("STEP, IGES, BREP, FreeCAD, STL, 3MF, OBJ, PLY, AMF or DXF");
    }
    if b.clicked() || resp.clicked() {
        choose(ui, st);
    }
}

/// What can come in, as papers: a photo, a model and a data sheet. They spread as files come over (`k`).
fn fan(p: &egui::Painter, c: egui::Pos2, k: f32, t: &Theme) {
    // (Grays between the paper and the ink.)
    let g = |x: f32| {
        let c = widgets::lerp_color(t.surface, t.text2, x);
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    };
    let (faint, soft, mid, ink) = (g(0.10), g(0.17), g(0.30), g(0.50));
    let photo = format!(
        r##"<rect x="10" y="10" width="80" height="76" rx="7" fill="{soft}"/><circle cx="68" cy="31" r="7" fill="{mid}"/>
<path d="M10 74 L34 45 L54 68 L65 57 L90 79 a7 7 0 0 1 -7 7 H17 a7 7 0 0 1 -7 -7 Z" fill="{mid}"/><rect x="10" y="98" width="46" height="5" rx="2.5" fill="{soft}"/>"##
    );
    // An angle bracket with a hole in each leg, seen from a corner: each face is drawn flat, in its own plane.
    let model = format!(
        r##"<defs><clipPath id="a"><circle cx="17" cy="28" r="7.5"/></clipPath><clipPath id="b"><circle cx="29" cy="17" r="7.5"/></clipPath></defs>
<g transform="translate(44.8 64)"><g transform="matrix(.866 .5 0 -1 -29.44 17)"><path d="M0 0 H46 V10 H10 V44 H0 Z" fill="{mid}" stroke="{mid}" stroke-width=".6"/></g>
<g transform="matrix(-.866 .5 0 -1 39.84 23)"><rect width="34" height="10" fill="{ink}" stroke="{ink}" stroke-width=".6"/></g>
<g transform="matrix(.866 .5 -.866 .5 0 -10)"><rect x="10" width="36" height="34" fill="{faint}"/><g clip-path="url(#b)"><rect x="10" width="36" height="34" fill="{ink}"/><circle cx="33.5" cy="21.5" r="7.5" fill="{paper}"/></g></g>
<g transform="matrix(-.866 .5 0 -1 8.66 5)"><rect y="10" width="34" height="34" fill="{soft}"/><g clip-path="url(#a)"><rect y="10" width="34" height="34" fill="{ink}"/><circle cx="20.5" cy="25" r="7.5" fill="{paper}"/></g></g>
<g transform="matrix(.866 .5 -.866 .5 0 -44)"><rect width="10" height="34" fill="{faint}"/></g></g>"##,
        paper = g(0.0)
    );
    let notes = format!(
        r##"<g fill="{soft}"><rect x="12" y="14" width="44" height="6" rx="3" fill="{mid}"/><rect x="12" y="28" width="76" height="4.5" rx="2"/><rect x="12" y="38" width="66" height="4.5" rx="2"/></g>
<g fill="none" stroke="{ink}" stroke-width="1.6"><rect x="28" y="58" width="44" height="30" rx="3"/><circle cx="50" cy="73" r="7"/><path d="M28 99 H72 M28 95 V103 M72 95 V103 M83 58 V88 M79 58 H87 M79 88 H87"/></g>"##
    );
    let c = c - vec2(0.0, 6.0 * k);
    let (out, turn) = (76.0 + 20.0 * k, (9.0 + 4.0 * k).to_radians());
    for (name, inside, at, turn) in [("photo", photo, vec2(-out, 9.0), -turn), ("notes", notes, vec2(out, 9.0), turn), ("model", model, vec2(0.0, 0.0), 0.0)] {
        let r = Rect::from_center_size(c + at, vec2(200.0, 200.0));
        let sheet = |lit: bool, a: f32| {
            let line = if lit { g(1.0) } else { g(0.22) };
            let doc = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-50 -38 200 200"><defs><filter id="s" x="-40%" y="-40%" width="180%" height="180%"><feDropShadow dx="0" dy="5" stdDeviation="7" flood-color="#101014" flood-opacity="{}"/></filter></defs><rect width="100" height="124" rx="13" fill="{}" stroke="{line}" filter="url(#s)"/>{inside}</svg>"##,
                if t.dark { 0.45 } else { 0.10 },
                g(0.0)
            );
            icons::paint_svg_turned(p, &format!("import-{name}-{lit}-{}", t.dark), &doc, r, egui::Color32::WHITE.gamma_multiply(a), turn);
        };
        sheet(false, 1.0);
        if k > 0.0 {
            sheet(true, k);
        }
    }
}

/// The parts in 3D; the ones a question is about, when the pointer is on it.
fn picture(ui: &mut Ui, app: &mut App, st: &mut Import, r: Rect, t: &Theme) {
    ui.painter().rect_filled(r, cr(16.0), t.tile);
    let busy = st.busy();
    if let (Some(s), Some(rs), Some(renderer)) = (&st.sorted, app.rs.clone(), app.renderer.as_mut()) {
        let mut opacity = vec![];
        if !st.hover.is_empty() {
            let b = crate::real::get(s.kind);
            opacity = b.iter().flat_map(|b| b.parts.iter().enumerate()).filter(|(i, _)| !st.hover.contains(i)).map(|(_, p)| (p.name, 0.08)).collect();
        }
        let resp = ui.interact(r, ui.scope_id().with("import-picture"), Sense::click_and_drag());
        if !st.view.fitted && let Some(b) = crate::real::get(s.kind) {
            let corners: Vec<glam::Vec3> = b.parts.iter().flat_map(|p| (0..8).map(|k| glam::vec3(if k & 1 == 0 { p.lo.x } else { p.hi.x }, if k & 2 == 0 { p.lo.y } else { p.hi.y }, if k & 4 == 0 { p.lo.z } else { p.hi.z }))).collect();
            st.view.cam = crate::viewer::Camera::iso();
            st.view.cam.frame(&corners, r.size(), Rect::from_min_size(egui::Pos2::ZERO, r.size()).shrink(28.0));
            st.view.fitted = true;
        }
        let o = RenderOpts { background: Some(t.tile), dark: t.dark, pixels: ui.ctx().pixels_per_point(), opacity, ..Default::default() };
        st.view.show(ui, renderer, &rs, r, &resp, s.kind, crate::models::DEFAULT_COLOR, o);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(if resp.is_pointer_button_down_on() { CursorIcon::Grabbing } else { CursorIcon::Grab });
        }
    } else if busy {
        widgets::spinner(ui, r.center(), 22.0, t.muted);
        ui.ctx().request_repaint();
    }
    crate::assemble::dialog::corners(ui, r, ground(t), t);
}

/// The chat, and the box to write in under it. True when Import was pressed.
fn talk(ui: &mut Ui, app: &mut App, st: &mut Import, r: Rect, t: &Theme) -> bool {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    if !st.busy() {
        st.says = st.says(&|s, name| readable(&ctx, s, name));
    }
    let r = Rect::from_min_max(pos2(r.left(), r.top() + steps(ui, st, r, t)), r.max);
    let h = chat::import_height(app, ui, &st.text, r.width()).min(r.height() * 0.6);
    let foot = Rect::from_min_max(pos2(r.left(), r.bottom() - h), r.max);
    // The question comes a moment after the answer before it, as from someone who read that.
    let waits = st.busy() || now < st.answered + PAUSE;
    let asked = st.asked().filter(|_| !waits);
    // Replies to pick from, till something is typed.
    let id = Id::NULL.with("import-replies");
    let bare = st.saving.is_none() && (st.text.trim().is_empty() || st.text == st.put);
    let next = st.asked().filter(|_| bare).map_or(vec![], |q| st.offers(q));
    let list = if waits { &[][..] } else { &next[..] };
    let (tall, grows) = st.offers.offer(ui, id, r.width(), st.answers.len(), list, waits && !next.is_empty());
    let log = Rect::from_min_max(r.min, pos2(r.right(), foot.top() - tall - 14.0));
    let mut c = widgets::child(ui, log, "import-chat");
    st.hover.clear();
    egui::ScrollArea::vertical().id_salt("import-scroll").auto_shrink([false, false]).show(&mut c, |ui| {
        // (Room for the scroll bar.)
        ui.set_width(r.width() - 12.0);
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        said(ui, app, st, asked, waits, t);
        let end = (st.answers.len(), waits);
        // (What is asked stays in view as the replies take their room.)
        if end != st.end || grows {
            st.end = end;
            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
        }
    });
    let saving = st.saving.is_some();
    let last = st.says.iter().filter(|s| s.q.is_some()).count() <= st.answers.len() + 1;
    // (A size has its answer on its card; the rest can be left open.)
    let card = matches!(asked, Some(Q::Unit | Q::Thick));
    let word = match asked {
        _ if saving => Some(("Importing…", true)),
        _ if last && st.sorted.is_some() => Some(("Import", true)),
        // (Nothing is asked before the files are read.)
        _ if st.sorted.is_none() || !st.text.trim().is_empty() => None,
        _ if card => Some(("Next", true)),
        _ => Some(("Skip", false)),
    };
    let placeholder = match asked {
        Some(Q::Unit) => "e.g. it’s in inches",
        Some(Q::Thick) => "e.g. 5 mm",
        Some(Q::Material) => "e.g. the plates are steel, the rest PETG",
        Some(Q::Moves) => "e.g. the arm swings 90° on the post",
        Some(Q::More) => "Add files or write a note",
        None => "",
    };
    let pressed = chat::import_composer(app, ui, foot, ImportBox { text: &mut st.text, placeholder, ready: asked.is_some() && !saving, word, empty: card, last });
    if pressed.add {
        choose(ui, st);
    }
    // One that is clicked is sent as if it was written.
    let picked = st.offers.show(ui, id, foot.min, r.width());
    let reply = if asked.is_some() && !saving { picked.or_else(|| st.replies.pop_front()) } else { None };
    if let Some(q) = asked.filter(|_| pressed.send || reply.is_some()) {
        let text = reply.unwrap_or_else(|| std::mem::take(&mut st.text));
        st.answer(&ctx, q, &text);
        return last;
    }
    if !st.replies.is_empty() {
        ctx.request_repaint();
    }
    false
}

/// How long the next question takes to come.
const PAUSE: f64 = 0.55;

/// How far through the questions it is: a piece for each, filled once it is answered, and a click
/// on one goes back to it. Returns the room it took.
fn steps(ui: &mut Ui, st: &mut Import, r: Rect, t: &Theme) -> f32 {
    const GAP: f32 = 5.0;
    const TALL: f32 = 5.0;
    let ctx = ui.ctx().clone();
    let open = st.says.iter().filter_map(|s| s.q).filter(|q| st.answers.iter().all(|a| a.0 != *q)).count();
    let (done, n) = (st.answers.len(), st.answers.len() + open);
    let k = widgets::anim(ui, Id::NULL.with("import-steps"), n > 1, 0.3);
    if n < 2 {
        return 24.0 * k;
    }
    let w = (r.width() - GAP * (n - 1) as f32) / n as f32;
    let mut back = None;
    for i in 0..n {
        let at = Rect::from_min_size(pos2(r.left() + i as f32 * (w + GAP), r.top()), vec2(w, TALL));
        let mut p = ui.painter().clone();
        p.multiply_opacity(k);
        let id = Id::NULL.with(("import-step", i));
        let can = i < done && st.saving.is_none();
        let resp = ui.interact(at.expand2(vec2(GAP / 2.0, 7.0)), id, if can { Sense::click() } else { Sense::hover() });
        let resp = if can { resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Change this answer") } else { resp };
        let lit = if can { widgets::hover_css(ui, &resp) } else { 0.0 };
        p.rect_filled(at.expand2(vec2(0.0, lit)), cr(TALL / 2.0 + lit), t.bg3);
        // (The one asked now is begun.)
        let full = widgets::tween(&ctx, id.with("full"), if i < done { 1.0 } else if i == done { 0.35 } else { 0.0 }, 0.4, ease);
        if full > 0.0 {
            let fill = Rect::from_min_size(at.min, vec2((w * full).max(TALL), TALL)).expand2(vec2(0.0, lit));
            p.rect_filled(fill, cr(TALL / 2.0 + lit), t.accent);
        }
        if resp.clicked() {
            back = Some(i);
        }
    }
    if let Some(i) = back {
        st.back(i);
    }
    24.0 * k
}

/// The files added after `after` answers, as the chat shows the ones sent with a message.
/// A click opens one large.
fn sent(ui: &mut Ui, app: &mut App, st: &mut Import, after: usize) {
    let on: Vec<usize> = st.files.iter().enumerate().filter(|(_, f)| f.after == after).map(|(i, _)| i).collect();
    if on.is_empty() {
        return;
    }
    let (top, w) = (ui.cursor().min, ui.available_width());
    let (mut drop, mut open) = (None, None);
    let saving = st.saving.is_some();
    let accent = crate::widgets::theme(ui.ctx()).accent;
    let items: Vec<&Sent> = on.iter().map(|&i| &st.files[i].sent).collect();
    let end = sent_each(ui, &items, 0x1_0000 + after as u64, top.x + w, top.y, w, |_, _| (true, false), |k, r, hit| {
        if hit {
            open = Some((on[k], r));
        }
        // As a file in the composer is taken off again.
        if saving || !ui.rect_contains_pointer(r) {
            return;
        }
        let c = pos2(r.right() - 15.0, r.top() + 15.0);
        let resp = ui.interact(Rect::from_center_size(c, vec2(23.0, 23.0)), Id::NULL.with(("import-remove", &st.files[on[k]].path)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Remove");
        ui.painter().circle_filled(c, 10.0, egui::Color32::from_black_alpha(if resp.hovered() { 230 } else { 165 }));
        icons::paint(ui.painter(), icons::X, c, 12.0, egui::Color32::WHITE);
        widgets::ring(ui.painter(), &resp, Rect::from_center_size(c, vec2(20.0, 20.0)), 10.0, accent);
        if resp.clicked() {
            drop = Some(on[k]);
        }
    });
    ui.allocate_exact_size(vec2(w, end - top.y), Sense::hover());
    ui.add_space(8.0);
    if let Some((i, r)) = open.filter(|_| drop.is_none()) {
        app.editor.chat.look_at(ui.ctx(), st.files.iter().map(|f| f.path.clone()).collect(), i, r);
    }
    if let Some(i) = drop {
        st.files.remove(i);
        // (What was said names files by their place.)
        st.says.clear();
        st.stale = true;
    }
}

/// The chat: the files and what Ploceus says of them, each question with its answer, and the one
/// that is `asked` now, or that something is still to come (`waits`).
fn said(ui: &mut Ui, app: &mut App, st: &mut Import, asked: Option<Q>, waits: bool, t: &Theme) {
    let ctx = ui.ctx().clone();
    let w = ui.available_width();
    let (mut again, mut wanted) = (vec![], vec![]);
    let gap = |ui: &mut Ui| ui.add_space(8.0);
    sent(ui, app, st, 0);
    let says = st.says.clone();
    for s in says.iter().filter(|s| s.q.is_none()) {
        say(ui, st, s, &mut again, &mut wanted, t);
        ui.add_space(6.0);
    }
    let mut back = None;
    for (i, (q, text)) in st.answers.clone().iter().enumerate() {
        if let Some(s) = says.iter().find(|s| s.q == Some(*q)) {
            say(ui, st, s, &mut again, &mut wanted, t);
        }
        gap(ui);
        let at = ui.cursor().min;
        let b = chat::bubble(ui, text, pos2(at.x + w, at.y), w, ("import-answer", i));
        let row = Rect::from_min_max(at, pos2(at.x + w, b.bottom()));
        if st.saving.is_none() && ui.rect_contains_pointer(row) && IconBtn::new(icons::PENCIL).ghost().size(28.0).icon_size(14.0).show(ui, pos2(b.left() - 20.0, b.center().y), ("import-change", i)).on_hover_text("Change this answer").clicked() {
            back = Some(i);
        }
        ui.allocate_exact_size(vec2(w, b.height()), Sense::hover());
        gap(ui);
        sent(ui, app, st, i + 1);
    }
    if waits {
        let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
        chat::working_dots(ui, ui.painter(), pos2(r.left() + 7.0, r.center().y), 12.0, t.text, st.answered.max(st.opened));
        if st.reading() || st.sorted.is_none() {
            let what = if st.files.len() == 1 { "Reading your file" } else { "Reading your files" };
            put(ui.painter(), pos2(r.left() + 24.0, r.center().y), Align2::LEFT_CENTER, galley(ui, what, sans(SIZE, 500), t.text2));
        }
        ctx.request_repaint();
    }
    if let Some(s) = asked.and_then(|q| says.iter().find(|s| s.q == Some(q))) {
        let since = widgets::appeared(&ctx, Id::NULL.with(("import-asked", st.answers.len())), true).unwrap_or(0.0);
        let k = widgets::play(&ctx, since, 0.0, 0.35, ease);
        ui.scope(|ui| {
            ui.set_opacity(ui.opacity() * k);
            say(ui, st, s, &mut again, &mut wanted, t);
        });
    }
    if let Some(e) = &st.problem {
        gap(ui);
        say(ui, st, &Say::new(e.clone()), &mut again, &mut wanted, t);
    }
    if let Some(i) = back {
        st.back(i);
    }
    // The parts' pictures, a few at a time.
    if let (Some(s), Some(rs), Some(renderer)) = (&st.sorted, app.rs.clone(), app.renderer.as_mut()) {
        let ppp = ctx.pixels_per_point().max(1.0);
        for part in wanted.into_iter().filter(|p| *p < s.all.parts.len()).take(3) {
            let made = renderer.thumbnail_of(&rs, s.kind, crate::models::DEFAULT_COLOR, 96.0, ppp, Some(&s.all.parts[part].name));
            st.pics.insert(part, made);
            ctx.request_repaint();
        }
    }
    for i in again {
        st.files[i].read(&ctx);
        st.stale = true;
    }
}

const SIZE: f32 = 14.5;
const LINE: f32 = 1.45;

/// A thing Ploceus says, with its card.
fn say(ui: &mut Ui, st: &mut Import, s: &Say, again: &mut Vec<usize>, wanted: &mut Vec<usize>, t: &Theme) {
    let w = ui.available_width();
    let text = american(&s.text);
    let h = chat::md_measure(ui, w, &text, SIZE, LINE);
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if ui.is_rect_visible(r) {
        chat::md(ui, ui.painter(), r.min, w, &text, SIZE, LINE, t.text);
    }
    let mut all = r;
    if let Some(card) = &s.card {
        let live = s.of.iter().any(|l| !l.is_empty());
        let id = Id::NULL.with(("import-card", &card.title));
        let at = ui.cursor().min + vec2(0.0, 2.0);
        let laid = found::card(ui, at, w, card, id, st.shown.contains(&card.title), live, matches!(s.ask, Some(Ask::Unit)));
        if laid.toggled && !st.shown.remove(&card.title) {
            st.shown.insert(card.title.clone());
        }
        for (i, row) in laid.rows.iter().filter(|_| live) {
            let Some(&part) = s.of[*i].first() else { continue };
            match st.pics.get(&part) {
                Some((target, size)) => {
                    if let Some(tex) = target.tex {
                        ui.painter().with_clip_rect(laid.clip).image(tex, crate::viewer::thumb_rect(*size, found::picture(*row)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                }
                None => wanted.push(part),
            }
            if let Some(Ask::Thick(files)) = &s.ask {
                let field = Rect::from_center_size(pos2(row.right() - 62.0, row.center().y), vec2(58.0, 28.0));
                let p = ui.painter().clone();
                p.rect(field, cr(9.0), t.bg1, Stroke::new(1.0, t.line2), StrokeKind::Inside);
                put(&p, pos2(field.right() + 7.0, row.center().y), Align2::LEFT_CENTER, galley(ui, "mm", sans(13.0, 480), t.text2));
                let edit = egui::TextEdit::singleline(&mut st.files[files[*i]].thick).id_salt(("import-thick", files[*i])).frame(egui::Frame::NONE).font(sans(13.5, 540)).text_color(t.text).align(Align2::CENTER_CENTER).margin(egui::Margin::ZERO);
                // (In a ui of its own: it takes no room under the card.)
                if widgets::child(ui, field, ("import-field", files[*i])).put(field.shrink2(vec2(6.0, 0.0)), edit).lost_focus() {
                    // (No thickness at all would leave no part to ask about.)
                    if st.files[files[*i]].asked().thick.is_none() {
                        st.files[files[*i]].thick = "3".into();
                    }
                    again.push(files[*i]);
                }
            }
        }
        if let Some(Ask::Unit) = s.ask {
            let mut unit = st.unit;
            widgets::segmented(ui, laid.head.right_center() + vec2(0.0, 1.0), Align2::RIGHT_CENTER, "import-unit", &UNITS.map(|u| SegOpt::label(u.0)), &mut unit, true);
            if unit != st.unit {
                again.extend(st.take_unit(unit));
            }
        }
        if let Some(i) = laid.over {
            st.hover = s.of[i].clone();
        }
        let (r, _) = ui.allocate_exact_size(vec2(w, laid.height + 2.0), Sense::hover());
        all = all.union(r);
    }
    // (The sentence itself: all it is about.)
    if st.hover.is_empty() && !s.parts.is_empty() && ui.rect_contains_pointer(all) {
        st.hover = s.parts.clone();
    }
}

/// `s` with the letters the app's font does not have written plainly (`Lengőkar` has no `ő`); where
/// that does not help (`底座`), the name the part has in the design.
fn readable(ctx: &Context, s: &str, name: &str) -> String {
    let font = sans(14.5, 700);
    ctx.fonts_mut(|f| {
        let out: String = s.chars().map(|c| if f.has_glyph(&font, c) { c.to_string() } else { ploceus_eval::incoming::plain(&c.to_string()) }).collect();
        if f.has_glyphs(&font, &out) { out } else { name.replace('_', " ") }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(ctx: &Context, st: &mut Import) {
        for _ in 0..600 {
            st.poll(ctx);
            if !st.stale && !st.reading() && st.sorting.is_none() && st.saving.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("still reading");
    }

    fn cad(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/ploceus-kernel/tests").join(name)
    }

    /// Files dropped on the window become a design of their parts, with what was picked for them;
    /// what cannot come in says what to do, and what is about them goes along.
    #[test]
    fn dropped_files_become_a_design() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("Pin-holder");
        std::fs::create_dir_all(from.join("docs")).unwrap();
        std::fs::copy(cad("dialects/onshape_assembly_m.step"), from.join("holder.STEP")).unwrap();
        std::fs::copy(cad("cad/plate.stl"), from.join("plate.stl")).unwrap();
        std::fs::write(from.join("docs/notes.txt"), "it holds pins").unwrap();
        std::fs::write(from.join("old.SLDPRT"), "").unwrap();
        std::fs::write(from.join("broken.stp"), "not a STEP file").unwrap();
        let ctx = Context::default();
        let mut app = App::bare();
        open(&mut app, &ctx, vec![from.clone()]);
        let mut st = app.import.take().unwrap();
        done(&ctx, &mut st);
        let said: Vec<_> = st.files.iter().map(|f| (shown(&f.path), match (&f.what, &f.state) {
            (What::No(why, fix), _) => format!("{why}. {fix}"),
            (_, State::Failed(..)) => "failed".into(),
            (_, State::Read(r)) => format!("{} parts", r.parts.len()),
            _ => "kept".into(),
        })).collect();
        let of = |n: &str| said.iter().find(|s| s.0 == n).unwrap().1.as_str();
        assert_eq!((of("holder.STEP"), of("plate.stl"), of("notes.txt"), of("broken.stp")), ("3 parts", "1 parts", "kept", "failed"));
        assert!(of("old.SLDPRT").contains("SolidWorks") && of("old.SLDPRT").contains("STEP"), "{}", of("old.SLDPRT"));
        // Two of the three are the same block: they are asked about once.
        let labels: Vec<_> = st.sorted.as_ref().unwrap().open.iter().map(|u| u.parts.len()).collect();
        assert_eq!(labels.iter().sum::<usize>(), 4);
        assert!(labels.contains(&2), "{labels:?}");
        // What the files leave open is said in words, with what to do about it.
        let words = |st: &Import| st.says(&|s, _| s.into()).into_iter().map(|s| format!("{} {:?}", s.text, s.card)).collect::<Vec<_>>();
        let has = |l: &[String], s: &str| assert!(l.iter().any(|x| x.contains(s)), "{s}: {l:#?}");
        let l = words(&st);
        for s in ["I can’t open 2 of these files", "In SolidWorks, export it", "broken.stp", "I’ve read 2 files", "This file doesn’t say its unit", "60 × 40 × 8 mm", "No material"] {
            has(&l, s);
        }
        // One question at a time, till all have an answer; what is said of a unit is taken as that.
        st.says = st.says(&|s, _| s.into());
        assert_eq!(st.asked(), Some(Q::Unit));
        st.answer(&ctx, Q::Unit, "no, that one is in inches");
        done(&ctx, &mut st);
        has(&words(&st), "1524 × 1016 × 203.2 mm");
        let designs = dir.path().join("designs");
        assert_eq!(st.title(), "Pin holder");
        st.save(&ctx, designs.clone());
        let folder = st.saving.take().unwrap().recv().unwrap().unwrap();
        assert_eq!(folder, designs.join("Pin holder"));
        let src = std::fs::read_to_string(folder.join(crate::home::ENTRY)).unwrap();
        assert!(src.starts_with("design pin_holder \"Pin holder\"") && src.contains("scale: 25.4"), "{src}");
        let m = ploceus_eval::evaluate_in(&src, Some(&folder));
        let errors: Vec<_> = m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).map(|d| d.code).collect();
        assert!(errors.iter().all(|c| *c == "E0622") && m.parts.len() == 4, "{errors:?}");
        // An answer can be taken back; it is there again to change, and so are those after it.
        for (q, text) in [(Q::Material, " All PETG. "), (Q::Moves, "")] {
            assert_eq!(st.asked(), Some(q));
            st.answer(&ctx, q, text);
        }
        st.back(1);
        assert_eq!((st.asked(), st.text.as_str()), (Some(Q::Material), "All PETG."));
        st.answer(&ctx, Q::Material, "All ABS.");
        assert_eq!((st.asked(), st.text.as_str()), (Some(Q::Moves), "I’m not sure. Work it out."));
        for (q, text) in [(Q::Moves, ""), (Q::More, "Make it blue.")] {
            assert_eq!(st.asked(), Some(q));
            st.answer(&ctx, q, text);
        }
        assert_eq!(st.asked(), None);
        // The chat goes on in the design: the files, each question and its answer, and the last
        // of them as the message.
        let mut asked = vec![];
        let chat = st.hand_over(&|s, _| s.into(), &mut |p| {
            asked.push(p);
            None
        });
        // (Every part on a card is pictured.)
        assert!(asked.len() >= 4, "{asked:?}");
        assert_eq!((chat.text.as_str(), chat.cad.len(), chat.files.len()), ("Make it blue.", 2, 1));
        let answers: Vec<&str> = chat.said.iter().filter_map(|s| if let Said::User(t) = s { Some(t.as_str()) } else { None }).collect();
        assert_eq!(answers, ["no, that one is in inches", "All ABS.", "I’m not sure. Work it out."]);
        assert!(chat.said.iter().any(|s| matches!(s, Said::Ploceus(_, Some(c)) if c.title == "No material" && c.count == 4)));
        assert!(chat.about.contains("holder.STEP, plate.stl") && chat.about.contains("made of: `") && chat.about.contains("Test nothing"), "{}", chat.about);
        // The same again: a folder beside it.
        st.save(&ctx, designs.clone());
        assert_eq!(st.saving.take().unwrap().recv().unwrap().unwrap(), designs.join("Pin holder 2"));
    }

    /// Which model is to finish it is asked on top of the window, the second time too.
    #[test]
    fn the_model_is_asked_for_over_the_window_each_time() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(cad("dialects/onshape_assembly_m.step"), dir.path().join("holder.step")).unwrap();
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let mut app = App::bare();
        app.editor.chat.fixed_agents();
        open(&mut app, &ctx, vec![dir.path().join("holder.step")]);
        done(&ctx, app.import.as_mut().unwrap());
        for q in [Q::Material, Q::Moves] {
            app.import.as_mut().unwrap().answers.push((q, "x".into()));
        }
        let mut time = 0.0;
        let mut frame = |app: &mut App, key: Option<egui::Key>| {
            time += 1.0;
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }).into_iter().collect();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1300.0, 850.0))), time: Some(time), events, ..Default::default() };
            ctx.run_ui(input, |ui| show(app, ui.ctx())).textures_delta.clear();
        };
        let box_id = Id::NULL.with("import-text");
        for _ in 0..3 {
            for _ in 0..3 {
                frame(&mut app, None);
                ctx.memory_mut(|m| m.request_focus(box_id));
            }
            frame(&mut app, Some(egui::Key::Enter));
            assert!(app.editor.chat.picking());
            frame(&mut app, None);
            frame(&mut app, None);
            // (Over the message box, near the window's right foot.)
            let top = ctx.layer_id_at(pos2(1000.0, 700.0)).unwrap();
            assert_eq!(top.id, Id::NULL.with("model-picker-popup"));
            frame(&mut app, Some(egui::Key::Escape));
            assert!(!app.editor.chat.picking() && app.import.as_ref().is_some_and(|i| i.closing.is_none()));
        }
    }

    #[test]
    fn a_reply_to_pick_says_what_is_understood() {
        let mut app = App::bare();
        open(&mut app, &Context::default(), vec![]);
        let mut st = app.import.take().unwrap();
        for unit in 0..UNITS.len() {
            st.unit = unit;
            let l = st.offers(Q::Unit);
            assert_eq!(unit_in(&l[0]), Some(unit));
            assert!(unit_in(&l[1]).is_some_and(|u| u != unit), "{l:?}");
        }
        assert!(st.offers(Q::Thick).iter().all(|s| number_in(s).is_some() && unit_in(s) == Some(0)));
    }

    #[test]
    fn a_size_is_read_from_what_is_written() {
        assert_eq!([number_in("about 3,5 mm"), number_in("3."), number_in("thin"), number_in("0"), number_in("1/8\""), number_in("1 1/2 in"), number_in("3 or 4")], [Some(3.5), Some(3.0), None, None, Some(0.125), Some(1.5), None]);
        assert_eq!([unit_in("Inches please"), unit_in("1/8\""), unit_in("4mm"), unit_in("centimetres"), unit_in("yes"), unit_in("0.5 in"), unit_in("it goes in a box")], [Some(2), Some(2), Some(0), Some(1), None, Some(2), None]);
        assert_eq!(unit_in("the plate in inches, the rest in mm"), None);
    }
}
