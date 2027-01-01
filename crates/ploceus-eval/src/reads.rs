//! What a step of the build reads, written down as it reads it.
//!
//! A step (a feature line, a check, a part from the standard library) is worked out from its
//! own text and from what it looks up on the way: params and lets, components, parts built
//! above it. [`Ev`] keeps those in the wrappers below, which note every lookup while a step is
//! being recorded ([`Reads::begin`] .. [`Reads::end`]). The rebuild cache keeps the notes with
//! the step's result, each with a key of what the lookup gave ([`Dep`], [`Ev::now`]): the
//! result is used again only where the same lookups would give the same things.
//!
//! Nothing can be read past the notes: the maps and the list are private to the wrappers, a
//! lookup by name notes that name, and any use of a whole list notes all of it.

use crate::value::Value;
use crate::{Ev, FeatInfo, FeatureReport, Inst, PartModel};
use ploceus_geom::Fingerprint;
use ploceus_kernel::Body;
use ploceus_lang::ast::Component;
use std::collections::{HashMap, HashSet};
use std::hash::Hasher;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub(crate) type Key = (u64, u64);
type Box3 = (ploceus_geom::Vec3, ploceus_geom::Vec3);

/// Two independent 64-bit hashes made in one pass, a word at a time (as the kernel's face
/// keys): made of whole bodies, and nobody chooses designs to collide.
pub(crate) struct Fp(u64, u64);

impl Fp {
    pub fn new(tag: &str) -> Fp {
        let mut h = Fp(0x243f_6a88_85a3_08d3, 0x1319_8a2e_0370_7344);
        h.str(tag);
        h
    }
    fn word(&mut self, x: u64) {
        let mix = |a: u64, k: u64| {
            let m = a as u128 * k as u128;
            (m as u64) ^ (m >> 64) as u64
        };
        self.0 = mix(self.0 ^ x, 0x9e37_79b9_7f4a_7c15).wrapping_add(0xa409_3822_299f_31d1);
        self.1 = mix(self.1.rotate_left(29) ^ x, 0xd6e8_feb8_6659_fd93).wrapping_add(0x082e_fa98_ec4e_6c89);
    }
    pub fn str(&mut self, s: &str) -> &mut Fp {
        self.write(s.as_bytes());
        self
    }
    pub fn key(&mut self, k: Key) -> &mut Fp {
        self.word(k.0);
        self.word(k.1);
        self
    }
    pub fn num(&mut self, x: f64) -> &mut Fp {
        self.word(x.to_bits());
        self
    }
    pub fn int(&mut self, x: usize) -> &mut Fp {
        self.word(x as u64);
        self
    }
    pub fn of(&mut self, x: &impl Fingerprint) -> &mut Fp {
        x.fingerprint(self);
        self
    }
    /// A value by its `{:?}` text (numbers print exactly).
    pub fn debug(&mut self, x: &impl std::fmt::Debug) -> &mut Fp {
        use std::fmt::Write;
        let _ = write!(self, "{x:?}");
        self.word(0x5bd1_e995);
        self
    }
    pub fn end(&self) -> Key {
        (self.0, self.1)
    }
}

