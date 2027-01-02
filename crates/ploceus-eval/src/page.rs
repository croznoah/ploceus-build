//! The web page of a thing to buy, put in the design where the thing is.

use ploceus_lang::ast::Item;
use ploceus_lang::diag::Span;
use std::ops::Range;

/// What to change in `src` for the thing bought at `at` (a hardware line, a part that is `bought`
/// or the glue of a `glue` line) to have the page `url`: what to replace, and with what. `name`:
/// what a part is called that gives no name of a product of its own.
pub fn put(src: &str, at: Span, name: &str, url: &str) -> Option<(Range<usize>, String)> {
    let url: String = url.trim().chars().map(|c| match c { '"' => "%22".into(), '{' => "%7B".into(), '}' => "%7D".into(), ' ' => "%20".into(), '\\' => "%5C".into(), c if c.is_control() => String::new(), c => c.to_string() }).collect();
    let at = at.start as usize..at.end as usize;
    let text = src.get(at.clone())?;
    let (file, _) = ploceus_lang::parser::parse(src);
    let glue = file.items.iter().find_map(|i| match i {
        Item::Glue { with: Some(w), span, .. } if span.start as usize == at.start => Some(w.span.start as usize..w.span.end as usize),
        _ => None,
    });
    // (A page that is there is replaced.)
    if let Some(name) = glue {
        let old = found(&src[name.end..at.end]).map(|r| name.end + r.start..name.end + r.end);
        return Some(match old {
            Some(r) => (r, format!("@\"{url}\"")),
            None => (name.end..name.end, format!(" @\"{url}\"")),
        });
    }
    if text.starts_with("hardware") {
        return Some(match found(text) {
            Some(r) => (at.start + r.start..at.start + r.end, format!("@\"{url}\"")),
            None => (at.end..at.end, format!(" @\"{url}\"")),
        });
    }
    // `part motor bought "Gearmotor" @"…" {`
    let head = &src[at.start..];
    let head = &head[..outside(head, |rest| rest.starts_with('{'))?];
    let word = outside(head, |rest| rest.starts_with("bought") && !rest[6..].starts_with(|c: char| c.is_alphanumeric() || c == '_'))?;
    let after = &head[word + 6..];
    let gap = after.len() - after.trim_start().len();
    let end = at.start + word + 6;
    if let Some(r) = after.trim_start().strip_prefix('"').and_then(|r| r.find('"')) {
        let named = end + gap + r + 2;
        return Some(match found(&src[named..at.start + head.len()]).filter(|f| src[named..named + f.start].trim().is_empty()) {
            Some(f) => (named + f.start..named + f.end, format!("@\"{url}\"")),
            None => (named..named, format!(" @\"{url}\"")),
        });
    }
    Some((end..end, format!(" \"{}\" @\"{url}\"", name.replace(['"', '{', '}'], ""))))
}

/// The same for nuts that no line of the design buys: a line of their own, after the screws' at
/// `at`. `words`: `M3 nut`.
pub fn put_nuts(src: &str, at: Span, words: &str, count: u32, url: &str) -> Option<(Range<usize>, String)> {
    let end = at.end as usize;
    let line = src.get(..end)?.rfind('\n').map_or(0, |i| i + 1);
    let indent: String = src[line..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    // (After a comment on the line.)
    let end = end + src[end..].find('\n').unwrap_or(src.len() - end);
    let text = format!("hardware {words} x{count}");
    let (_, page) = put(&text, Span { start: 0, end: text.len() as u32 }, "", url)?;
    Some((end..end, format!("\n{indent}{text}{page}")))
}

/// Where the first place is, outside strings and comments, that `is` what is looked for.
fn outside(s: &str, is: impl Fn(&str) -> bool) -> Option<usize> {
    let (mut quoted, mut noted) = (false, false);
    for (i, c) in s.char_indices() {
        match c {
            '\n' => noted = false,
            _ if noted => {}
            '"' => quoted = !quoted,
            _ if quoted => {}
            _ if is(&s[i..]) => return Some(i),
            '/' if s[i..].starts_with("//") => noted = true,
            _ => {}
        }
    }
    None
}

/// Where `@"…"` is in some text.
fn found(s: &str) -> Option<Range<usize>> {
    let a = outside(s, |rest| rest.starts_with('@'))?;
    let rest = &s[a + 1..];
    let n = match rest.strip_prefix('"') {
        Some(r) => r.find('"')? + 2,
        None => rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len()),
    };
    Some(a..a + 1 + n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_goes_where_the_thing_is() {
        let src = "design d \"d\"
part a { b = box(60, 60, h: 6) }
part c { b = box(20, 20, h: 5) at {z: 6} }
part cap bought specs {voltage: \"5 V\"} { b = box(9, 9, h: 9) at {x: 60} } // a { brace
part motor bought \"Motor, 37 mm\" @\"https://old.com/m\" { b = box(20, 20, h: 20) at {z: 6, y: 20} }
glue a to c with superglue 15 MPa
hardware M4x12 socket head screw x2 \"long ones\" // here
";
        let m = crate::evaluate(src);
        let url = "https://shop.com/x?q=\"a\"";
        let of = |w: &str| {
            let l = m.hardware.iter().find(|l| l.words.to_lowercase().contains(w)).unwrap_or_else(|| panic!("{w}: {:?}", m.hardware.iter().map(|l| &l.words).collect::<Vec<_>>()));
            let (r, new) = put(src, l.span, "Cap", url).unwrap();
            let mut s = src.to_string();
            s.replace_range(r, &new);
            let now = crate::evaluate(&s);
            assert_eq!(now.hardware.iter().filter(|l| l.page.as_deref() == Some("https://shop.com/x?q=%22a%22")).count(), 1, "{s}\n{:?}", now.diags);
            s
        };
        assert!(of("cap").contains("bought \"Cap\" @\"https://shop"));
        assert!(!of("motor").contains("old.com"));
        assert!(of("superglue").contains("superglue @\"https://shop.com/x?q=%22a%22\" 15 MPa"));
        assert!(of("m4").contains("\"long ones\" @\"https://shop.com/x?q=%22a%22\" // here"));
        let l = m.hardware.iter().find(|l| l.words.contains("M4")).unwrap();
        let (r, new) = put_nuts(src, l.span, "M4 nut", 2, url).unwrap();
        assert_eq!((&src[r.start..r.start + 1], new.as_str()), ("\n", "\nhardware M4 nut x2 @\"https://shop.com/x?q=%22a%22\""));
    }
}
