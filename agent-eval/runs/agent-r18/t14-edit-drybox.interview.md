# t14-edit-drybox

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Groove only 0.75 mm deep in the first delivery.** This was mainly my error: a text replacement for the cord line also hit the groove line, and I filtered the digest so I didn't see it.
  - The tool did have a clue. N0593 said "`seal` is soft and gives way: parts `box` and `seal` overlap: 2331.694 mm³". That is half the cord's volume, inside the box. It should say "the cord is sunk 1.5 mm into the groove floor; groove 0.75 mm deep for a 3 mm cord".
  - The W0594 groove check is documented for O-rings. My cord was hardware in quotes, and I got no squeeze check. The docs should say how to get one for cut cord.
- **Cord ring.** `revolve(circle(...), r: ...)` gave "`revolve` takes angle, start", which didn't help. The later `torus` error gave a proper recipe, and E0321 should give it too. I also placed the ring half a cord too low, so the docs should say which point of a revolve `at` places.
- **Lid strength run gave no result.** The message said "the run is too large for this budget". Removing the top chamfer got it through. It should name the small faces that make the mesh large.
- **Pads not turned.** `at [list] along [...]` made four pads all facing the same way, without a warning. The docs should point to `repeat 4 around z` there.
- **W0731 false alarm.** It treated the 203 mm cavity as the roll's hinge hole, and I had to accept two warnings.

**2. What would have shown them**
- **Groove:** the `groove` line's z range in the digest, and the zoomed y=0 section. I had that section on screen and missed the shallow groove. A printed depth on the section would have helped.
- **Cord height:** the same section showed it, and I caught it there.
- **Pads:** the top view and the box's size in the digest showed it at once.

**3. Other confusing points**
- `<= (cord*squeeze/4) mm` failed with "unexpected `mm` after this item", though `load (…) N` works. The message should say to drop the unit.
- `within r 90..101` gave "unexpected `90`". It should list the ranges allowed.
- The final digest said "`lid` slide … see W0570", but the output I saw had no W0570 entry.
- Searching "PTFE fitting" found nothing, while "bowden" found the push-in fittings.
- `body = std.toggle_latch(...)` failed because the latch has its own `body`. The error was clear, but the catalogue entry could warn about it.

**4. What I couldn't write**
- A load on just the ring of the lid above the cord, or a check of lid lift at the seal only. I loaded the rim's top face instead.
- A toggle latch at a set hook length. I cut off its catch and drew my own.
- An M10 push fitting from the catalogue. I drew one from assumed sizes.
- "The lid comes off before the roll". Moving the roll alone gave W0570 against the closed lid, so I removed that motion.

**5. The single most useful change**
A built-in cord seal: give the cord size and path, and it cuts the groove, draws the squeezed cord, and reports depth, squeeze and closing force. It would probably have prevented the groove and cord mistakes, and could supply the lid load too.
