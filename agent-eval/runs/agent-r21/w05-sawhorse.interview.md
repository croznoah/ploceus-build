# w05-sawhorse

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Choosing a face by condition:** I wrote `on body.(if s < 0 then top else bottom)` and got "expected a name after `.`, found `(`". The sheet doc has the working form, `body.side(if s < 0 then +x else -x)`, and I had read it. The error could still show that form as its fix.
- **Grain of a leaning board:** `grain: [0, …, …]` gave "expected a direction for the grain, found `[`". It should list what is allowed. I fell back to `grain: z`, so the legs were solved with grain 15° off. I didn't tell the user that, and should have.
- **W0640:** it said "nothing holding the parts still" although four feet had `rests` lines, and `assembly_safety` solved the same cases. Its fix, `fixed top1…`, would have held the top artificially. It should say: "`top1` is not held by itself; `assembly_safety` covers this case". I accepted it five times.
- **C0439:** "not simulated: the build was stopped first" gives no reason. I ran other commands alongside or just before it both times, so I suspected a CPU limit, but never confirmed that. It should name the limit and say whether to rerun.

**2. Would a view or digest line have shown them?**
- No render would have. The `loads` block did show the four `rests`, which contradicted W0640. A line giving each part's grain direction would have exposed the leg approximation.

**3. Other confusing or missing things**
- `makeable` treated a leg as "89 mm sheet, 712 × 230.1 mm flat". It is a 38x89 board with bevelled ends, so that pass says little about cutting it from a 2x4.
- "`leg4` is nearer its limit, at 3.39: check it too" was useful, but it appears inside a long line. My quoted 3.4 comes from there, not from a separate check on `leg4`.
- The stability notes say `leg5` to `leg8` each "falls over as it stands", though they are screwed into a horse.
- The screw check gave the same 1149 N pull-out for the beam's end grain as for side grain. End grain is normally weaker, and no note says whether this was considered.

**4. What I could not do**
- I found no way to get a cut list: stock size, tip-to-tip length, end angles, quantity and board layout. I worked those out by hand and with a small script, so no check covers them.
- I also couldn't set grain along a slanted board. I didn't find a way to declare the second horse as a copy, so I used a loop.

**5. The single most helpful change**
- Add a lumber part type, such as `board(38, 89, length, ends: bevel 15)`. Grain would follow its length, `makeable` would understand saw cuts, and the build would print a cut list with a stock layout.
