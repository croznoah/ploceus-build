//! A broken mesh is never exported silently. Before a part's STL or 3MF mesh is written it is
//! validated (closed, manifold, consistently oriented, outward, no degenerate or crossing
//! triangles), and its exact body before a STEP file. A part that fails is left out of the
//! file with a line saying what is wrong and which feature's faces it is on; with
//! `--allow-invalid` it is written anyway, with a warning line.

use ploceus_kernel::validate::{Validation, validate_mesh};
use ploceus_kernel::{Body, Mesh};

/// What to do with one part about to be written: `Ok(warning)` writes it (the warning, if
/// any, is printed), `Err(reason)` leaves it out.
pub fn mesh_ok(part: &str, body: &Body, mesh: &Mesh, allow: bool) -> Result<Option<String>, String> {
    decide(part, "mesh", &validate_mesh(mesh, Some(body)), allow)
}

/// The same for a part's exact body (STEP).
pub fn body_ok(part: &str, body: &Body, allow: bool) -> Result<Option<String>, String> {
    decide(part, "solid", &ploceus_kernel::validate(body), allow)
}

/// A printed part is one solid (`single_solid`): pieces that do not touch print as loose
/// bits, or were meant to be joined. Checked before its mesh is written.
pub fn single_ok(part: &str, solids: usize, allow: bool) -> Result<Option<String>, String> {
    if solids == 1 {
        return Ok(None);
    }
    let text = format!("it is {solids} separate solids (single_solid fails)");
    if allow {
        Ok(Some(format!("warning: `{part}` written as {solids} solids (--allow-invalid)")))
    } else {
        Err(format!("not exported: `{part}`: {text}. Join the pieces (they must overlap or touch over an area) or make each its own part, or add --allow-invalid to write it anyway"))
    }
}

pub fn allowed(args: &[String]) -> bool {
    args.iter().any(|a| a == "--allow-invalid")
}

fn decide(part: &str, what: &str, v: &Validation, allow: bool) -> Result<Option<String>, String> {
    if v.is_valid() {
        return Ok(None);
    }
    let text = describe(v);
    if allow {
        Ok(Some(format!("warning: `{part}` written with a broken {what} (--allow-invalid): {text}")))
    } else {
        Err(format!("not exported: `{part}` has a broken {what}: {text}. Fix what the build reports at that feature, or add --allow-invalid to write it anyway"))
    }
}

/// The problems in one line: each kind with its first message and the features involved.
pub fn describe(v: &Validation) -> String {
    let mut parts: Vec<String> = Vec::new();
    for p in v.problems.iter().filter(|p| p.kind.breaks_solid()) {
        let mut feats: Vec<&str> = Vec::new();
        for t in &p.faces {
            if !feats.contains(&t.feature.as_str()) {
                feats.push(&t.feature);
            }
        }
        let on = if feats.is_empty() { String::new() } else { format!(" (faces of {})", feats.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", ")) };
        parts.push(format!("{}: {}{on}", p.kind.name(), p.message));
        if parts.len() == 3 {
            break;
        }
    }
    parts.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::{Frame, v3};
    use ploceus_kernel::{ExtrudeNames, MeshParams, Profile, extrude, tessellate};

    fn block() -> Body {
        extrude(&Frame::WORLD, &Profile::rect(10.0, 10.0), 10.0, &ExtrudeNames::new("body")).unwrap()
    }

    #[test]
    fn a_good_mesh_passes_and_a_holed_one_is_refused_naming_its_feature() {
        let b = block();
        let mut m = tessellate(&b, &MeshParams::default());
        assert_eq!(mesh_ok("p", &b, &m, false), Ok(None));
        m.triangles.pop();
        m.tri_face.pop();
        let e = mesh_ok("p", &b, &m, false).unwrap_err();
        assert!(e.starts_with("not exported: `p` has a broken mesh: not closed") && e.contains("`body`") && e.contains("--allow-invalid"), "{e}");
        let w = mesh_ok("p", &b, &m, true).unwrap().unwrap();
        assert!(w.starts_with("warning: `p` written with a broken mesh"), "{w}");
    }

    #[test]
    fn crossing_solids_are_refused_for_step() {
        let mut b = block();
        let post = extrude(&Frame::WORLD.offset(v3(5.0, 0.0, 5.0)), &Profile::circle(2.0, "side"), 10.0, &ExtrudeNames::new("post")).unwrap();
        ploceus_kernel::text::append(&mut b, &post);
        let e = body_ok("p", &b, false).unwrap_err();
        assert!(e.contains("faces pass through each other") && e.contains("`post`"), "{e}");
    }
}
