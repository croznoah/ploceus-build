# m-desk-system

## Problems

A reviewer found these problems:
- judge: Card holder slot is 80 mm long, shorter than a 90 mm business card, so cards can't sit sideways as in a normal card holder (the design's notes say 90x55 cards); Minor: the 90 mm card holder sticks out about 12.5 mm past the tray edge in the end sockets, and the round plugs let modules turn in their sockets

## Answer

1. **Card slot too short.** I sized the slot at 80 mm inside a 90 mm block so the end walls would stay 5 mm thick, and I never compared it with the 90 mm card width I wrote in my own header comment. I didn't weigh the alternative of making the block wider than 90 mm, or of cutting the slot through the ends. My list said "90x55 cards", but I didn't check it against the slot. I only checked that the slot stayed inside the block.

   **Overhang past the tray edge.** I said the end sockets were affected. They aren't affected in the layout I built, because I put the card holder at x = 22.5, which is inside the tray. But the plug is a general module, and I never checked that a 90 mm module stays on the tray when it sits in an end socket. I assumed overhang was acceptable and said so in my reply. I didn't consider limiting module width to what the tray edge allows, or putting wide modules in inner sockets only.

   **Round plug turns.** I picked a round plug because it matches a drilled hole and is simple. I didn't consider a key, a flat or a square or D-shaped plug. For a pen cup this doesn't matter, but for a phone stand or card holder it does, because the slot would turn out of alignment.

2. I didn't see the slot length. The digest showed `slot box 80x5x30 …`, and the iso view showed the slot inside the block, but I didn't compare either with the card size. A `reference` card part would have shown it, either through a W0520 overlap warning or through the gaps note. I skipped that, even though the instructions say to model held objects. I did notice the phone slot breaking out through the front, because the digest said "also opens through". I saw nothing about the overhang or the turning. The renders and digest don't report either. A check that each module's footprint stays within the tray would have shown the overhang.

3. The docs weren't confusing. The gaps were mine:
   - The workflow says "model that object too as a `reference` part", and I ignored it for the cards and the phone.
   - Nothing in the tool output flags that a part's own comment states a size the geometry doesn't meet.
   - The `checked:` note does say "Not checked: fit to anything not modelled". That was accurate, but I treated it as optional.
   - The tilt behaviour needed a trial build. The docs say the feature "pivots about its point", and my first `at {y: 8}` was a world coordinate that put the pivot at the wall.

4. A warning when a part's footprint extends past the part it plugs into or sits on, with the same rule applied to any part placed on a face. Failing that, a short checklist item in the workflow that turns each stated size into a check: for every size you write in the header, make a reference object or a `require` for it.
