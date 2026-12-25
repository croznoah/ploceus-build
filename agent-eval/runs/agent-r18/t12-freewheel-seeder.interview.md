# t12-freewheel-seeder

## Problems

A reviewer passed the design.

## Answer

1. **Problems, all fixed before I replied**
   - **Gear teeth clashed (W0710):** the message was clear and gave the exact fix, `spin -2.46`. But that is now a fixed number in a parametric design, so it goes stale when the tooth counts change. The docs should give a formula or an automatic option.
   - **Frame bolts (W0521):** it said the screws "cross a 15 mm gap before they reach `ground_wheel`" and suggested a boss. The real fault was that I hadn't modelled the seeder frame, and the holes ran the wrong way. It should also ask: "Do these screws go into something not modelled? Add it as a reference part, or turn the hole round."
   - **Thin chute wall, 0.73 mm (W0530):** this was my arithmetic. The message was good.
   - **Shaft gap, 0.2 mm:** I set a 0.3 mm limit and then missed it. The tool was right.

2. **What showed them**
   - The digest caught all four. The `y=53` section also shows the chute wall, and a zoomed front view should show the tooth clash, though I didn't render one.
   - Nothing I ran showed whether the wheel picks one pea at a time.

3. **Confusing or missing**
   - W0599 says "the design is a figure (`housing.tail`, `housing.ears`)". This is a machine part, so it looks like a false alarm, possibly set off by the feature names. I accepted it.
   - W0630 assumed a 220 mm bed and offered fixes marked "not tried in time, so build it to check".
   - The quick reference lists `ploceus inspire` without its arguments. My call only returned the usage line.
   - My long docs printout came back with its start cut off (`…truncated…`).
   - The note about water standing in the seed wheel's cells was noise here.

4. **What I couldn't do, or didn't find**
   - I wanted to simulate loose peas: filling, doubles and release. My brief search of the sims doc found nothing for this. I didn't try `lands(...)`.
   - I wanted one `at` list with a different direction for each copy. I used a `for` loop and didn't test whether a list can do it.
   - I worked out the hopper's capacity in Python. I didn't search the docs for a built-in way.

5. **Most helpful single change:** a simple loose-grain simulation that turns the wheel and reports misses, doubles and drop spacing. That is the main job of this design, and it remains untested.
