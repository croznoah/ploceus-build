//! 3MF export (3D Manufacturing Format, core spec 1.3): the package slicers read.
//!
//! One mesh object per part, named, at its assembled position, with a base material colour,
//! in millimetres. The package is a zip of three parts written here (deflated with
//! miniz_oxide): `[Content_Types].xml`, `_rels/.rels` and `3D/3dmodel.model`.

use crate::mesh::Mesh;
use std::fmt::Write as _;
use std::io::{self, Write};

/// One part to print: its name, its watertight mesh and its colour (sRGB in 0..1).
pub struct ThreeMfPart<'a> {
    pub name: &'a str,
    pub mesh: &'a Mesh,
    pub colour: [f64; 3],
}

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
 <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
 <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>
"#;

const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
 <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>
"#;

pub fn write_3mf(parts: &[ThreeMfPart], out: &mut impl Write) -> io::Result<()> {
    let model = model_xml(parts);
    let files: [(&str, &[u8]); 3] =
        [("[Content_Types].xml", CONTENT_TYPES.as_bytes()), ("_rels/.rels", RELS.as_bytes()), ("3D/3dmodel.model", model.as_bytes())];
    out.write_all(&zip(&files))
}

/// The 3D model part: base materials, one object per part, and a build item for each.
pub fn model_xml(parts: &[ThreeMfPart]) -> String {
    let mut s = String::new();
    s += "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
    s += "<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n";
    s += " <metadata name=\"Application\">Panda Build</metadata>\n <resources>\n  <basematerials id=\"1\">\n";
    for p in parts {
        let [r, g, b] = p.colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        let _ = writeln!(s, "   <base name=\"{}\" displaycolor=\"#{r:02X}{g:02X}{b:02X}FF\"/>", xml(p.name));
    }
    s += "  </basematerials>\n";
    for (k, p) in parts.iter().enumerate() {
        let _ = writeln!(s, "  <object id=\"{}\" type=\"model\" name=\"{}\" pid=\"1\" pindex=\"{k}\">", k + 2, xml(p.name));
        s += "   <mesh>\n    <vertices>\n";
        for v in &p.mesh.positions {
            let _ = writeln!(s, "     <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", num(v.x), num(v.y), num(v.z));
        }
        s += "    </vertices>\n    <triangles>\n";
        for t in &p.mesh.triangles {
            // The spec forbids a triangle that uses one vertex twice.
            if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
                continue;
            }
            let _ = writeln!(s, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", t[0], t[1], t[2]);
        }
        s += "    </triangles>\n   </mesh>\n  </object>\n";
    }
    s += " </resources>\n <build>\n";
    for k in 0..parts.len() {
        let _ = writeln!(s, "  <item objectid=\"{}\"/>", k + 2);
    }
    s += " </build>\n</model>\n";
    s
}

/// Up to six decimals (a nanometre), without trailing zeros.
fn num(x: f64) -> String {
    let s = format!("{x:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A zip archive of deflated files.
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let crc = crc32(data);
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let offset = out.len() as u32;
        // Local file header: version 2.0, no flags, deflate, a fixed DOS time (1 Jan 2000).
        let mut head = Vec::new();
        head.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        head.extend_from_slice(&20u16.to_le_bytes());
        head.extend_from_slice(&0u16.to_le_bytes());
        head.extend_from_slice(&8u16.to_le_bytes());
        head.extend_from_slice(&0u16.to_le_bytes());
        head.extend_from_slice(&0x2821u16.to_le_bytes());
        head.extend_from_slice(&crc.to_le_bytes());
        head.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        head.extend_from_slice(&(data.len() as u32).to_le_bytes());
        head.extend_from_slice(&(name.len() as u16).to_le_bytes());
        head.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&head);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);
        // Central directory entry: the same fields, plus where the file starts.
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&head[4..30]);
        central.extend_from_slice(&0u16.to_le_bytes()); // comment length
        central.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    !data.iter().fold(!0u32, |c, &b| table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(-0.0000001), "0");
        assert_eq!(num(2.5), "2.5");
    }
}
