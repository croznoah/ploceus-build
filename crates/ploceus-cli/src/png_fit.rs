//! `ploceus png-fit <max_w> <max_h> < in.png > out.png`: shrink a picture to what the agent is
//! shown, for the agent's shell tool (ui/agent/workbench.py, which used to do it in pure Python:
//! about 0.3 s for one 1400 x 1026 look, now a few milliseconds).
//!
//! The same result as workbench.py's `resize_png`: 8-bit RGB or RGBA, not interlaced, alpha
//! dropped, an area-average downscale to fit the box with each side snapped to 28 px patches.
//! Exit 0 with the new PNG on stdout; exit 2 (nothing written) when the picture already fits or
//! is a kind this does not read, so the caller keeps the original.

use std::io::{Read, Write};
use std::process::ExitCode;

pub fn run(args: &[String]) -> ExitCode {
    let dims: Vec<usize> = args.iter().filter_map(|a| a.parse().ok()).collect();
    let &[max_w, max_h] = dims.as_slice() else {
        eprintln!("usage: ploceus png-fit <max_w> <max_h> < in.png > out.png");
        return ExitCode::from(1);
    };
    let mut png = Vec::new();
    if std::io::stdin().read_to_end(&mut png).is_err() {
        return ExitCode::from(1);
    }
    match fit(&png, max_w, max_h) {
        Some(out) if std::io::stdout().write_all(&out).is_ok() => ExitCode::SUCCESS,
        Some(_) => ExitCode::from(1),
        None => ExitCode::from(2),
    }
}

/// The shrunk PNG, or None when `png` already fits or cannot be read.
pub fn fit(png: &[u8], max_w: usize, max_h: usize) -> Option<Vec<u8>> {
    let (w, h, rgb) = decode_rgb(png)?;
    let scale = (max_w as f64 / w as f64).min(max_h as f64 / h as f64).min(1.0);
    if scale >= 0.99 {
        return None;
    }
    // Python's round() rounds halves to even; so does round_ties_even.
    let snap = |n: usize| ((n as f64 * scale / 28.0).round_ties_even() as usize * 28).min(n).max(28);
    let (nw, nh) = (snap(w), snap(h));
    let (sx, sy) = (w as f64 / nw as f64, h as f64 / nh as f64);
    let span = |i: usize, s: f64, n: usize| {
        let a = (i as f64 * s) as usize;
        (a, ((((i + 1) as f64) * s + 0.9999) as usize).min(n).max(a + 1))
    };
    let xs: Vec<(usize, usize)> = (0..nw).map(|x| span(x, sx, w)).collect();
    let mut out = vec![0u8; nw * nh * 3];
    let mut sums = vec![0u32; nw * 3];
    for y in 0..nh {
        let (y0, y1) = span(y, sy, h);
        sums.iter_mut().for_each(|s| *s = 0);
        for row in rgb[y0 * w * 3..y1 * w * 3].chunks_exact(w * 3) {
            for (x, &(x0, x1)) in xs.iter().enumerate() {
                let px = &row[x0 * 3..x1 * 3];
                for c in 0..3 {
                    sums[x * 3 + c] += px.iter().skip(c).step_by(3).map(|&v| v as u32).sum::<u32>();
                }
            }
        }
        for (x, &(x0, x1)) in xs.iter().enumerate() {
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            for c in 0..3 {
                out[(y * nw + x) * 3 + c] = (sums[x * 3 + c] / n) as u8;
            }
        }
    }
    Some(crate::view::png(&out, nw, nh))
}

/// Decode an 8-bit RGB or RGBA, non-interlaced PNG to packed RGB.
pub fn decode_rgb(data: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let (mut pos, mut idat) = (8, Vec::new());
    let (mut w, mut h, mut bpp) = (0usize, 0usize, 0usize);
    while pos + 8 <= data.len() {
        let len = u32::from_be_bytes(data[pos..pos + 4].try_into().ok()?) as usize;
        let kind = &data[pos + 4..pos + 8];
        let body = data.get(pos + 8..pos + 8 + len)?;
        pos += 12 + len;
        match kind {
            b"IHDR" => {
                w = u32::from_be_bytes(body[0..4].try_into().ok()?) as usize;
                h = u32::from_be_bytes(body[4..8].try_into().ok()?) as usize;
                let (depth, ctype, interlace) = (body[8], body[9], body[12]);
                bpp = match (depth, ctype, interlace) {
                    (8, 2, 0) => 3,
                    (8, 6, 0) => 4,
                    _ => return None,
                };
            }
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
    }
    if w == 0 || h == 0 || w > 20_000 || h > 20_000 {
        return None;
    }
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&idat, h * (w * bpp + 1)).ok()?;
    let stride = w * bpp;
    if raw.len() != h * (stride + 1) {
        return None;
    }
    let mut prev = vec![0u8; stride];
    let mut row = vec![0u8; stride];
    let mut rgb = Vec::with_capacity(w * h * 3);
    for line in raw.chunks_exact(stride + 1) {
        row.copy_from_slice(&line[1..]);
        match line[0] {
            0 => {}
            1 => (bpp..stride).for_each(|i| row[i] = row[i].wrapping_add(row[i - bpp])),
            2 => (0..stride).for_each(|i| row[i] = row[i].wrapping_add(prev[i])),
            3 => (0..stride).for_each(|i| {
                let a = if i >= bpp { row[i - bpp] as u16 } else { 0 };
                row[i] = row[i].wrapping_add(((a + prev[i] as u16) >> 1) as u8);
            }),
            4 => (0..stride).for_each(|i| {
                let (a, c) = if i >= bpp { (row[i - bpp], prev[i - bpp]) } else { (0, 0) };
                row[i] = row[i].wrapping_add(paeth(a, prev[i], c));
            }),
            _ => return None,
        }
        if bpp == 3 {
            rgb.extend_from_slice(&row);
        } else {
            row.chunks_exact(4).for_each(|p| rgb.extend_from_slice(&p[..3]));
        }
        std::mem::swap(&mut prev, &mut row);
    }
    Some((w, h, rgb))
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let (pa, pb, pc) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - c as i16).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_and_keeps_colour() {
        let (w, h) = (1400, 1026);
        let rgb: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, 128, 7]).collect();
        let out = fit(&crate::view::png(&rgb, w, h), 672, 476).unwrap();
        let (nw, nh, px) = decode_rgb(&out).unwrap();
        assert_eq!((nw, nh), (644, 476));
        assert!(px.chunks_exact(3).all(|p| p[1] == 128 && p[2] == 7));
    }

    #[test]
    fn leaves_small_pictures() {
        assert!(fit(&crate::view::png(&[9; 30 * 20 * 3], 30, 20), 672, 476).is_none());
    }
}
