# u14-enclosure-long-edit

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**

- **Snap-on lid and `assembly_order()`:** this cost the most time. It failed with "`spacer_f2` finds no way out past the rest within its share of the budget", and listed nearly every part. In the same build, N0301 said the front "comes off `back` toward -y past a catch 0.55 mm deep". The check seems to treat snap hooks as rigid: it failed even with a 0.3 mm catch and passed with no hooks. It should let `snap_hook` bend, or say "blocked only by snap hooks `back.low_r`…; treated as rigid". I removed the check and told the user.
- **A `slide` line on the snap-on lid:** this gave W0570, although the docs say a catch passed near the closed position is a snap. The arm rubbed the wall for about 21 mm, and the docs' limit is 15 mm. The warning was cut off in my output, so it may have said so.
- **Airflow:** in the first, shallow case N0701 listed only two "uncovered openings", one of them the display window, and none of my vents. It should say "12 cut slots not counted, because…". The window was also counted as open with the OLED's glass 0.4 mm behind it.
- **W0521 on `back.screws`:** it said the screws "cross a 3.8 mm gap". The real gap was the 1.4 mm Pi board; the extra 2.4 mm looks like the countersink depth. It should name the reference part filling the gap.
- **Screws into the OLED:** `at front.oled_s` drew them coming in from the front, with only a "length not checked" note. `cut hole(M2 clearance)` over the board's existing 2.54 mm holes then gave W0510, "does not change the part". The docs should show how to screw a catalogue board down from behind.
- **`M2.5x16 countersunk`:** W0587 listed only socket screw sizes. It should suggest `countersunk cross screw`, which worked.

**2. Would a view have shown it?**

- **OLED screws:** yes, the first front and bottom views showed them sticking out.
- **Snap hooks:** the `z=39` section showed them seated, but no view shows them bending in.
- **Vents:** only the N0701 text showed this. A render colouring the counted openings would have made it obvious.
- **Ghost parts:** the OLED was so faint in the renders that the window looked empty. That made it hard to judge the display's position.

**3. Other confusing or missing things**

- `keeps_shape` said "only 10 °C below… 10 °C asked" and failed. It needs a decimal place.
- `ambient` and `heat` have no guidance on typical board power. I guessed 2 W, then lowered it to 1 W partly because PLA failed. The user later said 1.5 W.
- Long tier explanations repeat in every heat check, so I kept filtering the output with `grep`.
- Pi connectors are 1 mm markers, so I added socket sizes from memory.

**4. What I couldn't write or find**

- An assembly check that understands snaps.
- A catalogue USB-C panel socket, nylon spacer or stick-on heatsink. The socket and heatsink sizes are my assumptions.
- A way to mark a window as closed by the glass behind it. I didn't find one, but I didn't search the docs thoroughly.
- A built-in way to compare heat across several variants. I wrote a script; `ploceus sweep` may do some of this, but I didn't try it.

**5. The one change that would help most**

Make `assembly_order()` treat `snap_hook` arms as flexible, using the bend already worked out in N0307. Screwless lids are a common request, and today the check fails on a lid that the snap notes say goes on.
