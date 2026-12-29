//! Joining a blend's edge tools: in a balanced order, each level on all cores.
//!
//! A blend makes one tool per edge (or chain of edges) and joins them before cutting or
//! adding the lot. Joined one after another, every union reads the whole tool built so far;
//! joined in pairs, then pairs of pairs, the unions of one level are independent and run on
//! all cores, and the levels are about log2 n. The pairs keep the tools' order, so the result
//! does not depend on the threads.

use crate::topo::Body;
use crate::{BoolOp, KernelError, boolean_touching};
use ploceus_geom::Surface;

/// One tool, or tools joined so far, and whether a failed union with it may leave it to be
/// cut from the part on its own (`apart`) instead of failing the blend.
pub(crate) struct Piece {
    pub body: Body,
    pub apart_ok: bool,
}

/// The pieces joined into one body (`None` when there are none). A union that fails sets its
/// later half apart when every tool in it may be (it is then taken from the part on its own),
/// and so does one of tools that only touch where `cut` says they may: two rounds of half a
/// wall's width meet along a line on top of it, which no one solid can, while the part they
/// leave is the full round asked for. Otherwise the first such failure, through `corner`, is
/// the answer.
pub(crate) fn join(pieces: Vec<Piece>, touching: &[(Surface, Surface)], apart: &mut Vec<Body>, mut cut: Option<&mut dyn FnMut(&KernelError) -> bool>, corner: impl Fn(KernelError) -> KernelError) -> Result<Option<Body>, KernelError> {
    let mut level = pieces;
    while level.len() > 1 {
        let mut pairs: Vec<(Piece, Option<Piece>)> = Vec::with_capacity(level.len().div_ceil(2));
        let mut it = level.into_iter();
        while let Some(a) = it.next() {
            pairs.push((a, it.next()));
        }
        let joined = crate::par::map(&pairs, |(a, b)| b.as_ref().map(|b| boolean_touching(&a.body, &b.body, BoolOp::Union, touching)));
        let mut next = Vec::with_capacity(pairs.len());
        for ((a, b), u) in pairs.into_iter().zip(joined) {
            match (b, u) {
                (None, _) => next.push(a),
                (Some(b), Some(Ok(u))) => next.push(Piece { body: u, apart_ok: a.apart_ok && b.apart_ok }),
                (Some(b), Some(Err(e))) if b.apart_ok || (e.fault.kind == crate::FaultKind::ZeroThickness && cut.as_deref_mut().is_some_and(|c| c(&e))) => {
                    apart.push(b.body);
                    next.push(a);
                }
                (Some(_), Some(Err(e))) => return Err(corner(e)),
                (Some(_), None) => unreachable!("a pair has a union"),
            }
        }
        level = next;
    }
    Ok(level.pop().map(|p| p.body))
}
