# p11-microscope-xy

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**
- **`assembly_order()` failed with the wrong lead.** It blamed the holder screws ("`base` blocks the driver") and said "`carriage` finds no way out past the rest within its share of the budget". A real fault I found was the X slide modelled touching the carriage, with no gap. It should say: "`xslide` touches `carriage` at z 7.2 with 0 gap; leave 0.1 mm."
- **Checks disagreed.** The motion note said the X slide "moves freely", while `assembles(xslide, carriage)` said it was blocked. They should treat touching faces the same way.
- **My own omission:** I replaced `assembly_order()` with pairwise checks and did not rerun it after adding the gap. I also didn't tell the user. So the full order is not proven by the tool.
- **The base strength check was skipped** because FEA ran out of time. The message suggested `fine: true` or a slice. I also left out the rack teeth and chamfers with `ignore:`, which the message could suggest by name.
- **`W0519`** warned that "nothing gets through it (water, air, a cable)" about tapped screw holes. It should skip holes that have a screw in them.

**2. What would have shown them**
- The `assembles(xslide, carriage)` line gave the contact point, which led me to the missing gap. A digest line listing sliding pairs with 0 mm gap would have shown it on the first build.
- The top view showed my X bar starting too far right, behind the holder's left screw. I missed it at first; the thin-wall warnings made me look.

**3. Confusing or missing**
- "stopped at -12.5 mm (`carriage` meets `base`)": those parts always touch. The stop I designed is the tongue meeting the slot end 0.2 mm later, and I never tested it.
- The `rack` docs say "through the point it is placed at", but not that the rack is centred there.
- The digest shortened many notes and warnings, and printing whole doc files cut off their start.

**4. What I could not write**
- `assembles(yknob, [base, tongue, keeper])`: a list of parts was refused.
- An assembly order of my own, with subassemblies, for the tool to verify.
- I did not find a way to give a spring finger both its free and its fitted shape. I modelled it overlapping the slide.

**5. The change that would help most**
Let the designer write the assembly steps, for example "holder + X slide, then onto carriage, then onto base". The build would check each step and name the exact contact that blocks it.