impl Hasher for Fp {
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut w = [0u8; 8];
            w[..c.len()].copy_from_slice(c);
            self.word(u64::from_le_bytes(w));
        }
        self.word(bytes.len() as u64);
    }
    fn write_u64(&mut self, x: u64) {
        self.word(x);
    }
    fn write_usize(&mut self, x: usize) {
        self.word(x as u64);
    }
    fn write_u8(&mut self, x: u8) {
        self.word(x as u64);
    }
    fn write_u32(&mut self, x: u32) {
        self.word(x as u64);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

impl std::fmt::Write for Fp {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.write(s.as_bytes());
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------
// The notes

/// One thing a step looked up.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Dep {
    /// The value of a name (or that it has none).
    Var(String),
    /// Every name with a value (for "did you mean").
    Vars,
    /// Which part a name is, and whether it is built yet.
    Name(String),
    /// Every part's name and place.
    Names,
    /// A component by name (or that there is none).
    Comp(String),
    /// A part, whole.
    Part(usize),
    /// How many parts are built.
    Count,
    /// Every part built so far.
    Parts,
    /// A file it read: how long it is and when it was last written.
    File(std::path::PathBuf),
    /// All the text of the design: what the step made points outside its own lines.
    Text,
}

/// The notes of the steps being recorded, innermost last. Shared by the wrappers of one `Ev`
/// (and by the threads that read them).
#[derive(Default)]
pub(crate) struct Reads {
    depth: AtomicUsize,
    open: Mutex<Vec<(Vec<Dep>, HashSet<Dep>)>>,
}

impl Reads {
    pub fn new() -> Arc<Reads> {
        Arc::new(Reads::default())
    }
    pub fn on(&self) -> bool {
        self.depth.load(Ordering::Relaxed) > 0
    }
    pub fn note(&self, d: impl FnOnce() -> Dep) {
        if self.on()
            && let Some(last) = self.open.lock().unwrap().last_mut()
        {
            let d = d();
            if !last.1.contains(&d) {
                last.1.insert(d.clone());
                last.0.push(d);
            }
        }
    }
    pub fn begin(&self) {
        self.open.lock().unwrap().push(Default::default());
        self.depth.fetch_add(1, Ordering::Relaxed);
    }
    /// What was read since the last `begin`, which goes on.
    pub fn so_far(&self) -> Vec<Dep> {
        self.open.lock().unwrap().last().map(|o| o.0.clone()).unwrap_or_default()
    }
    /// What was read since the matching `begin`, in the order first read. The step around this
    /// one read it too.
    pub fn end(&self) -> Vec<Dep> {
        let got = {
            let mut open = self.open.lock().unwrap();
            self.depth.fetch_sub(1, Ordering::Relaxed);
            open.pop().map(|o| o.0).unwrap_or_default()
        };
        for d in &got {
            self.note(|| d.clone());
        }
        got
    }
}

// ---------------------------------------------------------------------------------------
// The wrappers

/// The values of names: params, lets, sketches.
#[derive(Clone)]
pub(crate) struct Vars {
    map: HashMap<String, (Value, Arc<std::sync::OnceLock<Key>>)>,
    /// Names given values by a component (or library part) being built, and by which: they come
    /// from what the step works out, not from the design around it.
    inner: HashMap<String, u32>,
    level: u32,
    reads: Arc<Reads>,
}

impl Vars {
    pub fn new(reads: &Arc<Reads>) -> Vars {
        Vars { map: HashMap::new(), inner: HashMap::new(), level: 0, reads: reads.clone() }
    }
    /// The same values, noting to `reads`.
    pub fn with(&self, reads: &Arc<Reads>) -> Vars {
        Vars { reads: reads.clone(), ..self.clone() }
    }
    /// From now on names are given values by a component or a library part (until the caller
    /// puts back the `Vars` it had).
    pub fn enter(&mut self) {
        self.level += 1;
    }
    fn note(&self, n: &str) {
        match self.inner.get(n) {
            None => self.reads.note(|| Dep::Var(n.to_string())),
            Some(l) if *l == self.level => {}
            // A component used inside another sees the other's own names: what it gives then
            // depends on who used it first.
            Some(_) => self.reads.note(|| Dep::Text),
        }
    }
    pub fn get(&self, n: &str) -> Option<&Value> {
        self.note(n);
        self.map.get(n).map(|v| &v.0)
    }
    pub fn insert(&mut self, n: String, v: Value) {
        if self.level > 0 {
            self.inner.insert(n.clone(), self.level);
        } else {
            self.inner.remove(&n);
            // (No step gives names values out here; if one did, what it made of them would
            // not be known by its notes.)
            self.reads.note(|| Dep::Text);
        }
        self.map.insert(n, (v, Default::default()));
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.reads.note(|| Dep::Vars);
        self.map.keys()
    }
    fn key(&self, n: &str) -> Key {
        self.map.get(n).map_or((0, 0), |(v, k)| *k.get_or_init(|| Fp::new("value").debug(v).end()))
    }
    fn all_key(&self) -> Key {
        let mut names: Vec<&String> = self.map.keys().collect();
        names.sort();
        let mut h = Fp::new("values");
        for n in names {
            h.str(n).key(self.key(n));
        }
        h.end()
    }
}

/// The parts' places in the file, by name (known before any is built).
#[derive(Clone)]
pub(crate) struct Names {
    map: Arc<HashMap<String, usize>>,
    reads: Arc<Reads>,
}

impl Names {
    pub fn new(reads: &Arc<Reads>) -> Names {
        Names { map: Default::default(), reads: reads.clone() }
    }
    pub fn with(&self, reads: &Arc<Reads>) -> Names {
        Names { reads: reads.clone(), ..self.clone() }
    }
    pub fn insert(&mut self, n: String, i: usize) {
        Arc::make_mut(&mut self.map).insert(n, i);
    }
    pub fn get(&self, n: &str) -> Option<&usize> {
        self.reads.note(|| Dep::Name(n.to_string()));
        self.map.get(n)
    }
    pub fn contains_key(&self, n: &str) -> bool {
        self.get(n).is_some()
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.reads.note(|| Dep::Names);
        self.map.keys()
    }
}

/// Components by name, each with a key of its text and the file it is from.
#[derive(Clone)]
pub(crate) struct Comps {
    map: HashMap<String, (Component, Key)>,
    /// The design's own `catalog` entries, for the words of holes and hardware lines.
    own: Arc<Vec<crate::catalog::Entry>>,
    reads: Arc<Reads>,
}

impl Comps {
    pub fn new(reads: &Arc<Reads>) -> Comps {
        Comps { map: HashMap::new(), own: Arc::default(), reads: reads.clone() }
    }
    pub fn with(&self, reads: &Arc<Reads>) -> Comps {
        Comps { reads: reads.clone(), ..self.clone() }
    }
    /// `text`: the component as written; `from`: the file it is from, when not the design's own.
    pub fn insert(&mut self, n: String, c: Component, text: &str, from: &str) {
        let key = Fp::new("component").str(text).str(from).end();
        if c.catalog.is_some() {
            let mut own: Vec<_> = Arc::try_unwrap(std::mem::take(&mut self.own)).unwrap_or_else(|a| a.iter().map(|e| crate::catalog::Entry::of(&e.comp(), &e.text)).collect());
            own.push(crate::catalog::Entry::of(&c, text));
            self.own = Arc::new(own);
        }
        self.map.insert(n, (c, key));
    }
    /// The design's own catalogue entries: words are looked up in all of them, so what is made
    /// from one depends on the whole text.
    pub fn own_entries(&self) -> Arc<Vec<crate::catalog::Entry>> {
        self.own();
        self.own.clone()
    }
    pub fn own(&self) -> &[crate::catalog::Entry] {
        if !self.own.is_empty() {
            self.reads.note(|| Dep::Text);
        }
        &self.own
    }
    pub fn get(&self, n: &str) -> Option<&Component> {
        self.reads.note(|| Dep::Comp(n.to_string()));
        self.map.get(n).map(|c| &c.0).or_else(|| crate::stdparts::shape(n))
    }
    /// One of Ploceus's own shapes, not one of the design's.
    pub fn built_in(&self, n: &str) -> bool {
        !self.map.contains_key(n) && crate::stdparts::shape(n).is_some()
    }
    pub fn contains_key(&self, n: &str) -> bool {
        self.get(n).is_some()
    }
}

/// The parts built so far. Cheap to copy (for work on another thread); each part's key
/// ([`part_key`]) is worked out when first asked for and forgotten when the part is changed.
#[derive(Clone)]
pub(crate) struct Parts {
    list: Arc<Vec<PartModel>>,
    keys: Arc<Mutex<Vec<Option<Key>>>>,
    /// Each body's own key ([`body_key`]), as `keys`.
    bodies: Arc<Mutex<Vec<Option<Key>>>>,
    /// Each body's box, as `keys`.
    boxes: Arc<Mutex<Vec<Option<Option<Box3>>>>>,
    reads: Arc<Reads>,
}

impl Parts {
    pub fn new(reads: &Arc<Reads>) -> Parts {
        Parts { list: Default::default(), keys: Default::default(), bodies: Default::default(), boxes: Default::default(), reads: reads.clone() }
    }
    pub fn with(&self, reads: &Arc<Reads>) -> Parts {
        Parts { reads: reads.clone(), ..self.clone() }
    }
    /// The key of part `i`'s body alone, for results that read nothing else of the part.
    pub fn body(&self, i: usize) -> Key {
        self.reads.note(|| Dep::Part(i));
        let Some(b) = self.list.get(i).and_then(|p| p.body.as_ref()) else { return (0, 0) };
        let mut keys = self.bodies.lock().unwrap();
        if keys.len() < self.list.len() {
            keys.resize(self.list.len(), None);
        }
        *keys[i].get_or_insert_with(|| body_key(b))
    }
    /// The box of part `i`'s body, worked out once (a dozen looks at the finished parts ask).
    pub fn bounds(&self, i: usize) -> Option<Box3> {
        self.reads.note(|| Dep::Part(i));
        let b = self.list.get(i)?.body.as_ref()?;
        if let Some(Some(known)) = self.boxes.lock().unwrap().get(i) {
            return *known;
        }
        let made = crate::cache::memo(|| Fp::new("bounds").key(self.body(i)).end(), || b.bounds());
        let mut boxes = self.boxes.lock().unwrap();
        if boxes.len() < self.list.len() {
            boxes.resize(self.list.len(), None);
        }
        boxes[i] = Some(made);
        made
    }
    /// Part `i` (all of them when `None`) is about to change.
    fn forget(&mut self, i: Option<usize>) {
        let mut boxes = self.boxes.lock().unwrap().clone();
        match i {
            Some(i) => {
                if let Some(k) = boxes.get_mut(i) {
                    *k = None;
                }
            }
            None => boxes.clear(),
        }
        self.boxes = Arc::new(Mutex::new(boxes));
        let mut own = self.bodies.lock().unwrap().clone();
        match i {
            Some(i) => {
                if let Some(k) = own.get_mut(i) {
                    *k = None;
                }
            }
            None => own.clear(),
        }
        self.bodies = Arc::new(Mutex::new(own));
    }
    fn keys_mut(&mut self) -> std::sync::MutexGuard<'_, Vec<Option<Key>>> {
        // A copy of the parts keeps its own keys once this one changes.
        if Arc::strong_count(&self.keys) > 1 {
            let own = self.keys.lock().unwrap().clone();
            self.keys = Arc::new(Mutex::new(own));
        }
        self.keys.lock().unwrap()
    }
    /// A part finished, with its key when it is known.
    pub fn push(&mut self, pm: PartModel, key: Option<Key>) {
        let n = self.list.len();
        let mut k = self.keys_mut();
        k.resize(n, None);
        k.push(key);
        drop(k);
        if Arc::strong_count(&self.bodies) > 1 || Arc::strong_count(&self.boxes) > 1 {
            self.forget(Some(n));
        }
        Arc::make_mut(&mut self.list).push(pm);
    }
    pub fn len(&self) -> usize {
        self.reads.note(|| Dep::Count);
        self.list.len()
    }
    /// Whether part `i` is built (the note a name's lookup makes covers it: [`Dep::Name`]).
    pub fn built(&self, i: usize) -> bool {
        i < self.list.len()
    }
    pub fn get(&self, i: usize) -> Option<&PartModel> {
        self.reads.note(|| Dep::Part(i));
        self.list.get(i)
    }
    pub fn into_vec(self) -> Vec<PartModel> {
        Arc::try_unwrap(self.list).unwrap_or_else(|a| (*a).clone())
    }
    pub fn key(&self, i: usize) -> Key {
        let Some(pm) = self.list.get(i) else { return (0, 0) };
        if let Some(Some(k)) = self.keys.lock().unwrap().get(i) {
            return *k;
        }
        let k = part_key(pm);
        let mut keys = self.keys.lock().unwrap();
        if keys.len() < self.list.len() {
            keys.resize(self.list.len(), None);
        }
        keys[i] = Some(k);
        k
    }
}

