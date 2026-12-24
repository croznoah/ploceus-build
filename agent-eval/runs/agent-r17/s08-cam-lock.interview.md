# s08-cam-lock

## Problems

A reviewer passed the design.

## Answer

No build gave an error or warning, so these are gaps I worked around, not failures. I read the docs only through a few greps and `docs syntax`, so some of what I call missing may exist.

**1. Problems, and what should have been said**
- **Lever stop:** N0300 says "past 0° it runs on 8 to 20° until `lever` meets `foot`". The heel already sits flat on the washer at 0°, and that is the intended stop. The note doesn't mention the washer, perhaps because the two already touch. It should say something like "`lever` already rests on `washer` at 0°; turning on would press into it by x mm per degree".
- **Tapped hole on a stud:** I cut the pin's thread as a plain 8 mm cylinder, because I expected a tap-size hole to clash with the 8 mm reference stud. I didn't test that. The result is that the exported pin has the wrong drill size, and only my reply says so. The docs should show a tapped part screwed onto a stud, and N0760 could flag an 8 mm hole filled by an 8 mm stud: "thread or clearance?"
- **Clamping force:** nothing I found covers cam force, self-locking or lift. My two checks are hand formulas with an assumed friction of 0.12. They pass as C0001, which looks the same as a check on the geometry.

**2. Would a view or digest line have shown it?**
- **Stop:** the closed front view and the y=0 section show the heel on the washer, which contradicts the note.
- **Thread:** the digest has `thread cylinder d8`, but nothing marks it as a problem.
- **Travel:** the digest gave no gap for the open pose. I confirmed 2 mm with a probe and a posed section.
- **Force:** no view or line would show this.

**3. Other confusing or missing things**
- `cam shaft` in the assembly docs is about a lifter pushed by a cam. From the lines I saw, it wasn't clear whether it suits a cam lever pressing on a fixed face.
- `ploceus hardware M8 washer` gave only the 16 mm ISO 7089 washer. I modelled the 24 mm one by hand, without trying another search for it.
- N0760 says the round cross pin is "cut from +z, -z". That is odd advice for bar stock, which would be sawn, faced and cross-drilled.
- The pin's safety factor of 26 comes from my holding the whole thread wall rigid, which is generous. A hint on how to hold threaded parts would help.

**4. What I wanted to write**
- `check gap(lever, washer, pose: lever=90) >= 1.9`. I didn't try a pose in a check or look it up.
- A cam contact giving lift, force and holding angle from friction and hand force.
- A threaded joint between a pin and a stud, which would also show the 1.25 mm per turn adjustment.

**5. The single most helpful change**
Report contact and gap between a moving part and its neighbours at both ends of its range, including reference parts and parts already touching. For this design: "0°: rests on `washer`; 90°: 2.0 mm clear". That would correct the stop note and prove the travel on every build.
