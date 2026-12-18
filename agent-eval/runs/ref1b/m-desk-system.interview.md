# m-desk-system

## Problems

A reviewer passed the design.

## Answer

1. **Overlap and overhang in the first layout.**
   - I picked module widths (96 mm card holder, 76 mm phone stand) and socket positions separately. I never checked them against the 40 mm socket pitch or the tray edge.
   - I only thought about the 85 mm card width. The phone stand at x = 80 then ran past the tray edge at x = 100 and into the card holder.
   - I didn't consider placing the modules by socket first and sizing them after. The build's W0520 warning and the top view caught it.

2. **Things I did not verify, and my summary was looser than it should have been.**
   - I wrote "wide enough for 85 × 54 mm cards" without modelling a card as a `reference` part. The instructions say a fit counts as checked only with one, and I skipped it. The same goes for the phone and the pens.
   - I never confirmed the phone slot's lean direction. I trusted the doc sentence "something standing in a tilted slot leans the opposite way". The section I rendered was `x=40`, and I only glanced at it.
   - I offset the slot to `y: 25 + 6` by guesswork. The digest shows the slot at y 20..37, centred about 28.6 against a body centre of 25, and I never checked that this was what I wanted.
   - The phone slot has no front lip and I never checked that a phone would stay in it.
   - The digest's `hollows with nothing modelled in them` note was a clear prompt, and I ignored it.
   - A reference phone and card in the views would have made all of this visible.

3. **Confusing or missing in the docs and tools.**
   - The tilt doc gives the cut's direction and the object's lean as opposites, and an `at` offset is in part coordinates. That makes it easy to get wrong without noticing.
   - The `checked:` note says "whether it does its job (render it and check your list)". That puts the whole burden on me.
   - The shared plug doesn't need a key, but nothing prompted me to think about rotation. The tool gave no sign that I'd skipped something.
   - The comment I wrote in the file ("print upside down-free") is garbled. That was my mistake, not the docs'.

4. **One change:** make the digest report the real fit for slots and cups. For example, a built-in `reference` library of common objects (phone, card, pen) that can be dropped into a hollow, with the digest then printing the clearance, such as "card 85 × 54 in slot 88 × 5: 1.5 mm per side". That would turn my assumptions into checked numbers.
