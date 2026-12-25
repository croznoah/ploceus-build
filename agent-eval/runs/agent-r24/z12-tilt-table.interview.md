# z12-tilt-table

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the message should have said**
- **`assembly_safety(table, tight: 8000 N)`** was skipped: "has no screw to pull on: none has its head on one of … and its thread or a nut in another". The same digest said "6x M8x20 … thread 9 mm into `table`" and "M16x80 … thread 40 mm into `arm`". These contradict each other. It should list each screw and why it was rejected. I never found the reason. Without `tight:` it ran out of its 14 s budget. I didn't try the `fine: true` it suggested, so the whole assembly was never solved.
- **Threads made as parts.** A 12 mm stud in `hole(M12 tap)` gave W0520 (overlap), and W0570 for the lever turning on it. The fixes offered were to move it, make room or use `soft`; neither mentions threads. I drew the threads at core size, which makes the exported stud wrong unless someone reads my note. It should say "this looks like a thread in its tapped hole; write it like this".
- **`hardware M12 washer x1 at friction_plate.lock`** was drawn floating about 100 mm in front of the hole, with only a normal N0201 note. It should say where the washer sits and warn if it touches nothing.
- **E0641**, "nothing of `bracket.prongs.top` lies within that stretch", printed the range of one copy only, and the wrong one for my load. I guessed that `prongs[2]` was needed, and that worked. It should say that the feature has two copies and give both ranges.
- **The 45° stop.** One build said "stopped at … 45° (`bracket` meets `stud`)". After I moved parts in y, it said "past 45° it runs on 8 to 20° until `bracket` meets `arm`". A test with a longer range showed the stud still stops it at 45°, so the second note was wrong.

2. **What would have shown them**
- The right view showed the floating washer, and the bottom view showed the pivot bolt head close to the drill hole. No digest line reported either.
- The deflection check found the bending arms.
- No view would explain the skipped assembly check. A picture of which screws the solver found would.

3. **Other confusing or missing things**
- W0760 counted 184 engraved scale corners together with real ones. The first real one, "the deepest 20 mm", appeared only because it became the deepest. I then accepted W0760 for the whole bracket, which could hide later real corners. `accept W0760 bracket.tick0` was refused because the warning is "reported at bracket".
- `ploceus hardware clamping lever` found nothing, so I modelled the lever.
- The tap table I saw in the shapes doc had eight sizes, and I took it to end at M10. M12 and M16 worked, but I first wrote a plain 14 mm hole for M16.

4. **What I could not do**
- Say that two faces are clamped by a lever with a given force, and check that they don't slip. I did that by hand in `require` lines, so the grip result is only my formula.
- Check strength with the table tilted. I used the worst-angle moment for the grip and the arm, but the table and bracket were solved only at 0°.
- Pass the table's load on to the bracket and arm in separate part checks. I had to work out stand-in loads by hand.

5. **The one change:** make `assembly_safety` work reliably on a bolted assembly of this size, and have it list which screws it used or rejected, with the reason. That would have replaced most of my hand-made loads and tested the joints themselves.
