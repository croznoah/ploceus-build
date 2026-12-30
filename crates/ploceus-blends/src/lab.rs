//! Recorded operations ([`ploceus_solids::lab`]) read back.

pub use ploceus_solids::lab::*;
use crate::capture::Call;
use crate::snapshot::Fixture;
use std::path::Path;

/// A recorded operation read back: the design it came from, and the call with its operands.
pub fn load(path: &Path) -> Result<(String, Fixture), String> {
    let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let raw = std::fs::read(path).map_err(|e| bad(&e))?;
    let raw = miniz_oxide::inflate::decompress_to_vec(&raw).map_err(|e| bad(&e))?;
    let text = String::from_utf8(raw).map_err(|e| bad(&e))?;
    let mut parts = text.split(SEP);
    let design = parts.next().unwrap_or("?").to_string();
    let call = Call::from_line(parts.next().ok_or_else(|| bad(&"no call"))?)?;
    let operands = parts.map(|t| crate::dump::load(t).map_err(|e| bad(&e))).collect::<Result<Vec<_>, _>>()?;
    if operands.len() != call.operand_names().len() {
        return Err(bad(&"wrong number of operands"));
    }
    Ok((design, Fixture { dir: path.to_path_buf(), call, operands, signature: None, expect: None }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recorded call reads back whole, and recording it twice keeps one case.
    #[test]
    fn a_case_reads_back() {
        let dir = std::env::temp_dir().join(format!("ploceus-lab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let block = |w: f64, name| crate::extrude(&ploceus_geom::Frame::WORLD, &crate::Profile::rect(w, 3.0), w, &crate::ExtrudeNames { feature: name, top: "top", bottom: "bottom" }).unwrap();
        let (a, b) = (block(2.0, "a"), block(5.0, "b"));
        let call = Call::Boolean { op: crate::BoolOp::Union };
        record(&dir, &call, &[&a, &b]);
        record(&dir, &call, &[&a, &b]);
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
        assert_eq!(files.len(), 1);
        let (_, f) = load(&files[0]).unwrap();
        assert_eq!(f.call.to_line(), call.to_line());
        assert_eq!(crate::dump::save(&f.operands[1]), crate::dump::save(&b));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
