//! CAD files on their way to being a design: what each solid is (a screw is bought, not made),
//! what it is made of as far as the file says, which are copies of one another, and what the
//! files leave out. The design written from it is the user's to go on with.

use crate::import::{self, Unread};
use ploceus_kernel::read::{Asked, Format};
use ploceus_kernel::step_read::Imported;
use ploceus_kernel::Body;
use ploceus_geom::{Surface, Vec3};
use ploceus_sim::material::{Class, Material};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

/// One solid, a part of the design to be.
#[derive(Clone, Debug)]
pub struct Arrived {
    /// Its part's name.
    pub name: String,
    /// What its file calls it (nothing when that says nothing).
    pub said: String,
    /// The file, of [`Incoming::files`], and which of its solids.
    pub file: usize,
    pub solid: usize,
    /// What the file says it is made of, in its own words.
    pub file_material: Option<String>,
    /// What it is made of, as a design writes it.
    pub material: Option<String>,
    /// What to buy, for a screw, a nut or a bearing.
    pub bought: Option<String>,
}

/// A file read.
#[derive(Clone, Debug)]
pub struct Source {
    /// As the design names it.
    pub file: String,
    pub asked: Asked,
    pub read: Arc<Imported>,
}

#[derive(Clone, Debug, Default)]
pub struct Incoming {
    pub files: Vec<Source>,
    pub parts: Vec<Arrived>,
}

/// Parts there is one thing to ask about.
#[derive(Clone, Debug, PartialEq)]
pub struct Unknown {
    /// What to call them.
    pub label: String,
    /// Of [`Incoming::parts`].
    pub parts: Vec<usize>,
}

/// A round part of one solid in a round hole of another, about one line.
#[derive(Clone, Debug)]
pub struct Fit {
    pub shaft: usize,
    pub hole: usize,
    pub d: f64,
    pub play: f64,
    /// The face of each that is round there, as a design numbers them (`body.face(7)`).
    pub faces: (usize, usize),
    pub at: Vec3,
    pub along: Vec3,
}

/// Letters with marks, and Cyrillic, as plain ones: `Csapágyház` is `Csapagyhaz`.
pub fn plain(s: &str) -> String {
    const LATIN: &[(&str, &str)] = &[
        ("àáâãäåāăą", "a"), ("çćĉċč", "c"), ("ďđð", "d"), ("èéêëēĕėęě", "e"), ("ĝğġģ", "g"), ("ĥħ", "h"), ("ìíîïĩīĭįı", "i"), ("ĵ", "j"), ("ķ", "k"), ("ĺļľŀł", "l"),
        ("ñńņňŉ", "n"), ("òóôõöøōŏő", "o"), ("ŕŗř", "r"), ("śŝşšș", "s"), ("ţťŧț", "t"), ("ùúûüũūŭůűų", "u"), ("ŵ", "w"), ("ýÿŷ", "y"), ("źżž", "z"), ("ß", "ss"), ("æ", "ae"), ("œ", "oe"), ("þ", "th"),
        ("а", "a"), ("б", "b"), ("в", "v"), ("г", "g"), ("д", "d"), ("еёэ", "e"), ("ж", "zh"), ("з", "z"), ("ийі", "i"), ("к", "k"), ("л", "l"), ("м", "m"), ("н", "n"), ("о", "o"), ("п", "p"),
        ("р", "r"), ("с", "s"), ("т", "t"), ("у", "u"), ("ф", "f"), ("х", "h"), ("ц", "c"), ("ч", "ch"), ("ш", "sh"), ("щ", "sch"), ("ъь", ""), ("ы", "y"), ("ю", "yu"), ("я", "ya"),
    ];
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c);
            continue;
        }
        let low: String = c.to_lowercase().collect();
        match LATIN.iter().find(|(k, _)| k.contains(&low)) {
            Some((_, to)) if low.starts_with(c) => out.push_str(to),
            Some((_, to)) => {
                let mut t = to.chars();
                out.extend(t.next().map(|x| x.to_ascii_uppercase()));
                out.push_str(t.as_str());
            }
            None => out.push(c),
        }
    }
    out
}

