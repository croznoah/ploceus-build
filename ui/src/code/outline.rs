//! What a `.weave` file holds, for the list beside it: its parameters, parts, joints, loads and
//! checks, and where each is. It reads the text line by line, so it goes on working while the
//! file is being typed in and does not parse.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Param,
    Check,
    Load,
    Joint,
    Part,
}

impl Kind {
    /// In the order they are listed: the short lists first.
    pub const ALL: [Kind; 5] = [Kind::Param, Kind::Check, Kind::Load, Kind::Joint, Kind::Part];

    pub fn title(self) -> &'static str {
        match self {
            Kind::Param => "Parameters",
            Kind::Check => "Checks",
            Kind::Load => "Loads",
            Kind::Joint => "Joints",
            Kind::Part => "Parts",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: Kind,
    /// Its name; of a check or a load, all that it says.
    pub name: String,
    /// What a parameter is set to, or the kind of a joint.
    pub value: String,
    /// The byte it starts at, and its first and last lines (from 1).
    pub start: usize,
    pub line: usize,
    pub last: usize,
}

/// The line without what is in quotes or after `//`, and how many blocks it opens less those it closes.
fn code(line: &str) -> (&str, isize) {
    let (mut quoted, mut depth) = (false, 0);
    let mut before = ' ';
    for (i, c) in line.char_indices() {
        match c {
            '"' if before != '\\' => quoted = !quoted,
            '/' if !quoted && line[i + 1..].starts_with('/') => return (&line[..i], depth),
            '{' if !quoted => depth += 1,
            '}' if !quoted => depth -= 1,
            _ => {}
        }
        before = c;
    }
    (line, depth)
}

pub fn read(text: &str) -> Vec<Item> {
    let mut out: Vec<Item> = vec![];
    let (mut depth, mut start) = (0isize, 0);
    // The block that is open at the top: the item it is, or whether it is an assembly's.
    let (mut open, mut assembly) = (None, false);
    for (n, line) in text.split('\n').enumerate() {
        let (code, turns) = code(line);
        let said = code.trim();
        let (word, rest) = said.split_once(char::is_whitespace).map_or((said, ""), |(w, r)| (w, r.trim()));
        let name = |s: &str| s.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default().to_string();
        let mut add = |kind, name: String, value: String| {
            if !name.is_empty() {
                out.push(Item { kind, name, value, start: start + line.len() - line.trim_start().len(), line: n + 1, last: n + 1 });
            }
        };
        let at = place(depth, assembly);
        match (at, word) {
            (0, "param") => {
                let value = rest.split_once('=').map_or("", |r| r.1);
                let value = value.split_once(" in ").map_or(value, |v| v.0);
                let value = value.split_once('"').map_or(value, |v| v.0);
                add(Kind::Param, name(rest), value.trim().to_string());
            }
            (0, "part") => add(Kind::Part, name(rest), String::new()),
            (0, "check" | "require") => add(Kind::Check, rest.to_string(), String::new()),
            (0, "load" | "fixed" | "gravity" | "pressure" | "heat" | "loadcase") => add(Kind::Load, said.trim_end_matches('{').trim().to_string(), String::new()),
            (0, "assembly") => assembly = true,
            // `lid hinge -x at …`
            (1, _) => {
                let kind = name(rest);
                if ["hinge", "slide", "screw", "ball"].contains(&kind.as_str()) {
                    add(Kind::Joint, name(word), kind);
                }
            }
            _ => {}
        }
        if depth == 0 && turns > 0 {
            open = (!assembly && out.last().is_some_and(|i| i.line == n + 1)).then(|| out.len() - 1);
        }
        depth = (depth + turns).max(0);
        if depth == 0 {
            if let Some(i) = open.take() {
                out[i].last = n + 1;
            }
            assembly = false;
        }
        start += line.len() + 1;
    }
    // (One that isn't closed yet goes to the end.)
    if let Some(i) = open {
        out[i].last = text.split('\n').count();
    }
    out
}

/// Where a line is: 0 at the top, 1 in an assembly, 2 in anything else.
fn place(depth: isize, assembly: bool) -> u8 {
    match depth {
        0 => 0,
        1 if assembly => 1,
        _ => 2,
    }
}

/// The part `name` was drawn from: `wheel` for one of its copies too.
pub fn part<'a>(items: &'a [Item], name: &str) -> Option<&'a Item> {
    let base = name.split(['.', '#', '[']).next().unwrap_or(name);
    let find = |n: &str| items.iter().find(|i| i.kind == Kind::Part && i.name == n);
    find(name).or_else(|| find(base))
}

/// For each of a design's checks, as its build says them, the item it is written as. One the build
/// says in other words is found by its place, when they are all there.
pub fn checks<'a>(items: &'a [Item], said: &[&str]) -> Vec<Option<&'a Item>> {
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let written: Vec<&Item> = items.iter().filter(|i| i.kind == Kind::Check).collect();
    let call = |s: &str| s.split('(').next().unwrap_or_default().trim().to_string();
    said.iter()
        .enumerate()
        .map(|(n, s)| {
            let of = bare(s);
            written.iter().find(|i| bare(&i.name) == of).or_else(|| written.get(n).filter(|i| written.len() == said.len() && call(&i.name) == call(s))).copied()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_listed_with_where_each_thing_is() {
        let text = "design box \"A { box\"\nparam wall = 2 mm in 1..4 \"Thick\" // in all\nparam n = wall * 2\n\npart lid material PLA {\n  top = box(1, 2, h: 3) // }\n  part_of = add box(1)\n}\nassembly {\n  lid hinge -x at {x: 0} range [0, 110]\n}\nload 2 kg at lid.top\ncheck mass(lid) <= 60 g // light\npart foot { a = box(1) }";
        let of = |k| read(text).into_iter().filter(|i| i.kind == k).map(|i| (i.name, i.value, i.line, i.last)).collect::<Vec<_>>();
        let row = |n: &str, v: &str, a, b| (n.to_string(), v.to_string(), a, b);
        assert_eq!(of(Kind::Param), [row("wall", "2 mm", 2, 2), row("n", "wall * 2", 3, 3)]);
        assert_eq!(of(Kind::Part), [row("lid", "", 5, 8), row("foot", "", 14, 14)]);
        assert_eq!(of(Kind::Joint), [row("lid", "hinge", 10, 10)]);
        assert_eq!(of(Kind::Load), [row("load 2 kg at lid.top", "", 12, 12)]);
        assert_eq!(of(Kind::Check), [row("mass(lid) <= 60 g", "", 13, 13)]);
        for i in read(text) {
            assert!(text[i.start..].starts_with(match i.kind { Kind::Param => "param", Kind::Part => "part", Kind::Joint => "lid hinge", Kind::Load => "load", Kind::Check => "check" }), "{i:?}");
        }
        let at = |said: &[&str]| checks(&read(text), said).iter().map(|i| i.map(|i| i.line)).collect::<Vec<_>>();
        assert_eq!(at(&["mass(lid)<=60 g"]), [Some(13)]);
        assert_eq!(at(&["mass(lid) <= 0.06 kg"]), [Some(13)]);
        assert_eq!(at(&["gap(lid) >= 1", "mass(lid) <= 60 g"]), [None, Some(13)]);
        assert_eq!(part(&read(text), "lid#2").map(|i| i.line), Some(5));
    }

    #[test]
    fn a_part_still_being_typed_goes_to_the_end() {
        let items = read("part a {\n  b = box(1)\n\n");
        assert_eq!((items.len(), items[0].last), (1, 4));
        assert!(read("part").is_empty() && read("").is_empty());
    }
}
