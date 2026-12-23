# a05-trowel

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Handle built upside down.** I guessed that a loft `along +y` keeps outline y pointing up, but it points down. The freeform doc's loft section doesn't say. I also hadn't opened the placement doc, so it may be covered there. The loft section should say: "`along +y`: outline y points to -z".
- **Strength results followed my clamp, not the trowel.** `fixed scoop.handle.top` held a 141 mm² sliver, giving 1.64 at the clamp. A line like "peak is at the held face, which is small; the clamp may be causing this" would have helped. Clamping `scoop.butt` instead gave "not a clean beam", so the check was skipped.
- **Fine FEA never ran.** The skipped check said "ask for it with `fine: true`", but I had already tried that and it needed about 76,107 tetrahedra. It shouldn't suggest a route it can predict will fail.
- **Implausible buckling result.** The final push case said "buckling factor 0.00307 … buckles at 0.46 N against 150 N", yet the safety check passed with no warning. I think it applied the thin tip's stiffness to the full 215 mm. I dismissed it and should have told you in my reply; I haven't verified that explanation.
- **Rounding the handle end took many tries.** E0904 suggested other orders or sizes, but none I tried cleared that corner. "Not possible at this corner; shape the loft end instead" would have saved several builds.

**2. What would have shown them**
- The first four-view render showed the upside-down handle, as did `z -27.05..0` in the digest.
- A zoomed render showed the notch where the fillet stopped. The digest only hinted at it with "46 mm, part of the `handle.top` outline: 58 mm long", and the build reported 0 warnings.
- The studio view showed the end edge still sharp. N0111 had also listed that edge earlier.
- A stress-coloured render would have exposed the clamp problem.

**3. Other confusing things**
- "part of the ? outline" has a missing name.
- "too many values for `edges`", with the fix "`edges` takes along", didn't say to put faces in a list.
- `trough.side(3)` and similar numbers were hard to match to faces without a labelled picture.
- The bevel cut kept triggering "untested: nothing is modelled in `scoop.bevel`", though it isn't a pocket.
- Deleted scratch `.weave` files came back on later calls.
- `fine: true` printed dozens of repeated progress lines.

**4. What I couldn't do**
- Round the handle's end all the way round, stopping cleanly at the bed.
- Blend the handle into the blade: `blend trough to handle 3` failed at a corner at the far end of the handle.
- Define a handle section once and reuse it with different sizes, as far as I know. I generated the outlines in Python, so the handle's numbers are fixed and aren't adjustable parameters.

**5. The one change that would help most**
Make fillets and blends work on lofted shapes where they meet a flat base, or stop cleanly there. That caused the most rework here.
