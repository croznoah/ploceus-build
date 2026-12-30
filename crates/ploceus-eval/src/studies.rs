//! Studies of a design ([`ploceus_studies::studies`]), and holes tried on it built anew.

pub use ploceus_studies::studies::*;
use crate::Model;
use crate::loads::LoadCase;

/// Tries a part's holes on the design as it is written: see [`Tried`]. (In a check the build does
/// this itself.)
pub fn try_holes(src: &str, dir: Option<&std::path::Path>, model: &Model, part: &str, cases: &[String], s: &mut Spare) -> Result<Tried, String> {
    use ploceus_lang::ast::Item;
    let shop = Shop::of(model);
    let cases: Vec<&LoadCase> = cases.iter().map(|c| shop.case(c)).collect::<Result<_, String>>()?;
    // (Without its checks: they are not what is asked.)
    let mut bare = src.to_string();
    let mut checks: Vec<_> = ploceus_lang::parser::parse(src).0.items.iter().filter_map(|it| if let Item::Check { span, .. } | Item::Require { span, .. } = it { Some(*span) } else { None }).collect();
    checks.sort_by_key(|c| std::cmp::Reverse(c.start));
    for c in checks {
        bare.replace_range(c.start as usize..c.end as usize, "");
    }
    if at_end_of(&bare, part, &[]).is_none() {
        return Err(format!("`{part}` is not written out in this file, so the holes were not tried"));
    }
    shrunk_until_strong(&shop, part, &cases, s, |lines| {
        let (at, text) = at_end_of(&bare, part, lines).expect("it was there");
        let mut next = bare.clone();
        next.insert_str(at, &text);
        let mut m = crate::evaluate_in(&next, dir);
        let i = m.parts.iter().position(|p| p.name == part && p.body.is_some()).filter(|_| m.errors() == 0).ok_or("the part does not build with the holes")?;
        Ok((m.parts.swap_remove(i), m.loads))
    })
}
