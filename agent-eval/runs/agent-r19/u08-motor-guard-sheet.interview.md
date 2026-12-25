# u08-motor-guard-sheet

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what should have been said**
- **Lid walls swapped.** I turned the lid over with `along -z`, so its `body.front` faced +y. My hinge holes landed on the latch side, with 0 warnings. The sheet doc suggests `along -z` for lids but doesn't say front and back swap; its example only uses left and right. It should say so. `body.back.side(+y)` on a wall that faces -y should also warn.
- **Hinges and latches turned wrong.** The catalogue gives extents and z ranges, but not "pin runs along y" or "lever end towards +y". I guessed, and the hinges came out 90° off and the latches upside down. The build was clean, though their holes matched none in the sheet. It should say "hinge holes do not line up with `pan.hinge_h`".
- **"`pan` did not build"**, beside "0 errors". The pan had built. I then removed `fixed` after `made: sheet` and split the check in two at the same time, so I don't know which cured it. The message should give the real reason.
- **Wrong rivets accepted.** 3x8 needs at least 3.5 mm of grip and I had 3 mm. The 4 mm rivet heads (8.4 mm) would have overlapped at 8 mm spacing. I found both from the catalogue figures. N0201 only said "in a d3.2 hole 157.5 mm deep", which measures across to the far wall. It should give grip against the allowed range, and head overlap.

**2. What would have shown them**
- The four-view render showed the wrong hinges, latches and hole sides at once. The digest's "(facing -y)" was a clue, but reads like a detail.
- The section at x=112 showed the lid rivets going in from the inside.
- Nothing flagged the grip or the head overlap.

**3. Other confusing things**
- "stands on `drive`": the pan was treated as standing on the reference shafts.
- "fine FEA: the quick one could not answer" doesn't say whether to worry.
- Rivets are drawn unset, with long mandrels, which looks like a fault.

**4. What I could not do**
- I found no way to make a catalogue hinge or latch move. I placed each twice and cut away opposite halves, which also risks confusing the parts list.
- I saw no ready way to test the lid's load through the hinges and latches, so I fixed the lid at its holes. The strength result covers only the lid sheet. I didn't search the sims doc for one.

**5. The one change**
Make catalogue hinges and latches real two-part joints: name the two parts and the hole sets, and the tool places them, moves them, and checks hole alignment and fastener grip. That would have prevented most of the rework.
