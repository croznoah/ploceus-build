# q14-slot-stool

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **`routed_box(x:, y:, z:)`**: the instructions say "`box(x:, y:, z:)` sets world-axis dimensions on any face", and I assumed `routed_box` did the same. E0560 suggested "did you mean `w`", then said that doesn't build. It should say "`routed_box` takes w, d, h; turn it with `along`" and show the corrected line.
- **`use "design.weave"` with load lines**: my instructions say loads "stay behind", but it gave eight E0206 errors such as "unknown name `leg_a`" from the `fixed` and `load` lines. Either `use` should skip those lines, or the message should say to move the sizes to their own file.
- **`assembly_safety` failures**: the fix text was "spread the load over more screws or a larger washer", on a joint with no screws. The 74.9 MPa peak sat on a contact edge, and nothing said whether it was real or a mesh effect.
- **`assembly_safety` skipped**: it advised `fine: true` on one check at a time. I did that and it still ran out of time in most runs. The one pass was on an earlier size. I took the check out of the final file, so its "8 checks pass" doesn't show that gap.
- **`tip_angle(seat)`**: it passed at 86.9 deg. That seems to treat the seat as standing alone, which says nothing about the stool. It should warn when the part rests on other parts.

**2. Would a view or digest line have shown it?**
- **Seat levering off the crossed legs**: a bottom view with the support outline and load point drawn on it would have. The digest's "stays on ... under the loads of cases" line left out my edge case without saying whether it failed or wasn't tested. I worked the problem out by hand from the contact forces.
- **Weak stretcher ends**: no view showed it. I found it by hand, then wrote a load case for it.
- **Nesting mistake**: my own arithmetic. The top view of the layout confirmed the fix.

**3. Other confusing or missing things**
- `moves` holds every other part fixed, so it can't show the whole stool tipping. The docs do say so, but the pass line ("it stays put") reads as more reassuring than it is.
- The build stopped at the processor limit while running "heat, water and movement", though I had asked for no heat or water check.
- The sheet docs' only plywood example is a shelf. There is nothing on half-laps, stools or tab shoulder reliefs.

**4. What I couldn't do**
- Export one nested DXF. The refusal was "each is a part of its own", so the user has to place four files by hand.
- Relieve a tab's inside corners with one word. I placed cylinders by hand, using a 0.68 factor to avoid sliver warnings.
- Check the tipping of the whole assembly under an off-centre person. I saw `tip_angle(..., case:)` in the docs but didn't try it, so it may cover part of this.

**5. The single change that would help most**
Make `assembly_safety` finish reliably on a small slotted assembly within the tool's limit, even with a coarse answer marked as coarse. It was the most important check here, and the final design has no result from it.