fn words(s: &str) -> Vec<String> {
    plain(s).to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Materials as CAD libraries turn them round, or call them in other languages.
const CALLED: &[(&[&str], &str)] = &[
    (&["ironcast", "guss", "grauguss", "ghisa", "fonte", "ontottvas", "castgrayiron"], "castiron"),
    (&["irongray", "irongrey"], "castiron"),
    (&["ironductile"], "ductileiron"),
    (&["steelmild", "steelcarbon", "stahl", "acier", "acero", "acciaio", "acel", "ocel", "stal", "staal", "aco"], "steel"),
    (&["steelstainless", "edelstahl", "rostfrei", "acierinoxydable", "aceroinoxidable", "nirosta", "steelaustenitic"], "stainless"),
    (&["steelalloy"], "alloysteel"),
    (&["steelgalvanized", "steelgalvanised"], "galvanisedsteel"),
    (&["aluminio", "alluminio", "aluminij", "hlinik", "alumiinium"], "al6061"),
    (&["messing", "laiton", "laton", "ottone", "sargarez", "mosaz"], "brass"),
    (&["kupfer", "cuivre", "cobre", "rame"], "copper"),
    (&["titan", "titane", "titanio"], "titanium"),
    (&["nylon", "polyamide", "polyamid"], "pa66"),
    (&["nylon12", "polyamide12", "polyamid12"], "pa12"),
    (&["nylon6", "polyamide6", "polyamid6"], "pa6"),
    (&["polyoxymethylene", "acetalresin"], "pom"),
    (&["gummi", "caoutchouc", "goma", "gomma", "gumi"], "nbr"),
    (&["glas", "verre", "vidrio", "vetro"], "glass"),
];

/// The material a CAD file's words stand for: `Steel, Mild` is mild steel, `6061-T6 (SS)`
/// aluminium. Nothing for the names of no material (`Generic`) and of finishes (`Perlite`).
pub fn material_of(said: &str) -> Option<&'static Material> {
    let ws = words(said);
    // (A kind of plastic, not the resin a printer hardens.)
    if ws.iter().any(|w| w == "thermoplastic") {
        return None;
    }
    for i in 0..ws.len() {
        // (The longest name that starts here: `stainless steel` before `steel` is met.)
        for n in (1..=4.min(ws.len() - i)).rev() {
            let w = ws[i..i + n].concat();
            let known = CALLED.iter().find(|(l, _)| l.contains(&w.as_str())).map_or(w.as_str(), |x| x.1);
            if let Some(m) = ploceus_sim::material::lookup(known) {
                return Some(m);
            }
        }
    }
    None
}

/// The metal a density (g/cm³) alone tells of. (1 is what CAD programs fill in for none.)
fn metal_of(density: f64) -> Option<&'static Material> {
    let name = match density {
        2.66..=2.83 => "al6061",
        4.4..=4.56 => "titanium",
        7.78..=7.9 => "steel",
        7.9..=8.05 => "stainless",
        8.4..=8.6 => "brass",
        8.9..=8.97 => "copper",
        _ => return None,
    };
    ploceus_sim::material::lookup(name)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Screw,
    Nut,
    Washer,
    Bearing,
    Clip,
    Pin,
    Other,
}

/// What the parts that come in a packet are called.
const BOUGHT: &[(Kind, &[&str])] = &[
    (Kind::Screw, &["screw", "screws", "bolt", "bolts", "shcs", "bhcs", "fhcs", "setscrew", "capscrew", "schraube", "schrauben", "bolzen", "vis", "vite", "bullone", "tornillo", "perno", "parafuso", "csavar", "sroub", "sruba", "bout", "schroef", "vint", "bolt", "skruv"]),
    (Kind::Nut, &["nut", "nuts", "locknut", "hexnut", "nyloc", "mutter", "ecrou", "dado", "tuerca", "porca", "anya", "matice", "nakretka", "moer", "gaika", "mutteri"]),
    (Kind::Washer, &["washer", "washers", "unterlegscheibe", "rondelle", "rondella", "arandela", "arruela", "alatet", "podlozka", "podkladka", "shaiba"]),
    (Kind::Bearing, &["bearing", "bearings", "ballbearing", "lager", "kugellager", "roulement", "cuscinetto", "rodamiento", "rolamento", "csapagy", "golyoscsapagy", "lozisko", "lozysko", "podshipnik"]),
    (Kind::Clip, &["circlip", "circlips", "eclip", "snapring", "seegerring", "sicherungsring"]),
    (Kind::Pin, &["dowel", "zylinderstift", "splitpin", "rollpin", "cotterpin"]),
    (Kind::Other, &["oring", "rivet", "motor", "gearmotor", "servo", "stepper", "nema17", "nema23", "nema14", "battery", "lipo", "arduino", "raspberry", "esp32", "spring", "rugo", "druckfeder", "ressort", "heatset"]),
];

/// Words of what holds, covers or is made for one of those: `motor mount` is made.
const FOR_ONE: &[&str] = &[
    "mount", "mounting", "bracket", "holder", "plate", "housing", "block", "case", "cover", "box", "support", "carrier", "spacer", "adapter", "adaptor", "seat", "boss", "house", "retainer", "clamp", "arm", "body", "base", "frame", "tray", "door", "lid", "knob",
    "gehause", "halter", "halterung", "deckel", "platte", "haz", "tarto", "fedel", "supporto", "soporte", "plaque", "boitier", "shaft", "tengely", "hub", "gear", "pulley", "horn", "cap", "sleeve", "guide", "bore", "hole",
];

