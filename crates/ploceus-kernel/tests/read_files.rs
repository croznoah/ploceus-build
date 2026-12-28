//! CAD files of every kind Ploceus reads. `tests/cad` holds the same shapes as OpenCascade
//! writes them (BREP, and IGES as loose faces, as solids and in inches), which must come back
//! with OpenCascade's volumes; the rest is written here.

use ploceus_kernel::read::{Asked, Format, read};
use ploceus_kernel::step_read::Imported;
use ploceus_kernel::topo::Body;
use ploceus_kernel::{KernelError, mass_props};
use std::f64::consts::PI;
use std::path::Path;

fn file(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cad").join(name)).unwrap()
}

fn get(name: &str, bytes: &[u8], asked: Asked) -> Result<Imported, KernelError> {
    read(Format::of(name).unwrap(), bytes, &asked)
}

fn sound(name: &str, i: &Imported, volume: f64, within: f64) {
    assert!(i.skipped.is_empty(), "{name}: skipped {:?}", i.skipped.iter().map(|s| s.why.to_string()).collect::<Vec<_>>());
    let v = mass_props(&i.body).volume;
    assert!((v - volume).abs() <= within * volume, "{name}: volume {v}, want {volume}");
    let r = ploceus_kernel::check::check(&i.body);
    assert!(r.is_valid(), "{name}: {:?}", r.problems);
}

const VOLUMES: [(&str, f64); 9] = [
    ("plate", 17625.473031928967),
    ("rounded", 14235.185789489238),
    ("all_round", 13802.654703996952),
    ("bracket", 12357.300918301273),
    ("ball", 4188.790204786392),
    ("ring", 9869.604401089357),
    ("tilted", 5717.2566611769225),
    ("hollow", 7095.221315766138),
    ("vase", 11553.298681799453),
];

#[test]
fn opencascade_shapes_come_back_from_brep_and_iges() {
    let mut seen = 0;
    for e in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cad")).unwrap() {
        let name = e.unwrap().file_name().into_string().unwrap();
        if !matches!(Format::of(&name), Some(Format::Brep | Format::Iges)) {
            continue;
        }
        seen += 1;
        let want = VOLUMES.iter().find(|v| name.starts_with(&format!("{}.", v.0))).unwrap().1;
        let i = get(&name, &file(&name), Asked::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(i.solids, 1, "{name}");
        sound(&name, &i, want, 1e-5);
    }
    assert!(seen >= 13, "only {seen}");
}

#[test]
fn a_mesh_of_a_plate_has_round_holes_again() {
    let i = get("plate.stl", &file("plate.stl"), Asked::default()).unwrap();
    sound("plate", &i, VOLUMES[0].1, 1e-6);
    // Six sides, four bolt holes, a countersink, and a pocket's wall and floor.
    assert_eq!(i.body.faces.len(), 13);
}

#[test]
fn a_mesh_with_no_unit_takes_the_one_it_is_given() {
    let i = get("rounded.stl", &file("rounded.stl"), Asked { unit: Some(25.4), ..Asked::default() }).unwrap();
    sound("rounded", &i, VOLUMES[1].1 * 25.4f64.powi(3), 1e-3);
}

/// The corners and sides of a box, as four-cornered faces.
fn cube(x: f64, y: f64, z: f64) -> (Vec<[f64; 3]>, [[usize; 4]; 6]) {
    let c = (0..8).map(|i| [if i & 1 > 0 { x } else { 0.0 }, if i & 2 > 0 { y } else { 0.0 }, if i & 4 > 0 { z } else { 0.0 }]).collect();
    (c, [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]])
}

