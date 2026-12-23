# c07-lantern

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **E0515 on `grip_scr`:** I cut a recess upward from the underside, then put screw holes on `grip_rm.floor`. In a cut made that way, `floor` is the open side at z=0 and `opening` is the ceiling. The message said "a later feature covered or cut it away, or the cut ran out of the part there" and suggested `room.floor`, the lamp room's floor on the far side of the base. It should say: "this cut starts at the part's surface, so its floor is open; the ceiling is `grip_rm.opening`".
   - **W0581 in the same build:** "use a 3 mm screw" was only a knock-on of the failed holes. It should be held back or marked as such.
   - **E0003 on `^`:** the message was clear. The function list I had grepped doesn't mention that there is no power sign.
   - **Unprintable nut pocket (W0752) and roof corners (W0751):** these were my geometry mistakes, and both warnings were useful. For the pocket, "add a rib across it" doesn't suit a nut seat; a cone or a hex nut trap does.
   - **Unclosed string (E0001):** this was my own script's text replacement, not Ploceus.

2. **Would a view have shown them?**
   - **Floor/opening:** the `N0604` line naming `grip_rm.opening` as a bridge gives it away. A feature line giving each face's height and direction would be clearer.
   - **Nut pocket:** the x=0 section shows its flat ceiling, and `N0604` gives the 25.9 mm span.
   - **Roof corners:** W0751 was the best source. An x=0 section misses the corners.

3. **Confusing or missing**
   - "0 warnings (2 accepted)": I wrote no `accept` line. I assume it means the two soft-cable overlaps, but the digest doesn't say.
   - The lid's W0752 called the hollow roof "the slot `body` runs along", which is misleading for a lift-off lid.
   - The catalogue has nothing for E14, lampholder or bulb, so I assumed those sizes.
   - My first call printed too much and lost its beginning, including the catalogue results, so I had to repeat it.
   - The studio renders left out the bulb and cable, with no note saying so.

4. **What I couldn't do**
   - I found no way to fill a wall panel with a repeating cell, clipped at the edges. `cut lattice` is for cores inside a part. I wrote the cell formula by hand and repeated the cut for each direction and row type. Components might have shortened this, but I didn't read that topic.
   - I also wanted a render with the bulb lit, to judge the glow and shadows.

5. **Most helpful change:** a panel pattern feature, such as `cut pattern(ogee, cell: 15, bar: 2.4) on body.side(...)`, with edge clipping and a printable-overhang check. The best small fix is the E0515 message.