/// Screws, nuts and the rest by the number of their standard.
const STANDARDS: &[(Kind, &str, &[&str])] = &[
    (Kind::Screw, "socket head cap screw", &["iso4762", "din912", "bs4168", "cns4558", "ansib1831m", "asmeb1831m", "gb701", "jisb1176", "uni5931"]),
    (Kind::Screw, "button head screw", &["iso7380", "ansib1834m", "asmeb1834m", "gb702"]),
    (Kind::Screw, "countersunk screw", &["iso10642", "din7991", "ansib1835m", "asmeb1835m", "iso7046", "din965", "iso2009", "din963", "iso14581", "gb703"]),
    (Kind::Screw, "hex bolt", &["iso4014", "iso4017", "din931", "din933", "ansib18231m", "ansib18235m", "asmeb18231m", "gb5782", "gb5783"]),
    (Kind::Screw, "pan head screw", &["iso7045", "din7985", "iso1580", "din85", "iso14583", "gb818"]),
    (Kind::Screw, "set screw", &["iso4026", "iso4027", "iso4028", "iso4029", "din913", "din914", "din915", "din916", "ansib1836m", "asmeb1836m"]),
    (Kind::Nut, "nut", &["iso4032", "iso4033", "din934", "gb6170"]),
    (Kind::Nut, "thin nut", &["iso4035", "iso4036", "din439", "din936"]),
    (Kind::Nut, "lock nut", &["iso7040", "iso7042", "iso10511", "din985", "din982", "din980"]),
    (Kind::Nut, "flange nut", &["iso4161", "din6923"]),
    (Kind::Washer, "washer", &["iso7089", "iso7090", "iso7091", "din125", "din126", "gb97"]),
    (Kind::Washer, "large washer", &["iso7093", "din9021"]),
    (Kind::Washer, "spring washer", &["din127", "din128", "din137"]),
    (Kind::Pin, "dowel pin", &["iso2338", "iso8734", "din7", "din6325"]),
    (Kind::Pin, "spring pin", &["iso8752", "iso8748", "din1481"]),
    (Kind::Pin, "split pin", &["iso1234", "din94"]),
    (Kind::Clip, "circlip for a shaft", &["din471"]),
    (Kind::Clip, "circlip for a bore", &["din472"]),
    (Kind::Clip, "E-clip", &["din6799"]),
];

/// The thread and length in a name: `M3 x 0.5 x 10` is (3, 10), `M3-10` too, `M3x0,5` (3, none).
fn thread(name: &str) -> Option<(f64, Option<f64>)> {
    let s = name.to_lowercase().replace(',', ".");
    let b = s.as_bytes();
    let mut i = 0;
    while let Some(k) = s[i..].find('m') {
        let at = i + k;
        i = at + 1;
        if at > 0 && b[at - 1].is_ascii_alphanumeric() || !b.get(i).is_some_and(u8::is_ascii_digit) {
            continue;
        }
        let mut ns: Vec<f64> = vec![];
        let mut j = i;
        loop {
            let from = j;
            while b.get(j).is_some_and(|c| c.is_ascii_digit() || *c == b'.' && b.get(j + 1).is_some_and(u8::is_ascii_digit)) {
                j += 1;
            }
            let Ok(n) = s[from..j].parse() else { break };
            ns.push(n);
            // To the next number: over spaces and one `x`, `*` or `-`.
            let mut k = j;
            while b.get(k) == Some(&b' ') || b.get(k) == Some(&b'_') {
                k += 1;
            }
            if !matches!(b.get(k), Some(b'x' | b'*' | b'-')) || ns.len() == 3 {
                break;
            }
            k += 1;
            while b.get(k) == Some(&b' ') || b.get(k) == Some(&b'_') {
                k += 1;
            }
            j = k;
        }
        let d = *ns.first().filter(|d| (1.0..=64.0).contains(*d))?;
        // (A pitch is well under half the thread's width.)
        return Some((d, match ns[1..] {
            [_, l] => Some(l),
            [l] if l >= 0.4 * d => Some(l),
            _ => None,
        }));
    }
    None
}

/// `8x14x4` in a name.
fn three(name: &str) -> Option<String> {
    let low = name.to_lowercase();
    low.split(|c: char| !(c.is_ascii_digit() || c == 'x' || c == '.')).find(|w| {
        let n: Vec<&str> = w.split('x').collect();
        n.len() == 3 && n.iter().all(|x| x.parse::<f64>().is_ok())
    }).map(str::to_string)
}

