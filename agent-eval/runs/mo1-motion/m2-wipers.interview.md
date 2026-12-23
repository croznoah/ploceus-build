# m2-wipers

## Problems

A reviewer passed the design.

## Answer

**1. Problems and their messages**
- **Motor shaft:** `std.tt_motor` is one still body, so W0570 reported the pinion hitting `motor.shaft`. Its fix only covered `big_gear with pinion`. It should say "this shaft should turn with the pinion", and the catalogue motor should have a turning shaft. I cut the shaft off and modelled it separately, which I should have told you.
- **Wear:** `check wear` treated the 608 bearing joints as a "2.5 mm pin 1 mm long", apparently taking the screw hole as the pin. It should use the `hardware` bearing or say it can't judge. I removed this failing check after adding link bearings and never re-ran it. My reply didn't say so.
- **Range units:** `swing = 80 deg in 60..90` gave "`swing` = 1.396 is outside its range". It should say "write 60 deg..90 deg".
- **Component holes:** `conrod.eyes.bearing` was reported as `conrod.eyes`, "a d8 hole", which was the lip, not the bearing seat.

**2. Would a view or digest line have shown them?**
- The W0570 line showed the shaft clash, and the wear line showed its wrong pin size.
- A section through a link eye would have shown the correct bearing seat. No render would have shown the unit or wear problems.

**3. Other confusing things**
- `cycle(pinion)` passed but warned "the linkage does not come back to its start". That is normal at 4:1; it should run four pinion turns.
- W0599 said "the design is a figure (`big_gear.eye`, `wiper_left.tail`)", apparently because of the feature names.
- W0546 suggested sizing the windscreen recess to fit the motor.
- M3 tap holes got "length not checked… plain d2.5 hole", so screw lengths were never verified.
- `safety_factor(base)` was 4622, with the peak on the plate's underside and the post's sharp edge excluded. That isn't a useful strength figure, and I didn't flag it.
- The last line says "1 of 9 checks FAILED" without naming it. With long output truncated, I couldn't see which.

**4. What I couldn't do**
- Declare a joint as running on a bearing, so that wear and motion checks use it.
- Turn only the shaft of a catalogue motor.

**5. Most helpful single change**
Make bought parts work in mechanisms: motors with turning shafts, and bearings that joints and wear checks recognise.
