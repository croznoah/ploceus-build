//! FreeCAD's own files (`.FCStd`): a zip of the document's tree and each object's shape as BREP.
//! What the tree shows is what comes in, where its groups, assemblies and links put it.

use super::xml::{Ev, Xml};
use super::zip::Zip;
use super::{Piece, brep};
use crate::{FaultKind, KernelError};
use ploceus_geom::{Frame, v3};
use std::collections::{BTreeMap, BTreeSet, HashMap};

type R<T> = Result<T, KernelError>;

#[derive(Default)]
struct Object {
    kind: String,
    label: String,
    shape: Option<String>,
    place: Option<Frame>,
    /// Only a link's: whether the linked object's own place counts too.
    both: bool,
    group: Vec<String>,
    linked: Option<(String, String)>,
    /// Every object it is made with.
    uses: Vec<String>,
    shown: Option<bool>,
    colour: Option<[f64; 3]>,
}

impl Object {
    fn container(&self) -> bool {
        self.shape.is_none() && !self.group.is_empty() || matches!(self.kind.as_str(), "App::Part" | "App::DocumentObjectGroup" | "Assembly::AssemblyObject")
    }
}

fn read(z: &Zip, file: &str, all: &mut BTreeMap<String, Object>) -> Option<()> {
    let text = z.get(file)?;
    let text = String::from_utf8_lossy(&text);
    let (mut object, mut property) = (String::new(), String::new());
    for e in Xml::new(&text) {
        match e {
            Ev::Open("Object" | "ViewProvider", a, _) => {
                object = a.text("name").unwrap_or_default();
                if let Some(k) = a.text("type") {
                    all.entry(object.clone()).or_default().kind = k;
                }
            }
            Ev::Close("Object" | "ViewProvider") => object.clear(),
            Ev::Open("Property", a, _) => property = a.text("name").unwrap_or_default(),
            Ev::Close("Property") => property.clear(),
            Ev::Open(tag, a, _) => {
                let Some(o) = all.get_mut(&object) else { continue };
                match (tag, property.as_str()) {
                    ("String", "Label") => o.label = a.text("value").unwrap_or_default(),
                    ("Part", "Shape") => o.shape = a.text("file").filter(|f| !f.is_empty()),
                    ("PropertyPlacement", "Placement" | "LinkPlacement") => {
                        let n = |k| a.num(k).unwrap_or(0.0);
                        let (x, y, z, w) = (n("Q0"), n("Q1"), n("Q2"), n("Q3"));
                        let l = (x * x + y * y + z * z + w * w).sqrt();
                        let (x, y, z, w) = if l > 0.0 { (x / l, y / l, z / l, w / l) } else { (0.0, 0.0, 0.0, 1.0) };
                        let ax = v3(1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w));
                        let az = v3(2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y));
                        o.place = Some(Frame::new(v3(n("Px"), n("Py"), n("Pz")), az, ax));
                    }
                    ("Bool", "LinkTransform") => o.both = a.get("value") == Some("true"),
                    ("Bool", "Visibility") => o.shown = a.get("value").map(|v| v == "true"),
                    ("PropertyColor", "ShapeColor") => {
                        let c = a.num("value").unwrap_or(0.0) as u32;
                        o.colour = Some([24, 16, 8].map(|k| (c >> k & 255) as f64 / 255.0));
                    }
                    ("XLink", "LinkedObject") => o.linked = a.text("name").map(|n| (a.text("file").unwrap_or_default(), n)),
                    ("Link", "Group") => o.group.extend(a.text("value")),
                    ("Link" | "LinkSub" | "XLink", _) => o.uses.extend(a.text("value").or(a.text("name")).or(a.text("obj"))),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    Some(())
}

struct Tree<'a> {
    z: Zip<'a>,
    all: BTreeMap<String, Object>,
    used: BTreeSet<String>,
    /// Whether the file says what is shown.
    seen: bool,
    out: Vec<Piece>,
    /// The pieces each object's file made, and what they are placed by.
    made: HashMap<(String, Vec<String>), std::ops::Range<usize>>,
}

impl Tree<'_> {
    fn walk(&mut self, name: &str, at: Frame, own: Option<Frame>, within: &[String], root: bool, deep: usize) -> R<()> {
        let Some(o) = self.all.get(name).filter(|_| deep < 32) else { return Ok(()) };
        if root && if self.seen { o.shown == Some(false) } else { self.used.contains(name) } {
            return Ok(());
        }
        // (A link puts what it shows where it says, not where that is.)
        let place = own.or(o.place).unwrap_or(Frame::WORLD);
        if let Some((file, to)) = &o.linked {
            let (to, both) = (to.clone(), o.both);
            if !file.is_empty() {
                let why = KernelError::new(format!("it is in another FreeCAD file, \"{file}\"")).kind(FaultKind::Unsupported).hint("import that file too, or export the whole assembly as STEP");
                self.out.push(Piece { text: Err(why), places: vec![at], name: o.label.clone(), within: within.to_vec(), ..Default::default() });
                return Ok(());
            }
            let inner = both.then(|| self.all.get(&to).and_then(|t| t.place)).flatten().unwrap_or(Frame::WORLD);
            return self.walk(&to, at, Some(place.compose(&inner)), within, false, deep + 1);
        }
        if o.container() {
            let mut inside = within.to_vec();
            inside.push(o.label.clone());
            let at = if o.kind == "App::DocumentObjectGroup" { at } else { at.compose(&place) };
            for m in o.group.clone() {
                self.walk(&m, at, None, &inside, true, deep + 1)?;
            }
            return Ok(());
        }
        let Some(file) = &o.shape else { return Ok(()) };
        // (The shape is saved where the object itself is.)
        let at = match (own, o.place) {
            (Some(p), Some(q)) => at.compose(&p).compose(&brep::inverse(&q)),
            (Some(p), None) => at.compose(&p),
            _ => at,
        };
        let key = (file.clone(), within.to_vec());
        if let Some(r) = self.made.get(&key) {
            for p in &mut self.out[r.clone()] {
                let own: Vec<Frame> = p.places[..p.first].iter().map(|f| brep::inverse(&p.from).compose(f)).collect();
                p.places.extend(own.iter().map(|f| at.compose(f)));
            }
            return Ok(());
        }
        let Some(text) = self.z.get(file) else { return Ok(()) };
        let from = self.out.len();
        match brep::pieces(&String::from_utf8_lossy(&text)) {
            Ok(ps) => {
                for mut p in ps.into_iter().filter(|p| p.loose.is_none()) {
                    p.name = o.label.clone();
                    p.colour = o.colour;
                    p.within = within.to_vec();
                    (p.from, p.first) = (at, p.places.len());
                    p.places.iter_mut().for_each(|f| *f = at.compose(f));
                    self.out.push(p);
                }
            }
            Err(e) => self.out.push(Piece { text: Err(e), places: vec![at], name: o.label.clone(), within: within.to_vec(), ..Default::default() }),
        }
        self.made.insert(key, from..self.out.len());
        Ok(())
    }
}

