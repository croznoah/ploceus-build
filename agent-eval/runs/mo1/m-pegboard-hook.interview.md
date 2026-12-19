# m-pegboard-hook

## Problems

A reviewer found these problems:
- judge: Both pegs are straight with no upward bend or retaining clip, so the headphones' weight on the long arm pulls the top peg out and the hook falls off the board; The 5.9 mm pegs sit loosely in the 6.35 mm holes, so nothing else holds the hook in place

## Answer

1. **What I assumed.**
   - **Retention:** I assumed the hook's own weight would keep it seated, and I treated retention as a limitation to mention in the reply. I did not consider a retention feature. That meant a downturned peg tip, a spring clip, or a peg that angles up. I also did not reason through the load path. The headphones hang on a long arm, so they pull the top peg outward and the bottom peg inward. I only wrote "a hard upward knock could lift it off", which understated this. I should have treated "stays on the board under load" as a requirement and not an afterthought.
   - **Loose pegs:** I chose 5.9 mm in 6.35 mm from the usual rule of 0.2–0.3 mm clearance per side for printed fits. I took that as the right fit and did not ask what the loose fit does to a cantilever. The play lets the hook tilt, and tilting is what pulls the pegs out. I did not consider an interference fit, ribs, or a tapered peg.

2. **Did I see it?** No. The renders showed straight pegs, and I read that as correct. The digest gave no hint, because nothing in the design modelled a pegboard or a load. I had no `reference` pegboard, so there was no fit check. I also wrote no `check moves(hook, load: … at …)`, which the instructions recommend for anything hung. Modelling the board with its holes and running that check would have exposed the problem.

3. **What was confusing or missing.**
   - The prompt's step 1 says to "walk through one use of it" and "what carries load and which way". I read it and still didn't do it for the pull-out case.
   - The `checked:` note says "Not checked: … whether it does its job". It is accurate, but it left me feeling the build was fine.
   - Nothing in the digest or the tool output flagged a cantilevered load on unretained pegs.
   - I didn't load any skills, so I can't say whether the docs cover pegboard hooks or retention.

4. **Single change.** Put a worked example for hung or pegged objects into the prompt and docs. It would show a `reference` pegboard with 6.35 mm holes at 25.4 mm pitch and a `check moves(…, load: …)` line. It would also say that a hook needs a retention feature, because a straight peg with clearance fails under a cantilever load. A stronger version would make the build warn when a part with `hook`-like load has no `moves` check.
