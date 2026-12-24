# l05-tap-handle

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Strength check never ran on the real part.** `safety_factor(handle) >= 3` was skipped in every build that had it.
     - The first skip blamed load ("the machine was busy") and suggested `fine: true`, though the top line already said "fine FEA … gave no result". The next said "meshing failed" at `body.side(10)` and advised "a larger radius there… or a chamfer", which didn't tell me which detail to simplify.
     - It should say at once: "this shape does not mesh; check it without these features: …".
     - I solved a hand-made plain core in `/tmp` and removed the check from the design. The factors there are now only a comment, which goes stale if a parameter changes.
   - **Radius next to a spline (E0341).** This was my mistake: the quick reference says those corners "take no radius". The error was clear and its fix was tested, but it reprinted the whole polygon to change one point.
   - **Gallery held water.** My first version had no drains. The tool caught this well.

2. **What showed them**
   - The `skip` line and "1 check NOT RUN" showed the strength gap. No render would.
   - "keeps 2.5 ml of water standing" and note N0702 showed the puddle. The section view shows the trough too, if you think of water.

3. **Other confusing things**
   - N0101 says "hollows open to the top" about `stud_room`, which opens downward.
   - `ploceus hardware 3/8-16` gives the heat-set range as "M2x4 … 5/16-18x12.7", which looks as if 3/8-16 isn't stocked. The search with "insert" found it.
   - The print note says layers are "about half as strong", while the safety factor uses yield "in the peak's direction". It isn't clear whether the factor already includes the layer weakness.
   - The two-view studio render drew the tall part very small.

4. **What I couldn't do**
   - Run the strength check while ignoring named decorative features.
   - I also wanted red bands on a single part. I knew only of colour per part and didn't search the docs for more, so the stripes became filament-change heights in my reply.

5. **Best single change**
   - Let a strength check leave out named features, for example `check safety_factor(handle, ignore: [door, panes, rails]) >= 3`, and have the skip message suggest it. The proof would then stay in the design and update with it.
