# n09-snap-battery

## Problems

A reviewer passed the design.

## Answer

The design had no errors or warnings at any build. These are the places where I lost time or worked around something.

**1. Problems, and what the message should say**
- **The strain check on the lid never ran.** The first skip said "for a run of up to 20 s... put `fine: true` in the check's brackets". I did, and it stopped again after 11.3 s "with 0% of the load on". The structural note had already said the mesh needed about 34,573 tetrahedra against a cap of 15,000. It should say up front that `fine: true` probably won't finish for this part, and give a slice to test.
- **"Ask it of a slice of the part"** gives no example of how. I built a separate tongue in `/tmp` and replaced the check in the design with a hand formula, so the saved file has no simulation of the real lid.
- **My own mistake, which nothing flagged:** the groove depth is a fixed 0.7 mm, but `bump` can go up to 1.1. Above about 0.95 the bump would press on the groove floor. My advice to raise it 0.1 at a time only holds for one step. I also didn't build at the ends of the parameter ranges.

**2. Would a view or line have shown it?**
- The zoomed section at y=0 shows the small gap between bump and groove at the default size, but not the limit. A digest line such as "`bump` above 0.95 touches `box.groove`" would have. I could also have looked with `ploceus sweep`, which I didn't try.

**3. Confusing or missing**
- The motion note says "something must bend that far each time", but for my hand-drawn catch it gave no strain or pull-off force in the lines I saw. The docs say such estimates exist for hand-shaped catches. I didn't open `--detail N0300`, so they may be there.
- The print note suggests `print: -y` because the layers would then run along the load. It doesn't mention what that would cost in supports.

**4. What I couldn't write**
- I didn't find a feature for a snap tongue cut into a lid wall. `snap_hook` makes a separate arm standing out from a face, so I drew the slits, bump and groove by hand.
- I also saw no way to load two mirrored bumps outward in one line. `toward +x` pushes one of them inward, so I loaded only one.

**5. Single most useful change**
- Add a wall-tongue snap feature that also cuts its matching groove, and reports strain, push-on force and pull-off force like `snap_hook` does. It would have removed the failed simulation, the hand formula and the groove mistake.
