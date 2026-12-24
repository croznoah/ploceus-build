# g10-gripper

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **W0685 (finger bolts):** this cost me three builds. It said the screws "stop short of passing through their nuts". For the same screws, N0201 said "the screw passes 0.9 mm beyond it", and also "too short to pass through the captive nuts". I never learned what W0685 measures. It should print its numbers: screw end, nut far face and required projection. The suggested M4x25 fix was itself reported to raise W0581. I accepted the warning on the strength of the section view.
- **Torque load:** the quick reference and params doc list `torque 2 N*m on …`, but only the build said "a torque) is not applied in FEA yet", and the check was skipped. The docs should say so beside the syntax.
- **Name clash (E0205):** a feature called `face` clashed with my `let face`. The message was clear, but I hadn't seen the rule in what I read.
- **Mount screws:** with `through` and a start point in mid-air, the screws were drawn about 70 mm behind the part. The digest only said they "go into nothing in the design (as screws into a wall should)". It should say that the heads float clear of the part.
- **MG996R:** the catalogue entry has no shaft position, hole spacing or horn. It says so honestly, but I had to assume all three.

2. **What would have shown them**
- The zoomed section at x=9 settled the bolt question, and the default four views showed the floating screws.
- The digest caught the rack hitting the housing (W0570), the 0.4 mm wall and the short cover chamfer well.

3. **Other confusion**
- The N0300 note says "hits nothing; stopped at 0° (`bar1` meets `cover`)". I modelled 0.5 mm of clearance there, so I couldn't tell whether this meant contact or just the end of the range.
- `rack` is documented as "teeth toward +y", but placed `along +y` its teeth pointed down. I needed a test file to find out. A table of local axes for each `along` would help.
- With `--detail` off, many notes are cut mid-sentence, while loads and unchanged parts still take up space.

4. **What I couldn't do**
- Apply a torque in FEA.
- Get servo horn data from the catalogue.
- I didn't find a documented way to show an object, such as the bottle, only in one pose. I used a scratch copy.
- I also saw no check for grip force from servo torque and friction, so I did that by hand.

5. **Most useful single change:** make every fit or length warning print the measured positions and the threshold it used, and make sure it agrees with the related notes. That would have saved most of my rework at the end.