/// What to buy for a part of this name: `Csavar ANSI B18.3.4M - M3 x 0.5 x 10` is an
/// `M3x10 button head screw (ANSI B18.3.4M)`. Nothing for one that is made.
fn bought(name: &str) -> Option<(Kind, String)> {
    let ws = words(name);
    // (`iso` `4762`; `ansi` `b18` `3` `4m`; `asme` `ansi` `b18` ….)
    let standard = (0..ws.len()).find_map(|i| {
        (1..=4.min(ws.len() - i)).rev().find_map(|n| {
            let w = ws[i..i + n].concat();
            let (k, what, _) = STANDARDS.iter().find(|s| s.2.contains(&w.as_str()))?;
            Some((*k, *what, i, n))
        })
    });
    let size = thread(name);
    let sized = |what: &str| size.map_or(what.to_string(), |(d, l)| if what.contains("screw") || what.contains("bolt") { format!("M{d}{} {what}", l.map(|l| format!("x{l}")).unwrap_or_default()) } else { format!("M{d} {what}") });
    if let Some((k, what, i, n)) = standard {
        // The standard as it is written there.
        let (from, to) = (ws[..i].iter().map(String::len).sum::<usize>(), ws[..i + n].iter().map(String::len).sum::<usize>());
        let mut seen = 0;
        let written: String = plain(name).chars().filter(|c| { if c.is_alphanumeric() { seen += 1; } let k = seen - c.is_alphanumeric() as usize; k >= from && seen <= to && !(k == to) }).collect();
        return Some((k, format!("{} ({})", sized(what), written.trim_matches(|c: char| !c.is_alphanumeric()).replace('_', " "))));
    }
    // (Two words that are one: `e-clip`, `o-ring`, `dowel pin`.)
    let pairs: Vec<String> = ws.windows(2).map(|w| w.concat()).collect();
    let (kind, _) = ws.iter().chain(&pairs).find_map(|w| BOUGHT.iter().find(|b| b.1.contains(&w.as_str())).map(|b| (b.0, w)))?;
    // (`cap screw` is a screw, `motor cap` is made.)
    if ws.iter().any(|w| FOR_ONE.contains(&w.as_str()) && !(kind == Kind::Screw && w == "cap")) {
        return None;
    }
    let what = match (kind, size, three(name)) {
        (Kind::Screw, Some((_, Some(_))), _) => sized("screw"),
        (Kind::Nut, Some(_), _) => sized("nut"),
        (Kind::Washer, Some(_), _) => sized("washer"),
        (Kind::Bearing, _, Some(s)) => format!("Ball bearing, {s} mm"),
        _ => tidy(name),
    };
    Some((kind, what))
}

/// A name from a file on one line, fit for a string or a note.
fn tidy(name: &str) -> String {
    name.replace(['_', '"', '\\'], " ").split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(80).collect()
}

/// A steel part of a packet, whatever its look in the file is called.
fn metal(m: &Material) -> bool {
    matches!(m.class, Class::Metal | Class::Aluminium | Class::Steel | Class::Stainless)
}

/// A name in the design that is not taken.
fn free(name: String, taken: &mut HashSet<String>) -> String {
    if taken.insert(name.clone()) {
        return name;
    }
    let mut k = 2;
    while !taken.insert(format!("{name}_{k}")) {
        k += 1;
    }
    format!("{name}_{k}")
}

/// An assembly of a file, as a group of the design.
struct Assembly {
    name: String,
    /// What the file calls it, where that says more.
    title: Option<String>,
    /// By number, without those of the assemblies inside it.
    parts: Vec<usize>,
    groups: Vec<Assembly>,
}

/// A group of more parts than this has the file's assemblies inside it as groups too: of fewer, all
/// are seen at once.
const MANY: usize = 8;

/// Parts by the assemblies each is in, outermost first: those that are in none with another, and
/// the assemblies.
fn assemblies(mut of: Vec<(usize, Vec<&str>)>, taken: &mut HashSet<String>) -> (Vec<usize>, Vec<Assembly>) {
    // (What they are all in says nothing.)
    let all = of.first().map_or(0, |f| of.iter().map(|p| p.1.iter().zip(&f.1).take_while(|(a, b)| a == b).count()).min().unwrap_or(0));
    of.iter_mut().for_each(|p| _ = p.1.drain(..all));
    let mut loose = vec![];
    let mut sets: Vec<(&str, Vec<(usize, Vec<&str>)>)> = vec![];
    for (i, path) in of {
        let Some(&first) = path.first() else {
            loose.push(i);
            continue;
        };
        match sets.iter_mut().find(|s| s.0 == first) {
            Some(s) => s.1.push((i, path)),
            None => sets.push((first, vec![(i, path)])),
        }
    }
    let mut out = vec![];
    for (said, mut parts) in sets {
        if parts.len() < 2 {
            loose.push(parts.remove(0).0);
            continue;
        }
        let name = match import::identifier(said) {
            n if n.is_empty() => "group_1".to_string(),
            n => n,
        };
        let title = tidy(said);
        let title = (!title.is_empty() && title != name.replace('_', " ")).then_some(title);
        let name = free(name, taken);
        let (parts, groups) = if parts.len() > MANY { assemblies(parts, taken) } else { (parts.into_iter().map(|p| p.0).collect(), vec![]) };
        out.push(Assembly { name, title, parts, groups });
    }
    loose.sort_unstable();
    (loose, out)
}

