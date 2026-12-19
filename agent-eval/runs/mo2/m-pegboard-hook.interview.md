# m-pegboard-hook

## Problems

A reviewer found these problems:
- judge: Both pegs are straight with no hook or bend behind the board, so the outward load pulls the top peg out and the hook falls off; Pegs are only 10 mm long and the board sits 2 mm behind the hook, so they barely clear a 6 mm board; The 46 mm arm puts the headband about 27 mm from the board; 80-100 mm ear cups hanging either side would hit the board

## Answer

I'm answering from the file and my earlier reply, without repeating the summary.

**1. What I assumed**
- **Straight pegs:** I knew they hold by friction only, and I said so in my reply. I did not consider a bent or barbed peg or a retaining clip. I assumed pegs in holes were enough, and I never checked pull-out with a load. The top peg is the one that gets pulled outward, as the reviewer says.
- **Peg length:** The pegs run 10 mm behind the plate. I wrote "3–6 mm boards" in my comments, but I never modelled a real board against the plate. I put the ghost board at y -6..-2, with a made-up 2 mm gap behind the plate. That left only about 4 mm of board-plus-slack to work with, and I never checked it against a real board thickness. I also dismissed the W0520 overlap warning as intended instead of fixing the board placement. I did not consider the alternative.
- **Cups hitting the board:** I made a real mistake here. I treated the ear cup's thickness (about 40 mm) as its extent in y. The cups hang either side of the arm with their flat faces toward each other, so their 80–100 mm diameter lies in y and z. A cup centred about 27 mm out reaches back to or past the board. I chose 56 mm of arm without modelling the headphones at all.

**2. Did I see it?**
No. The renders showed a tidy hook and a board, and nothing marked a problem. I did not model the headphones as a `reference` part, although my instructions say to do that for anything the design holds. If I had, the cup would have shown as a gray ghost running into the board. A flush board with real holes would also have shown the peg fit.

**3. Confusing or missing**
- Nothing was misleading. The gap was in what I did, not in the tools.
- The digest says "Not checked: … whether it does its job (write measurable needs as `check` lines)". My two checks, `single_solid` and `min_wall`, passed, which looked complete but covered none of the real requirements. The digest doesn't warn when a hanging design has no load or clearance check.
- There is no standard pegboard reference part with its holes and spacing. I had to invent the board.
- The overlap warning for pegs passing through a board with no holes looks like noise, so it is easy to ignore.

**4. Single most useful change**
A `std.pegboard` reference part with real holes, thickness and 25.4 mm spacing. A hanging design could then be placed `at pegboard.holes`. The build would also warn when a hook or holder has no modelled load or no clearance check against the object it carries.
