# c08-duck-automaton

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Cam:** I wrote `duck slide +z cam lifter`, with `lifter with shaft`. The duck moved 1 mm instead of 13. W0710 said "`duck` rests on the cam `lifter`, but as built it is 3.5 mm clear of it". That 3.5 mm matches the shaft's flat, not the lifter, so I infer it used the shaft's outline. Hinging `lifter` and writing `shaft with lifter` fixed it. The message should name the part and face it measured, and the docs should cover a cam fixed to a shaft.
- **Crank arm:** `stroke(..., round: true)` rounds inside the end points; I expected it to extend past them. The arm came out short. The docs say only "`round: true` its ends".
- **Wave touching the base:** both were at z = 5. `cycle` passed, and I saw "rubbing: `wave_back` slides 3.7 mm against `the rest`" only with `--detail all`. That should be a warning naming `frame`.
- **Load direction:** `load 20 N on crank.knob.side` was accepted on the first build as "toward -y", then refused with E0642 after I edited the crank. It should always ask on a round face.
- **My own slips:** a misplaced wave slot, a blind eye hole and a beak hitting the eye. W0520 and `min_wall` caught these well.

**2. What would have shown them**
- **Cam:** the `duck` range in `cycle`, or a render at `lifter=180`.
- **Arm:** the crank's size line and the back view.
- **Rubbing:** the full `cycle` line, or a zoomed front view.

**3. Other confusion**
- `cycle` listed dozens of "turns back at 1 mm" entries, burying the useful part.
- W0751 called the beak slot roof "held at one end only, so it is no bridge". I accepted it as a bridge between side walls, but did not test that.
- `hole(flat:)` puts the flat "on the face's +y side", which is hard to picture on a vertical face.
- Parts without `print:` gave many warnings about standing on edge.
- One long docs read came back cut, so I had to read part of it again.

**4. What I could not do**
- I found no check for the whole toy's size over a full turn. I worked out the 134 mm width by hand.
- `top(duck, pose: …) >= top(duck) + bob - 0.2` was skipped with "compare it with a length".
- I found no direct way to write an eccentric disc in a slot. The docs ask for a separate small part, so I added two real roller rings.

**5. The one change**

Make `cam` use the outline of the part named, even when it rides `with` a shaft, and print which outline it used and the resulting lift.
