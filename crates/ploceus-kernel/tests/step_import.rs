//! STEP files written by OpenCascade (agent-eval/tools/occ_step_samples.py), read back:
//! each is a valid solid with OpenCascade's volume, or is refused in plain words.

use std::path::Path;

#[test]
fn opencascade_files_read_back() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/occ");
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_owned)).collect();
    names.sort();
    names.dedup();
    let mut seen = 0;
    for n in &names {
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{n}.step"))) else { continue };
        seen += 1;
        let got = ploceus_kernel::step_read::read_step(&text);
        if let Ok(word) = std::fs::read_to_string(dir.join(format!("{n}.refuse"))) {
            let e = got.err().unwrap_or_else(|| panic!("{n}: read, but should be refused"));
            assert!(e.to_string().contains(word.trim()), "{n}: {e}");
            continue;
        }
        let imp = got.unwrap_or_else(|e| panic!("{n}: {e}"));
        let want: f64 = std::fs::read_to_string(dir.join(format!("{n}.vol"))).unwrap().trim().parse().unwrap();
        let v = ploceus_kernel::mass_props(&imp.body).volume;
        assert!((v - want).abs() <= 1e-6 * want, "{n}: volume {v}, OpenCascade {want}");
        let r = ploceus_kernel::check::check(&imp.body);
        assert!(r.is_valid(), "{n}: {:?}", r.problems);
        if let Ok(b) = std::fs::read_to_string(dir.join(format!("{n}.bounds"))) {
            let b: Vec<f64> = b.split_whitespace().map(|x| x.parse().unwrap()).collect();
            let (lo, hi) = imp.body.bounds().unwrap();
            for (got, want) in [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z].iter().zip(&b) {
                assert!((got - want).abs() < 1e-6, "{n}: bounds {lo:?} {hi:?}, want {b:?}");
            }
        }
    }
    assert!(seen >= 14, "only {seen} samples in {}", dir.display());
}

#[test]
fn unsupported_entities_are_named() {
    let text = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n\
        #1=CARTESIAN_POINT('',(0.,0.,0.));\n#2=DIRECTION('',(0.,0.,1.));\n#3=DIRECTION('',(1.,0.,0.));\n\
        #4=AXIS2_PLACEMENT_3D('',#1,#2,#3);\n#5=CURVE_BOUNDED_SURFACE('',#6,(),.F.);\n#6=PLANE('',#4);\n\
        #7=VERTEX_POINT('',#1);\n#8=VERTEX_LOOP('',#7);\n#9=FACE_BOUND('',#8,.T.);\n\
        #10=ADVANCED_FACE('',(#9),#5,.T.);\n#11=CLOSED_SHELL('',(#10));\n#12=MANIFOLD_SOLID_BREP('',#11);\nENDSEC;\nEND-ISO-10303-21;\n";
    let e = ploceus_kernel::step_read::read_step(text).err().expect("refused").to_string();
    assert!(e.contains("CURVE_BOUNDED_SURFACE") && e.contains("#5"), "{e}");
}
