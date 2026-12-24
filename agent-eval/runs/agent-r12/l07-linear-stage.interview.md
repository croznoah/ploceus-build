# l07-linear-stage

## Problems

A reviewer passed the design.

## Answer

The finished design has no open problem that I know of. These are the ones I hit on the way.

**1. Messages and docs**
- **Lead nut:** `ploceus hardware Tr8x8 lead screw nut` says "model it: `body = std.lead_nut("Tr8x8")`". That fails with E0582, because the entry already has a `body`. `--weave` prints `flange = …`, which works; both should print that.
- **Ratio:** `ratio lead / 360` gave "expected a value, found `/`". It should say "put a calculation here in brackets: `ratio (lead / 360)`".
- **Loop variable:** in `for i, x in …`, `along +x` gave "got a number". It should say "`x` is your loop variable here; rename it".
- **Tolerance on the rod bores:** E0646 said `rods` "has no one size across: only something round does". They are round holes, but the set screw holes break into them, which seems to be the cause. The message should say so. Its fix (`distance`, `flatness`) pointed the wrong way.

**2. Would a view or digest line have shown it?**
No render would have shown these; they were language errors. For the bores, a digest line such as "`rods`: bore broken by `grubs`" would have.

**3. Other confusing things**
- The payload insert note says "the screws through `base.feet` thread into them". That is wrong: those screws go into the uprights.
- The lead nut screw note calls `nut_taps` "a plain d2.6 hole, narrower than an M3", though I wrote `hole(M3 tap printed)`. The length went unchecked.
- `--detail assembly_order` still cut the order short with "more: --detail all". I didn't follow that up, so I only read the first steps.
- Long docs came back with their start "…truncated…", so I missed parts of them.
- The hardware lookup doesn't list a part's features or which way it faces. I built a test file to find them.

**4. What I couldn't do**
- Put H7 on a bore that a set screw enters. I had to split each bore into two features.
- I found no check for clamp grip or for bearings binding, though I didn't search the docs for either. I worked out rod bending by hand and didn't try a check on the rods.

**5. The one change that would help most**
Have `ploceus hardware <part>` print a tested line to paste, plus the part's feature names, origin and direction. That would have avoided one error and the test file.
