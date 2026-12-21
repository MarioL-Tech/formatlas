//! Synthetic imported assembly. Both levels deliberately use occurrence ID 7.
use super::{parse, text};
use crate::sldasm::{container::Split, graphics::split::decode};
use glam::Vec3;

fn xml(level: usize) -> String {
    let mut files = String::new();
    let mut models = String::new();
    for (i, name) in ["Frame", "Insert", "Wedge"]
        .into_iter()
        .enumerate()
        .skip(level)
    {
        let (kind, ext) = if i == 2 {
            ("PART", "sldprt")
        } else {
            ("ASSEMBLY", "sldasm")
        };
        let id = i + 1;
        files.push_str(&format!(
            r#"<swFile id="1{id}" swPath="{name}.{ext}" swDocType="{kind}"/>"#
        ));
        models.push_str(&format!(r#"<swModel id="{id}" swFileRef="1{id}" swName="{name}" swConfigurationName="Main"
            swConfigurationId="0" swLastModifiedStamp="{id}" swBoundingBox="0 0 0 1 1 1" swAssemblyFeatureEffectedComponents="">"#));
        if let Some(child) = ["Insert", "Wedge"].get(i) {
            models.push_str(&format!(r#"<swReference id="2{id}" swModelRef="{}" swName="{child}" swReferenceNumber="1"
                swID="7" swConfigurationName="Main" swConfigurationId="0" swHidden="NO" swSuppressed="NO"
                swFlexible="NO" swIsVirtualComponent="NO" swExcludeFromBOM="NO"
                swTransform="1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1"/>"#,id+1));
        }
        models.push_str("</swModel>");
    }
    let states = if level == 2 {
        ""
    } else {
        r#"<swDisplayStateList swCompNameList="7,">
        <swDisplayState swDisplayStateName="Shown" swShowState="Yes,"/></swDisplayStateList>"#
    };
    format!(
        r#"<swSolidWorks xmlns="http://www.solidworks.com/sw2003/schema" swVersion="17000">
        <swHeader>{files}</swHeader><swModelList>{models}</swModelList>
        <swConfigurationList><swConfiguration id="30" swModelRef="{}" swID="0" swName="Main"
            swMostRecentConfiguration="YES" swConfigurationNeedsUpdate="NO">{states}</swConfiguration>
        </swConfigurationList></swSolidWorks>"#,
        level + 1
    )
}

fn words(out: &mut Vec<u8>, fields: &[u32]) {
    out.extend(fields.iter().flat_map(|x| x.to_le_bytes()));
}

const PATH: &str = "Insert-1@Frame/Wedge-1@Insert";
fn fixture() -> (Vec<u8>, Split) {
    let mut d = Vec::new();
    words(&mut d, &[2, 1, 1, 2]);
    text(&mut d, PATH);
    words(&mut d, &[3, 0, 0, 0, 0, 11, 12]);
    text(&mut d, "000-000-001");
    words(&mut d, &[0, 1, 13, 14, 15]);

    let mut display = b"\x03\0".to_vec();
    let none = u32::MAX;
    for (i, (tag, path, name, file)) in [
        (
            &b"\xff\xff\x01\0\x1a\0uoTempSubAssemblySHDData_c"[..],
            "Frame",
            "",
            "",
        ),
        (
            &b"\x36\x80"[..],
            "Insert-1@Frame",
            "Insert",
            "Insert.sldasm",
        ),
        (
            &b"\xff\xff\x01\0\x17\0uoTempAssemblySHDData_c"[..],
            PATH,
            "Wedge",
            "Wedge.SLDPRT",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        display.extend(tag);
        text(&mut display, path);
        display.push(0);
        display.extend([0., 0., 0., 1.].into_iter().flat_map(f64::to_le_bytes));
        display.push(0);
        display.extend(
            [0.5, 0.5, 0.5, 1., 1., 1., 0., 0., 0., 0.75f64.sqrt()]
                .into_iter()
                .flat_map(f64::to_le_bytes),
        );
        display.extend([0; 2]);
        text(&mut display, "Main");
        words(&mut display, &[0, i as u32 + 1, 0]);
        text(&mut display, name);
        text(&mut display, file);
        display.extend([0; 32]);
        words(
            &mut display,
            &[
                if i == 0 { none } else { 0 },
                if i == 2 { 33 } else { 1 },
                0,
                0,
                if i == 0 { none } else { 7 },
                none,
                0,
            ],
        );
        for s in ["", "", "", "Main"] {
            text(&mut display, s);
        }
        if i == 2 {
            display.extend([0; 174]);
            words(&mut display, &[13, 14, 15]);
            text(&mut display, "Surface");
        } else {
            display.extend([0; 852]);
            text(&mut display, "Shown");
            display.extend([0; 2]);
            words(&mut display, &[none]);
            if i == 0 {
                words(&mut display, &[0, 0, 0, none, 0]);
            } else {
                display.extend([1, 0]);
            }
        }
    }
    display.extend(b"\xff\xff\x01\0\x14\0uoTempPartTessData_c\x01\0\xff\xff\x01\0\x14\0uoTempBodyTessData_c\x04\0\xff\xff\x01\0\x14\0uoTempFaceTessData_c");
    let mut faces = Vec::new();
    words(&mut faces, &[0, 11, 12, 4]);
    let (o, x, y, z) = (Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z);
    for (i, [a, b, c]) in [[o, y, x], [o, x, z], [o, z, y], [x, y, z]]
        .into_iter()
        .enumerate()
    {
        let id = 40 + i as u32;
        if i > 0 {
            display.extend(b"\x3f\x80");
        }
        words(&mut display, &[1, none]);
        if i == 0 {
            display.extend(b"\x34\x80");
            display.extend([0; 647]);
        } else {
            display.extend(b"\x41\0");
            display.extend([0; 8]);
        }
        words(&mut display, &[1, none, 2, id, 0]);
        text(&mut display, "Face");
        display.extend([0; 8]);
        words(&mut faces, &[1, 1, 1, 0, 0, 1, 0, 0, 0, 0, 4, 8, 2, 1, 3]);
        let normal = (b - a).cross(c - a).normalize();
        for points in [[a, b, c], [normal; 3]] {
            words(&mut faces, &[12, 100, 2, 3]);
            for p in points {
                faces.extend(p.to_array().into_iter().flat_map(f32::to_le_bytes));
            }
        }
        words(
            &mut faces,
            &[4, 8, 2, 4, 0, 0, 0, 0, 4, 8, 2, 1, 4, 1, 8, 2, 4, 0],
        );
        words(&mut faces, &[0, 0, 1]);
        faces.extend([0; 156]);
        words(&mut faces, &[12, 100, 2, 0]);
        if i == 1 {
            words(&mut faces, &[1, 4, 100, 2, 1, 0, 4, 100, 2, 1, 0]);
        } else {
            words(&mut faces, &[0]);
        }
        words(&mut faces, &[0, 0, 0, id]);
        faces.extend([0; 288]);
        words(&mut faces, &[3]);
    }
    display.extend([0; 20]);
    display.extend(b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c");
    words(&mut display, &[1, 0]);
    (
        display,
        Split {
            directory: d,
            faces,
            assembly: "Insert.sldasm".into(),
            part: "Wedge.sldprt".into(),
            child_xml: xml(1).into_bytes(),
            part_xml: xml(2).into_bytes(),
        },
    )
}

#[test]
fn joins_nested_graphics_without_a_measurement_source() {
    let (display, split) = fixture();
    let tree = parse(xml(0).as_bytes()).unwrap();
    let (g, states) = decode(&display, &tree, &split).unwrap();
    assert_eq!(states, vec![("Shown".into(), vec![true])]);
    assert_eq!(g.indices.len(), 12);
    assert_eq!(g.components.len(), 3);
    assert_eq!(g.components[0].name, "Frame");
    for (i, row) in tree.rows.iter().enumerate() {
        assert_eq!(g.components[i + 1].depth, row.depth + 1);
        assert_eq!(g.components[i + 1].name, row.name);
    }
    assert!(g.components.iter().all(|c| c.indices == (0..12)));
    assert!(g.measure_source.is_none());
}

#[test]
fn rejects_stale_hidden_displaced_or_mismatched_imports() {
    let (display, mut split) = fixture();
    for (from, to) in [
        ("Yes,", "No,"),
        ("7,", "8,"),
        ("swFlexible=\"NO\"", "swFlexible=\"YES\""),
        ("0 0 0 1\"/>", "1 0 0 1\"/>"),
    ] {
        let tree = parse(xml(0).replacen(from, to, 1).as_bytes()).unwrap();
        assert_eq!(tree.rows.len(), 2);
        assert!(decode(&display, &tree, &split).is_none(), "{from}");
    }
    let tree = parse(xml(0).as_bytes()).unwrap();
    split.child_xml = xml(1).replace("Yes,", "No,").into_bytes();
    assert!(decode(&display, &tree, &split).is_none());
    split.child_xml = xml(1).into_bytes();
    split.part_xml = xml(2).replace("Stamp=\"3\"", "Stamp=\"4\"").into_bytes();
    assert!(decode(&display, &tree, &split).is_none());
}

#[test]
fn rejects_broken_directory_tables_and_seams() {
    let (display, mut split) = fixture();
    let tree = parse(xml(0).as_bytes()).unwrap();
    for index in [0, 20, split.directory.len() - 1] {
        split.directory[index] ^= 1;
        assert!(decode(&display, &tree, &split).is_none());
        split.directory[index] ^= 1;
    }
    for index in [4, 12, 24, 56, 16 + 236 + 200, split.faces.len() - 1] {
        split.faces[index] ^= 1;
        assert!(decode(&display, &tree, &split).is_none(), "{index}");
        split.faces[index] ^= 1;
    }
    for n in [0, display.len() / 2, display.len() - 1] {
        assert!(decode(&display[..n], &tree, &split).is_none());
    }
    // Endpoints 8 nm apart compare equal, but their display positions are
    // not moved. A 20 nm crack fails even though the box still matches.
    split.faces[92..96].copy_from_slice(&8e-9f32.to_le_bytes());
    assert!(decode(&display, &tree, &split).is_some());
    split.faces[92..96].copy_from_slice(&2e-8f32.to_le_bytes());
    assert!(decode(&display, &tree, &split).is_none());
}
