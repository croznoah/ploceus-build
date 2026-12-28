//! As much of XML as models are written in (3MF, AMF, FreeCAD, SVG): elements, attributes, text.

#[derive(Debug, PartialEq)]
pub enum Ev<'a> {
    /// An element opens: its name without a prefix, and its attributes. Whether it closes at once.
    Open(&'a str, Attrs<'a>, bool),
    Close(&'a str),
    Text(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attrs<'a>(&'a str);

pub struct Xml<'a> {
    s: &'a str,
    i: usize,
}

/// `p:path` as `path`.
fn local(n: &str) -> &str {
    n.rsplit(':').next().unwrap_or(n)
}

/// `&amp;` and its like as what they stand for.
pub fn plain(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e < 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let c = match &rest[1..end] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n => n.strip_prefix("#x").map(|h| u32::from_str_radix(h, 16)).or(n.strip_prefix('#').map(str::parse)).and_then(Result::ok).and_then(char::from_u32),
        };
        match c {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out + rest
}

impl<'a> Attrs<'a> {
    pub fn iter(self) -> impl Iterator<Item = (&'a str, &'a str)> {
        let mut rest = self.0;
        std::iter::from_fn(move || {
            let eq = rest.find('=')?;
            let name = rest[..eq].trim();
            let v = rest[eq + 1..].trim_start();
            let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let end = v[1..].find(q)? + 1;
            rest = &v[end + 1..];
            Some((name, &v[1..end]))
        })
    }
    pub fn get(self, name: &str) -> Option<&'a str> {
        self.iter().find(|(n, _)| local(n) == name).map(|x| x.1)
    }
    pub fn num(self, name: &str) -> Option<f64> {
        self.get(name)?.trim().parse().ok()
    }
    pub fn text(self, name: &str) -> Option<String> {
        self.get(name).map(plain)
    }
}

impl<'a> Xml<'a> {
    pub fn new(s: &'a str) -> Self {
        Xml { s, i: 0 }
    }
}

impl<'a> Iterator for Xml<'a> {
    type Item = Ev<'a>;
    fn next(&mut self) -> Option<Ev<'a>> {
        loop {
            let rest = &self.s[self.i..];
            if rest.is_empty() {
                return None;
            }
            if !rest.starts_with('<') {
                let n = rest.find('<').unwrap_or(rest.len());
                self.i += n;
                if rest[..n].trim().is_empty() {
                    continue;
                }
                return Some(Ev::Text(&rest[..n]));
            }
            // What says nothing about the model.
            for (from, to) in [("<!--", "-->"), ("<?", "?>"), ("<![CDATA[", "]]>"), ("<!", ">")] {
                if rest.starts_with(from) {
                    let n = rest[from.len()..].find(to)?;
                    self.i += from.len() + n + to.len();
                    if from == "<![CDATA[" {
                        return Some(Ev::Text(&rest[from.len()..from.len() + n]));
                    }
                    break;
                }
            }
            if self.s[self.i..].len() != rest.len() {
                continue;
            }
            // (A `>` inside quotes does not end it.)
            let mut quote = None;
            let end = rest.bytes().position(|c| match quote {
                Some(q) => {
                    if c == q {
                        quote = None;
                    }
                    false
                }
                None if matches!(c, b'"' | b'\'') => {
                    quote = Some(c);
                    false
                }
                None => c == b'>',
            })?;
            self.i += end + 1;
            let tag = &rest[1..end];
            if let Some(n) = tag.strip_prefix('/') {
                return Some(Ev::Close(local(n.trim())));
            }
            let (tag, empty) = tag.strip_suffix('/').map_or((tag, false), |t| (t, true));
            let n = tag.find(|c: char| c.is_whitespace()).unwrap_or(tag.len());
            return Some(Ev::Open(local(&tag[..n]), Attrs(&tag[n..]), empty));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_attributes_and_text() {
        let s = "<?xml version='1.0'?><!-- <no> --><m:model unit=\"inch\" p:path='a>b'><v x=\"1\" y=\"-2e1\"/>Bolt &amp; nut &#x41;<![CDATA[<raw>]]></m:model>";
        let all: Vec<Ev> = Xml::new(s).collect();
        let Ev::Open("model", a, false) = &all[0] else { panic!("{all:?}") };
        assert_eq!((a.get("unit"), a.get("path"), a.get("none")), (Some("inch"), Some("a>b"), None));
        let Ev::Open("v", a, true) = &all[1] else { panic!("{all:?}") };
        assert_eq!(a.num("y"), Some(-20.0));
        let Ev::Text(t) = &all[2] else { panic!("{all:?}") };
        assert_eq!(plain(t), "Bolt & nut A");
        assert_eq!(all[3..], [Ev::Text("<raw>"), Ev::Close("model")]);
        for n in 0..s.len() {
            if s.is_char_boundary(n) {
                let _ = Xml::new(&s[..n]).count();
            }
        }
    }
}
