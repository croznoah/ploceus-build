# dd05-guitar-pedal-riser

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Wrong faces loaded (the main one).** I took `side(3)` of the `stroke` for the deck's top, but it was the underside. My 500 N stomp pushed up, and `rests riser.body.bottom` held the sheet's cut end, not the feet. The build gave 0 warnings, and the safety factor of 1.52 came from that wrong setup. It should say: "this load pushes up on the underside of the deck" and "this `rests` face looks sideways (-x), not down".
- **Stroke face numbers.** I searched the outlines topic only for lines with "stroke" and found no numbering there, though I didn't read the whole topic. I found the faces by running ten small builds. The docs should say: "with n points, sides 1 to n-1 run along one side, then the end, then back along the other".
- **`rounded_box(x:, z:)` failed (E0321).** This was my mistake, as the instructions say only `box` takes those. The message could add that, and how to place a window in an upright wall.
- **Screw access.** The front screws first sat almost under the end of the cable slot, and nothing flagged it. I noticed it from the coordinates. I had no `hardware` line because the board is unknown, which may be why no driver check ran.

**2. What would have shown it**
- **Faces:** the digest did, in the `loads` block: "toward +z tilted 12° toward -y" and "facing -x". Load arrows on the normal render would have been quicker to spot.
- **Screws:** the top view showed the holes at the slot ends, but not whether a driver fits.

**3. Confusing or missing**
- The deflection fix, "make `riser` about 1.26× deeper", doesn't suit a fixed sheet thickness. A flange or a shorter span would. I raised my own guessed limit from 1 to 2 mm instead.
- "stopped refining at 19041 tets… peak stress may still change" sits beside a plain `pass` at 2.13 against a limit of 2. The pass line should carry that doubt.
- The sheet topic recommends a rivet nut, but the catalogue "has nothing for `rivet nut M4`".
- W0548 flagged my stand-in screwdriver for floating 3 mm up.
- `ploceus build` panicked with "Broken pipe" when my own faulty `sed` command quit.

**4. What I couldn't write**
- I found no way to name stroke faces by meaning, such as "deck top".
- I wanted a driver access check for a plain hole without choosing a screw, so I modelled a screwdriver.
- I wanted the pedal's stiff case to share the load. I didn't try the joined-parts check for that.

**5. Best single change**
Warn when a load or `rests` face points an unlikely way, and list each stroke face in the digest with its number and direction.
