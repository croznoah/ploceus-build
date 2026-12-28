//! Reads zip archives (3MF, FreeCAD's .FCStd, .stpz): the files in one, unpacked when asked for.

pub struct Zip<'a> {
    bytes: &'a [u8],
    /// Name, how it is packed, where its header is, how long it is packed and unpacked.
    files: Vec<(String, u16, usize, usize, usize)>,
}

/// The most one file may unpack to: a few times what any real model takes.
const MOST: usize = 1 << 30;

fn n16(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn n32(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

pub fn is(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

impl<'a> Zip<'a> {
    pub fn new(bytes: &'a [u8]) -> Option<Self> {
        // The end record, behind a comment of at most 64 K.
        let from = bytes.len().saturating_sub(65_557);
        let end = (from..bytes.len().saturating_sub(21)).rev().find(|&i| bytes[i..].starts_with(b"PK\x05\x06"))?;
        let (count, mut at) = (n16(bytes, end + 10)?, n32(bytes, end + 16)?);
        let mut files = vec![];
        for _ in 0..count {
            if !bytes.get(at..)?.starts_with(b"PK\x01\x02") {
                return None;
            }
            let (name, extra, note) = (n16(bytes, at + 28)?, n16(bytes, at + 30)?, n16(bytes, at + 32)?);
            let (packed, size) = (n32(bytes, at + 20)?, n32(bytes, at + 24)?);
            let text = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + name)?).replace('\\', "/");
            files.push((text, n16(bytes, at + 10)? as u16, n32(bytes, at + 42)?, packed, size));
            at += 46 + name + extra + note;
        }
        Some(Zip { bytes, files })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|f| f.0.as_str())
    }

    pub fn get(&self, name: &str) -> Option<Vec<u8>> {
        let name = name.trim_start_matches('/');
        let (_, how, at, packed, size) = self.files.iter().find(|f| f.0.trim_start_matches('/').eq_ignore_ascii_case(name))?;
        let from = at + 30 + n16(self.bytes, at + 26)? + n16(self.bytes, at + 28)?;
        let data = self.bytes.get(from..from + packed)?;
        match how {
            0 => Some(data.to_vec()),
            8 if *size <= MOST => miniz_oxide::inflate::decompress_to_vec_with_limit(data, (*size).max(1)).ok(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_zip_reads_back() {
        let long = "abc".repeat(5000);
        let z = crate::threemf::zip(&[("a/b.txt", b"hello"), ("c.xml", long.as_bytes())]);
        let r = super::Zip::new(&z).unwrap();
        assert_eq!(r.names().collect::<Vec<_>>(), ["a/b.txt", "c.xml"]);
        assert_eq!(r.get("/a/b.txt").unwrap(), b"hello");
        assert_eq!(r.get("C.XML").unwrap(), long.as_bytes());
        assert!(r.get("d").is_none());
        // Cut short anywhere, it is refused or gives less, never a crash.
        for n in 0..z.len() {
            if let Some(r) = super::Zip::new(&z[..n]) {
                let _ = r.get("c.xml");
            }
        }
    }
}
