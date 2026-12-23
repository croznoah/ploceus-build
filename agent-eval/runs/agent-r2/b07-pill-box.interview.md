# b07-pill-box

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**
- **Lid loop:** `for i in 1..7 { lid[i] hinge … }` gave E0102 "unexpected `[`", with the fix "put each feature or item on its own line". That didn't help. I had written `lid1` to `lid7` out by hand, which may be the cause, but I never confirmed it. If so, it should say "`lid[i]` only works for parts declared as `part lid[i]`".
- **Arm length:** E0577 said "make `l` at least 10.4". I used 11, then W0586 said it "cracks the first time it snaps in". The first message ignored print direction. It should give the length for the arm as printed.
- **Hook hitting the rim:** W0570 correctly reported the collision. The snap-fit docs don't explain that a hook on a hinged lid swings in an arc, so a flush groove can fail.
- **Missed snap:** the final motion note says "moves freely, hits nothing", but at 176° the hook overlaps the ridge. It should say "snaps past", with the depth.
- **Hinge play:** nothing warned that 0.4 mm of play could cancel a 0.5 mm click. The snap note should subtract it.
- **My mistakes:** the upside-down letters and the leaf hitting the rim were mine. `full` and `cells.bottom` were too, and their messages were clear.

**2. What showed them**
- The posed top view showed the letters, and W0570 caught the leaf and rim collisions.
- A zoomed section at 176° showed the missed snap.
- Nothing showed the play problem; I worked it out myself.

**3. Other confusing points**
- W0526, "`pin` stops 2.8 mm short of `body`", was a false alarm on a hinge pin.
- "nothing stops it at 0°" ignores that the open lid lies on the table.
- Notes repeated for seven near-identical lids bury the useful ones.
- PETG "allows 0.75% over and over", but the final arm is at 0.81% for a full 1 mm bend. It passed because I set my check at 1%. A warning there would have been fair.
- `inspire pill box` returned phone-stand-like forms.

**4. What I couldn't do**
- I found no documented way to pick a letter per loop number, so I generated seven nearly identical lid blocks with Python.
- I saw no documented way to run `latched` on a closed pose when the lid is modelled open. I didn't try it.

**5. Most useful single change**
Make the motion check report snaps reliably on hinged lids: bend depth after hinge play, the angle, and whether the catch holds when shut. A worked print-in-place lid with a catch in the docs should go with it.
