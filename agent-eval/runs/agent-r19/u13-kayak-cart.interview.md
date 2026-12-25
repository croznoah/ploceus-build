# u13-kayak-cart

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message should say**
- **Two loop variables on a part:** `part pad[i, j]` gave ten E0101 errors. My instructions show `for i in 1..3, j in 1..4 { … }` but not that a part takes only one index. The fix text, "inside `for i in 1..6 { … }` write `part pad[i]`", didn't say so either. It should say "a part takes one index: loop `k in 1..4` and look up both values from lists".
- **Tube faces:** I wrote `tube.side`; a tube has `.outside` and `.bore`. E0641 listed the right names, so that was a quick fix. The quick reference only mentions "a cylinder's `.side`".
- **Wheels and the floor:** N0306 said the wheels "reach the floor (z = 108)" and the hub caps rest on it. That was wrong: the wheels reach z = 0. It seems to treat `reference` wheels as ground, because the note came right when I removed `reference`. But then E0622 demanded a material, despite `weighs 1.8 kg`. I went back to `reference` and the wrong note.
- **Bought tube:** `made: cut` was read as "cut from sheet" ("400 mm sheet"), and `made: machined` warned about a deep bore (W0763). Neither describes stock tube.
- **Unsolved strength check:** a small change to the teardrop roof in the bunk block made its FEA give "no result". The message should name the sliver or face that broke it.
- **Level holes:** W0753 suggests turning the part or a hole of 10 mm or less. It should offer a teardrop recipe.

**2. Would a view or line have shown it?**
- The front view shows the wheels at z = 0, contradicting N0306.
- No line compared the wheels with the hatch. I worked that conflict out myself, and it's only in my reply, not in a check.
- I saw no render or digest line that located the FEA trouble.

**3. Other confusing or missing things**
- W0731 says the part "cracks or works loose" for any pin crossing a shaft seat, which is a normal joint.
- "it drags on it and does not push into it" appeared for sideways loads on tubes. I couldn't tell whether the load was applied as I meant.
- The axle's peak stress was "at a face that is held". My hand calculation gave a safety factor of about 3, against 2.01. The digest could say such a peak may come from the support.
- The digest was cut to 8,000 characters, so I kept filtering it.

**4. What I couldn't write**
- A check that a part passes through a round opening. I calculated the bunk's diagonal by hand.
- Stock tube as a way of making a part.
- `hypot` in a check. It was refused as "not a measure", so I used `sqrt` in a `let`.
- I found no ball-lock pin in the catalogue, so I drew plain ones. I also left the straps out of the model, so their path is unchecked.

**5. The one change that would help most**
Add `check passes_through(part, opening: circle(230))`, trying all orientations. Taking apart to fit the hatch was the heart of this request, and the tools couldn't test it.