impl Incoming {
    /// Read one more file: `shown` is how the design names it.
    pub fn add(&mut self, path: &Path, shown: &str, asked: Asked) -> Result<(), Unread> {
        let read = import::read_as(path, asked)?;
        let stem = Path::new(shown).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.take(read, shown, &stem, asked);
        Ok(())
    }

    pub fn take(&mut self, read: Arc<Imported>, shown: &str, stem: &str, asked: Asked) {
        let mut taken: HashSet<String> = self.parts.iter().map(|p| p.name.clone()).collect();
        let file = self.files.len();
        for (k, (p, name)) in read.parts.iter().zip(import::part_names(&read, stem)).enumerate() {
            let said = if import::filler(&p.name) { String::new() } else { p.name.split_whitespace().collect::<Vec<_>>().join(" ") };
            let (kind, buy) = bought(&said).map_or((None, None), |(k, b)| (Some(k), Some(b)));
            let of = p.material.as_deref().and_then(material_of).or_else(|| p.density.and_then(metal_of));
            let of = match kind {
                Some(Kind::Other) | None => of,
                // (Screws are often given another part's look.)
                Some(_) => of.filter(|m| metal(m) && !m.name.contains("cast")).or_else(|| ploceus_sim::material::lookup("steel")),
            };
            self.parts.push(Arrived { name: free(name, &mut taken), said, file, solid: k, file_material: p.material.clone(), material: of.map(Material::word), bought: buy });
        }
        self.files.push(Source { file: shown.to_string(), asked, read });
    }

    pub fn body(&self, i: usize) -> &Body {
        &self.files[self.parts[i].file].read.parts[self.parts[i].solid].body
    }

    /// The solids that could not be read: the file, their name there, and why.
    pub fn skipped(&self) -> Vec<(String, String, String)> {
        self.files.iter().flat_map(|f| f.read.skipped.iter().map(|s| (f.file.clone(), if import::filler(&s.name) { format!("solid {}", s.number) } else { tidy(&s.name) }, s.why.message.clone()))).collect()
    }

    /// For each part, the first one of its shape (itself, for that one).
    pub fn alike(&self) -> Vec<usize> {
        // (How far its corners and edges are from their middle, which is the same however it is
        // turned: exact volumes of a gearbox take seconds.)
        let marks: Vec<([usize; 3], [f64; 3])> = (0..self.parts.len()).map(|i| {
            let b = self.body(i);
            let mids: Vec<Vec3> = b.edges.iter().map(|e| e.curve.eval((e.t0 + e.t1) / 2.0)).collect();
            let all = || b.vertices.iter().map(|v| v.point).chain(mids.iter().copied());
            let c = all().fold(Vec3::ZERO, |a, p| a + p) * (1.0 / (b.vertices.len() + mids.len()).max(1) as f64);
            let far = |ps: &mut dyn Iterator<Item = Vec3>| ps.map(|p| p.distance(c)).sum::<f64>();
            ([b.faces.len(), b.edges.len(), b.vertices.len()], [far(&mut b.vertices.iter().map(|v| v.point)), far(&mut mids.iter().copied()), all().map(|p| (p - c).length_sq()).sum::<f64>().sqrt()])
        }).collect();
        let near = |a: &[f64; 3], b: &[f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1e-5 * a.abs().max(b.abs()).max(1e-3));
        (0..marks.len()).map(|i| (0..i).find(|&j| marks[i].0 == marks[j].0 && near(&marks[i].1, &marks[j].1)).unwrap_or(i)).collect()
    }

    /// The made parts whose material no file tells, by what there is to call them.
    pub fn no_material(&self) -> Vec<Unknown> {
        let open: Vec<usize> = (0..self.parts.len()).filter(|&i| self.parts[i].material.is_none() && self.parts[i].bought.is_none()).collect();
        if open.is_empty() {
            return vec![];
        }
        let alike = self.alike();
        let mut out: Vec<(usize, Unknown)> = vec![];
        for i in open {
            match out.iter_mut().find(|(k, _)| *k == alike[i]) {
                Some((_, u)) => u.parts.push(i),
                None => {
                    let p = &self.parts[i];
                    let label = if p.said.is_empty() { p.name.replace('_', " ") } else { tidy(&p.said) };
                    out.push((alike[i], Unknown { label, parts: vec![i] }));
                }
            }
        }
        out.into_iter().map(|x| x.1).collect()
    }

