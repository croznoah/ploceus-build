# k07-sheet-enclosure

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Bent sheet has no how-to.** My search of the skills for sheet, bend relief and flat patterns found only passing mentions. The useful text was in `ploceus docs materials`, which your topic list doesn't name. It explains flat patterns but not how to model a folded box. A worked tray with corner reliefs and an overlapping lid would fix that.
- **`--dxf` wrote nothing on my first build, with no message.** That build also had `--look` and a failed check. Later builds with a failed check but no `--look` did write the files, so I suspect the combination but didn't test it. It should say "DXF not written, because …".
- **The `air_rise` failure was hard to use.** It listed about 100 openings one by one but not what to change. I got there by trial over several builds. Better: "low vents X mm², high vents Y mm², about Z mm² more needed".
- **The lid strength check never ran.** The message was honest ("did not finish within its budget") and suggested `fine: true`. I didn't try that: I removed the load and both checks, and told the user strength was unverified. A quick plate estimate for a lid held by screws would help.
- **The loose supply was never flagged.** The digest only said `supply` touches `base`. It should say "nothing holds `supply`".

**2. Would a view or digest line have shown it?**
- The lid clearance fault (0.058 mm) was my own sizing error, and the `gap` check caught it with a location.
- The z=59 section showed no fixings on the supply, but no digest line pointed it out.
- A missing "wrote dxf/…" line was the only sign of the DXF problem.

**3. Other confusing or missing things**
- "Only .weave files outside ideas/ are saved" clashes with a request for flat patterns. The user has to export them.
- The base's flat drawing gave no slot size or pitch, and bend letter "D" was printed over the slots.
- "`nut1` comes off `base` in two moves" is noise for a press-in nut.

**4. What I couldn't write**
- A base sheet with flanges, automatic reliefs and closed corners. I used two `stroke` channels plus four boxes per part.
- Press-in or rivet nuts from the catalogue: "the catalogue has nothing for `clinch nut M3`". I modelled them by hand from remembered PEM sizes, so those need checking against the datasheet.

**5. The one change that would help most**
A sheet-metal feature, such as `flange on base.edge(+y) h: 60 r: 1.2`, with automatic corner reliefs and a worked box-and-lid example.