pub fn pieces(bytes: &[u8]) -> R<Vec<Piece>> {
    let Some(z) = Zip::new(bytes) else { return Err(KernelError::new("this is not a FreeCAD file, or it is cut short").kind(FaultKind::Unreadable)) };
    let mut all = BTreeMap::new();
    if read(&z, "Document.xml", &mut all).is_none() {
        return Err(KernelError::new("the FreeCAD file has no document in it").kind(FaultKind::Unreadable));
    }
    read(&z, "GuiDocument.xml", &mut all);
    let seen = all.values().any(|o| o.shown == Some(true) && (o.shape.is_some() || o.container() || o.linked.is_some()));
    // Used up by another shape (cut from it, joined to it), or a step on the way to a body.
    let used = all.values().filter(|o| o.shape.is_some()).flat_map(|o| o.uses.iter().chain(&o.group)).cloned().collect();
    let grouped: BTreeSet<String> = all.values().flat_map(|o| o.group.iter().cloned()).collect();
    let roots: Vec<String> = all.keys().filter(|n| !grouped.contains(*n)).cloned().collect();
    let mut t = Tree { z, all, used, seen, out: vec![], made: HashMap::new() };
    for r in roots {
        t.walk(&r, Frame::WORLD, None, &[], true, 0)?;
    }
    if t.out.is_empty() {
        return Err(KernelError::new("the FreeCAD file shows no solids").kind(FaultKind::NoSolids).hint("make the bodies you want visible in FreeCAD and save it again, or export them as STEP"));
    }
    Ok(t.out)
}
