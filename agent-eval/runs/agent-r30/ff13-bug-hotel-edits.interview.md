# ff13-bug-hotel-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should have said**
- **Load direction.** `load 15 N on house.bay_l.side(-z), …` pushed the floor *up*: the digest said "toward +z". On a cut, `side(-z)` is evidently the floor seen from the cavity. No warning came. It should say: "this load on a floor pushes up, against gravity; add `toward -z`".
- **Two roof faces.** E0642 was clear, and its fix worked first time.
- **Screws backwards.** I cut the holes from behind, so the screws pointed out of the fence. W0730 said "too short: it does not reach the part behind" and suggested 4.8x45. That was the wrong diagnosis. It should say: "the screw points away from `fence`; its head goes where the cut starts; cut from the other face". The N0200 note, "`fence` sits over 1 of 1… drive them before it goes on", was a hint, but an obscure one.
- **Post through the roof.** My mistake, and there was no message. A note such as "`post_top` breaks through the outside of `roof`" would help.
- **Tubes blocked by posts.** W0577 was right and named the posts. I accepted it with "shift sideways", and only fixed it when you asked for removable tubes. It treats 27 loose tubes as one body, which made it easy to dismiss. It could test each solid separately and say which ones are blocked.
- **`material cardboard`.** The W0622 fix offers cardboard with aluminium's numbers ("density: 2.7 g/cm3, E: 69 GPa"). It should suggest leaving the material off a `reference` part.

**2. What would have shown them**
- **Screws:** the `--section x=0` side view, clearly.
- **Post through the roof:** the iso view, clearly.
- **Load:** only the "loads" lines in the digest.
- **Blocked tubes:** W0577, or a front view of the house alone.

**3. Other confusing or missing things**
- "fine FEA: the quick one could not mesh it" and "would need more elements than it may take" don't say whether to trust the result.
- N0604 suggested printing on `-x`, without saying whether that would need supports.
- Every render reprinted the full warnings, which buried the useful output.
- My `grep` of the placement topic for list comprehensions found nothing. I guessed `for r in 0..5, c in 0..(if …)`, and it worked.
- `sed -i` failed because the shell uses the BSD version. The tool description could say so.

**4. What I couldn't write or do**
- I didn't find a way to declare a bundle of loose, individually removable items, or a woven mesh. I built the mesh from boxes, but I didn't search the docs for either.
- I know of no cut-list output for bought stock, so I worked that out by hand.
- I also know of no check for "comes out toward -y once the guard is off". I relied on W0577 disappearing.

**5. The one change that would help most**
Make the screw check recognise direction: report "points the wrong way", name the head side, and give the corrected hole line. The current message suggests a longer screw, which would not have fixed it.
