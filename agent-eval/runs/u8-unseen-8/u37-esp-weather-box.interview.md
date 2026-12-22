# u37-esp-weather-box

## Problems

A reviewer passed the design.

## Answer

1. Problems, one by one:
- **Heat-set insert line.** The assembly doc shows `hardware M3 heat-set insert x4 at box.inserts`. That line failed with E0107 "hardware needs a count like `x4`", although the count was there. I guessed the hyphen was the cause but didn't confirm it. `M3 insert` worked, found by trying variants. The message should name the word it could not read and list the accepted kinds.
- **`flat:` on `hole`.** The quick reference lists `hole(M3 clearance|tap|d:, flat:)` without saying what `flat` is. I guessed a flat-bottom switch and wrote `flat: true`. The error said only "expected a length, got true/false". It should say what the length measures.
- **`port` depth.** The shapes doc has `port(w, h, depth: 7)`. My `port(7.5, 2.4, depth: 5)` gave E0322 "too many values for `port`", and the fix line then listed `depth` as allowed. I dropped `depth` and never learned the cause.
- **`corners()` on a face.** Points are relative to the face centre, while `at {x, y}` is in world coordinates. My lid is centred at x = 7, so its screw holes landed 7 mm off the inserts. The quick reference says only "Missing coords in `at` default to face centre". It should say that point sets are centred on the face.
- **`mirror y` with a list of points.** W0515 said copies 5 to 8 "sit exactly on earlier copies". Its fix talked about points being "used on every face the feature is placed on", but my feature was on no face. It should mention `mirror`. I wrote the second side by hand and did not find out why it happened.
- **Inserts and screws.** After I declared inserts at the holes, W0521 still said the screws cross a gap and "nothing holds them there". I added reference inserts, and then W0582 complained about thread "in plastic" and suggested "a heat-set insert". I accepted that one. The checks should connect the insert line with the screw line.
- **My own slips.** I wrote `tube(d:, bore:)` without checking the doc; the error was clear. I also modelled the gland as one piece, and W0577 caught that correctly.

2. The digest showed the lid hole error best: `screws` x -49.7..63.7 in the W0731 text. W0731 itself blamed the groove, though. A line saying "lid.screws and body.inserts are not on the same axis, 7 mm apart" would have been direct. The top view of the lid might have shown it, but I had not rendered that yet. Renders would not have helped with the syntax errors.

3. Other confusing points:
- E0107 at one line stopped everything: "0 parts", "nothing to render". A bad hardware line should not block the geometry.
- "problems: E0107 x4" appeared with only one error shown, although it said "all of them, with fixes".
- W0554 asks for an open channel for the USB cable, which conflicts with a sealed box. It could mention sealed glands.
- "keeps 0.6 ml of water standing" did not say where. I worked out that it was probably the blind screw holes.

4. What I wanted to write but couldn't, or found no way to:
- A gasket groove as one feature. I cut a pocket and added an island back. I searched the docs only for "groove" and "gasket", so I may have missed a way.
- A check that no straight line passes through the louvers. I relied on a section view and point probes.
- An insert as a known item, with its hole size and thread.

5. Make heat-set inserts work from end to end: the documented line parses, the hole size comes from the insert, and the screw checks count its thread. That one topic cost me the most rebuilds. Running every doc example through the parser would also have caught the first failure.