#[test]
fn obj_ply_amf_and_3mf_boxes() {
    let (p, f) = cube(10.0, 20.0, 5.0);
    let tris: Vec<[usize; 3]> = f.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
    let mut obj = String::from("# a box\no lid\n");
    p.iter().for_each(|c| obj += &format!("v {} {} {}\n", c[0], c[1], c[2]));
    f.iter().for_each(|q| obj += &format!("f {}/1 {}/1 {}/1 {}/1\n", q[0] + 1, q[1] + 1, q[2] + 1, q[3] + 1));
    let mut ply = String::from("ply\nformat ascii 1.0\nelement vertex 8\nproperty float x\nproperty float y\nproperty float z\nelement face 6\nproperty list uchar int vertex_indices\nend_header\n");
    p.iter().for_each(|c| ply += &format!("{} {} {}\n", c[0], c[1], c[2]));
    f.iter().for_each(|q| ply += &format!("4 {} {} {} {}\n", q[0], q[1], q[2], q[3]));
    let amf = format!(
        "<?xml version=\"1.0\"?><amf unit=\"inch\"><object id=\"1\"><mesh><vertices>{}</vertices><volume>{}</volume></mesh></object></amf>",
        p.iter().map(|c| format!("<vertex><coordinates><x>{}</x><y>{}</y><z>{}</z></coordinates></vertex>", c[0], c[1], c[2])).collect::<String>(),
        tris.iter().map(|t| format!("<triangle><v1>{}</v1><v2>{}</v2><v3>{}</v3></triangle>", t[0], t[1], t[2])).collect::<String>(),
    );
    let model = format!(
        "<?xml version=\"1.0\"?><model unit=\"millimeter\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"><resources><object id=\"7\" name=\"foot\" type=\"model\"><mesh><vertices>{}</vertices><triangles>{}</triangles></mesh></object></resources><build><item objectid=\"7\"/><item objectid=\"7\" transform=\"1 0 0 0 1 0 0 0 1 50 0 0\"/></build></model>",
        p.iter().map(|c| format!("<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", c[0], c[1], c[2])).collect::<String>(),
        tris.iter().map(|t| format!("<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", t[0], t[1], t[2])).collect::<String>(),
    );
    let three = zip(&[("3D/3dmodel.model", model.as_bytes())]);
    for (name, bytes, n, volume) in [
        ("box.obj", obj.as_bytes(), 1, 1000.0),
        ("box.ply", ply.as_bytes(), 1, 1000.0),
        ("box.amf", amf.as_bytes(), 1, 1000.0 * 25.4f64.powi(3)),
        ("box.3mf", three.as_slice(), 2, 2000.0),
    ] {
        let i = get(name, bytes, Asked::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!((i.solids, i.body.faces.len()), (n, 6 * n), "{name}");
        sound(name, &i, volume, 1e-6);
    }
    let i = get("box.3mf", &three, Asked::default()).unwrap();
    assert!(i.parts.iter().all(|p| p.name == "foot"));
}

#[test]
fn a_mesh_with_a_hole_in_it_is_refused() {
    let (p, f) = cube(10.0, 20.0, 5.0);
    let mut obj = String::new();
    p.iter().for_each(|c| obj += &format!("v {} {} {}\n", c[0], c[1], c[2]));
    // Two sides that meet are missing: no flat cap closes it.
    f[..3].iter().chain(&f[4..5]).for_each(|q| obj += &format!("f {} {} {} {}\n", q[0] + 1, q[1] + 1, q[2] + 1, q[3] + 1));
    match get("box.obj", obj.as_bytes(), Asked::default()) {
        Err(e) => assert!(e.hint.is_some(), "{e}"),
        Ok(i) => assert!(!i.skipped.is_empty(), "read as {} faces", i.body.faces.len()),
    }
}

const DXF: &str = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nHOLE\n10\n0\n20\n0\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n2\n0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n";

/// A slot 40 by 10 with round ends, and two holes put in by a block.
fn slot() -> String {
    let mut s = String::from(DXF);
    s += "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n30\n20\n0\n42\n1\n10\n30\n20\n10\n10\n0\n20\n10\n42\n1\n";
    s += "0\nINSERT\n8\n0\n2\nHOLE\n10\n5\n20\n5\n0\nINSERT\n8\n0\n2\nHOLE\n10\n25\n20\n5\n";
    s + "0\nENDSEC\n0\nEOF\n"
}

#[test]
fn a_dxf_outline_is_a_plate_with_its_holes() {
    let s = slot();
    let e = get("slot.dxf", s.as_bytes(), Asked::default()).err().unwrap();
    assert!(e.message.contains("thick"), "{e}");
    let i = get("slot.dxf", s.as_bytes(), Asked { thick: Some(3.0), ..Asked::default() }).unwrap();
    assert_eq!(i.solids, 1);
    sound("slot", &i, 3.0 * (300.0 + PI * 25.0 - 2.0 * PI * 4.0), 1e-9);
}

#[test]
fn dxf_lines_and_arcs_join_in_any_order() {
    // A quarter disc: two lines and an arc, the lines out of order and one the wrong way.
    let s = format!("{DXF}0\nLINE\n10\n0\n20\n20\n11\n0\n21\n0\n0\nARC\n10\n0\n20\n0\n40\n20\n50\n0\n51\n90\n0\nLINE\n10\n20\n20\n0\n11\n0\n21\n0\n0\nENDSEC\n0\nEOF\n");
    let i = get("q.dxf", s.as_bytes(), Asked { thick: Some(2.0), ..Asked::default() }).unwrap();
    sound("quarter", &i, 2.0 * PI * 100.0, 1e-9);
    let open = s.replace("51\n90", "51\n80");
    let e = get("q.dxf", open.as_bytes(), Asked { thick: Some(2.0), ..Asked::default() }).err().unwrap();
    assert!(e.message.contains("do not join up"), "{e}");
}

/// A zip of files as they are.
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut dir) = (vec![], vec![]);
    let crc = |b: &[u8]| !b.iter().fold(!0u32, |c, x| (0..8).fold(c ^ *x as u32, |c, _| if c & 1 > 0 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }));
    for (n, b) in files {
        let at = out.len() as u32;
        let mut h = vec![];
        h.extend([20u16, 0, 0, 0, 0].iter().flat_map(|x| x.to_le_bytes()));
        h.extend([crc(b), b.len() as u32, b.len() as u32].iter().flat_map(|x| x.to_le_bytes()));
        h.extend([n.len() as u16, 0].iter().flat_map(|x| x.to_le_bytes()));
        out.extend(b"PK\x03\x04");
        out.extend(&h);
        out.extend(n.as_bytes());
        out.extend(*b);
        dir.extend(b"PK\x01\x02\x14\x00");
        dir.extend(&h);
        dir.extend([0u8; 10]);
        dir.extend(at.to_le_bytes());
        dir.extend(n.as_bytes());
    }
    let (at, n) = (out.len() as u32, files.len() as u16);
    out.extend(&dir);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([n, n].iter().flat_map(|x| x.to_le_bytes()));
    out.extend([dir.len() as u32, at].iter().flat_map(|x| x.to_le_bytes()));
    out.extend([0u8; 2]);
    out
}

