# b03-jar-lid

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **`flipped`:** the quick reference lists "modifiers: reference | fixed | dropped | print: -y (that side down on the bed)|flipped". The build rejected it with E0108. That one error also produced 8 follow-on errors ("`body` does not start an item"), and the whole list printed twice because I ran build and render together. The reference should drop `flipped`, E0108 should say "for upside down write `print: +z`", and a bad part header should not hide the part's body.
- **Outline direction on a helix:** the docs give the helix's start and hand, but not which way the outline's x and y point. I guessed x correctly (outward) and y wrongly (it points down), so my first asymmetric ridge was upside down. The docs should say "on a helix, outline +x is away from the axis, +y is toward -z", with a thread ridge example.
- **`real: true` threads:** the docs recommend these for "a jar lid", but they are ISO profiles, about 2.5 mm deep at 4 mm pitch. I judged that this could hit a typical shallow glass thread, so I drew my own. The docs should warn about this and show a jar profile.
- **Safety factor:** the same check gave 1.96, then 0.143, then 62.7 after small changes to the thread end. The 0.143 line quoted 223 MPa, a "peak 2.34 MPa" and 192 MPa together. It should name one governing stress and place, and say if it is probably a mesh or clamp-edge artefact. The 62.7 "pass" came from a stress described as "at least that", so it is only an upper limit on safety. It should read "not proven", not "pass".
- **Torque:** `torque` is documented, but FEA does not apply it. The skip message explained the workaround well; the docs should say it too.
- **CPU limit:** builds with the screw joint sometimes finished and sometimes stopped at "what holds the moving parts". I first blamed the motion range, which was wrong. A time per stage would have shown the cause. I ended up removing the joint from the file.

**2. Would a view or digest line have shown it?**
- **Upside-down ridge:** yes. The digest showed the thread at `z -0.9..8.23`, below the lid's open edge, and that is how I caught it. A zoomed section also shows it. A warning such as "`thread` sticks out 0.9 mm below `body`" would be better.
- **Stress spike:** a stress-coloured render zoomed on the peak would have helped. I did not check whether one exists.
- **Slow stage:** no view would show this; it needs timings in the digest.

**3. Other confusing or missing things**
- W0577 says the lid and jar are "locked together" even when a screw joint is declared and N0300 says it "moves freely, hits nothing". The joint should clear it.
- N0301 called a 0.07 mm rub against the liner a snap fit.
- When a render hit the limit, I got only "image not found or invalid", or "nothing new to show". It should say that the render never ran because the build timed out.
- My first search of the docs for "thread" returned a lot of text with long paths, and the start was cut off. A `ploceus docs thread` topic lookup would be better.

**4. What I wanted but could not do**
- Write a thread with my own profile, clearance and tapered ends in one line. I used a four-outline loft along a helix instead.
- Apply a torque in FEA.
- Keep the screw joint in the file and still build reliably within the limit.
- Render without running the full analysis. I did not find an option for that, though I did not search the CLI docs thoroughly.

**5. The single most helpful change**
Add a jar or bottle thread feature, for example `cut thread(d: 63, pitch: 4, turns: 1.5, profile: jar, fit: 0.8, real: true)`, with tapered ends and an overhang that prints without support. Most of my work and several of the problems above came from building that by hand.
