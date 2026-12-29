//! Sheets as one PDF, a page each: lines as strokes, and text as text in the embedded Figtree,
//! so it stays sharp and can be searched and copied.

use crate::{Anchor, Doc, Item, arrow_pts, pen_style};
use ploceus_kernel::font::{FIGTREE_BOLD, FIGTREE_REGULAR, Font, layout};
use std::collections::BTreeMap;
use std::fmt::Write;

/// PDF points in a millimetre.
const PT: f64 = 72.0 / 25.4;

/// The file, object by object (numbered from 1).
struct File {
    out: Vec<u8>,
    at: Vec<usize>,
}

impl File {
    fn object(&mut self, n: usize, body: &[u8]) {
        self.at[n - 1] = self.out.len();
        self.out.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        self.out.extend_from_slice(body);
        self.out.extend_from_slice(b"\nendobj\n");
    }
    fn stream(&mut self, n: usize, extra: &str, data: &[u8]) {
        let z = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
        let mut body = format!("<< /Length {} /Filter /FlateDecode{extra} >>\nstream\n", z.len()).into_bytes();
        body.extend_from_slice(&z);
        body.extend_from_slice(b"\nendstream");
        self.object(n, &body);
    }
}

/// UTF-16, big end first, as hex: how a PDF writes any text.
fn utf16(s: &str) -> String {
    s.encode_utf16().map(|u| format!("{u:04X}")).collect()
}

const FACES: [(&str, &[u8]); 2] = [("Figtree-Regular", FIGTREE_REGULAR), ("Figtree-Bold", FIGTREE_BOLD)];

fn fonts() -> [Font<'static>; 2] {
    FACES.map(|(_, ttf)| Font::parse(ttf).expect("Figtree"))
}

/// The glyphs each font shows, and the character each stands for.
type Used = [BTreeMap<u16, char>; 2];

/// `docs` as one PDF called `title`.
pub fn to_pdf(docs: &[Doc], title: &str) -> Vec<u8> {
    to_pdf_with(docs, title, None)
}

/// The same, with a `note` for whoever reads the file with a program: nobody sees it on a page.
pub fn to_pdf_with(docs: &[Doc], title: &str, note: Option<&str>) -> Vec<u8> {
    let fonts = fonts();
    let mut used = Used::default();
    let pages: Vec<_> = docs.iter().map(|d| (d.w, d.h, content(d, &fonts, &mut used))).collect();
    file(&pages, &[], &fonts, &used, title, note)
}

/// Something on a page of a report, in millimetres from its top left corner.
pub enum Mark {
    /// `y` is where its letters stand.
    Text { x: f64, y: f64, s: String, size: f64, anchor: Anchor, bold: bool, color: [u8; 3] },
    /// A filled box, its corners `round`.
    Fill { x: f64, y: f64, w: f64, h: f64, round: f64, color: [u8; 3] },
    Line { from: (f64, f64), to: (f64, f64), width: f64, color: [u8; 3] },
    /// One of the report's pictures, by its number.
    Picture { n: usize, x: f64, y: f64, w: f64, h: f64 },
}

/// A picture, three bytes to a pixel.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

/// Pages of a report as one PDF, each `size` (width, height).
pub fn report_pdf(pages: &[Vec<Mark>], size: (f64, f64), pictures: &[Picture], title: &str, note: Option<&str>) -> Vec<u8> {
    let fonts = fonts();
    let mut used = Used::default();
    let pages: Vec<_> = pages.iter().map(|p| (size.0, size.1, marks(p, size.1, &fonts, &mut used))).collect();
    file(&pages, pictures, &fonts, &used, title, note)
}

