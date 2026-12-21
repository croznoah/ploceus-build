# h-mug

## Problems

A reviewer passed the design.

## Answer

I don't see a serious fault in the finished mug. A few minor ones are listed below.

**1. Problems and what led to them**
- **Capacity:** I wrote "roughly 400 ml to the brim" without calculating it. The cavity is π·37²·89 ≈ 383 ml. The figure was about right, but I estimated it from memory when the digest already had the numbers. I didn't consider computing it.
- **Printing remark:** I called the handle's inner curve a "bridge". It's really an overhang that steepens toward the bottom of the loop, and I never rendered or checked it for printing. I assumed it would print and said nothing firmer.
- **Requirements list:** I skipped the step of writing a full list of what the mug must satisfy. I wrote only a two-line comment. I assumed a mug was simple enough to hold in my head. Things like handle width, grip comfort and rim thickness weren't checked item by item.
- **Handle shape:** I built a thick round ring, 12 mm wide and 12 mm radially. I chose it because `tube` lying along y was the quickest option, and I didn't weigh it against a slimmer or D-shaped handle. The loop was never really checked against a hand.

**2. Did I see them?**
No, none of them showed up in the render or the digest. The section view confirmed the wall, floor and handle joint, but it can't show print orientation or how it feels in the hand. A volume-in-ml line in the digest would have caught the capacity guess.

**3. Confusing or missing**
- The first two skill calls returned only "Launching skill" with no content. The text arrived in a later message, so for a moment it looked like they had failed.
- The digest line `handle tube d60/36 at … along +y 490,778 mm³` shows the part's cumulative volume after each feature, not the feature's own volume. Handle volume appears to be 490k, which is wrong at a glance. The docs do say "the part's volume after it", but the line reads as the feature's own.
- Nothing reports the volume of a hollow's contents or the open gap in a handle. I measured the 26 mm finger gap by hand from the circle geometry.

**4. Single most useful change**
Add a measurement tool or digest line, such as `ploceus measure` or a cavity-capacity line (in ml) for open pockets. A distance query between surfaces, for example "gap from mug.side to handle inner edge", would also help. Both would have replaced my guesses with numbers.