impl std::ops::Index<usize> for Parts {
    type Output = PartModel;
    fn index(&self, i: usize) -> &PartModel {
        self.reads.note(|| Dep::Part(i));
        &self.list[i]
    }
}

impl std::ops::IndexMut<usize> for Parts {
    fn index_mut(&mut self, i: usize) -> &mut PartModel {
        self.forget(Some(i));
        if let Some(k) = self.keys_mut().get_mut(i) {
            *k = None;
        }
        &mut Arc::make_mut(&mut self.list)[i]
    }
}

impl std::ops::Deref for Parts {
    type Target = Vec<PartModel>;
    fn deref(&self) -> &Vec<PartModel> {
        self.reads.note(|| Dep::Parts);
        &self.list
    }
}

impl std::ops::DerefMut for Parts {
    fn deref_mut(&mut self) -> &mut Vec<PartModel> {
        self.forget(None);
        self.keys_mut().clear();
        Arc::make_mut(&mut self.list)
    }
}

impl<'a> IntoIterator for &'a Parts {
    type Item = &'a PartModel;
    type IntoIter = std::slice::Iter<'a, PartModel>;
    fn into_iter(self) -> Self::IntoIter {
        (**self).iter()
    }
}

impl Ev {
    /// The key of what a lookup gives here and now.
    pub(crate) fn now(&self, d: &Dep) -> Key {
        match d {
            Dep::Var(n) => self.vars.key(n),
            Dep::Vars => self.vars.all_key(),
            Dep::Name(n) => match self.part_index.map.get(n) {
                Some(&i) => Fp::new("name").int(i).int(self.parts.built(i) as usize).end(),
                None => (0, 0),
            },
            Dep::Names => {
                let mut all: Vec<_> = self.part_index.map.iter().collect();
                all.sort();
                Fp::new("names").debug(&all).end()
            }
            Dep::Comp(n) => self.components.map.get(n).map_or((0, 0), |c| c.1),
            Dep::Part(i) => self.parts.key(*i),
            Dep::Count => (1, self.parts.list.len() as u64),
            Dep::Parts => {
                let mut h = Fp::new("parts");
                for i in 0..self.parts.list.len() {
                    h.key(self.parts.key(i));
                }
                h.end()
            }
            Dep::File(p) => match std::fs::metadata(p) {
                Ok(m) => Fp::new("file").int(m.len() as usize).debug(&m.modified().ok()).end(),
                Err(_) => (0, 0),
            },
            Dep::Text => self.text_key,
        }
    }
}

