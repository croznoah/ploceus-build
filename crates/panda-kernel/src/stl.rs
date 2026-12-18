//! Binary STL export from a tessellation.

use crate::mesh::Mesh;
use std::io::{self, Write};

pub fn write_stl(mesh: &Mesh, name: &str, out: &mut impl Write) -> io::Result<()> {
    let mut header = [0u8; 80];
    let text = format!("Panda Build: {name}");
    let n = text.len().min(80);
    header[..n].copy_from_slice(&text.as_bytes()[..n]);
    out.write_all(&header)?;
    out.write_all(&(mesh.triangles.len() as u32).to_le_bytes())?;
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
        let n = (b - a).cross(c - a).try_normalized().unwrap_or_default();
        for v in [n, a, b, c] {
            for x in [v.x, v.y, v.z] {
                out.write_all(&(x as f32).to_le_bytes())?;
            }
        }
        out.write_all(&[0, 0])?;
    }
    Ok(())
}