fn place(x: f64) -> String {
    format!("<Property name=\"Placement\" type=\"App::PropertyPlacement\"><PropertyPlacement Px=\"{x}\" Py=\"0\" Pz=\"0\" Q0=\"0\" Q1=\"0\" Q2=\"0\" Q3=\"1\"/></Property>")
}

#[test]
fn a_freecad_file_brings_what_its_tree_shows() {
    let label = |l: &str| format!("<Property name=\"Label\" type=\"App::PropertyString\"><String value=\"{l}\"/></Property>");
    let shape = |f: &str| format!("<Property name=\"Shape\" type=\"Part::PropertyPartShape\"><Part file=\"{f}\"/></Property>");
    let object = |n: &str, p: String| format!("<Object name=\"{n}\"><Properties Count=\"3\">{p}</Properties></Object>");
    let doc = format!(
        "<?xml version='1.0' encoding='utf-8'?><Document SchemaVersion=\"4\"><Objects Count=\"5\"><Object type=\"App::Part\" name=\"Part\"/><Object type=\"PartDesign::Body\" name=\"Body\"/><Object type=\"Part::Feature\" name=\"Old\"/><Object type=\"App::Link\" name=\"Link\"/><Object type=\"Part::Feature\" name=\"Ring\"/></Objects><ObjectData Count=\"5\">{}{}{}{}{}</ObjectData></Document>",
        object("Part", label("Stand") + &place(100.0) + "<Property name=\"Group\" type=\"App::PropertyLinkList\"><LinkList count=\"1\"><Link value=\"Body\"/></LinkList></Property>"),
        object("Body", label("Base &amp; top") + &place(0.0) + &shape("PartShape.brp")),
        object("Old", label("Old") + &place(0.0) + &shape("PartShape.brp")),
        object("Link", label("Second") + &place(300.0).replace("\"Placement\"", "\"LinkPlacement\"") + "<Property name=\"LinkedObject\" type=\"App::PropertyXLink\"><XLink file=\"\" stamp=\"\" name=\"Body\"/></Property>"),
        object("Ring", label("Ring") + &place(0.0) + &shape("PartShape1.brp")),
    );
    let view = |n: &str, on: bool, more: &str| format!("<ViewProvider name=\"{n}\"><Properties Count=\"1\"><Property name=\"Visibility\" type=\"App::PropertyBool\"><Bool value=\"{on}\"/></Property>{more}</Properties></ViewProvider>");
    let red = "<Property name=\"ShapeColor\" type=\"App::PropertyColor\"><PropertyColor value=\"4278190335\"/></Property>";
    let gui = format!("<?xml version='1.0'?><Document><ViewProviderData Count=\"5\">{}{}{}{}{}</ViewProviderData></Document>", view("Part", true, ""), view("Body", true, red), view("Old", false, ""), view("Link", true, ""), view("Ring", true, ""));
    let (tilted, ring) = (file("tilted.brep"), file("ring.brep"));
    let f = zip(&[("Document.xml", doc.as_bytes()), ("GuiDocument.xml", gui.as_bytes()), ("PartShape.brp", &tilted), ("PartShape1.brp", &ring)]);
    let i = get("stand.FCStd", &f, Asked::default()).unwrap();
    sound("stand", &i, 2.0 * VOLUMES[6].1 + VOLUMES[5].1, 1e-5);
    let x = |b: &Body| mass_props(b).centroid.x;
    let base = get("tilted.brep", &tilted, Asked::default()).unwrap();
    let mut at: Vec<(String, Vec<String>, f64)> = i.parts.iter().map(|p| (p.name.clone(), p.within.clone(), (x(&p.body) - x(&base.body)).round())).collect();
    at.retain(|a| a.0 != "Ring");
    at.sort_by(|a, b| a.2.total_cmp(&b.2));
    assert_eq!(at[0], ("Base & top".into(), vec!["Stand".into()], 100.0));
    assert_eq!(at[1].2, 300.0);
    let red = i.parts.iter().find(|p| p.name == "Base & top").unwrap().colour.unwrap();
    assert!(red[0] > 0.99 && red[1] < 0.01, "{red:?}");
}

