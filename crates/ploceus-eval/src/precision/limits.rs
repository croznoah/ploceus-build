//! What a tolerance's letters and numbers stand for: ISO 286 fits, ISO 2768-1 general tolerances.
//! `docs/tolerance-sources.md` has the pages, and how the tables were held against each other.

/// Sizes up to and with, mm.
const UPTO: [f64; 13] = [3., 6., 10., 18., 30., 50., 80., 120., 180., 250., 315., 400., 500.];
/// ISO 286-1: how wide each grade is, µm, IT5 to IT13.
const GRADES: [[u16; 13]; 9] = [
    [4, 5, 6, 8, 9, 11, 13, 15, 18, 20, 23, 25, 27],
    [6, 8, 9, 11, 13, 16, 19, 22, 25, 29, 32, 36, 40],
    [10, 12, 15, 18, 21, 25, 30, 35, 40, 46, 52, 57, 63],
    [14, 18, 22, 27, 33, 39, 46, 54, 63, 72, 81, 89, 97],
    [25, 30, 36, 43, 52, 62, 74, 87, 100, 115, 130, 140, 155],
    [40, 48, 58, 70, 84, 100, 120, 140, 160, 185, 210, 230, 250],
    [60, 75, 90, 110, 130, 160, 190, 220, 250, 290, 320, 360, 400],
    [100, 120, 150, 180, 210, 250, 300, 350, 400, 460, 520, 570, 630],
    [140, 180, 220, 270, 330, 390, 460, 540, 630, 720, 810, 890, 970],
];

/// How far a shaft of each letter is from its size, µm: under it (d to g), its nearest limit; over
/// it (k to p), its least. (k: grades 5 to 7.)
const OFF: [(&str, bool, [u16; 13]); 8] = [
    ("d", false, [20, 30, 40, 50, 65, 80, 100, 120, 145, 170, 190, 210, 230]),
    ("e", false, [14, 20, 25, 32, 40, 50, 60, 72, 85, 100, 110, 125, 135]),
    ("f", false, [6, 10, 13, 16, 20, 25, 30, 36, 43, 50, 56, 62, 68]),
    ("g", false, [2, 4, 5, 6, 7, 9, 10, 12, 14, 15, 17, 18, 20]),
    ("k", true, [0, 1, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4, 5]),
    ("m", true, [2, 4, 6, 7, 8, 9, 11, 13, 15, 17, 20, 21, 23]),
    ("n", true, [4, 8, 10, 12, 15, 17, 20, 23, 27, 31, 34, 37, 40]),
    ("p", true, [6, 12, 15, 18, 22, 26, 32, 37, 43, 50, 56, 62, 68]),
];
/// r and s change in finer steps of size.
const FINE: [f64; 22] = [3., 6., 10., 18., 30., 50., 65., 80., 100., 120., 140., 160., 180., 200., 225., 250., 280., 315., 355., 400., 450., 500.];
const R: [u16; 22] = [10, 15, 19, 23, 28, 34, 41, 43, 51, 54, 63, 65, 68, 77, 80, 84, 94, 98, 108, 114, 126, 132];
const S: [u16; 22] = [14, 19, 23, 28, 35, 43, 53, 59, 71, 79, 92, 100, 108, 122, 130, 140, 158, 170, 190, 208, 232, 252];

/// How wide grade IT`g` is at `d` mm; none outside the table.
pub fn grade(g: usize, d: f64) -> Option<f64> {
    let k = UPTO.iter().position(|u| d <= u + 1e-9)?;
    Some(*GRADES.get(g.checked_sub(5)?)?.get(k)? as f64 / 1000.0)
}

/// Whether a word is written as a fit is: `H7`, `js6`.
pub fn is_fit(w: &str) -> bool {
    let n = w.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let l = w.len() - n.len();
    (1..=2).contains(&l) && !n.is_empty() && n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit())
}

/// Whether a fit's letter is a hole's.
pub fn of_hole(w: &str) -> bool {
    w.starts_with(|c: char| c.is_ascii_uppercase())
}

