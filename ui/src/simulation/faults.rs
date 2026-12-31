//! Where on a part a warning of the build is, for its row under "The fix" to go to: of a sharp inside
//! corner the edge itself, of others the point they name.
use super::*;
use crate::real::{Build, Diag, Part};

pub(super) struct Fault {
    /// The warning, as an index into the build's.
    pub diag: usize,
    pub name: String,
    pub at: Vec3,
    /// Outward from the surface there.
    pub normal: Vec3,
    pub line: Vec<field::Inside>,
}

/// The place a warning is at, where it is at one.
pub(super) fn find(b: &Build, diag: usize) -> Option<Fault> {
    let d = &b.diags[diag];
    let part = b.part(tested::about(b, d))?;
    let near = triple(d.message.split_once("near ")?.1)?;
    let name = tested::named(b, d);
    let of = |at, normal, line| Some(Fault { diag, name, at, normal, line });
    if d.code == "W0644" {
        let line = corner(part, near);
        // (Its top, where it has one: that is seen from above. It is as sharp all the way round.)
        let up = |e: &field::Inside| e.normals[0].z + e.normals[1].z;
        let top = line.iter().map(up).fold(f32::NEG_INFINITY, f32::max);
        let (at, e) = line.iter().filter(|e| up(e) > top - 0.01).map(|e| (on(e.ends, near), e)).min_by(|x, y| x.0.distance_squared(near).total_cmp(&y.0.distance_squared(near)))?;
        let normal = (e.normals[0] + e.normals[1]).normalize_or(Vec3::Z);
        return of(at, normal, line);
    }
    let (at, normal) = answers::on_surface(part, near)?;
    of(at, normal, vec![])
}

/// All of the sharp edge nearest to a point: where the same two features meet.
fn corner(part: &Part, near: Vec3) -> Vec<field::Inside> {
    let mut all = field::inside_edges(part);
    let of = |e: &field::Inside| {
        let mut two = e.faces.map(|f| part.faces.get(f as usize).map(|f| (f.feature.clone(), f.instance)));
        two.sort();
        two
    };
    let Some(first) = all.iter().min_by(|x, y| on(x.ends, near).distance_squared(near).total_cmp(&on(y.ends, near).distance_squared(near))).map(of) else { return vec![] };
    all.retain(|e| of(e) == first);
    all
}

/// The point of a line nearest to `p`.
fn on([a, b]: [Vec3; 2], p: Vec3) -> Vec3 {
    a.lerp(b, ((p - a).dot(b - a) / (b - a).length_squared().max(1e-12)).clamp(0., 1.))
}

/// A sharp inside corner in plain words: which features meet there, and the round that helps.
pub(super) fn says(d: &Diag) -> Option<String> {
    if d.code != "W0644" {
        return None;
    }
    let feature = |path: &str| path.split('.').nth(1).map(|f| f.replace('_', " "));
    let (_, place) = d.message.split_once(": ")?;
    let mut names = place.split('`').skip(1).step_by(2).filter_map(feature);
    let place = if place.starts_with("where ") {
        format!("Where the {} meets the {}. ", names.next()?, names.next()?)
    } else if place.starts_with("at the root") {
        format!("At the root of the {}. ", names.next()?)
    } else {
        String::new()
    };
    let round = d.message.split_once("; a ").and_then(|(_, r)| r.split_once(" mm fillet")).map(|r| r.0);
    let fix = round.map_or("Round it off.".into(), |r| format!("Round it with a {} mm fillet.", r.trim()));
    Some(place + &fix)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOOK: &str = "design d \"d\"
printer { infill: 100 }
part coat_hook material PETG {
  plate = box(32, 6, h: 60) at {x: 0, y: 0, z: 0}
  arm = add box(14, 8, h: 45) on plate.side(+y) at {x: 0, z: 40}
}
fixed coat_hook.plate.side(-y)
loadcase daily { load 60 N on coat_hook.arm.top toward -z }
check safety_factor(coat_hook, case: daily) >= 2
";

    #[test]
    fn a_sharp_corner_is_shown_where_it_is() {
        let b = crate::real::test(HOOK, std::path::Path::new("design.weave"), &[]);
        let i = b.diags.iter().position(|d| d.code == "W0644").unwrap();
        let f = find(&b, i).unwrap();
        assert_eq!(f.name, "Sharp inside corner");
        // The four sides of the arm where it stands on the plate, and the mark in the middle of its top.
        assert!(f.line.iter().flat_map(|e| e.ends).all(|p| (p.y - 3.).abs() < 1e-3 && p.x.abs() < 7.001 && (p.z - 40.).abs() < 4.001), "{:?}", f.at);
        let long: f32 = f.line.iter().map(|e| e.ends[0].distance(e.ends[1])).sum();
        assert!((long - 44.).abs() < 1e-2, "{long}");
        assert!(f.at.distance(Vec3::new(0., 3., 44.)) < 0.1, "{:?}", f.at);
        assert!(f.normal.y > 0.7 && f.normal.z > 0.7, "{:?}", f.normal);
        assert_eq!(says(&b.diags[i]).unwrap(), "Where the arm meets the plate. Round it with a 2 mm fillet.");
        // Its row goes there, under what the loads do: they say whether the part passes.
        for (limit, how, status) in [(">= 2", tested::How::Passes, answers::Status::Pass), (">= 3", tested::How::Fails, answers::Status::Fail)] {
            let b = crate::real::test(&HOOK.replace(">= 2", limit), std::path::Path::new("design.weave"), &[]);
            let reads: Vec<_> = b.checks.iter().map(|c| read(c, &b)).collect();
            let cases = vec![answers::case(&b, "coat_hook", "daily", false)];
            let summary = answers::summary(&b, &reads);
            let all = tested::all(&b, &reads, &summary, &cases);
            let part = &all.iter().find(|f| f.group == answers::Group::Strength).unwrap().parts[0];
            let last = part.blocks.last().unwrap();
            assert_eq!((part.how, last.title.as_str(), last.rows[0].name.as_str()), (how, tested::SUGGESTION, "Sharp inside corner"));
            assert!(matches!(last.rows[0].pick, tested::Pick::Fault(_)));
            assert_eq!(summary.get(answers::Group::Strength).unwrap().status, status);
        }
    }
}
