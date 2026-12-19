# x-split-edit

## Problems

A reviewer found these problems:
- judge: 12 mm cable hole (z 0.8-12.8) is partly blocked outside by the -x mounting tab (z 0-4, 20 mm wide), leaving only ~8.8 mm clear, so a 12 mm cable/grommet cannot pass; cable hole leaves only 0.8 mm of wall above the back face, in the 2.5 mm base fillet zone, and cuts into the tab's joint with the wall; new round hole overlaps the old 10x5 cable slot, making one odd-shaped opening

## Answer

**1. What I assumed**
- **Literal reading.** I took "centred on the board's height" to mean the board's mid-plane, z 6.8, and built it without checking that a 12 mm hole fits there. The floor is 2 mm, the tab is 4 mm tall, and the board sits only 6 mm up. Before building, I did think the tab and the 0.8 mm bottom edge might be a problem. I chose to build it literally and report the conflicts afterwards, rather than shifting the hole. That was a judgement call to avoid overriding the user, but I could have proposed a better z up front.
- **The old slot.** "Add" made me keep the existing 10x5 slot. I never weighed replacing it, so the two openings merged into one odd shape.
- **The 0.8 mm bottom edge.** I knew about it and mentioned it, but I did not treat it as a failure. The base fillet zone didn't occur to me.

**2. Did I see it?**
- **Seen in the digest:** I saw the W0518 warning, the `z 0.8..12.8` range and the "cuts 2 separate pieces of material" note. I understood them and reported them. I did not act on them.
- **Not seen:** The left view shows the tab crossing the hole, but I read it too quickly. I never measured the clear opening. What would have helped is a clear-opening figure in the warning, for example "12 mm hole, 8.8 mm unobstructed". A check like `check clear_area(cable_round) >= ...` would also have made it visible.

**3. Confusing or missing**
- **Warning wording.** W0518 says the tab "covers part of the opening", with no size. It also offers "move one of them clear", which reads as optional rather than as a design failure.
- **Soft bottom-edge limit.** Nothing warns about a hole 0.8 mm from the bottom face. The prompt does say to keep 2 mm of material between a hole and any edge it is not meant to break, but no tool enforces it. The digest's "walls at least 0.8 mm thick" line is a weak threshold.
- **Silent chamfer failure.** The overlap with the old slot turned into an unrelated E0904 error on the chamfer, `cable_e`. That error didn't tell me the real cause, which was the two cutouts overlapping. I just deleted the chamfer to clear the error.
- **Split files.** Because the box no longer includes the board, I couldn't write "on the board's height" as a reference. I typed `floor_t + post_h + 0.8` instead, which only works while the board is 1.6 mm thick.

**4. Most useful change**
Make a feature that overlaps another cutout, or that is partly blocked by a later `add`, a clear failure. The message should give the numbers (unobstructed size against the nominal size) and suggest moving the feature. A minimum-edge-distance check for holes would be the second most useful.
