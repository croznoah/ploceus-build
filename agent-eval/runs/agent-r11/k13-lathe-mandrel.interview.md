# k13-lathe-mandrel

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the tools should have said**
- **Bore depth on the drawing:** the body sheet said "Ø6.8 x 64 DEEP / CBORE Ø14.5 x 24.99 DEEP". The first depth is from the nose, the second from the inner end of the taper. Both should be from the nose ("Ø14.5 x 42 DEEP"), or the callout should name its start face. My workaround was an extra 42 ±0.2 dimension; the odd callout is still there.
- **Lost dimension:** chamfering the thread mouth made "CONE Ø20.5 TO Ø14.5" vanish from the sheet, with no warning. The skill promises "every step, edge, hole, radius, chamfer and slope has its size and place". `drawing` should list any size it leaves out.
- **W0731 was a false alarm:** it said the screw "bears on a split wall there", but the screw passes through that Ø14.5 bore with clearance and seats on the plug. Its fix, moving the hole's "y low side from -2 to 8.2", would ruin the slot end. It should check where the head seats.
- **Unsteady safety factor:** it read 3.01, 6.77, 3.28 and 6.77 across small changes, and passed each time. The mesh caveat sits in a long note. The check line should say "not settled, 3 to 7".
- **My errors:** I guessed the 5 MPa load and got 1.2 mm of expansion. I also wrote `relief.bottom` where a cut has `.floor`; E0514 gave the right fix.

**2. What would have shown them**
- The drawing PNG showed both drawing faults, but only by careful reading. The build digest showed neither.
- The deflection line exposed my bad load.
- The section render didn't help with the plug: where it touches the body, it was drawn in red and blue stripes.

**3. Also confusing**
- The skill says "each size given once", but Ø16, Ø25 and "2x Ø4 THRU" appear in two views, with the fits on only one.
- The slot width appears only as positions 11.5 and 13.5, never as "2 wide".
- `makeable` described a mostly turned part as "held 6 ways up", with no mention of a lathe.
- Only `.weave` files are saved, so a user who asks for a drawing gets a command to run. The drawings skill doesn't mention this.

**4. What I couldn't do, or found no way to do**
- Load the fingers by a radial expansion in mm; I scaled a pressure instead.
- Check grip torque from screw torque, taper and friction. My 10 N·m advice was a hand estimate, and I should have said so.
- Put my own notes on the sheet, such as "finish Ø25 after slotting", or choose a section view. I found neither in the drawings skill.

**5. The single most helpful change**
Make `ploceus drawing` check its own sheet: every size present, every depth from a stated face, and anything missing or ambiguous reported as a warning. For turned parts, it should default to a half-section with the bores and tapers dimensioned on it.