/// How wide `s` is at `size`.
pub fn text_width(s: &str, size: f64, bold: bool) -> f64 {
    static FONTS: std::sync::OnceLock<[Font<'static>; 2]> = std::sync::OnceLock::new();
    let f = &FONTS.get_or_init(fonts)[bold as usize];
    layout(f, s).1 / f.units_per_em() * size
}

/// Pages (width, height and drawing operators) as a file.
fn file(pages: &[(f64, f64, String)], pictures: &[Picture], fonts: &[Font; 2], used: &Used, title: &str, note: Option<&str>) -> Vec<u8> {
    // 1 the catalogue, 2 the pages, 3 the title; five for each font; one for each picture; two for
    // each page.
    let (font_at, picture_at) = (4, 4 + 5 * fonts.len());
    let page_at = picture_at + pictures.len();
    let count = page_at - 1 + 2 * pages.len();
    let mut f = File { out: b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec(), at: vec![0; count] };
    f.object(1, b"<< /Type /Catalog /Pages 2 0 R /ViewerPreferences << /DisplayDocTitle true >> >>");
    let kids: String = (0..pages.len()).map(|i| format!("{} 0 R ", page_at + 2 * i)).collect();
    f.object(2, format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", pages.len()).as_bytes());
    f.object(3, format!("<< /Title <FEFF{}> /Producer (Ploceus){} >>", utf16(title), note.map(|n| format!(" /Ploceus <FEFF{}>", utf16(n))).unwrap_or_default()).as_bytes());
    for (i, ((name, ttf), font)) in FACES.iter().zip(fonts).enumerate() {
        let n = font_at + 5 * i;
        let em = 1000.0 / font.units_per_em();
        let widths: String = used[i].keys().map(|g| format!("{g} [{:.1}] ", font.advance(*g) * em)).collect();
        f.object(n, format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>", n + 1, n + 4).as_bytes());
        f.object(
            n + 1,
            format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /CIDToGIDMap /Identity /FontDescriptor {} 0 R /W [{widths}] >>", n + 2).as_bytes(),
        );
        f.object(
            n + 2,
            format!("<< /Type /FontDescriptor /FontName /{name} /Flags 4 /FontBBox [-200 -250 1200 950] /ItalicAngle 0 /Ascent 950 /Descent -250 /CapHeight 700 /StemV {} /FontFile2 {} 0 R >>", [80, 140][i], n + 3).as_bytes(),
        );
        f.stream(n + 3, &format!(" /Length1 {}", ttf.len()), ttf);
        let mut map = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
        // (At most a hundred to a block.)
        for block in used[i].iter().collect::<Vec<_>>().chunks(100) {
            let _ = writeln!(map, "{} beginbfchar", block.len());
            for (g, c) in block {
                let _ = writeln!(map, "<{g:04X}> <{}>", utf16(&c.to_string()));
            }
            map += "endbfchar\n";
        }
        map += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
        f.stream(n + 4, "", map.as_bytes());
    }
    for (i, p) in pictures.iter().enumerate() {
        f.stream(picture_at + i, &format!(" /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8", p.w, p.h), &p.rgb);
    }
    let shown: String = (0..pictures.len()).map(|i| format!("/P{i} {} 0 R ", picture_at + i)).collect();
    let shown = if shown.is_empty() { shown } else { format!(" /XObject << {shown}>>") };
    for (i, (w, h, page)) in pages.iter().enumerate() {
        let n = page_at + 2 * i;
        f.object(
            n,
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources << /Font << /F0 {font_at} 0 R /F1 {} 0 R >>{shown} >> /Contents {} 0 R >>", w * PT, h * PT, font_at + 5, n + 1).as_bytes(),
        );
        f.stream(n + 1, "", page.as_bytes());
    }
    let xref = f.out.len();
    let mut end = format!("xref\n0 {}\n0000000000 65535 f \n", count + 1);
    for at in &f.at {
        let _ = write!(end, "{at:010} 00000 n \n");
    }
    let _ = write!(end, "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n", count + 1);
    f.out.extend_from_slice(end.as_bytes());
    f.out
}

/// A line of text as its glyphs are shown, and how far back from its anchor it starts.
fn shown(s: &str, size: f64, anchor: Anchor, font: &Font, used: &mut BTreeMap<u16, char>) -> (String, f64) {
    let em = font.units_per_em();
    let (glyphs, width) = layout(font, s);
    let back = width / em * size * match anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => 0.5,
        Anchor::End => 1.0,
    };
    let (mut show, mut pen) = (String::from("["), 0.0);
    for ((g, to), c) in glyphs.iter().zip(s.chars()) {
        // Kerning: what the next glyph is moved by from where the last one ended.
        if (to - pen).abs() > 1e-9 {
            let _ = write!(show, "{:.1}", (pen - to) * 1000.0 / em);
        }
        let _ = write!(show, "<{g:04X}>");
        pen = to + font.advance(*g);
        used.entry(*g).or_insert(c);
    }
    show += "] TJ";
    (show, back)
}

/// A report page's drawing operators.
fn marks(page: &[Mark], tall: f64, fonts: &[Font; 2], used: &mut Used) -> String {
    let mut o = format!("{PT:.6} 0 0 {:.6} 0 {:.3} cm\n1 J 1 j\n", -PT, tall * PT);
    let ink = |c: &[u8; 3]| c.map(|v| format!("{:.3}", v as f64 / 255.0)).join(" ");
    for m in page {
        match m {
            Mark::Fill { x, y, w, h, round, color } => {
                let r = round.min(w / 2.0).min(h / 2.0);
                // (A quarter of a circle as a curve: its handles are this far along.)
                let k = r * 0.4477;
                let (x1, y1) = (x + w, y + h);
                let _ = writeln!(
                    o,
                    "{} rg {:.3} {y:.3} m {:.3} {y:.3} l {:.3} {y:.3} {x1:.3} {:.3} {x1:.3} {:.3} c {x1:.3} {:.3} l {x1:.3} {:.3} {:.3} {y1:.3} {:.3} {y1:.3} c {:.3} {y1:.3} l {:.3} {y1:.3} {x:.3} {:.3} {x:.3} {:.3} c {x:.3} {:.3} l {x:.3} {:.3} {:.3} {y:.3} {:.3} {y:.3} c f",
                    ink(color), x + r, x1 - r, x1 - k, y + k, y + r, y1 - r, y1 - k, x1 - k, x1 - r, x + r, x + k, y1 - k, y1 - r, y + r, y + k, x + k, x + r
                );
            }
            Mark::Line { from, to, width, color } => {
                let _ = writeln!(o, "{} RG {width:.3} w {:.3} {:.3} m {:.3} {:.3} l S", ink(color), from.0, from.1, to.0, to.1);
            }
            // (A picture's own up is the other way.)
            Mark::Picture { n, x, y, w, h } => {
                let _ = writeln!(o, "q {w:.3} 0 0 {:.3} {x:.3} {:.3} cm /P{n} Do Q", -h, y + h);
            }
            Mark::Text { x, y, s, size, anchor, bold, color } => {
                let k = *bold as usize;
                let (show, back) = shown(s, *size, *anchor, &fonts[k], &mut used[k]);
                let _ = writeln!(o, "BT {} rg /F{k} {size:.2} Tf 1 0 0 -1 {:.3} {y:.3} Tm {show} ET", ink(color), x - back);
            }
        }
    }
    o
}

/// A sheet's drawing operators, in its own millimetres, y down.
fn content(d: &Doc, fonts: &[Font; 2], used: &mut Used) -> String {
    let mut o = format!("{PT:.6} 0 0 {:.6} 0 {:.3} cm\n1 j\n", -PT, d.h * PT);
    for it in &d.items {
        let Item::Line { pts, pen } = it else { continue };
        let (w, dash) = pen_style(*pen);
        let _ = write!(o, "{w} w {} J [{dash}] 0 d", if dash.is_empty() { 1 } else { 0 });
        for (i, (x, y)) in pts.iter().enumerate() {
            let _ = write!(o, " {x:.3} {y:.3} {}", if i == 0 { "m" } else { "l" });
        }
        o += " S\n";
    }
    for it in &d.items {
        let [a, b, c] = match it {
            Item::Arrow { tip, dir } => arrow_pts(*tip, *dir),
            Item::Fill { pts } => *pts,
            _ => continue,
        };
        let _ = writeln!(o, "{:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} l f", a.0, a.1, b.0, b.1, c.0, c.1);
    }
    // A white halo behind text keeps it readable where it crosses a line.
    o += "1 G 0.7 w 1 J [] 0 d\n";
    for it in &d.items {
        let Item::Text { x, y, s, size, anchor, vertical, bold, .. } = it else { continue };
        let k = *bold as usize;
        let (show, back) = shown(s, *size, *anchor, &fonts[k], &mut used[k]);
        // Vertical text reads upwards.
        let at = if *vertical { format!("0 -1 -1 0 {x:.3} {:.3}", y + back) } else { format!("1 0 0 -1 {:.3} {y:.3}", x - back) };
        let _ = writeln!(o, "BT /F{k} {size:.2} Tf 1 Tr {at} Tm {show} 0 Tr {at} Tm {show} ET");
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, Sheet, drawing, drawn};

    #[test]
    fn a_page_for_each_part_and_every_object_where_it_says() {
        let m = ploceus_eval::evaluate("design d \"Two — parts\"\npart a material PLA {\n  b = box(40, 20, h: 10)\n  h = cut hole(d: 4) on b.top through\n}\npart c material PLA {\n  b = box(5, 5, h: 5) at {x: 60}\n}\n");
        assert_eq!(m.errors(), 0);
        let parts = drawn(&m);
        let docs: Vec<Doc> = parts.iter().enumerate().flat_map(|(i, p)| drawing(&m, p, &Options { sheet: Sheet::A4, date: "2026-01-01".into(), page: (i + 1, parts.len()), copies: None })).collect();
        let pdf = to_pdf(&docs, "Two — parts");
        let find = |what: &str, from: usize| pdf[from..].windows(what.len()).position(|w| w == what.as_bytes()).map(|i| i + from);
        assert!(find("/Count 2 /Kids", 0).is_some() && find("/MediaBox [0 0 841.890 595.276]", 0).is_some());
        // The table at the end points at the start of each object.
        let xref = find("\nxref\n", 0).unwrap() + 1;
        let table = String::from_utf8(pdf[xref..].to_vec()).unwrap();
        assert!(table.contains(&format!("startxref\n{xref}\n")));
        for (n, line) in table.lines().skip(3).take_while(|l| l.ends_with("n ")).enumerate() {
            let at: usize = line[..10].parse().unwrap();
            assert!(pdf[at..].starts_with(format!("{} 0 obj\n", n + 1).as_bytes()), "object {}", n + 1);
        }
        // What is written can be read back: every character has its glyph's code.
        let fonts = [FIGTREE_REGULAR, FIGTREE_BOLD].map(|f| Font::parse(f).unwrap());
        let mut used = Default::default();
        let page = content(&docs[0], &fonts, &mut used);
        assert!(page.contains(" TJ") && used[0].values().any(|c| *c == 'Ø'));
    }
}
