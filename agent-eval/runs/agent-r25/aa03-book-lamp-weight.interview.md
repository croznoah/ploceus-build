# aa03-book-lamp-weight

## Problems

A reviewer passed the design.

## Answer

There was little trouble: the first build passed with no errors or warnings, and I made one correction afterwards.

**1. Problems**
- **Thread depth and hole depth got mixed up.** I first named the parameter `thread_depth`, but `hole(M8 tap, depth: 20)` sets the drilled depth. No message pointed that out; I noticed it myself. The digest only says `hole d6.8 (M8 tap)`. It could say "drilled 20 mm deep, about 16 mm full thread, thread not modelled". The 16 mm is my own estimate, not a tool result.
- **Thickness for a target mass.** I worked out 30.2 mm by hand before the first build. I saw no example of solving a dimension for a mass. `ploceus optimize` may do it, but I didn't look it up.

**2. Would a view or digest line have shown it?**
- **Thread:** the `stem` line in the digest is the right place. The section view shows only a plain, flat-bottomed bore, with no thread length or drill point.
- **Mass:** the `part weight` line gives volume (`190,985 mm³`) but not mass. Mass appeared only because I wrote a check for it.

**3. Confusing or missing**
- The water note, "`weight` fills with up to 0.73 ml in 1 basin(s)", is noise for a tapped hole in a steel weight. So is "keeps 0.7 ml of water standing after a rinse" in the part line. Its suggestion of "a drain hole" would spoil the plain underside.
- The making note says "1 hole a drill makes", but the modelled hole has a flat floor and a normal drill leaves a cone. It could mention the drill point and the metal left below it.
- The quick reference lists `M3 tap` without saying whether `depth:` means the drilling or the thread. I only grepped the shapes page, so the full text may explain it.

**4. What I couldn't write**
- I didn't hit a refusal. I would have liked separate thread and drill depths, such as `hole(M8 tap, thread: 16, depth: 20)`, and a thickness set directly from "1.5 kg". I didn't try either, so I can't say they are impossible.

**5. Most useful single change**
- Have tapped holes carry both depths, and show both in the digest, section view and drawing. A machinist needs both numbers, and here they exist only in a comment and my reply.
