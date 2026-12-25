# y05-window-prop

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **Hardware search:** `ploceus hardware M6 countersunk 35` said "the catalogue has nothing for `M6 countersunk 35`", yet `hardware M6x35 countersunk` builds. It should say: "write it `M6x35 countersunk`".
- **E0641:** I wrote `within y -13..-6, y 6..13`, meaning two stretches. It said "nothing of `pin.shaft.side` lies within that stretch". I think ranges are combined with "and". If so, it should say: "`y` is given twice; write two `fixed` lines". Two lines worked.
- **W0570 fix:** for the pin it suggested `check sequence("sash_wood=11", "pin=45")`. The pin and its bracket both ride on the sash, so that can't separate them. It also called the pin's features `sash_wood.tab` and `sash_wood.leash`, which misled me about which part collided.
- **W0525:** it treated a pivot bolt with a lock nut as a wall screw. It should skip bolts with a nut.
- **Flex loads:** a note said the click force "could not be worked out", while the check gave a force and passed. The note should point to the check.
- **Buckling:** the first result, 1.09, treated the arm's far end as free. It should state that and suggest `rests` on the guided sides.

**2. What showed the problems**
- W0570 showed the stowed pin's tab hitting the frame as the window opened. W0520 showed the bracket overlaps, and `min_wall` a 1 mm fin.
- No default view showed the pinned positions. I needed a scratch copy and posed renders.

**3. Other confusion**
- The digest was "over the budget of 8000" and shortened, so I filtered it and saw some lines twice. The duplicates came from my filter.
- W0577 tries only straight moves, so a swing-then-pull pin needs an `accept`. That rests on my reasoning, not a check.

**4. What I couldn't write**
- I found no way to give one part two motions in turn (swing, then pull), or a second place to sit (stowed or in use).
- I didn't find a way to load the assembly in a chosen pose. I loaded each part separately in the shut pose, along the main direction only, so the slanted pull at 5 cm was not run.

**5. The most useful change**
Named states, such as `state open_10 { sash_wood=7.2, arm=97.3, pin in frame_bracket.pin_bore }`, usable in renders, collision checks and loads. They should also allow ordered steps between states. That would have replaced my scratch copy and two of the four `accept` lines, probably a third.