/// The least and the most a size of `d` mm may be off, mm, for a fit: `H7` on 8 mm is 0 to 0.015.
pub fn fit(w: &str, d: f64) -> Result<(f64, f64), String> {
    const KNOWN: &str = "Ploceus knows holes D E F G H JS K M N P R S and shafts d e f g h js k m n p r s, grades 5 to 13";
    let letter = w.trim_end_matches(|c: char| c.is_ascii_digit());
    let g: usize = w[letter.len()..].parse().map_err(|_| format!("`{w}` is not a fit"))?;
    let hole = of_hole(w);
    let l = letter.to_ascii_lowercase();
    if letter != l && letter != l.to_ascii_uppercase() {
        return Err(format!("`{w}` mixes a hole's letter (capital) with a shaft's (small)"));
    }
    let it = grade(g, d).ok_or_else(|| if d > 500.0 { "the fit table ends at 500 mm".to_string() } else { format!("there is no grade {g} in the table: {KNOWN}") })?;
    let k = UPTO.iter().position(|u| d <= u + 1e-9).expect("it has a grade");
    if l == "h" {
        return Ok(if hole { (0.0, it) } else { (-it, 0.0) });
    }
    if l == "js" {
        return Ok((-it / 2.0, it / 2.0));
    }
    let (over, off) = match OFF.iter().find(|o| o.0 == l) {
        Some(o) => (o.1, o.2[k]),
        None if l == "r" || l == "s" => {
            let k = FINE.iter().position(|u| d <= u + 1e-9).expect("as far as the other");
            (true, if l == "r" { R[k] } else { S[k] })
        }
        None => return Err(format!("`{letter}` is not a letter in the table: {KNOWN}")),
    };
    let off = off as f64 / 1000.0;
    if !over {
        return Ok(if hole { (off, off + it) } else { (-off - it, -off) });
    }
    if !hole {
        if l == "k" && g > 7 {
            return Err(format!("k goes with grades 5 to 7, not {g}: `k6` is the usual one"));
        }
        return Ok((off, off + it));
    }
    // A hole that grips is its shaft turned over, moved by the step between its grade and the one
    // finer, so that a hole and a shaft of one letter fit alike.
    let tight = matches!(l.as_str(), "k" | "m" | "n");
    if tight && g > 8 || g < 6 {
        return Err(format!("`{w}` is not in the table: {letter} goes with grades 6 to {}", if tight { 8 } else { 13 }));
    }
    let step = if d > 3.0 && (tight || g <= 7) { it - grade(g - 1, d).expect("6 and up") } else { 0.0 };
    // (The standard's one exception.)
    let top = if l == "m" && g == 6 && d > 250.0 && d <= 315.0 { -0.009 } else { step - off };
    Ok((top - it, top))
}

/// ISO 2768-1: what a size with no tolerance of its own may be off, for its class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum General {
    Fine,
    Medium,
    Coarse,
    VeryCoarse,
}

