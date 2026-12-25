# aa09-epicyclic-hoist

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**

- **Bolt heads drawn outside their counterbore.** I cut a clearance hole starting at the counterbore floor, plus a separate cylinder for the head. The render drew the M5 heads about 5 mm proud of the gearbox, in the crank's path, and the M6 head proud of the grip. The digest said the opposite: "80 mm long from its seat, 6.4 mm down". Digest and picture should use the same seat, or a warning should say: "head seat unclear; use `hole(d:, cbore:, cbore_depth:)`".
- **Wood screws floating in front of the plate.** With a plain hole they were drawn far off, tips not even in the holes. The only text was "go into nothing in the design (as screws into a wall should)", which sounds fine. I never found out why; countersunk holes and naming the screw countersunk fixed it.
- **Axle bolt.** I started its bore 1 mm behind the plate, and the head was drawn sticking out of the back. No message said the head was not on its pocket floor.
- **Nut messages.** My pocket was `hex(af: 8.3)`, and W0584 said "`plate` is in its way there". It did not say that a pocket was already there but not named in `nut:`. I then wrote `nut: plate.nuts lock` and got E0106; its fix line was clear. W0685 next suggested "M5x84", which I don't believe is a standard length.
- **Sun gear strength.** The check was skipped because the FEA needed "about 161,221 tetrahedra". The advice, "a larger radius there", does not suit gear teeth. I used my own Lewis formula instead.

**2. What would have shown it**

The section renders at `x=34` and `z=38` showed the bolt heads clearly, and the first studio view hinted at it. No digest line did. A line such as "head stands 5 mm proud of `gearbox`, in the path of `crank`" would have. The assembly docs do say hardware is not seen by a `gap` or motion check.

**3. Other confusing points**

- W0570 on the ratchet gave generic advice ("make room for the motion"). The real fix, the `follows … steps` line, was in the passing `one_way` check, and the shortened digest cut it off.
- "`pawl` following in steps, 0° a turn" reads as if the pawl does not move.
- The motion check covered only 270° of the carrier. It said so, and I did not run the longer range.
- The parts list says "2x M8 washer" although I wrote `washer: nut`. I did not resolve that, and I should have told you.

**4. What I could not write**

- A gear-tooth strength check.
- A rope that winds on a drum, with its length and layers.
- Efficiency or friction through a gear train. I worked out the handle force by hand, so that check only tests my own formula.

**5. The one change**

Make bought screws real solids in the collision and motion checks, seated exactly where the digest says, with a warning when a head stands proud or floats.
