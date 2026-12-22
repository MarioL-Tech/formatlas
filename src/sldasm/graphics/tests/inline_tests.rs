//! Two inline tetrahedra and another placement of the second.
use super::{parse, pose, text};
use crate::sldasm::{container::Stamps, graphics::inline::decode};
use glam::Vec3;

fn xml() -> String {
    let mut refs = String::new();
    for (x, (model, name, number)) in [(5, "Base", 1), (6, "Tip", 1), (6, "Tip", 2)]
        .into_iter()
        .enumerate()
    {
        let id = x + 1;
        refs.push_str(&format!(r#"<swReference id="2{id}" swModelRef="{model}" swName="{name}" swReferenceNumber="{number}"
            swID="{id}" swConfigurationName="Main" swConfigurationId="0"
            swHidden="NO" swSuppressed="NO" swFlexible="NO" swIsVirtualComponent="NO" swExcludeFromBOM="NO"
            swTransform="1 0 0 0 0 1 0 0 0 0 1 0 {x} 0 0 1"/>"#));
    }
    format!(
        r#"<swSolidWorks xmlns="http://www.solidworks.com/sw2003/schema" swVersion="11000">
    <swHeader><swFile id="1" swPath="Grid.sldasm" swCreationTime="8" swDocType="ASSEMBLY"/>
    <swFile id="2" swPath="Base.sldprt" swCreationTime="9" swDocType="PART"/>
    <swFile id="3" swPath="Tip.sldprt" swCreationTime="10" swDocType="PART"/></swHeader>
    <swModelList><swModel id="4" swFileRef="1" swName="Grid" swConfigurationName="Main" swConfigurationId="0"
        swLastModifiedStamp="41" swBoundingBox="0 0 0 3 1 1" swAssemblyFeatureEffectedComponents="">{refs}</swModel>
    <swModel id="5" swFileRef="2" swName="Base" swConfigurationName="Main" swConfigurationId="0"
        swLastModifiedStamp="42" swBoundingBox="0 0 0 1 1 1"/>
    <swModel id="6" swFileRef="3" swName="Tip" swConfigurationName="Main" swConfigurationId="0"
        swLastModifiedStamp="43" swBoundingBox="0 0 0 1 1 1"/></swModelList>
    <swConfigurationList><swConfiguration id="7" swModelRef="4" swName="Main" swID="0" swReference="Grid"
        swMostRecentConfiguration="YES" swConfigurationNeedsUpdate="NO" swLinkDS="View,">
        <swDisplayStateList swCompNameList="2,3,1,"><swDisplayState swDisplayStateName="View" swShowState="Yes,Yes,Yes,"/>
        </swDisplayStateList></swConfiguration></swConfigurationList></swSolidWorks>"#
    )
}

fn words(b: &mut Vec<u8>, values: &[u32]) {
    b.extend(values.iter().flat_map(|x| x.to_le_bytes()));
}

const NONE: u32 = u32::MAX;

fn tetra(b: &mut Vec<u8>, first: bool, version: u32) {
    let compact = version != 11000;
    let list = version == 10000;
    if compact {
        b.extend([0x37 + u8::from(list), 0x80, 1, 0]);
        if first {
            b.extend(b"\xff\xff\x01\0\x14\0uoTempBodyTessData_c\x04\0");
        } else {
            b.extend([0x3b + u8::from(list), 0x80, 4, 0]);
        }
    } else if first {
        b.extend(b"\xff\xff\x01\0\x14\0uoTempPartTessData_c\x01\0\xff\xff\x01\0\x14\0uoTempBodyTessData_c\x04\0");
    } else {
        b.extend(b"\x3a\x80\x01\0\x3c\x80\x04\0");
    }
    let (o, x, y, z) = (Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z);
    for (i, [a, c, d]) in [[o, y, x], [o, x, z], [o, z, y], [x, y, z]]
        .into_iter()
        .enumerate()
    {
        if i == 0 && first {
            b.extend(b"\xff\xff\x01\0\x14\0uoTempFaceTessData_c");
        } else if version == 9000 {
            b.extend(b"\x3d\x80");
        } else {
            b.extend(b"\x3e\x80");
        }
        let key = i as u32 + 10;
        words(b, &[1, 1, 4, 8, 2, 1, 3]);
        let normal = (c - a).cross(d - a).normalize();
        for points in [[a, c, d], [normal; 3]] {
            words(b, &[12, 100, 2, 3]);
            for p in points {
                b.extend(p.to_array().into_iter().flat_map(f32::to_le_bytes));
            }
        }
        words(
            b,
            &[
                4, 8, 2, 4, 0, 0, 0, 0, 4, 8, 2, 1, 4, 1, 8, 2, 4, 0, 0, 0, 1,
            ],
        );
        let high = a.max(c).max(d).as_dvec3();
        for p in [high * 0.5, high, glam::DVec3::ZERO] {
            b.extend(p.to_array().into_iter().flat_map(f64::to_le_bytes));
        }
        b.extend((high.length() * 0.5).to_le_bytes());
        words(b, &[0, u32::from(!list)]);
        if compact {
            words(b, &[1 | (key << 16)]);
            words(b, &[u32::from(list), u32::from(list), 0, 0, 0, 0]);
            words(b, &[1, 8, 100, 2, 0, 1, 12, 100, 2, 0, 12, 100, 2, 0]);
            if list && i == 0 {
                words(b, &[1]);
                for _ in 0..2 {
                    words(b, &[4, 100, 2, 3, 0, 1f32.to_bits(), 0]);
                }
            } else {
                words(b, &[0]);
            }
            words(b, &[0, 0, 1, NONE]);
            b.extend([0; 2]);
            let id = if list && !first { key + 100 } else { key };
            words(b, &[id, 23, 0, key + 10]);
            continue;
        }
        b.extend([0; 28]);
        words(
            b,
            &[
                1, 8, 100, 2, 0, 1, 12, 100, 2, 0, 12, 100, 2, 0, 0, 0, 0, 0, key,
            ],
        );
        b.extend([0; 92]);
        words(b, &[1, 1, 2, 0, 0, 1, 102, 1, NONE]);
        b.extend([0; 2]);
        words(b, &[key + 100, 23, 0, key]);
    }
    words(b, &[0, 102, 0, 1, NONE]);
    if first {
        b.extend(b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c");
    } else if version == 9000 {
        b.extend(b"\x42\x80");
    } else {
        b.extend(b"\x43\x80");
    }
    b.extend([0; 2]);
    words(b, &[1, 6, 0, 1, 0]);
    text(b, "Extrude");
    for (gap, value) in [
        (if compact { 22 } else { 26 }, ""),
        (0, "Metal"),
        (72, ""),
        (16, "Blue"),
        (81, "texture"),
        (12, ""),
        (76, ""),
        (8, ""),
        (8, ""),
    ] {
        b.extend(vec![0; gap]);
        text(b, value);
    }
    words(b, &[0, 1, NONE]);
    if list {
        words(b, &[0]);
    }
    if !compact {
        words(b, &[0, 0]);
    }
    words(b, &[12, 1, 102, 0, 0, 1, 0]);
}

fn fixture() -> Vec<u8> {
    let mut b = b"\x04\0\xff\xff\x01\0\x1a\0uoTempSubAssemblySHDData_c".to_vec();
    for (i, (path, name, time, stamp)) in [
        ("Grid", "Grid", 4, 15),
        ("Base-1@Grid", "Base", 9, 42),
        ("Tip-1@Grid", "Tip", 10, 43),
        ("Tip-2@Grid", "Tip", 10, 43),
    ]
    .into_iter()
    .enumerate()
    {
        let root = i == 0;
        if i == 1 {
            b.extend(b"\xff\xff\x01\0\x17\0uoTempAssemblySHDData_c");
        }
        if i >= 2 {
            b.extend(b"\x38\x80");
        }
        pose(
            &mut b,
            path,
            i.saturating_sub(1) as f64,
            if root { 3. } else { 1. },
        );
        text(&mut b, "Main");
        words(&mut b, &[0, stamp, time]);
        text(&mut b, if root { "" } else { name });
        text(
            &mut b,
            &format!("{name}.{}", if root { "sldasm" } else { "sldprt" }),
        );
        words(&mut b, &[0, 0, 6, 0, 0x408f4000, 1, 0, u32::from(!root)]);
        words(
            &mut b,
            &[
                if root { NONE } else { 0 },
                1,
                0,
                0,
                if root { NONE } else { i as u32 },
                NONE,
                0,
            ],
        );
        for s in ["", "", name, "Main"] {
            text(&mut b, s);
        }
        words(
            &mut b,
            &[
                0,
                0,
                0,
                1,
                0,
                0,
                0,
                0,
                u32::from(i == 1),
                [0, 4, 3, 3][i],
                0,
            ],
        );
        b.extend([0; 2]);
        if root {
            b.extend([0; 2]);
            words(&mut b, &[NONE, 0, 0, 0, NONE, 0]);
        } else {
            if i == 3 {
                b.extend(71u16.to_le_bytes());
            } else {
                tetra(&mut b, i == 1, 11000);
            }
            words(&mut b, &[NONE, 0, 0, 0, 1, 0]);
        }
    }
    words(&mut b, &[0, 0, 0, 0, 3, 0, 0]);
    b
}

fn stamps() -> Stamps {
    Stamps {
        version: 11000,
        created: 8,
        modified: 41,
        root: 15,
        visuals: None,
        unlinked: None,
    }
}

#[test]
fn compact_pair_requires_placed_spheres_and_counted_property_class() {
    compact(9000);
}

#[test]
fn flat_list_checks_extended_attributes_and_global_face_ids() {
    compact(10000);
}

fn compact(version: u32) {
    let list = version == 10000;
    let mut source = xml();
    let start = source.find(r#"<swReference id="23""#).unwrap();
    source.replace_range(start..source.find("</swModel>").unwrap(), "");
    let source = source
        .replace("11000", &version.to_string())
        .replace("3 1 1\"", "2 1 1\"")
        .replace("2,3,1,", "2,1,")
        .replace("Yes,Yes,Yes,", "Yes,Yes,")
        .replace(r#"swLinkDS="View,""#, "");
    let tree = parse(source.as_bytes()).unwrap();
    let layout = tree.inline.as_ref().unwrap();
    let saved = Stamps {
        version,
        ..stamps()
    };
    let mut b = b"\x03\0\xff\xff\x01\0\x17\0uoTempAssemblySHDData_c".to_vec();
    pose(&mut b, "Grid", 0., 2.);
    let radius = b.len() - 10;
    b[radius..radius + 8].copy_from_slice(&((1. + 3f64.sqrt()) * 0.5).to_le_bytes());
    const E: u32 = 0xfffeff;
    words(
        &mut b,
        &[
            E,
            0,
            if list { 101 } else { 15 },
            if list { 0 } else { 4 },
            E,
            E,
            0,
            0,
            6,
            0,
            0x408f4000,
            1,
            0,
            1,
            NONE,
            1,
            0,
            0,
            NONE,
            NONE,
            0,
            E,
            E,
            E,
            0,
            0,
            0,
            1,
            0,
            0,
        ],
    );
    if list {
        words(&mut b, &[0, 0]);
    }
    b.extend(b"\xff\xff\x01\0\x14\0uoTempPartTessData_c\0\0");
    words(
        &mut b,
        &[
            0,
            if list { 631132200 } else { 631170000 },
            0,
            0,
            NONE,
            0,
            NONE,
            0,
            0,
            0,
            NONE,
            0,
        ],
    );
    for (name, id) in [("Base", 1), ("Tip", 2)] {
        b.extend([0x35 + u8::from(list), 0x80]);
        pose(&mut b, &format!("{name}-1@Grid"), f64::from(id - 1), 1.);
        text(&mut b, "Main");
        words(&mut b, &[0, 41 + id, 8 + id]);
        text(&mut b, name);
        text(&mut b, &format!("{name}.sldprt"));
        words(
            &mut b,
            &[
                0, 0, 6, 0, 0x408f4000, 1, 0, 1, 0, 1, 0, 0, id, NONE, 0, E, E,
            ],
        );
        text(&mut b, name);
        words(&mut b, &[0, 0, 0, 1, 0, 0]);
        if list {
            words(&mut b, &[0, 0]);
        }
        tetra(&mut b, id == 1, version);
        words(&mut b, &[NONE, 0, 0, 0, 1, 0]);
    }
    if list {
        words(&mut b, &[0, 0, 0, 0, 3, 0, 0]);
    } else {
        words(&mut b, &[0, 0, 0, 0, 8, 0]);
    }
    let (mesh, states) = decode(&b, &tree, layout, &saved).unwrap();
    assert_eq!(mesh.components[2].indices, 12..24);
    assert!(mesh.measure_source.is_none());
    assert_eq!(states, [("View".to_owned(), vec![true, true])]);
    let class = super::find(&b, &[0x42 + u8::from(list), 0x80, 0, 0, 1, 0]).unwrap();
    if list {
        let mut prefix = b"\x36\x80\xff\xfe\xff".to_vec();
        prefix.extend(&b);
        assert!(decode(&prefix, &tree, layout, &saved).is_none());
        let attr = super::find(&b, b"\x04\0\0\0\x64\0\0\0\x02\0\0\0\x03\0\0\0").unwrap();
        let face = super::find(&b, b"\x6e\0\0\0\x17\0\0\0\0\0\0\0\x14\0\0\0").unwrap();
        for (pos, value) in [
            (attr + 12, 4),
            (attr + 16, f32::NAN.to_bits()),
            (attr + 28, 8),
            (face, 10),
        ] {
            let mut bad = b.clone();
            bad[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
            assert!(decode(&bad, &tree, layout, &saved).is_none());
        }
    }
    for pos in [radius + 6, radius - 72 + 6, class, b.len() - 8] {
        let mut bad = b.clone();
        bad[pos] ^= 1;
        assert!(decode(&bad, &tree, layout, &saved).is_none());
    }
    assert!(decode(&b, &tree, layout, &stamps()).is_none());
    let hidden = parse(source.replace("Yes,Yes,", "Yes,No,").as_bytes()).unwrap();
    assert!(hidden.inline.is_none());
}

#[test]
fn places_repeated_prototypes_and_refuses_ambiguous_metadata() {
    let bytes = fixture();
    let tree = parse(xml().as_bytes()).unwrap();
    let layout = tree.inline.as_ref().unwrap();
    let (g, states) = decode(&bytes, &tree, layout, &stamps()).unwrap();
    assert_eq!(states, [("View".to_string(), vec![true; 3])]);
    assert!(g.measure_source.is_none());
    assert_eq!(g.components.len(), 4);
    assert_eq!(g.components[3].indices, 24..36);
    assert_eq!(g.components[3].name, "Tip-2");
    assert!(
        ((g.vertices[24][0] - g.vertices[12][0]) as f64 * g.units_per_normalized - 1.).abs() < 1e-6
    );
    for (from, to) in [
        ("Yes,Yes,Yes,", "Yes,No,Yes,"),
        ("View,", "Other,"),
        ("Stamp=\"43", "Stamp=\"44"),
        ("Time=\"10", "Time=\"11"),
        ("2 0 0 1\"", "3 0 0 1\""),
    ] {
        let changed = xml().replacen(from, to, 1);
        assert_ne!(changed, xml());
        let inventory = parse(changed.as_bytes()).unwrap();
        assert_eq!(inventory.rows.len(), 3);
        assert!(
            inventory
                .inline
                .as_ref()
                .and_then(|l| decode(&bytes, &inventory, l, &stamps()))
                .is_none()
        );
    }
    for bad in [
        Stamps {
            root: 16,
            ..stamps()
        },
        Stamps {
            modified: 42,
            ..stamps()
        },
        Stamps {
            created: 9,
            ..stamps()
        },
        Stamps {
            version: 9000,
            ..stamps()
        },
    ] {
        assert!(decode(&bytes, &tree, layout, &bad).is_none());
    }
    let first = super::find(&bytes, b"uoTempFaceTessData_c").unwrap() + 20;
    for offset in [
        0,
        first,
        first + 8,
        first + 40,
        first + 204 + 296, // counted edge references after the first triangle
        first + 204 + 200, // duplicated face key
        bytes.len() - 54,
        bytes.len() - 1,
    ] {
        let mut bad = bytes.clone();
        bad[offset] ^= 1;
        assert!(decode(&bad, &tree, layout, &stamps()).is_none(), "{offset}");
    }
    for size in [0, first, bytes.len() / 2, bytes.len() - 1] {
        assert!(decode(&bytes[..size], &tree, layout, &stamps()).is_none());
    }
}
