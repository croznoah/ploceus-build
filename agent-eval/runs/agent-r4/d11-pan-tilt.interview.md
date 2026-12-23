# d11-pan-tilt

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what should have been said**
- **Tilt servo turned wrong, twice.** I guessed the `spin` for a part laid `along +x`: none, then 90, then -90. I didn't find a statement of where a part's own x and y go for each `along` direction, though I didn't read the placement doc. A small table there, or a digest line such as "local +y now points to world +y", would settle it.
- **Camera first placed upside down.** The camera entry gives hole and lens positions, but not which edge has the ribbon. It should say "ribbon edge is +y, lens faces +z".
- **Foot fillet.** E0520 said "the largest fillet that fits there is just under 1.47 mm". I used 1.2 and got E0904 instead. The first message should only promise a size that has been tried.
- **`cradle.seat.floor` did not exist.** `yoke.seat.floor` worked for a similar pocket, but in the cradle that face was called `.opening`. E0641 listed the names without saying which was the pocket's floor.

**2. What would have shown them**
- **Servo:** the W0520 overlap lines and the iso-back view did.
- **Camera:** the x=0 section did, as did the ribbon's z range with `--detail camera`. No warning covers it.
- **Fillet and face name:** only the errors showed these. A picture with the face names labelled would have helped.

**3. Other confusing points**
- "stopped at -20° (`cradle` meets `yoke`)" was misleading. The gap there was 1.95 mm, and it was still clear at -26°.
- "`cradle.screws` is a plain d1.6 hole… cut it `hole(M2 tap)`": I had written exactly that.
- "may only come from `yoke.foot` failing" appeared on W0731 and on the servo overlap. Neither came from that.
- W0731 called the base's hollow a "hole on the axis" and warned of cracking, for a simple cable notch.
- N0604 suggested printing the round base on its side for strength, without mentioning supports or the safety factor of 59.5.
- The assembly doc promises a screwdriver check, but the `assembly_order()` result never mentioned screws, so I worked out screw access myself.

**4. What I could not do**
- Use a complete SG90. `std.sg90()` is "envelopes only", so I wrote the servo and horn from memory. I also hard-coded their sizes, so they don't follow the parameters. That was my shortcut, not a language limit.
- Round the foot of the upright; I used a sloped wedge instead.

**5. The one change**
Add a detailed typical SG90 with its horns to the library: adjustable sizes, a named shaft axis, and matching cutouts for the ears and horn. It should be clearly marked "typical, measure yours". That would remove most of the guessing here, and placing it by its shaft axis could have avoided the spin mistakes.