#[test]
fn what_is_not_the_kind_of_file_it_is_named_is_said_so() {
    for name in ["a.igs", "a.brep", "a.FCStd", "a.dxf", "a.stl", "a.3mf", "a.obj", "a.ply", "a.amf", "a.step"] {
        for junk in [&b""[..], b"hello\nthere\n", &[0u8, 255, 3, 9, 200, 0, 0, 1]] {
            let e = get(name, junk, Asked { thick: Some(1.0), ..Asked::default() }).err().unwrap_or_else(|| panic!("{name} read {junk:?}"));
            assert!(!e.message.is_empty());
        }
    }
    // Cut short anywhere, a file is refused or read as less, never a crash.
    for name in ["tilted.brep", "ball.faces.igs", "rounded.stl"] {
        let b = file(name);
        for k in 1..40 {
            let _ = get(name, &b[..b.len() * k / 40], Asked::default());
        }
    }
}

/// A quarter of a ball whose round face is an arc turned about the x axis: which way that
/// surface looks depends on the way the arc runs and the half of the circle it is on.
#[test]
fn a_swept_ball_faces_the_way_its_arc_says() {
    let ball = |arc: &str, same: &str| {
        format!(
            "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n\
             #1=CARTESIAN_POINT('',(0.,0.,0.));\n#2=DIRECTION('',(0.,0.,1.));\n#3=DIRECTION('',(1.,0.,0.));\n#4=DIRECTION('',(0.,-1.,0.));\n\
             #5=AXIS2_PLACEMENT_3D('',#1,#2,#3);\n#6=AXIS2_PLACEMENT_3D('',#1,#4,#3);\n#7=CIRCLE('',#5,10.);\n#8=CIRCLE('',#6,10.);\n\
             #9=CARTESIAN_POINT('',(10.,0.,0.));\n#10=CARTESIAN_POINT('',(-10.,0.,0.));\n#11=VERTEX_POINT('',#9);\n#12=VERTEX_POINT('',#10);\n\
             #13=VECTOR('',#3,1.);\n#14=LINE('',#1,#13);\n\
             #15=EDGE_CURVE('',#12,#11,#14,.T.);\n#16=EDGE_CURVE('',#11,#12,#7,.T.);\n#17=EDGE_CURVE('',#11,#12,#8,.T.);\n\
             #20=ORIENTED_EDGE('',*,*,#15,.F.);\n#21=ORIENTED_EDGE('',*,*,#16,.F.);\n#22=EDGE_LOOP('',(#20,#21));\n#23=FACE_OUTER_BOUND('',#22,.T.);\n#24=PLANE('',#5);\n#25=ADVANCED_FACE('',(#23),#24,.F.);\n\
             #30=ORIENTED_EDGE('',*,*,#15,.T.);\n#31=ORIENTED_EDGE('',*,*,#17,.T.);\n#32=EDGE_LOOP('',(#30,#31));\n#33=FACE_OUTER_BOUND('',#32,.T.);\n#34=PLANE('',#6);\n#35=ADVANCED_FACE('',(#33),#34,.T.);\n\
             #40=ORIENTED_EDGE('',*,*,#16,.T.);\n#41=ORIENTED_EDGE('',*,*,#17,.F.);\n#42=EDGE_LOOP('',(#40,#41));\n#43=FACE_OUTER_BOUND('',#42,.T.);\n\
             #44=AXIS1_PLACEMENT('',#1,#3);\n#45={arc};\n#46=SURFACE_OF_REVOLUTION('',#45,#44);\n#47=ADVANCED_FACE('',(#43),#46,{same});\n\
             #50=CLOSED_SHELL('',(#25,#35,#47));\n#51=MANIFOLD_SOLID_BREP('',#50);\nENDSEC;\nEND-ISO-10303-21;\n"
        )
    };
    let trimmed = |a: f64, b: f64, on: &str| format!("TRIMMED_CURVE('',#7,(PARAMETER_VALUE({a:?})),(PARAMETER_VALUE({b:?})),{on},.PARAMETER.)");
    for (arc, same) in [
        (trimmed(0.0, PI, ".T."), ".F."),
        (trimmed(PI, 2.0 * PI, ".T."), ".T."),
        (trimmed(0.0, PI, ".F."), ".F."),
        (trimmed(PI, 0.0, ".F."), ".T."),
    ] {
        let i = get("ball.step", ball(&arc, same).as_bytes(), Asked::default()).unwrap_or_else(|e| panic!("{arc}: {e}"));
        sound(&arc, &i, PI * 1000.0 / 3.0, 1e-9);
    }
}