// ---------------------------------------------------------------------------------------
// Keys of content

/// A key of a whole body, exactly as stored, with its faces' names. (Every field is named, so
/// one added later does not compile until it is hashed.)
pub(crate) fn body_key(b: &Body) -> Key {
    use ploceus_kernel::topo::{Coedge, Edge, Face, Loop, Shell, Vertex};
    let mut h = Fp::new("body");
    // (`boxed` is worked out from the rest.)
    let Body { surfaces, vertices, edges, coedges, loops, faces, shells, made, boxed: _ } = b;
    for n in [surfaces.len(), vertices.len(), edges.len(), coedges.len(), loops.len(), faces.len(), shells.len(), made.len()] {
        h.int(n);
    }
    for s in surfaces {
        h.of(s);
    }
    for Vertex { point, tol } in vertices {
        h.of(point).num(*tol);
    }
    for Edge { curve, t0, t1, start, end, tol } in edges {
        h.of(curve).num(*t0).num(*t1).num(*tol).int(start.ix()).int(end.ix());
    }
    for Coedge { edge, forward, pcurve, loop_ } in coedges {
        h.int(edge.ix()).of(forward).of(pcurve).int(loop_.ix());
    }
    for Loop { face, coedges } in loops {
        h.int(face.ix()).int(coedges.len());
        for c in coedges {
            h.int(c.ix());
        }
    }
    for Face { surface, sense, loops, shell, tag, merged } in faces {
        h.int(surface.ix()).of(sense).int(shell.ix()).int(loops.len()).int(merged.len());
        for l in loops {
            h.int(l.ix());
        }
        for t in std::iter::once(tag).chain(merged) {
            let ploceus_kernel::Tag { feature, role, instance } = t;
            h.str(feature).str(role).int(*instance as usize);
        }
    }
    for ploceus_kernel::topo::Made { tag: ploceus_kernel::Tag { feature, role, instance }, rings, left } in made {
        h.str(feature).str(role).int(*instance as usize).int(left.len());
        for rings in std::iter::once(rings).chain(left) {
            h.int(rings.len());
            for r in rings.iter() {
                h.int(r.len());
                for q in r {
                    h.of(q);
                }
            }
        }
    }
    for Shell { faces } in shells {
        h.int(faces.len());
        for f in faces {
            h.int(f.ix());
        }
    }
    h.end()
}

