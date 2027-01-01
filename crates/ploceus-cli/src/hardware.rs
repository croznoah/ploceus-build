//! `ploceus hardware [words]`: the catalogue of bought parts, searched; one of them in full with
//! `--all` its sizes, or as the design that draws it with `--weave`.

use ploceus_eval::catalog::{self, Item};
use std::fmt::Write;
use std::process::ExitCode;

pub fn run(args: &[String]) -> ExitCode {
    let words: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with("--")).collect();
    if let Some(bad) = args.iter().find(|a| a.starts_with("--") && !matches!(a.as_str(), "--weave" | "--all")) {
        eprintln!("`ploceus hardware` has no option {bad}: its options are --all --weave");
        return ExitCode::from(2);
    }
    match text(&words.join(" "), args.iter().any(|a| a == "--weave"), args.iter().any(|a| a == "--all")) {
        Ok(t) => {
            print!("{t}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// What `ploceus hardware <query>` says.
pub fn text(query: &str, weave: bool, all: bool) -> Result<String, String> {
    let mut o = String::new();
    let given: Vec<String> = query.split_whitespace().map(str::to_string).collect();
    // Words that name one thing: that thing.
    if !given.is_empty()
        && let Ok(it) = catalog::find(&given, &[])
        && (weave || it.row.is_none_or(|_| given.iter().any(|w| w.bytes().any(|c| c.is_ascii_digit()) || it.entry.sizes.iter().any(|s| s.eq_ignore_ascii_case(w)))))
    {
        if weave {
            return Ok(it.design());
        }
        return Ok(one(&it, all));
    }
    let mut hits = catalog::search(query);
    // `rubber feet`, `magnets`: one of them.
    if hits.is_empty() {
        let one = |w: &str| if w.eq_ignore_ascii_case("feet") { "foot".to_string() } else { w.strip_suffix('s').filter(|x| x.len() > 2).unwrap_or(w).to_string() };
        hits = catalog::search(&query.split_whitespace().map(one).collect::<Vec<_>>().join(" "));
    }
    if hits.is_empty() {
        // The thing is there, in other sizes.
        if let Err(catalog::Miss::Size(title, sizes)) = catalog::find(&given, &[])
            && !sizes.is_empty()
        {
            let near = sizes.iter().take(16).cloned().collect::<Vec<_>>().join(", ");
            return Err(format!("`{query}` is not a size the catalogue has of {}. The nearest of its {}: {near}", title.to_lowercase(), sizes.len()));
        }
        // The nearest: what has one of its words in its name.
        let mut near: Vec<&str> = Vec::new();
        for w in given.iter().filter(|w| given.len() > 1 && !w.bytes().any(|c| c.is_ascii_digit())) {
            for (e, _) in catalog::search(w).into_iter().take(4) {
                if !near.contains(&e.title.as_str()) {
                    near.push(&e.title);
                }
            }
        }
        let near = if near.is_empty() { String::new() } else { format!(" The nearest it has: {}.", near.join("; ")) };
        return Err(format!("the catalogue has nothing for `{query}`.{near} `ploceus hardware` lists what it has"));
    }
    if weave {
        let it = Item::shown(hits[0].0, hits[0].1).ok_or("nothing to draw")?;
        return Ok(it.design());
    }
    if let [(e, row)] = hits.as_slice()
        && let Some(it) = Item::shown(e, *row)
    {
        return Ok(one(&it, all));
    }
    if query.trim().is_empty() {
        let sizes: usize = hits.iter().map(|h| h.0.sizes.len()).sum();
        let _ = writeln!(o, "{} kinds of bought part in {sizes} sizes. `ploceus hardware bearing` searches them, `ploceus hardware 608 bearing` gives one.", hits.len());
    }
    let mut groups: Vec<&str> = Vec::new();
    for (e, _) in &hits {
        if !groups.contains(&e.group()) {
            groups.push(e.group());
        }
    }
    for g in groups {
        let _ = writeln!(o, "\n{g}");
        for (e, row) in hits.iter().filter(|h| h.0.group() == g) {
            let Some(it) = Item::shown(e, *row) else { continue };
            let n = e.sizes.len();
            let range = match (e.sizes.first(), e.sizes.last()) {
                (Some(a), Some(b)) if n > 1 => format!("{a} … {b} ({n} sizes)"),
                (Some(a), _) => a.clone(),
                _ => "any size".into(),
            };
            let _ = writeln!(o, "  {:<34} {:<36} e.g. {}", e.title, range, it.words());
        }
    }
    Ok(o)
}

fn one(it: &Item, all: bool) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "{}{}", it.label(), if it.assumed { " (the usual kind: the words do not say which)" } else { "" });
    let dims = catalog::spec(&it.dims(), ", ");
    if !dims.is_empty() {
        let _ = writeln!(o, "  size:      {dims}");
    }
    if let Some(s) = it.source() {
        let _ = writeln!(o, "  source:    {s}");
    }
    if let Some(n) = it.word("note") {
        let _ = writeln!(o, "  note:      {n}");
    }
    let w = it.words();
    let _ = writeln!(o, "  buy it:    hardware {w} x1 at part.hole");
    if it.number("hole").is_some() {
        let _ = writeln!(o, "  its hole:  cut hole({w}) on body.top{}", if it.number("depth").is_some() { "" } else { " through" });
    }
    if it.number("hex").is_some() {
        let _ = writeln!(o, "  its pocket: cut hex({w}) on body.top (in an upright wall, one corner up as it prints, or its roof needs support: `spin 30` turns it so)");
    }
    if it.cutout().is_some() || it.cutout_d().is_some() {
        let _ = writeln!(o, "  its panel opening: cut cutout({w}) on body.side(-y) through{}", if it.number("hole_pitch").is_some() || it.number("hole_x").is_some() { " (the opening only: cut its screw holes on their own, by the hole sizes above)" } else { "" });
    }
    // (Its first line has a name the entry leaves free, and it builds: it is built here.)
    let design = it.design();
    if let Some(line) = design.lines().find(|l| l.contains(&format!("std.{}", it.call()))) {
        let _ = writeln!(o, "  model it:  part it bought {{ {} }}", line.trim());
    }
    let m = ploceus_eval::evaluate(&design);
    if let (0, Some(p)) = (m.errors(), m.parts.first()) {
        let n = ploceus_lang::units::trim;
        let near = |v: f64| n((v * 100.0).round() / 100.0);
        if let Some((lo, hi)) = p.body.as_ref().and_then(|b| b.bounds()) {
            let _ = writeln!(o, "  it fills:  x {}..{}, y {}..{}, z {}..{}, standing on the origin as it comes (`along` says where its +z goes)", near(lo.x), near(hi.x), near(lo.y), near(hi.y), near(lo.z), near(hi.z));
        }
        let named: Vec<String> = p.features.iter().map(|f| match f.extent {
            Some((lo, hi)) => format!("{} (z {}..{})", f.name, near(lo.z), near(hi.z)),
            None => f.name.clone(),
        }).collect();
        let _ = writeln!(o, "  features:  {}", named.join(", "));
        // Where it is screwed down: what a mount, a spacer or a case is drawn from.
        for f in p.features.iter().filter(|f| f.summary.starts_with("hole d")) {
            let at = ploceus_eval::copy_middles(p, f);
            if at.len() > 1 {
                let d = f.summary.split_whitespace().nth(1).unwrap_or_default();
                let _ = writeln!(o, "  {}:{}{d} at {}; `add cylinder(…) on floor.top at board.{}` puts one under each, `board` being its part", f.name, " ".repeat(10usize.saturating_sub(f.name.len()).max(1)), at.iter().map(|c| format!("({}, {})", near(c.x), near(c.y))).collect::<Vec<_>>().join(", "), f.name);
            }
        }
    }
    let sizes = &it.entry.sizes;
    if sizes.len() > 1 {
        let shown = if all { sizes.len() } else { 30.min(sizes.len()) };
        // (Numbers a maker gives say nothing of the size: with what each measures.)
        let coded = |s: &String| s.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && sizes.len() <= 30;
        let each: Vec<String> = sizes[..shown]
            .iter()
            .map(|s| match Item::sized(it.entry, s).filter(|_| sizes.iter().all(coded)).map(|x| catalog::spec(&x.dims(), ", ")).filter(|d| !d.is_empty() && d.len() < 50) {
                Some(d) => format!("{s} ({d})"),
                None => s.clone(),
            })
            .collect();
        let _ = writeln!(o, "  sizes:     {}{}", each.join(", "), if shown < sizes.len() { format!(", … ({} in all: --all)", sizes.len()) } else { String::new() });
    }
    o
}