    /// Where a round part of one solid sits in a round hole of another: what may turn or slide.
    /// (Screws in their holes and the like are left out.)
    pub fn fits(&self) -> Vec<Fit> {
        struct Round {
            part: usize,
            hole: bool,
            r: f64,
            face: usize,
            at: Vec3,
            along: Vec3,
            ends: (f64, f64),
        }
        let made: Vec<usize> = (0..self.parts.len()).filter(|&i| self.parts[i].bought.is_none()).collect();
        let rounds: Vec<Round> = ploceus_kernel::par::map(&made, |&i| {
            let b = self.body(i);
            let mut out: Vec<Round> = vec![];
            for (k, f) in b.faces.iter().enumerate() {
                let Surface::Cylinder { frame, radius } = b.surfaces[f.surface.ix()] else { continue };
                let ps: Vec<f64> = b.edges_of_face(ploceus_kernel::topo::FaceId(k as u32)).iter().flat_map(|e| { let e = &b.edges[e.ix()]; [b.vertices[e.start.ix()].point, b.vertices[e.end.ix()].point] }).map(|p| (p - frame.origin).dot(frame.z)).collect();
                let (lo, hi) = ps.iter().fold((f64::MAX, f64::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
                // (Each axis written one way: both sides of a fit then read alike.)
                let z = frame.z;
                let turn = [z.x, z.y, z.z].iter().find(|c| c.abs() > 1e-6).is_some_and(|c| *c < 0.0);
                let (z, ends) = if turn { (-z, (-hi, -lo)) } else { (z, (lo, hi)) };
                if hi - lo > 1.0 && radius > 0.75 && !out.iter().any(|o| o.hole != f.sense && (o.r - radius).abs() < 1e-6 && off(o.at, o.along, frame.origin) < 1e-3 && o.along.dot(z) > 0.999) {
                    out.push(Round { part: i, hole: !f.sense, r: radius, face: k + 1, at: frame.origin, along: z, ends });
                }
            }
            out
        }).into_iter().flatten().collect();
        let mut out: Vec<Fit> = vec![];
        for s in rounds.iter().filter(|r| !r.hole) {
            for h in rounds.iter().filter(|r| r.hole && r.part != s.part) {
                let play = 2.0 * (h.r - s.r);
                if !(-0.02..=0.6).contains(&play) || s.along.dot(h.along) < 0.9999 || off(s.at, s.along, h.at) > 0.1 {
                    continue;
                }
                let by = (h.at - s.at).dot(s.along);
                let (lo, hi) = (s.ends.0.max(h.ends.0 + by), s.ends.1.min(h.ends.1 + by));
                if hi - lo < 1.0 || out.iter().any(|f| (f.shaft, f.hole) == (s.part, h.part)) {
                    continue;
                }
                out.push(Fit { shaft: s.part, hole: h.part, d: 2.0 * s.r, play, faces: (s.face, h.face), at: s.at + s.along * ((lo + hi) / 2.0), along: s.along });
            }
        }
        out
    }

    /// The parts as a design writes them.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for p in &self.parts {
            let f = &self.files[p.file];
            let one = &f.read.parts[p.solid];
            let mut line = format!("part {}", p.name);
            if let Some(b) = &p.bought {
                line += &format!(" bought \"{}\"", b.replace(['"', '\\'], "'"));
            }
            if let Some(m) = &p.material {
                line += &format!(" material {m}");
            }
            if let Some(c) = one.colour {
                line += &format!(" color \"{}\"", import::hex(c));
            }
            // The file's own words, where the part's name does not say them already.
            let said = tidy(&p.said);
            let own = !said.is_empty() && p.bought.as_ref() != Some(&said) && p.name != said && !p.name.strip_prefix(said.as_str()).is_some_and(|r| r.starts_with('_'));
            let stuff = p.file_material.as_deref().map(tidy).filter(|m| !m.is_empty() && !matches!(m.to_lowercase().as_str(), "generic" | "default" | "none"));
            let note = [own.then_some(said), stuff.filter(|_| p.bought.is_none())].into_iter().flatten().collect::<Vec<_>>().join("; ");
            let which = if f.read.parts.len() + f.read.skipped.len() > 1 { format!(", solid: {}", one.number.max(1)) } else { String::new() };
            let scale = f.asked.unit.map(|u| format!(", scale: {u}")).unwrap_or_default();
            let h = f.asked.thick.map(|h| format!(", h: {h}")).unwrap_or_default();
            out += &format!("{line} {{{}\n  body = import(\"{}\"{which}{scale}{h})\n}}\n", if note.is_empty() { String::new() } else { format!("  // {note}") }, f.file);
        }
        self.groups().iter().for_each(|g| self.group_text(g, 0, &mut out));
        out
    }

