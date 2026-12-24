# m08-crimp-die

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **Load on the wrong face:** I wrote `die.body.side(5)` for the V wall, but that was the relief slot's side wall. The build had 0 errors and 0 warnings. It should say: "side(5) is vertical, so a load toward -z only drags along it; did you mean side(4)?" I found it by recounting the outline points.
   - **Stop screws ignored:** after I added them touching the punch, the motion note still said "past 0 mm it runs on 2 to 5 mm until `punch` meets `die`". It should name the stop screws, or say that reference parts are left out.
   - **Zero clearance:** with 10 mm pins in 10 mm bores, the note still said "moves freely, hits nothing". It should add "no clearance; relies on the F7 tolerance".
   - **Square inside corners:** the corners where the punch wedge ends meet the underside of the body are not rounded, which is a crack risk in hardening. I had thought of a fillet, left it out and didn't tell the user. The making note said "no sharp inside corners", which is about cutter access. A hardened steel part deserves its own warning.

2. **What would have shown them**
   - **Wrong face:** the `loads` block did, indirectly, with "128.8 mm², 1 face". A render with load arrows and face numbers would be clearer.
   - **Square corners:** a zoomed view from below should show them, but I didn't make one.
   - **Stops and clearance:** no digest line I read showed either.

3. **Other confusing or missing things**
   - The water note ("a drain hole… empties it") is noise on a machined die.
   - Reference parts are drawn as grey ghosts, so the pins and screws were hard to see.
   - My search of the docs for bend, die and punch showed no bending force, springback or die opening guidance. The output was cut off and I didn't read the sheet topic in full, so it may exist.

4. **What I couldn't write**
   - I didn't find a load normal to a face with a given total force, so I split it into down and outward loads. I didn't search the docs thoroughly for one.
   - I drew the pins and screws by hand as reference parts. `hardware` lines or the `std` models would probably have been better, so that was my choice, not a limit.

5. **Most useful single change:** show each load as an arrow on its named face in a render, and warn when a load runs along a face instead of into it.
