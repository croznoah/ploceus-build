# l11-tensile-grips

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Turning the lower grip over** cost the most rebuilds.
  - The files doc says "`tilt deg toward +x` place the included parts as they place a feature". But E0568 says "`toward` does not place an included file". One of them is wrong.
  - Without `toward`, E0538 said "lean it at most 75 degrees, or turn it with `spin` and lean the other way". That can't turn a part upside down. It should say "to turn it over, put it `on` a face that looks down", which is what worked.
- **Joints in the turned grip:** the include turned the parts, but not my `slide [0, k, 1]` direction. No doc I read mentions this. Either turn the vector too, or warn about it.
- **Shoulder screw:** W0588 called my M5 tapped hole "too small… it goes in a d6.5 hole". Only the shoulder is 6.5 mm; the thread needs the M5 tap. I ended up drawing simple stand-in screws.
- **Strength fix:** the failed check said to make the body "about 1.01× deeper". Making it 12% deeper only moved the safety factor from 1.97 to 2.02. A thicker crown with a larger corner radius gave 3.11. The fix should name the corner.
- **My own mistakes:** I expected `along -x` to mirror an outline, though the doc is clear. I also wrote `cover[i]` for parts named `cover1` and `cover2`.

**2. What showed the problems**
- **Lower grip not turned over:** the side view showed it at once.
- **Lower jaw direction:** the N0300 motion lines listed the same direction for both grips. W0570 then flagged the lower jaws.
- **Weak corner:** the peak stress position was in the check line, but only as coordinates.

**3. Other confusing points**
- W0599 said "the design is a figure". It went away after I renamed `eye` to `tip`, so I suspect the name triggered it. The message doesn't say so.
- W0552 talked about parts that "are to roll", on a grip with no wheels.
- For `cover[i]`, E0646 said "`general` is for a whole part". The real cause was the unknown name, which E0206 gave next.
- After the tilt error, the lower grip was still placed the wrong way up. That added about ten follow-on warnings.
- Springs are drawn at free length, so they poke into the body with no note.

**4. What I couldn't do**
- Turn an included grip over directly.
- Place a real shoulder screw in a tapped hole without a warning.
- Dimension the teeth as one pattern. Each jaw drawing takes four sheets, three of them mostly tooth positions.
- Check whether the teeth slip. My friction check is only arithmetic on an assumed value.

**5. The most useful single change**
Let `include` turn a part over, for example `turn 180 about x`, and carry its joints, loads and hardware with it.
