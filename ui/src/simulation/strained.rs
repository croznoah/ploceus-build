//! What the build finds wrong with a part's strength by itself, that no check of the design asked
//! about: a card beside those of its loads, so that it is not hidden under ones that hold.
use super::*;
use super::answers::{case_name, figures, lower};
use super::tested::{Bar, How, Row};
use crate::real::Diag;

pub(super) struct Strained {
    pub part: &'static str,
    pub card: Row,
    pub fix: Row,
}

/// The first number after `key`.
fn after(text: &str, key: &str) -> Option<f64> {
    let rest = &text[text.find(key)? + key.len()..];
    let rest = rest.trim_start();
    rest[..rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len())].trim_end_matches('.').parse().ok()
}

fn card(name: &str, value: String, says: &str) -> Row {
    Row { says: says.into(), ..Row::plain(name, value, How::ToFix) }
}

/// One held to the most it takes.
fn most(name: &str, (has, need): (f64, f64), unit: &str, says: &str) -> Row {
    Row { bar: Some(Bar::against(has, need, true, false)), brief: format!("may be {}{unit}", figures(need)), ..card(name, format!("{}{unit}", figures(has)), says).under(format!("At most {}{unit}", figures(need))) }
}

/// What a part that nothing holds by itself is on, by its weld or its screws.
fn with(m: &str) -> Option<String> {
    let of = [" and welded to `", " and screwed to `"].iter().find_map(|k| m.split_once(k))?.1.split('`').next()?;
    Some(lower(&tested::title(of)))
}

/// What to do about a part that carries a load and is not held by itself.
pub(super) fn unheld(d: &Diag) -> Option<String> {
    let m = d.message.as_str();
    (d.code == "W0740" && m.contains(" is loaded in case ")).then(|| match with(m) {
        Some(other) => format!("Test it together with the {other} to know whether it holds."),
        None if m.contains("moves on a joint") => "Test it together with what it moves on to know whether it holds.".into(),
        None => "Say where it is held, so that its strength can be worked out.".into(),
    })
}

/// `loaded`: its page has cards of its loads. (Where it has none, that nothing holds it is all there is
/// to say, and its page says that.)
pub(super) fn of(b: &Build, d: &Diag, loaded: impl Fn(&str) -> bool) -> Option<Strained> {
    let part = tested::about(b, d);
    let (m, todo) = (d.message.as_str(), d.fix.as_deref().unwrap_or_default());
    let (card, fix, how) = match d.code.as_str() {
        "W0740" if m.contains("goes past its limit in case") => {
            let case = m.split('`').nth(3)?;
            let has = after(m, "it takes ")?;
            let by = b.checks.iter().position(|c| m.contains(&format!("as solved for `{}`", c.text.split(" >").next().unwrap_or(&c.text))) || m.contains(&format!("as solved for `{}`", c.text)));
            let more = by.and_then(|i| study::of_check(b, i)).map(|of| tested::pushed_on(b, &of)).unwrap_or_default();
            let bar = Some(Bar::against(has, 1., false, true));
            let name = lower(&tested::title(part));
            (Row { bar, more, ..card(&case_name(case), tested::margin(has, Some(1.)), "").under("Breaks under 1×".into()) }, format!("Make the {name} stronger"), "Thicker where it is most stressed, or of a stronger material.".into())
        }
        "W0740" if loaded(part) => {
            let case = m.split('`').nth(3)?;
            let held = tested::named(b, d);
            let more = m.split_once("` (").and_then(|x| x.1.split_once(')')).map(|x| x.0.to_string()).unwrap_or_default();
            // (What is on it is not of its strength until something holds it.)
            let (name, how) = match with(m) {
                Some(other) => (format!("Test it together with the {other}"), "Until then nothing says whether it holds this load.".into()),
                None => (held.clone(), unheld(d)?),
            };
            (Row { more, brief: lower(&held), ..card(&case_name(case), "Not checked".into(), "").under(held) }, name, how)
        }
        "W0586" => {
            let c = most("Snapping in", (after(m, "strains ")?, after(m, "takes even once (")?), "%", "Cracks");
            let long = after(todo, "`l: ").map(|l| format!("{} mm long", figures(l)));
            if todo.starts_with("print the part lying") {
                (c, "Print it lying on its side".into(), long.map(|l| format!("Or make the hook {l}.")).unwrap_or_default())
            } else {
                let thin = after(todo, "`t: ").map(|t| format!("{} mm thick", figures(t)));
                (c, "Make the hook longer or thinner".into(), long.into_iter().chain(thin).collect::<Vec<_>>().join(", or ") + ".")
            }
        }
        "W0585" => {
            let c = most("Snapping on", (after(m, "strains about ")?, after(m, "past about ")?), "%", "Too stiff");
            let to = after(todo, "about ").zip(after(todo, " mm thick over ")).map(|(t, l)| format!("About {} mm thick over {} mm. ", figures(t), figures(l))).unwrap_or_default();
            (c, "Make it thinner where it bends".into(), to + "Or cut a slot beside it, so that a tongue bends on its own.")
        }
        "W0680" => {
            let unit = if m.contains(" deg ") { "°" } else { " mm" };
            let has = ["must move ", "moving ", "wound ", "stretched "].iter().find_map(|k| after(m, k))?;
            let takes = after(m, "goes solid after ").or_else(|| after(m, " takes "))?;
            let c = most("Spring", (has, takes), unit, if m.contains("goes solid") { "Goes solid" } else { "Stays bent" });
            let (n, what) = after(todo, " turns: ").map(|n| (n, "turns")).or_else(|| Some((after(todo, " legs: ")?, "legs")))?;
            let long = after(todo, " l: ").or_else(|| after(todo, "(l: ")).map(|l| format!(", {} mm long", figures(l))).unwrap_or_default();
            (c, format!("Give the spring more {what}"), format!("{} {what}{long}.", figures(n)))
        }
        "W0681" => (card("Hinge", "Breaks".into(), "").under("It bends across the layers".into()), "Print it with the hinge flat on the bed".into(), String::new()),
        "W0682" => {
            let long = after(todo, " l: ").map(|l| format!("{} mm across the fold.", figures(l))).unwrap_or_default();
            (card("Hinge", "Wears out".into(), "").under("Too short for every fold asked of it".into()), "Make the hinge longer".into(), long)
        }
        _ => return None,
    };
    // (The card is what is wrong: what to do about it is not another.)
    Some(Strained { part, card, fix: Row::plain(&fix, String::new(), How::Plain).under(how) })
}

