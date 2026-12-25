//! The picture beside the agents, on the last stop.

use std::f32::consts::TAU;

use egui::{Color32, Pos2, Rect, Ui, Vec2, vec2};

use crate::brands;
use crate::icons;
use crate::theme::Theme;
use crate::widgets;

/// The agents' marks, by name, and whether each is in colours of its own.
const AGENTS: [(&str, &str, bool); 3] = [("claude", brands::CLAUDE_COLOR, true), ("openai", brands::OPENAI, false), ("google", brands::GOOGLE_COLOR, true)];

/// All of it, and the middle of the board's top.
const SIZE: Vec2 = vec2(400.0, 384.0);
const MID: Pos2 = Pos2::new(200.0, 252.0);
/// A tile and the socket it fits: how wide, how round, and how high or deep.
const TILE: (f32, f32, usize) = (62.0, 15.0, 11);
const SOCKET: (f32, f32, usize) = (67.0, 17.0, 9);
/// What one of those is drawn in, and where its middle is there.
const CELL: Vec2 = vec2(132.0, 96.0);
const CELL_MID: Pos2 = Pos2::new(66.0, 42.0);
/// How far over its socket a tile is, how far it goes up and down from there, and in how long.
const OVER: f32 = 108.0;
const SWAY: f32 = 4.5;
const PERIOD: f64 = 4.2;

/// The ground, seen from a corner as Home's drawing is.
fn on(at: Pos2) -> String {
    format!("matrix(.866 .5 -.866 .5 {} {})", at.x, at.y)
}

/// A flat shape on it, as wide as `a` and as deep as `b`.
fn flat(at: Pos2, (a, b): (f32, f32), round: f32, ink: &str) -> String {
    format!(r#"<rect transform="{}" x="{}" y="{}" width="{a}" height="{b}" rx="{round}" {ink}/>"#, on(at), -a / 2.0, -b / 2.0)
}

/// A slab: its side, then its top.
fn slab(at: Pos2, size: (f32, f32), round: f32, high: usize, side: &str, top: &str, edge: &str) -> String {
    let ink = |fill: &str, line: &str| format!(r#"fill="{fill}" stroke="{line}" stroke-width="1.4""#);
    (1..=high).rev().map(|n| flat(at + vec2(0.0, n as f32), size, round, &ink(side, side))).collect::<String>() + &flat(at, size, round, &ink(top, edge))
}

fn svg(size: Vec2, body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" fill="none">{body}</svg>"#, w = size.x, h = size.y)
}

/// A socket's opening, to draw what is down in it through.
fn opening() -> String {
    let (wide, round, _) = SOCKET;
    format!(r#"<clipPath id="in">{}</clipPath>"#, flat(CELL_MID, (wide, wide), round, ""))
}

/// A socket sunk into the board: the two walls at its back, and its floor.
fn socket() -> String {
    let (wide, round, deep) = SOCKET;
    let floor = flat(CELL_MID + vec2(0.0, deep as f32), (wide, wide), round, r##"fill="#f0b90f""##);
    let rim = flat(CELL_MID, (wide, wide), round, r##"stroke="#b98600" stroke-width="1.4""##);
    let (w, h) = (CELL.x, CELL.y);
    let walls = r##"<linearGradient id="w" x1="0" x2="1" y1="0" y2="0"><stop offset=".42" stop-color="#b67f00"/><stop offset=".58" stop-color="#cf9500"/></linearGradient>"##;
    svg(CELL, &format!(r#"{walls}{}<g clip-path="url(#in)"><rect width="{w}" height="{h}" fill="url(#w)"/>{floor}</g>{rim}"#, opening()))
}

/// What a tile takes of the light on a socket's floor.
fn shade() -> String {
    let (wide, round, _) = TILE;
    let blur = r#"<filter id="b" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="4"/></filter>"#;
    let shape = flat(CELL_MID + vec2(0.0, SOCKET.2 as f32), (wide - 10.0, wide - 10.0), round, r##"fill="#6b4300""##);
    svg(CELL, &format!(r#"{blur}{}<g clip-path="url(#in)"><g filter="url(#b)">{shape}</g></g>"#, opening()))
}

/// A tile of each over a board with a socket for it. The tiles float up and down a little, one
/// after the other.
pub fn show(ui: &mut Ui, r: Rect, t: &Theme) {
    let c = |l: &'static str, d: &'static str| if t.dark { d } else { l };
    let k = (r.width() / 440.0).min(r.height() / 400.0).clamp(1.0, 1.4);
    let at = |p: Pos2, size: Vec2| Rect::from_min_size(r.center() + (p - Pos2::ZERO - SIZE / 2.0) * k, size * k);
    let p = ui.painter();
    let cell = |key: &str, doc: &str, mid: Pos2, tint: Color32| icons::paint_svg(p, key, doc, at(mid - CELL_MID.to_vec2(), CELL), tint);

    let logo = include_str!("../../assets/logo.svg").split_once('>').map_or("", |(_, r)| r).rsplit_once("</svg>").map_or("", |(b, _)| b);
    let board = slab(MID, (272.0, 188.0), 26.0, 16, "#dfa400", "#feca21", "#b98600")
        + &format!(r##"<g transform="{} translate(-29 -29) scale(.1133)">{logo}<rect width="512" height="512" rx="115" stroke="#b98600" stroke-width="13"/></g>"##, on(MID + vec2(-46.0, 28.0)));
    icons::paint_svg(p, "tour-board", &svg(SIZE, &board), at(Pos2::ZERO, SIZE), Color32::WHITE);

    // Along the board, from the back.
    let places = [-82.0, 0.0, 82.0].map(|a: f32| MID + vec2(a * 0.866 + 30.0, a * 0.5 - 17.0));
    let turn = (widgets::now(ui) / PERIOD).fract() as f32;
    let up = |i: usize| ((turn - i as f32 * 0.16) * TAU).sin();
    for (i, at) in places.into_iter().enumerate() {
        cell("tour-socket", &socket(), at, Color32::WHITE);
        cell("tour-shade", &shade(), at, Color32::WHITE.gamma_multiply(0.34 - 0.1 * up(i)));
    }
    for (i, (at, (name, mark, own))) in places.into_iter().zip(AGENTS).enumerate() {
        let (wide, round, high) = TILE;
        let tint = if own { "none" } else { c("#161718", "#ffffff") };
        let tile = slab(CELL_MID, (wide, wide), round, high, c("#c9ced8", "#1b1c1f"), c("#ffffff", "#3a3b3f"), c("#b9bfca", "#55575d"))
            + &format!(r#"<g transform="{} translate(-18 -18) scale(1.5)" fill="{tint}">{mark}</g>"#, on(CELL_MID));
        cell(&format!("tour-tile-{name}-{}", t.dark), &svg(CELL, &tile), at - vec2(0.0, OVER + SWAY * up(i)), Color32::WHITE);
    }
    ui.request_repaint();
}
