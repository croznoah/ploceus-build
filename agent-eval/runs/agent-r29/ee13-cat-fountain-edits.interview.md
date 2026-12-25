# ee13-cat-fountain-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Jet and splash (the real design failure).** My first version had an open 6.5 mm bore pointing up, and every check passed. The water section I read covers only draining and standing water. It should say "pumped flow, jets and falling water are not simulated", and ideally offer `flow 200 L/h from pump.outlet`, reporting jet height and free drops. I should have worked that out myself.
- **`water_left`.** It kept saying "water under 2.1 mm deep does not push through the holes" after I went from 7 mm to 12 mm holes, though the total fell. It never said which opening set the 2.1 mm; I guessed the 3 mm slot. It should name it. I also raised my own limit from 5 to 20 ml to pass; the later tray leaves about 5 ml.
- **E0520 on the stem's lugs.** "Move one shape by 0.01 mm or more" didn't help: a 0.02 mm move led to a different E0520, "zero thickness along an edge". Sinking the lug deeper worked. It should suggest that first.
- **`assembles(cap, stem)`.** It passed while the lugs had failed to build, so it proved nothing. With the lugs built, it gave up after "7 poses in 406 ms". It should skip when a feature of either part failed, and try turns about a shared axis first.
- **PP counts as moulded.** `printable` then failed. The quick reference could say "PP needs `made: printed`".
- **`fit(cable.run)`.** The error was clear, but my quick reference shows only the port form.

**2. Would a view or digest line have shown it?**
- The first x=0 section showed the open bore and the drop off the disc. I looked at it and missed both.
- The z=109 section showed the missing lugs clearly.
- No view shows water moving.

**3. Other confusing or missing things**
- W0577 on the twist lock says "They can only be printed together", then ends by allowing a bayonet. That should come first.
- The tray's strength check depended on how busy the machine was: "it may finish on a quieter build". The same tray was skipped once and passed later.
- "`exit 1`" came back for failed checks as well as for errors.

**4. What I couldn't write**
- Pump flow, noise or vibration.
- A ready-made twist lock. I found none in the docs I searched, so I built one from about seven features.
- A twist-then-lift check of just two parts within the full design. I proved the lift in a scratch file, so the saved design checks only the twist.

**5. The single most useful change**
Add a simple pumped-water check: flow in, then jet height, free-fall drops and overflow capacity. It could have caught the fault you noticed before anything was printed.