/// What the list says of it, for one of several parts or of the only one.
pub(super) fn line(name: Option<&str>, r: &Row) -> String {
    let (who, its) = name.map_or(("It".to_string(), "Its".to_string()), |n| (n.into(), format!("{n}'s")));
    match (r.name.as_str(), r.says.as_str()) {
        ("Snapping in", _) => format!("{who} cracks as it snaps in"),
        ("Snapping on", _) => format!("{who} is too stiff to snap on"),
        ("Spring" | "Hinge", s) => format!("{its} {} {}", lower(&r.name), lower(if s.is_empty() { &r.value } else { s })),
        _ if r.value == "Not checked" => format!("{who} is {}", lower(&r.words)),
        _ => format!("{who} is too weak {}", tested::when(&lower(&r.name))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::tested::{Found, LOADS, Tested};

    fn found(src: &str) -> Vec<Found> {
        let b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().filter(|d| d.error).map(|d| &d.message).collect::<Vec<_>>());
        let reads: Vec<Read> = b.checks.iter().map(|c| read(c, &b)).collect();
        let s = answers::summary(&b, &reads);
        tested::all(&b, &reads, &s, &answers::cases(&b))
    }
    fn strength(all: &[Found]) -> &Found {
        all.iter().find(|f| f.group == answers::Group::Strength).unwrap()
    }
    fn rows<'a>(p: &'a Tested, title: &str) -> Vec<(&'a str, &'a str, &'a str, &'a str)> {
        p.blocks.iter().filter(|b| b.title == title).flat_map(|b| &b.rows).map(|r| (r.name.as_str(), r.value.as_str(), r.words.as_str(), r.says.as_str())).collect()
    }

    const POST: &str = "part base material steel { b = box(80, 80, h: 12) }\npart post material steel { p = box(16, 6, h: 150) at {x: 0, y: 0, z: 12} }\nweld post to base fillet 3\nloadcase push { fixed base.b.bottom; load 180 N on post.p.top toward +y }\nloadcase own { fixed post.p.bottom; load 20 N on post.p.top toward +y }\ncheck safety_factor(post, case: own) >= 2\n";

    #[test]
    fn a_load_no_check_asks_about_is_a_card_beside_the_one_that_holds() {
        let all = found(&format!("{POST}check assembly_safety(base, case: push) >= 2\n"));
        let f = strength(&all);
        let p = f.part("post").unwrap();
        assert_eq!((p.how, p.value.as_str(), p.words.as_str(), f.line.as_str()), (How::ToFix, "0.9×", "Push", "It is too weak for the push load"));
        assert_eq!(rows(p, LOADS), [("Push", "0.9×", "Breaks under 1×", ""), ("Own", "7.4×", "At least 2×", "")]);
        assert_eq!(p.rows().find(|r| r.name == "Push").unwrap().more, "180 N");
        assert_eq!(rows(p, tested::TO_FIX)[0].0, "Make the post stronger");
    }

    #[test]
    fn a_load_that_only_a_weld_holds_is_said_beside_the_one_that_is_checked() {
        let all = found(POST);
        let p = strength(&all).part("post").unwrap();
        assert_eq!((p.how, p.value.as_str(), p.words.as_str()), (How::ToFix, "Not checked", "Push, held only by its weld"));
        assert_eq!(rows(p, tested::TO_FIX), [("Test it together with the base", "", "Until then nothing says whether it holds this load.", "")]);
        assert_eq!(strength(&all).line, "It is held only by its weld");
        // With no other load there is no card to be mistaken for the answer.
        let all = found(&POST.lines().filter(|l| !l.contains("own")).collect::<Vec<_>>().join("\n"));
        let p = strength(&all).part("post").unwrap();
        assert_eq!(rows(p, tested::TO_FIX), [("Held only by its weld", "", "Test it together with the base to know whether it holds.", "")]);
        assert!(rows(p, LOADS).is_empty());
    }

    #[test]
    fn a_snap_that_cracks_and_a_spring_that_goes_solid_have_their_figures() {
        let lid = "param w = 40\nparam d = 30\nparam h = 20\nparam wall = 2\nlet hook = snap_hook(w: 8, overlap: 1.6, l: 13.9, release: 50)\npart box material PLA {\n  body   = box(w, d, h)\n  cavity = cut pocket(inset: wall, depth: h - wall) on body.top\n  window = cut box(9, wall + 2, h: 3) at {x: 0, y: d / 2 - wall / 2, z: 4} mirror y\n}\npart lid material PLA {\n  plate = box(w, d, h: 2) at {x: 0, y: 0, z: h}\n  hooks = add hook on plate.bottom at {x: 0, y: d / 2 - wall - 0.3} toward +y mirror y\n}\nloadcase press { fixed lid.plate.bottom; load 5 N on lid.plate.top toward -z }\ncheck safety_factor(lid, case: press) >= 2\n";
        let all = found(lid);
        let p = strength(&all).part("lid").unwrap();
        assert_eq!((p.how, p.value.as_str(), strength(&all).line.as_str()), (How::ToFix, "1.99%", "It cracks as it snaps in"));
        assert_eq!(rows(p, LOADS)[0], ("Snapping in", "1.99%", "At most 0.75%", "Cracks"));
        assert_eq!(rows(p, tested::TO_FIX), [("Print it lying on its side", "", "Or make the hook 23.5 mm long.", "")]);
        let all = found("part coil material PETG {\n  sp = spring(d: 12, wire: 1.6, turns: 5, l: 24, travel: 14)\n}\n");
        let p = strength(&all).part("coil").unwrap();
        assert_eq!(rows(p, LOADS), [("Spring", "14 mm", "At most 13.6 mm", "Goes solid")]);
        assert_eq!((rows(p, tested::TO_FIX)[0].0, strength(&all).line.as_str()), ("Give the spring more turns", "Its spring goes solid"));
    }

    /// Whatever the list says is not all right of a part, its page has a card that is not either.
    #[test]
    fn a_page_is_not_all_green_where_the_list_is_not() {
        let arm = |most: f64| format!("part arm material PETG {{\n  plate = box(10, 40, h: 60)\n  arm = add box(120, 14, h: 14) at {{x: 65, y: 0, z: 23}}\n}}\nfixed arm.plate.side(-x)\nload 12 N on arm.arm.top toward -z\ncheck safety_factor(arm) >= 2\ncheck deflection(arm) <= {most} mm\n");
        let says = |most: f64| {
            let all = found(&arm(most));
            let p = strength(&all).part("arm").unwrap();
            let row = p.blocks.iter().find(|b| b.title == LOADS).unwrap().rows[0].clone();
            let mm = p.rows().find(|r| r.name == "Deflection").and_then(|r| r.bar).unwrap().has;
            (p.how, row.says, mm)
        };
        let (how, said, mm) = says(100.);
        assert_eq!((how, said.as_str()), (How::Passes, ""));
        // So near to its limit a solve cannot tell, and the page says that as the list does.
        let all = found(&arm(mm * 1.01));
        let p = strength(&all).part("arm").unwrap();
        assert_eq!((p.how, p.rows().find(|r| r.name == "Deflection").map(|r| (r.how, r.value.as_str()))), (How::Unproven, Some((How::Unproven, "Not proven"))));
        let (how, said, _) = says(mm * 0.8);
        assert_eq!((how, said.as_str()), (How::Fails, "Bends too far"));
    }

    #[test]
    fn what_only_comes_near_has_nothing_to_fix() {
        let r = |how: How, says: &str| Row { says: says.into(), ..Row::plain("At 55 °C", "4.3×".into(), how) };
        assert!(!r(How::Passes, tested::NEARLY).fails() && !r(How::Passes, "").fails() && !r(How::Close, "").fails());
        assert!(r(How::Passes, "Bends too far").fails() && r(How::Fails, "").fails() && r(How::Fails, tested::NEARLY).fails());
    }
}
