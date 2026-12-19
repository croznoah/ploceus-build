# Panda form studies

Each of these small scripts demonstrates one construction principle. The CLI embeds them at build time. Ask for two related examples with `target/release/panda inspire "cat phone stand" refs.png`. It prints the source and draws the solids above their front and right silhouettes. Each column is fitted independently.

![Twelve studies in alphabetical order](library.jpg)

| Study | Try this | What to resolve in a product |
|---|---|---|
| [Arc](arc.panda) | A spline between two straight mounting surfaces | Fasteners, loads, print direction |
| [Bridge](bridge.panda) | A constant section swept through two bends | Finger clearance and screw engagement |
| [Fin](fin.panda) | Two cradles cut across a rising wave | Fit and access for the objects held |
| [Island](island.panda) | Concentrate height under one interface | Device sizes, sockets and cable exits |
| [Lantern](lantern.panda) | Shift a loft's waist and mouth off axis | Mounting and thermal requirements |
| [Pebble](pebble.panda) | A revolved spline and a narrow foot | Stability under load |
| [Pod](pod.panda) | Recess a thin band to separate two volumes | Split, hollow and fasten the housing |
| [Ribbon](ribbon.panda) | Fold one side profile around an open space | Actual device angle, screen and plug |
| [Spool](spool.panda) | Flare a turning surface away from the panel | Bore fit and torque transfer |
| [Sprout](sprout.panda) | Make the ears part of the silhouette | Drainage and saucer for a live plant |
| [Vent](vent.panda) | Group capsule slots in a broad margin | Airflow and panel attachment |
| [Vessel](vessel.panda) | Hollow a rounded rectangular loft | Capacity and watertightness |

## Worked examples with devices

[Kitten](kitten.panda) keeps the face below the screen. Its apron carries the eyes, whiskers and ears. A separate tapered support carries the phone. The plug runs through the seat to an open cable exit. The script checks visibility, stability, plug clearance, wall thickness, exit width and solid count for the modeled phone.

![Kitten phone stand](kitten.jpg)

[Terrace](terrace.panda) uses matched cradles with rounded cutaways. Cable channels open underneath, so the plugs can be laid in. Two device references exercise plug access, visibility and stability. This example and Kitten were developed from benchmark failures. Treat those prompts as practice cases when measuring generalization.

![Two-device dock](terrace.jpg)

To add a study, supply a parameter, a design explanation and a measurable check. Register its filename and search tags in [design.rs](../../crates/panda-cli/src/design.rs). Run `cargo test -p panda-cli design::tests`. Preview both ends of the parameter range before adopting it.

The studies illustrate shapes. They have no load, electrical, thermal or print certification.
