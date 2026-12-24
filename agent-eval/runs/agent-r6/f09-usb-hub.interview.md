# f09-usb-hub

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **Sprung latch (W0577, W0570).** The build has no notion of a printed tongue that bends within one part. W0577 said "cannot be put in place or taken out as modelled" and suggested opening the cut or adding a lid. It should say: "if a springy tongue blocks it, declare it like this…".
    - W0570 suggested `soft` "after its part name", but that marks the whole holder, not one feature. I accepted both warnings and built a scratch copy without the latch to prove the slide was free.
    - At first W0570 said "a catch is 2 mm at most". I cut the catch to 2 mm, and it then failed on a second rule: "contact extends past the 15 mm snap window". It should list all failed conditions at once.
- **Latch travel.** I first loaded the tab with 2.3 mm for a 2 mm catch. The catch sits nearer the root, so it moves less than the tab. I noticed this myself and changed it to 3.4 mm. By my hand estimate the catch then drops about 2.25 mm; no tool confirmed that. The note gives only the peak deflection.
- **Weak open front.** My first design hung the floor mostly from the back wall. The digest did show this well: 10.8 mm deflection.
- **`check deflection(holder, in: hanging)`** was my guess. The skip message listed the right options, which was good. The quick reference could show `case:`.
- **Heat.** The result moved between 59.3 and just over 60 °C with small geometry changes, and cell size changed too. A stated uncertainty would help; my pass is marginal.

**2. Would a view have shown it?**
- The deflection line showed the weak front, and the front view showed the missing post.
- No view I used showed the latch pressed. A render of the bent shape would have.

**3. Other confusing points**
- "`W0577` … fix it, don't dismiss it" conflicts with an intentional latch.
- The strength notes are very long. "FEA's own peak, 615 MPa … is a spike" is alarming beside a passing check.
- "fine FEA: the quick one could not answer" doesn't say why.

**4. What I couldn't write**
- Mark one feature as springy, pose it pressed, and check that the hub clears it.
- Ask for deflection at a named feature. The skip message lists `at:`, which may do this; I didn't try it.

**5. Most helpful single change**
- Feature-level flex, such as `flex holder.latch 3.4 mm`, used by the motion, assembly and render tools. A worked example of a sliding tray with a thumb latch should go with it.