impl General {
    pub const ALL: [General; 4] = [General::Fine, General::Medium, General::Coarse, General::VeryCoarse];
    pub fn word(self) -> &'static str {
        ["fine", "medium", "coarse", "very_coarse"][self as usize]
    }
    pub fn letter(self) -> &'static str {
        ["f", "m", "c", "v"][self as usize]
    }
    /// Plus or minus, mm, at a length.
    pub fn at(self, len: f64) -> f64 {
        const BY: [f64; 6] = [3., 6., 30., 120., 400., 1000.];
        // (Fine stops at 2000 mm, and very coarse starts at 3: the nearest it has.)
        const OFF: [[f64; 7]; 4] = [[0.05, 0.05, 0.1, 0.15, 0.2, 0.3, 0.5], [0.1, 0.1, 0.2, 0.3, 0.5, 0.8, 1.2], [0.2, 0.3, 0.5, 0.8, 1.2, 2.0, 3.0], [0.5, 0.5, 1.0, 1.5, 2.5, 4.0, 6.0]];
        OFF[self as usize][BY.iter().position(|u| len.abs() <= *u).unwrap_or(6)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Limits as printed (roymech, from ISO 286-2), µm, for 3 to 6 mm up to 315 to 400 mm.
    #[test]
    fn fits_are_the_printed_ones() {
        let sizes = [5., 8., 15., 25., 40., 60., 100., 150., 220., 300., 350.];
        let table: [(&str, [(i32, i32); 11]); 14] = [
            ("F8", [(10, 28), (13, 35), (16, 43), (20, 53), (25, 64), (30, 76), (36, 90), (43, 106), (50, 122), (56, 137), (62, 151)]),
            ("G7", [(4, 16), (5, 20), (6, 24), (7, 28), (9, 34), (10, 40), (12, 47), (14, 54), (15, 61), (17, 69), (18, 75)]),
            ("H7", [(0, 12), (0, 15), (0, 18), (0, 21), (0, 25), (0, 30), (0, 35), (0, 40), (0, 46), (0, 52), (0, 57)]),
            ("K7", [(-9, 3), (-10, 5), (-12, 6), (-15, 6), (-18, 7), (-21, 9), (-25, 10), (-28, 12), (-33, 13), (-36, 16), (-40, 17)]),
            ("M7", [(-12, 0), (-15, 0), (-18, 0), (-21, 0), (-25, 0), (-30, 0), (-35, 0), (-40, 0), (-46, 0), (-52, 0), (-57, 0)]),
            ("N7", [(-16, -4), (-19, -4), (-23, -5), (-28, -7), (-33, -8), (-39, -9), (-45, -10), (-52, -12), (-60, -14), (-66, -14), (-73, -16)]),
            ("P7", [(-20, -8), (-24, -9), (-29, -11), (-35, -14), (-42, -17), (-51, -21), (-59, -24), (-68, -28), (-79, -33), (-88, -36), (-98, -41)]),
            ("f7", [(-22, -10), (-28, -13), (-34, -16), (-41, -20), (-50, -25), (-60, -30), (-71, -36), (-83, -43), (-96, -50), (-108, -56), (-119, -62)]),
            ("g6", [(-12, -4), (-14, -5), (-17, -6), (-20, -7), (-25, -9), (-29, -10), (-34, -12), (-39, -14), (-44, -15), (-49, -17), (-54, -18)]),
            ("h6", [(-8, 0), (-9, 0), (-11, 0), (-13, 0), (-16, 0), (-19, 0), (-22, 0), (-25, 0), (-29, 0), (-32, 0), (-36, 0)]),
            ("k6", [(1, 9), (1, 10), (1, 12), (2, 15), (2, 18), (2, 21), (3, 25), (3, 28), (4, 33), (4, 36), (4, 40)]),
            ("m6", [(4, 12), (6, 15), (7, 18), (8, 21), (9, 25), (11, 30), (13, 35), (15, 40), (17, 46), (20, 52), (21, 57)]),
            ("n6", [(8, 16), (10, 19), (12, 23), (15, 28), (17, 33), (20, 39), (23, 45), (27, 52), (31, 60), (34, 66), (37, 73)]),
            ("p6", [(12, 20), (15, 24), (18, 29), (22, 35), (26, 42), (32, 51), (37, 59), (43, 68), (50, 79), (56, 88), (62, 98)]),
        ];
        for (w, want) in table {
            for (d, (lo, hi)) in sizes.iter().zip(want) {
                let (a, b) = fit(w, *d).unwrap();
                assert_eq!(((a * 1000.0).round() as i32, (b * 1000.0).round() as i32), (lo, hi), "{w} at {d} mm");
            }
        }
    }

    #[test]
    fn what_is_not_a_fit_says_so() {
        assert!(is_fit("H7") && is_fit("js6") && is_fit("H11") && !is_fit("flatness") && !is_fit("limits") && !is_fit("H"));
        for w in ["H4", "Hh7", "Q7", "k9", "N9"] {
            assert!(fit(w, 20.0).is_err(), "{w}");
        }
        assert!(fit("H7", 600.0).unwrap_err().contains("500"));
        assert_eq!(fit("js7", 20.0), Ok((-0.0105, 0.0105)));
        assert_eq!((General::Medium.at(30.0), General::Medium.at(30.1), General::Coarse.at(5000.0)), (0.2, 0.3, 3.0));
    }
}
