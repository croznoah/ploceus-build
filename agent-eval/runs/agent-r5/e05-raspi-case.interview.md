# e05-raspi-case

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages or docs should have said**
- **List numbering:** I wrote `p[0]`, and lists count from 1, which caused most of the 16 errors in my first build. The error was clear (*"items are counted from 1"*), but the quick reference never says it. Its `p[1]`, `p[2]` example should say "lists count from 1".
- **Plug size:** I wrote `plug: size(12.35, 6.5)`. The W0545 text says *"3 mm round the port and 30 mm straight out, or the port's `plug:`"*, which I read as a plug's outline. It should say "`plug:` is a length only". I had seen the `plug: 40` example too, so this was partly my misreading.
- **Heat:** a board with no material is treated as 0.3 W/m/K, which gave 368 °C. The result stated that value, but not that it ignores copper planes. It should warn about this and suggest a board value.
- **W0521:** *"cross a 5.5 mm gap… nothing holds them there"* looks wrong to me. 4 mm of that was the case's own posts and 1.4 mm was the board. It should count both as clamped material.
- **Hiding W0521:** drilling from `posts.top` cleared the warning, although the screws then *"bite into nothing"*. That deserves a warning, not a note.

**2. What would have shown them**
- The `x=-39` section showed solid posts around the screws, which is why I doubted W0521.
- The N0201 note showed that my screw edit was wrong.
- The temperature line showed the 0.3 assumption. No picture would have shown the list or `plug:` mistakes.

**3. Other confusing things**
- `material titanium` was silently solved as PLA. Only the assumptions text said so.
- The params doc says *"`material` is a label for now"*, but it changes the heat result.
- A fan counts only if its part name contains "fan". This is documented, but fragile: renaming it turned the fan off.
- `assembly_order` passed with the fan going in before the lid, then its screws from above. The nuts under the fan would be out of reach by then. I should have mentioned that you need to bolt the fan to the lid first.
- Some suggested fixes said *"it builds but does not clear this"*, which isn't much of a fix.
- The first build's errors were printed twice because I ran build and render together, and that cut off the top of the output.

**4. What I couldn't do**
- Set a board's conductivity directly. I used stainless steel as a stand-in.
- Give a port the width and height of a plug's grip.
- Get real Pi 4 connector sizes from the library. Most are 1 mm markers, so I typed typical sizes from memory.

**5. The single most useful change**
Make `std.raspberry_pi_4b` a complete board, with full-size connectors, plug sockets, the processor and realistic heat spreading. That would have removed most of my guesswork here.
