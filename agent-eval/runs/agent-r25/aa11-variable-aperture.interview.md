# aa11-variable-aperture

## Problems

A reviewer passed the design.

## Answer

Nothing blocked the build; these are the places that cost me a round or left something unproven.

**1. Problems and messages**
- **Text in a loop:** `for i, d in [d_open, 20, d_close]: … text("{d}")` gave E0206, "unknown name `d`", with the fix "write `{n}` there". `n` is my blade count, so that fix would have engraved 8. The same line worked with plain numbers, and here only the two param items failed. Either it should work, or the message should say: "a loop value taken from a param cannot be used in text; write the param's name".
- **Ring stops:** N0300 said "nothing stops it at 0° or 45°", but the slots are drawn to end about 0.2 mm past the pins. It should say how far past the range it looked, and what is hit just beyond. I told you the slot ends are the stops from the geometry; I never tested past the range.
- **Lettering size:** W0600 said "make it size: 6 or more" for the "3". At size 6 the "5" failed and needed 6.5. For looped text it should give one size that suits every copy.
- **Label "30":** W0603 said it "runs off face `plate.top`, or over an opening in it". I think it ran into the neighbouring label, but the message didn't name what it met.
- **Blade foot:** W0755 gave a point and "0.15 mm beside it", but not which feature of `base`. I chamfered the bore and moved the floor numbers together, so I don't know which cleared it.

**2. What would have shown them**
- The top render showed the crowded labels, and later the missing ones.
- No view or digest line showed whether the stops work. A pose slightly past the range, with contacts listed, would.

**3. Other confusing points**
- N0300 says "following in steps, 28.13° a turn", but the blade moves 28.13° over the ring's 45° travel.
- The docs describe `steps` pairs as "within 0..360" of a crank. They don't say it also suits a ring with a limited range, which it does.
- `--detail N0300` printed many other notes as well.
- `include` brings in the checks but not the loads, so `safety_factor` was skipped in my test file. The instructions do say to write the loads again.
- `--apart` drew 11 parts in one long line, too small to be useful.

**4. What I couldn't write**
- **Opening size:** I found no check for the clear opening at a pose, so I used gauge cylinders in a scratch file. Those checks aren't in `design.weave`.
- **Light gaps:** I found no check for these either, so I used my own Python script.
- **Pin in a curved slot:** I found no joint for this. I worked out the motion by formula and used it for both the slot and the `follows` steps. The collision check does test the two against each other.

**5. The one change**
Add a pin-in-slot joint that works out the follower's motion from the drawn slot and reports where the slot ends stop it. An iris example using it, with a clear-opening check, would help most.