    /// A group as it is written: on one line if it is short, each group inside it on its own.
    fn group_text(&self, g: &Assembly, deep: usize, out: &mut String) {
        let pad = "  ".repeat(deep);
        let head = format!("{pad}group {}{} {{", g.name, g.title.as_ref().map(|t| format!(" \"{t}\"")).unwrap_or_default());
        let names: Vec<&str> = g.parts.iter().map(|&i| self.parts[i].name.as_str()).collect();
        let line = format!("{head} {} }}\n", names.join(", "));
        if g.groups.is_empty() && line.len() <= 100 {
            *out += &line;
            return;
        }
        *out += &head;
        let mut wide = usize::MAX;
        for n in names {
            if wide.saturating_add(n.len() + 2) > 100 {
                *out += &format!("\n{pad} ");
                wide = pad.len() + 1;
            }
            *out += &format!(" {n},");
            wide += n.len() + 2;
        }
        *out += "\n";
        g.groups.iter().for_each(|i| self.group_text(i, deep + 1, out));
        *out += &format!("{pad}}}\n");
    }

    /// The files' own assemblies, as groups: each part is in the largest it is in that is not the
    /// whole file, and where that has many, in the next one in it.
    fn groups(&self) -> Vec<Assembly> {
        let mut taken = HashSet::new();
        (0..self.files.len())
            .flat_map(|k| {
                let within = |i: usize| self.files[k].read.parts[self.parts[i].solid].within.iter().map(String::as_str).filter(|n| !import::filler(n)).collect();
                let mine = (0..self.parts.len()).filter(|&i| self.parts[i].file == k).map(|i| (i, within(i))).collect();
                assemblies(mine, &mut taken).1
            })
            .collect()
    }

    /// The whole design's text.
    pub fn design(&self, title: &str) -> String {
        let n = self.parts.len();
        let from = match self.files.as_slice() {
            [f] => f.file.clone(),
            l => format!("{} files", l.len()),
        };
        let what = if n == 1 { "1 solid".to_string() } else { format!("{n} solids, each a part where its file puts it") };
        let left: String = self.skipped().iter().map(|(file, name, why)| format!("// Left out of {file}: {name}: {}\n", tidy(why))).collect();
        format!("design {} \"{}\"\n\n// From {from}: {what}.\n{left}\n{}", design_name(title), title.replace('"', "'"), self.text().replace("}\npart ", "}\n\npart ").replacen("}\ngroup ", "}\n\ngroup ", 1))
    }

    /// Write the design into `folder`, with a copy of each file it is from (`files`, in the order
    /// they were added). A design that is there already is never written over.
    pub fn save(&self, folder: &Path, files: &[std::path::PathBuf], title: &str) -> std::io::Result<std::path::PathBuf> {
        let to = folder.join("design.weave");
        if to.exists() {
            return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, format!("{} is there already", to.display())));
        }
        std::fs::create_dir_all(folder)?;
        for (f, from) in self.files.iter().zip(files) {
            let copy = folder.join(&f.file);
            if std::fs::canonicalize(&copy).ok().is_none_or(|c| Some(c) != std::fs::canonicalize(from).ok()) {
                std::fs::copy(from, copy)?;
            }
        }
        std::fs::write(&to, self.design(title))?;
        Ok(to)
    }

    /// The parts with no material, in a line.
    pub fn of_nothing(&self) -> Option<String> {
        const SAID: usize = 12;
        let open = self.no_material();
        let mut l: Vec<String> = open.iter().take(SAID).map(|u| {
            let n = &self.parts[u.parts[0]].name;
            if u.parts.len() > 1 { format!("`{n}` and {} like it", u.parts.len() - 1) } else { format!("`{n}`") }
        }).collect();
        if open.len() > SAID {
            l.push(format!("{} more", open.len() - SAID));
        }
        (!l.is_empty()).then(|| l.join(", "))
    }

    /// What is known and what is not, for whoever finishes the design (the agent).
    pub fn brief(&self) -> String {
        let mut out = String::new();
        for f in &self.files {
            let kind = Format::of(&f.file).map_or("", Format::name);
            out += &format!("- {}: {}, {} part{}\n", f.file, kind, f.read.parts.len(), if f.read.parts.len() == 1 { "" } else { "s" });
        }
        if let Some(open) = self.of_nothing() {
            out += &format!("- No material yet: {open}\n");
        }
        for (file, name, why) in self.skipped() {
            out += &format!("- Left out of {file}: {name}: {why}\n");
        }
        let fits = self.fits();
        if !fits.is_empty() {
            out += "- Round in round, about one line (what may turn or slide):\n";
            for f in fits.iter().take(24) {
                let n = |x: f64| { let r = (x * 100.0).round() / 100.0; if r == 0.0 { 0.0 } else { r } };
                out += &format!("  - `{}` (face {}), {} mm, in `{}` (face {}) with {} mm of play, at ({}, {}, {}) along ({}, {}, {})\n", self.parts[f.shaft].name, f.faces.0, n(f.d), self.parts[f.hole].name, f.faces.1, n(f.play), n(f.at.x), n(f.at.y), n(f.at.z), n(f.along.x), n(f.along.y), n(f.along.z));
            }
            if fits.len() > 24 {
                out += &format!("  - and {} more\n", fits.len() - 24);
            }
        }
        out
    }
}

