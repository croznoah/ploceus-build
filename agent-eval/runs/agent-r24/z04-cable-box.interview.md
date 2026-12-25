# z04-cable-box

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **`E0103` "`groove` does not start an item":** this was my mistake. My edit left an extra `}` that closed the part early. The message pointed at three correct lines and said "features go inside a part { … } block". It should say: "part `base` was closed by the `}` on line N; is that brace extra?"
   - **`E0201` "`groove` is made again by each pass of the `for`":** I had put a `for` with named features inside a part. The message and fix were good, and `groove[k]` worked. The gap is in the quick reference, which says repeats work "in a part" but only shows numbered parts (`blade[i]`), never a numbered feature.
   - **`W0516` on the tongue "joins the rest of `base2` only along an edge":** this was a real fault, as I had overlapped it by only 0.01 mm. The message was clear and correct.

2. **What would have shown them**
   - The `z=60` section zoomed on the joint shows the dovetail's fit, but `W0516` had already caught the weak root.
   - No render would help with the two errors, since they are about syntax.
   - No digest line says that the box halves can still slide apart upwards, or that the right lid is caught under the left one. I worked both out from the geometry. I only ran the left lid's motion, so the lid order I gave you was not tested.

3. **Confusing or missing**
   - `--detail base2` also printed the notes in full, including a very long airflow list with every vent. I expected only that part's features.
   - The airflow list gives identical 4 x 24 mm vents areas from 58 to 116 mm², presumably because of its 2.3 mm grid. That makes the per-vent figures look more exact than they are.
   - `assembly_safety(base1, lid1)` passed at 18.2, but its text says "`lid2` is nearer its limit, at 7.82: check it too". `lid2` was already named in my second check, which reported 19.5 with the same advice.
   - My search for "dovetail" in the parts and assembly docs found no example of joining a print that is too big for the bed.

4. **What I could not write directly**
   - I found no ready-made way to split a part for the bed with a joint, so I drew the tongue, groove and slanted underside by hand. I did not search every topic, so one may exist.
   - I tested the box halves going together in a scratch file, because I expected the strip and lids to get in the way in the main one. I did not look closely at `assembles` or `assembly_order()`, which may cover this.

5. **The one change that would help most:** a documented "too big for the bed" recipe or `split … joint: dovetail` feature. It should include the play, a stop, a printable underside and an insertion check, and state which directions the joint does not hold.