fn step_of(bodies: &[(&str, &Body)]) -> String {
    let parts: Vec<_> = bodies.iter().map(|(name, body)| ploceus_kernel::step::StepPart { name, body, colour: None }).collect();
    ploceus_kernel::step::step_string("set", &parts)
}

/// The number of the product definition of a part.
fn definition(text: &str, name: &str) -> u32 {
    let id = |l: &str| l.split('=').next().unwrap().trim().trim_start_matches('#').parse::<u32>().unwrap();
    let text = text.replace(" = ", "=");
    let find = |what: &str, has: &str| text.lines().find(|l| l.contains(what) && l.contains(has)).map(id).unwrap_or_else(|| panic!("no {what} with {has}"));
    let product = find("=PRODUCT(", &format!("'{name}'"));
    let formation = find("PRODUCT_DEFINITION_FORMATION", &format!("#{product})"));
    find("=PRODUCT_DEFINITION(", &format!("#{formation},"))
}

#[test]
fn a_step_file_says_what_its_parts_are_made_of() {
    let b = get("tilted.brep", &file("tilted.brep"), Asked::default()).unwrap().body;
    let text = step_of(&[("arm", &b), ("pin", &b.placed(&ploceus_geom::Frame { origin: ploceus_geom::v3(200.0, 0.0, 0.0), ..ploceus_geom::Frame::WORLD }))]);
    let d = definition(&text, "arm");
    let more = format!(
        "#9001=DESCRIPTIVE_REPRESENTATION_ITEM('Aluminium 6061','Aluminium 6061');\n#9002=REPRESENTATION('material name',(#9001),$);\n#9003=PROPERTY_DEFINITION('material property','material name',#{d});\n#9004=PROPERTY_DEFINITION_REPRESENTATION(#9003,#9002);\n\
         #9005=MEASURE_REPRESENTATION_ITEM('density measure',POSITIVE_RATIO_MEASURE(2.7),$);\n#9006=REPRESENTATION('density',(#9005),$);\n#9007=PROPERTY_DEFINITION('material property','density',#{d});\n#9008=PROPERTY_DEFINITION_REPRESENTATION(#9007,#9006);\n"
    );
    let at = text.rfind("ENDSEC;").unwrap();
    // (Long strings are cut across lines by some writers.)
    let text = format!("{}{}{}", &text[..at], more, &text[at..]).replacen("'Aluminium 6061',", "'Alumin\nium 6061',", 1);
    let i = get("set.step", text.as_bytes(), Asked::default()).unwrap();
    let of = |n: &str| i.parts.iter().find(|p| p.name == n).unwrap();
    assert_eq!((of("arm").material.as_deref(), of("arm").density), (Some("Aluminium 6061"), Some(2.7)));
    assert_eq!((of("pin").material.as_deref(), of("pin").density), (None, None));
}

#[test]
fn one_bad_solid_does_not_lose_the_rest() {
    let b = get("tilted.brep", &file("tilted.brep"), Asked::default()).unwrap().body;
    let far = b.placed(&ploceus_geom::Frame { origin: ploceus_geom::v3(200.0, 0.0, 0.0), ..ploceus_geom::Frame::WORLD });
    let text = step_of(&[("good", &b), ("bad", &far)]);
    // Take a face off the second shell.
    let at = text.rfind("CLOSED_SHELL('',(").unwrap() + "CLOSED_SHELL('',(".len();
    let comma = at + text[at..].find(',').unwrap() + 1;
    let text = format!("{}{}", &text[..at], &text[comma..]);
    let i = get("set.step", text.as_bytes(), Asked::default()).unwrap();
    assert_eq!((i.parts.len(), i.parts[0].name.as_str(), i.parts[0].number), (1, "good", 1));
    assert_eq!((i.skipped.len(), i.skipped[0].name.as_str(), i.skipped[0].number), (1, "bad", 2));
    assert!((mass_props(&i.body).volume - VOLUMES[6].1).abs() < 1e-3);
}