/// A key of everything a part holds, but how long its features took and where in the text its
/// mechanisms were written (two builds of the same lines agree on the rest).
pub(crate) fn part_key(pm: &PartModel) -> Key {
    let PartModel { name, given, soft, bought, fixed, material, made, grain, of, color, body, features, feats, failed, screws, last_extent, last_volume, added, threads, water, settles, measured: _, mechs, marks, moved: _, weighs, infill, walls, trims, cuts, unblended } = pm;
    let mut h = Fp::new("part");
    h.str(name).of(given).of(soft).of(bought).of(fixed).debug(material).debug(made).debug(grain).debug(of).debug(color).debug(weighs).debug(infill).debug(walls);
    match body {
        None => h.int(0),
        Some(b) => h.int(1).key(body_key(b)),
    };
    match unblended.as_deref() {
        None => h.int(0),
        // (Which line they end with, `feats` says.)
        Some(crate::Unblended { body, inner, last: _, hidden_by }) => h.int(1).key(body_key(body)).debug(inner).num(*hidden_by),
    };
    h.int(features.len());
    for FeatureReport { name, summary, status, volume, ms: _, extent } in features {
        h.str(name).str(summary).debug(status).of(volume);
        boxed(&mut h, extent);
    }
    h.int(feats.len());
    for FeatInfo { name, instances, drawn } in feats {
        h.str(name).int(instances.len()).debug(drawn);
        for Inst { frame, faces, centroid, number, entry, extent } in instances {
            h.of(frame).of(centroid).int(*number as usize).of(&entry.0).of(&entry.1);
            boxed(&mut h, extent);
            h.int(faces.len());
            for (role, place) in faces {
                h.str(role);
                match place {
                    None => h.int(0),
                    Some(ploceus_kernel::FacePlace { frame, lo, hi, area, outline, rounded }) => h.int(1).of(frame).of(lo).of(hi).num(*area).of(outline).debug(rounded),
                };
            }
        }
    }
    h.debug(failed).debug(screws).debug(added).debug(trims).debug(cuts).debug(threads).debug(water).debug(settles).debug(marks);
    boxed(&mut h, last_extent);
    h.of(last_volume).int(mechs.len());
    for crate::mech::MechRec { feature, spec, cutting, frame, span: _ } in mechs {
        h.str(feature).debug(spec).of(cutting).of(frame);
    }
    h.end()
}

fn boxed(h: &mut Fp, b: &Option<(ploceus_geom::Vec3, ploceus_geom::Vec3)>) {
    match b {
        None => h.int(0),
        Some((lo, hi)) => h.int(1).of(lo).of(hi),
    };
}
