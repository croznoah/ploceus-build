# aa06-hedgehog-pencils

## Problems

A reviewer passed the design.

## Answer

**1. Problems and their messages**

- **Loft cut by a flat plane.**
  - I cut the lofted snout level with `foot = cut box(...)`. The first bad build had no geometry error. It only said `tip_angle ... is -64.3 deg (its centre of mass is outside its footprint: it falls over as it stands)`, which was false. After a small nudge I got the real cause, `E0598 ... faces pass through each other ... (by 0.05 mm)`.
  - E0598 should have fired the first time. Its fix, "make `foot` smaller", did not help. It could say: "this loft is fitted, and a plane grazing it is unreliable; use a cone or ellipsoid, or move the plane". I got out of it by swapping the loft for a cone.
- **Chamfering hole rims on an ellipsoid.** This failed with E0520 ("try a smaller size") and E0904 ("not built yet"). I didn't try a smaller size. The edges doc should say up front that rims on ellipsoids may fail, and show a funnel cut instead.
- **My funnel left a thin shelf.** The message named `flare12.bottom`. I first read that as the small end, but I believe it was the wide end, buried under the slope. "The wide end of `flare12` stops inside the body; make it longer" would have saved a round.
- **`W0598` slivers** (edges around 1e-5 mm). They moved from hole to hole as I changed sizes. The message didn't say whether a seam in the body or in the hole caused them, so I nudged blindly.
- **`W0751` came back piecemeal.** Each fix exposed the next face. "And 1 more" hid one, even with `--detail W0751`.

**2. Would a view have shown it?**

- **Funnel shelf:** probably a zoomed section through an outer hole. I only cut at y=0, which misses those holes.
- **Snout:** the digest hinted at it with `face.side ... z -0.1` while the part's box said `z 0`. A line saying "face goes below the bed" would have made it plain.
- **Overhangs:** a bottom view with unsupported faces coloured would have helped. I never rendered the bottom.
- **Slivers:** no ordinary view would show them.

**3. Other confusing or missing things**

- `error[E0303] ... the numbers in names are 0 or more`: the quick reference doesn't mention this where it shows loops.
- `hole[i].side` works inside the loop, but `[for i in 1..16: hole[i].side]` gave "unknown name `hole`", with the suggestion "did you mean `hole1`".
- The sculpt doc's animal recipe says "cut the flat foot last", without warning that the underside will overhang.
- The warning list was shorter while there were errors: W0751 disappeared, then returned once they were fixed. The "partial" line covers this only in general terms.
- The digest repeated all 16 pencils in nearly the same words.

**4. What I couldn't write**

- "Round or flare the mouths of all these holes" on a curved back.
- "Cut to this depth from where the axis meets the surface". I had to solve the ellipsoid equation by hand in `let` lines.
- "Place spikes on this surface, along its normal, clear of the holes". I worked those positions out myself too.
- A self-supporting socket for a tilted round peg, such as a teardrop hole. I used a square peg turned on its corner. I didn't search the docs for a teardrop option, so one may exist.

**5. The single most useful change**

Add a hole for curved surfaces that takes a point, a direction, a depth measured from the surface and a mouth flare, for example `hole(d:, depth:, flare:)`. It would have replaced my hand-worked maths and avoided the chamfer failures and the funnel shelf. For reliability alone, I would put the missing E0598 on the first snout cut first.