/// A name for a design from a file's: `RC_Buggy-2` is `RC Buggy 2`.
pub fn title_of(file: &str) -> String {
    let stem = Path::new(file).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let t = stem.replace(['_', '-', '"', '\\', '/', ':'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() { "Imported design".into() } else { t }
}

/// A title as a design's name: `Bird feeder` is `bird_feeder`.
pub fn design_name(title: &str) -> String {
    let ws: Vec<String> = plain(title).to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect();
    let n = ws.join("_");
    if n.is_empty() || n.starts_with(|c: char| c.is_ascii_digit()) { format!("design_{n}").trim_end_matches('_').to_string() } else { n }
}

/// The names files get next to a design: their own, numbered where two are called the same.
pub fn side_by_side(files: &[std::path::PathBuf]) -> Vec<String> {
    let mut taken = HashSet::new();
    files.iter().map(|f| {
        let name = f.file_name().map(|n| n.to_string_lossy().replace(['"', '\\'], "_")).unwrap_or_default();
        let (stem, end) = name.rsplit_once('.').map_or((name.as_str(), String::new()), |(s, e)| (s, format!(".{e}")));
        (1..).map(|k| if k == 1 { name.clone() } else { format!("{stem}_{k}{end}") }).find(|n| taken.insert(n.to_lowercase())).unwrap_or_default()
    }).collect()
}

/// How far a point is off a line.
fn off(o: Vec3, z: Vec3, p: Vec3) -> f64 {
    let d = p - o;
    (d - z * d.dot(z)).length()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_words_for_a_material_are_read() {
        let of = |s: &str| material_of(s).map(|m| m.name);
        for (said, want) in [
            ("Steel, Mild", "Steel S235"),
            ("Stainless Steel, Polished", "Stainless 304"),
            ("Iron, Cast", "Grey cast iron"),
            ("Nylon 6/6", "Nylon 66"),
            ("Nylon", "Nylon 66"),
            ("Aluminum, Anodized Bronze", "Aluminium 6061-T6"),
            ("6061-T6 (SS)", "Aluminium 6061-T6"),
            ("AISI 304", "Stainless 304"),
            ("Plain Carbon Steel", "Steel S235"),
            ("ASTM A36 Steel", "Steel S235"),
            ("Edelstahl, rostfrei", "Stainless 304"),
            ("Acél", "Steel S235"),
            ("ABS", "ABS"),
            ("PC ABS", "PC/ABS"),
            ("Rubber", "Nitrile rubber 70A"),
        ] {
            assert_eq!(of(said), Some(want), "{said}");
        }
        for none in ["Generic", "Perlite", "LCP Plastic", "Thermoplastic Resin", "Linen, Beige", "Material <not specified>", "", "Default"] {
            assert_eq!(of(none), None, "{none}");
        }
    }

    #[test]
    fn what_comes_in_a_packet_is_bought() {
        let of = |s: &str| bought(s).map(|b| b.1);
        for (name, want) in [
            ("Csavar ANSI B18.3.4M - M3 x 0.5 x 10", "M3x10 button head screw (ANSI B18.3.4M)"),
            ("Csavar ASME_ANSI B18.3.5M - M3x6", "M3x6 countersunk screw (ANSI B18.3.5M)"),
            ("Csavar CNS 4558 - M3 x 0,5 x5_MIR", "M3x5 socket head cap screw (CNS 4558)"),
            ("Anya ISO 4035 - M3BS EN", "M3 thin nut (ISO 4035)"),
            ("ISO4762_M8x30", "M8x30 socket head cap screw (ISO4762)"),
            ("DIN 125 - A 5.3", "washer (DIN 125)"),
            ("Csapágy_8x14x4", "Ball bearing, 8x14x4 mm"),
            ("E-clip 3mm", "E-clip 3mm"),
            ("nut", "nut"),
            ("Hex Nut M6", "M6 nut"),
            ("M4x12 cap screw", "M4x12 screw"),
            ("NEMA17 stepper", "NEMA17 stepper"),
        ] {
            assert_eq!(of(name).as_deref(), Some(want), "{name}");
        }
        for made in ["motor mount", "Bearing_block", "Csapágyház_front", "nutcracker", "Plate", "l-bracket", "bolt_plate", "battery box", "Kerékanya_1", ""] {
            assert_eq!(of(made), None, "{made}");
        }
    }

    #[test]
    fn letters_with_marks_are_plain_ones() {
        assert_eq!(plain("Lengéscsillapító Ház_Ő"), "Lengescsillapito Haz_O");
        assert_eq!(plain("Größe Корпус"), "Grosse Korpus");
    }
}
