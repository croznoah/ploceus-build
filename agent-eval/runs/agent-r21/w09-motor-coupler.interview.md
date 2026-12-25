# w09-motor-coupler

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Unit after a bracket.** I wrote `torque (work_torque * 1000) N*mm on …` and got "E0102 unexpected `*` after this load line", with the fix "put each feature or item on its own line". That fix has nothing to do with the cause. My instructions show `load (mass * 9.81) N on …`, so I expected `N*mm` to work too. It should say: "a compound unit cannot follow a bracket; give the param its unit: `param t = 2 N*m`, then `torque t on …`".
- **Set screw strip torque.** `check strip_torque(hub.grub_ma)` was skipped: "is not a screw or insert size like M3x12". The assembly doc covers set screws, and the params doc lists `strip_torque` without this limit. The message should say "strip_torque does not cover set screws". I dropped the check, and my reply didn't say that thread stripping was left unproven. It should have.
- **Screws sticking out.** Two set screws stood 0.5 mm proud of a rotating part. The digest said so, but only in a note, with 0 warnings. It should be a warning that names the longest size that sits flush.

**2. Would a view or line have shown it?**
- The N0201 line, "standing 0.5 mm out of the face", showed the proud screws, and they were also just visible in the front view. The first and second problems only show in the messages.

**3. Confusing or missing**
- "stopped refining at 16381 tets" doesn't say how far off the peak stress might be, or how to get a finer run from there. The params doc does mention `fine: true`, but I didn't try it.
- The `loads` heading says "solved on every build by the reduced models", while the notes below it say FEA.
- I found no worked example of a shaft coupling or set-screw hub under torque in the parts I read. I searched by keyword and didn't read every topic in full.

**4. What I couldn't write**
- I found no check for a set screw's grip on a shaft, so I wrote the friction sum by hand, with my own friction and tightening factors.
- I also saw no way to give a set screw's tightening torque and have the tool work out its push on the thread and shaft. I entered 3000 N myself.

**5. Most useful single change**
- Add a set-screw check, such as `check shaft_grip(hub.grub_ma, tight: 3 N*m) >= 2 N*m`. It would cover slip, thread stripping and hub stress from tightening. Grip was the limit under torque here, and no built-in check I found covers it.
