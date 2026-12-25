# bb11-geneva-indexer

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages or docs should have said**

- **Loose nut on a screw.** I guessed `nut: M4` and got "`nut: M4` is no kind of nut, and no part … `nut: lock`, `plain`, `thin`…". I then wrote `nut: lock`, but I had a part named `lock`, so I got "`nut:` names the nut traps the screws go into… got a part", with the fix "a loose one on the far side is `nut: hex` or `nut: lock`". That fix repeats exactly what had just failed. It should say: "`lock` is also a part here; rename it or use `nut: hex`".
  - The W0730 fix was also wrong. It suggested `nut: M4 nut: lock`, pasting a second `nut:` after the bad one.
- **Motor direction.** The parts table says the `std.stepper_28byj48()` shaft is "8 off centre toward +y". It doesn't say where that goes after `along -z`, or which way `spin` then turns. I placed it wrong twice. The docs need one line, such as "with `along -z`, +y becomes -y; spin is seen from …".
- **Order of parts.** E0306, "part `motor` is defined further down", was clear and correct. The quick reference only hints at the rule by example.
- **W0525 on the motor screws.** It said "a wall or panel they screw into would run into the part itself". The screws hold a motor under the deck, and the motor fits. I accepted the warning with a reason. It should stay quiet when the screw line passes through another part's holes.
- **Pill in the carousel.** W0570 reported the carousel hitting the pill. Its fix talked about clearance and snap arms. For a loose reference part inside a moving one, it should suggest `pill with carousel`.
- **My own mistakes.** The self-crossing outline, the thin lid seat and the M4 nut hitting the motor can were mine. The messages for those were good.

**2. Would a view or digest line have shown it?**

- The motor error showed in the W0520 overlap lines, and `--detail motor` gave the shaft's position. A line such as "motor shaft axis at (49.5, 41.5), crank axis at (49.5, 49.5)" would have been quicker.
- The top section at z=72 was the best view for the Geneva drive and the screws.
- The nut clash appeared as W0584 only once the nut line was valid.

**3. Other confusing or missing things**

- The Geneva paragraph was very useful, but it doesn't warn that with many slots the wheel nearly reaches the crank's centre (1.75 mm here). The shaft then can't pass through the wheel's level. I worked that out by hand.
- `assembly_order(budget: 48 s)` said it "ran out of its time (5124 ms)", so the budget didn't seem to be used. It passed in a later build, after I had also changed the geometry, so I can't say why.
- The digest says "over the budget of 8000", yet the output was still long, and the feature tables I didn't need came before the problems.
- "Python + PIL are available" was wrong: I got `No module named 'PIL'`.
- N0201 said the M4 screws bite "into nothing in the design" while the real cause was the rejected `nut:` value.

**4. What I wanted but couldn't do or didn't find**

- A ready-made Geneva pair, like `gear`, giving both the wheel and the crank.
- A check that the locked lid stays shut. I made scratch copies with the slide direction changed and read the W0570 distances. Something like `check held(lid, pose: "lock=0") <= 1 mm` would do it. `moves(lid)` may cover part of this, but I didn't try it.
- Placing a motor by its shaft, for example `at` the shaft axis.

**5. The one change that would help most**

Let a bought part be placed by a named feature, such as "put `motor.shaft` on this axis, body down, ears this way", and print the resulting axis in the digest. That would have prevented my longest-running error. A Geneva generator comes second.
