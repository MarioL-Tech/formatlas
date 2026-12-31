use super::*;

fn text(out: &mut Vec<u8>, value: &str) {
    out.extend([255, 254, 255, value.len() as u8]);
    out.extend(value.encode_utf16().flat_map(u16::to_le_bytes));
}

fn name(id: u8, gear: bool) -> String {
    match (gear, id) {
        (true, 26) => "Boss-Extrude1".into(),
        (true, 28) => "Boss-Extrude2".into(),
        (true, 30) => "Cut-Extrude1".into(),
        _ => id.to_string(),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum History {
    Arm,
    Gear,
    Block,
}
use History::*;

fn created(id: u8, layout: History) -> u8 {
    match (layout, id) {
        (Block, 26) => 135,
        (Block, 28) => 140,
        (Gear | Block, 30) => 150,
        _ => id + 100,
    }
}

fn header(last: u8, offset: u8, layout: History) -> Vec<u8> {
    let compound = layout != Arm;
    let mut h = vec![];
    if offset != 0 {
        h.extend(b"\xff\xff\x01\0\x08\0moPart_c\0\0\0\0");
    }
    h.extend(b"\xff\xff\x01\0\x0a\0moHeader_c\xff\xff\0\0\x0f\0su_CStringArray\x01\0");
    text(&mut h, "");
    h.extend([3 + offset, 128, 1, 0]);
    text(&mut h, "");
    h.extend(b"\xff\xff\x01\0\x08\0suObList");
    h.extend([last - 1, 0]);
    for id in (0..=18).chain(21..=last) {
        let edits: &[u8] = match (layout, id) {
            (Gear, 25) => &[135],
            (Gear, 27) => &[136],
            (Gear, 28) => &[140, 160],
            (Gear, 29) => &[137],
            (Block, 25) => &[134],
            (Block, 27) => &[136],
            (Block, 29) => &[155, 159],
            (Arm, 25 | 27 | 29 | 31) => &[220],
            _ => &[],
        };
        if id == 0 {
            h.extend(b"\xff\xff\x01\0\x08\0moLogs_c\x01\0\xff\xff\x01\0\x09\0moStamp_c");
        } else {
            h.extend([8 + offset, 128, 1 + edits.len() as u8, 0, 10 + offset, 128]);
        }
        h.extend([0; 6]);
        h.extend([created(id, layout), 0, 0, 0]);
        text(&mut h, "Created");
        for &time in edits {
            h.extend([10 + offset, 128, 1, 0, 0, 0, 0, 0, time, 0, 0, 0]);
            text(&mut h, "Modified");
        }
        h.extend([id, 0, 0, 0]);
        text(&mut h, &name(id, compound));
    }
    let mut tail = [0; 262];
    tail[10] = 42;
    let handle = if last == 30 { 78 } else { 83 };
    tail[60..62].copy_from_slice(&[handle + offset, 128]);
    tail[124] = 5;
    tail[136] = 11;
    tail[158] = 4;
    tail[162] = if compound { 160 } else { last + 100 };
    tail[166..168].copy_from_slice(&[6 + offset, 128]);
    if compound {
        h.extend(&tail[..14]);
        h.extend(b"\xff\xff\x01\0\x0d\0moExtObject_c\xff\xff\x01\0\x11\0moCStringHandle_c");
        text(&mut h, "T.sldprt");
        h.extend([if layout == Gear { 80 } else { 79 } + offset, 128]);
        text(&mut h, "T");
        tail[76] = 2;
        tail[79] = 11;
        tail[92] = 161;
        h.extend(&tail[76..]);
    } else {
        h.extend(tail);
    }
    h
}

fn history(last: u8, layout: History) -> Vec<u8> {
    let (item, component, ids) = if layout == Block {
        (199, 124, vec![25, 26, 27, 28, 30, 29])
    } else if layout == Gear {
        (200, 125, vec![26, 25, 27, 29, 30, 28])
    } else if last == 30 {
        (198, 123, (25..=30).collect())
    } else {
        (204, 128, (25..=32).collect())
    };
    let mut h = vec![0; 394];
    h.extend(b"\xff\xff\x01\0\x11\0moHistoryFolder_c");
    h.resize(580, 0);
    h.extend([last - 24, 0]);
    for (i, id) in ids.into_iter().enumerate() {
        if i == 0 {
            h.extend(b"\xff\xff\x01\0\x17\0moHistoryFeatItemData_c");
        } else {
            h.extend([item, 128]);
        }
        h.extend([
            0, 0, 1, 0, 0, 0, 0, 0, 0, 64, 255, 255, 255, 255, 0, 0, 0, 0,
        ]);
        text(&mut h, "");
        if i == 0 {
            h.extend(b"\xff\xff\x01\0\x0f\0moCompFeature_c");
        } else {
            h.extend([item + 2, 128]);
        }
        h.extend([component, 128, 2, 0, 0, 0]);
        h.extend([0; 39]);
        h.extend([id, 0, 0, 0, created(id, layout), 0, 0, 0]);
    }
    h.extend(b"\xff\xff\x01\0\x16\0moSelectionSetFolder_c");
    h
}

fn catalog(last: u8, gear: bool) -> String {
    let mut xml = String::from(
        r#"<Keywords id="11"><Configuration id="0" Name="Default" Type="ConfigurationManager"/>"#,
    );
    for id in (1..=last).rev().filter(|&id| id != 20) {
        let tag = match id {
            2..=4 => r#"Feature Type="Plane""#,
            5 => r#"Sketch Type="Origin""#,
            19 => r#"Feature Type="Exploded Views""#,
            1..=24 => "Feature",
            26 => r#"Extrusion Type="Boss-Extrude""#,
            28 if gear => r#"Extrusion DissectableChildren="27""#,
            30 if gear => r#"Extrusion DissectableChildren="29""#,
            _ if id % 2 == 1 => "Sketch",
            _ => "Extrusion",
        };
        xml.push_str(&format!(r#"<{tag} id="{id}" Name="{}"/>"#, name(id, gear)));
    }
    xml.push_str("</Keywords>");
    xml
}

#[test]
fn sketch_refs_must_match_both_logs_the_catalog_and_resolved_operations() {
    for last in [30u8, 32] {
        let xml = catalog(last, false);
        let mut refs = visual(10000, if last == 30 { 8 } else { 9 });
        let log = header(last, 0, Arm);
        let mut active = header(last, 2, Arm);
        let mut resolved = history(last, Arm);
        let accepts = |v: &[u8], a: &[u8], k: &str, r: &[u8]| {
            let mut keywords = vec![0x86];
            keywords.extend(k.as_bytes());
            let data = container::tests::package(&[
                ("swXmlContents/FEATURES", xml10000().as_bytes()),
                ("swXmlContents/KEYWORDS", &keywords),
                ("Contents/DisplayLists", b"mesh"),
                ("ModelStamps", b"\x0b\0\0\0\x2a\0\0\0\x05\0\0\0"),
                ("_DL_VERSION_10000/DLUpdateStamp", b"\x2a\0\0\0\0\0"),
                ("Header2", &log),
                ("Contents/Config-0", a),
                ("Contents/Config-0-ResolvedFeatures", r),
                ("ThirdPtyStore/VisualStates", v),
            ]);
            matches!(
                container::part_display(&data, eligible),
                Some((container::PartLayout::Sketch(10000), _))
            )
        };
        assert!(accepts(&refs, &active, &xml, &resolved));
        let cut = xml.replace(r#"Sketch id="25""#, r#"Extrusion id="25""#);
        assert!(!accepts(&refs, &active, &cut, &resolved));
        for id in (2..=5).chain((25..last).step_by(2)) {
            let i = find(&refs, &[id, 0, 0, 0, id + 100, 0, 0, 0]).unwrap() + 4;
            refs[i] += 1;
            assert!(!accepts(&refs, &active, &xml, &resolved));
            refs[i] -= 1;
        }
        // The last extrusion is not in the visual table.
        let end = resolved.len() - 28;
        resolved[end - 4] ^= 1;
        assert!(!accepts(&refs, &active, &xml, &resolved));
        resolved[end - 4] ^= 1;
        active[80] ^= 1;
        assert!(!accepts(&refs, &active, &xml, &resolved));
    }
}

fn compound_config() -> (Vec<u8>, Vec<u8>) {
    fn ints(data: &mut Vec<u8>, values: &[u32]) {
        data.extend(values.iter().flat_map(|x| x.to_le_bytes()));
    }
    let mut h =
        b"\xff\xff\x01\0\x13\0dmConfigMgrHeader_c\x01\0\xff\xff\x01\0\x10\0dmConfigHeader_c"
            .to_vec();
    ints(&mut h, &[1]);
    text(&mut h, "Default");
    ints(&mut h, &[0, 42]);
    text(&mut h, "Default");
    ints(&mut h, &[u32::MAX, 0]);
    text(&mut h, "");
    text(&mut h, "");
    ints(&mut h, &[0x80400080, 161]);
    let mut cm = b"\xff\xff\x01\0\x14\0moConfigurationMgr_c".to_vec();
    cm.resize(161, 0);
    cm.extend(b"\xff\xff\x01\0\x15\0moPartConfiguration_c\xff\xff\x01\0\x0c\0moNodeName_c");
    text(&mut cm, "Default");
    cm.resize(918, 0);
    ints(&mut cm, &[0x80400080]);
    text(&mut cm, "");
    ints(&mut cm, &[33, 42]);
    cm.resize(1310, 0);
    ints(
        &mut cm,
        &[3, 101, 0, 102, 0, 103, 0, 0, 2, 103, 102, 102, 101],
    );
    cm.resize(1394, 0);
    ints(&mut cm, &[3]);
    for (atom, op, links) in [
        (101, 26, [&[][..], &[102], &[], &[102, 103]]),
        (102, 28, [&[101][..], &[103], &[101], &[103]]),
        (103, 30, [&[102][..], &[], &[101, 102], &[]]),
    ] {
        ints(&mut cm, &[atom]);
        if atom == 101 {
            cm.extend(b"\xff\xff\x01\0\x14\0moLinkedAtomIdNode_c");
        } else {
            cm.extend([9, 128]);
        }
        ints(&mut cm, &[atom]);
        cm.extend([1, 0, op, 0, 0, 0, 0, 0]);
        for set in links {
            ints(&mut cm, &[set.len() as u32]);
            for &id in set {
                ints(&mut cm, &[id]);
                cm.extend([0, 0]);
            }
        }
    }
    ints(&mut cm, &[0, 0, 0, 2, 102, 101, 103, 102]);
    (h, cm)
}

fn block_info() -> Vec<u8> {
    let mut b = b"\xff\xff\x01\0\x0e\0moBCModeInfo_c".to_vec();
    text(&mut b, "");
    b.extend(11u32.to_le_bytes());
    text(&mut b, "");
    b.extend([0; 6]);
    b.extend(1u32.to_le_bytes());
    for label in ["Material", "Steel"] {
        text(&mut b, "Default");
        text(&mut b, label);
        b.extend(1u32.to_le_bytes());
    }
    text(&mut b, "Default");
    b.extend([0; 4]);
    text(&mut b, "Default");
    b.extend(b"\xff\xff\0\0\x0f\0su_CStringArray\0\0");
    b.extend(160u32.to_le_bytes());
    b.extend(1u32.to_le_bytes());
    text(&mut b, "Default");
    text(&mut b, "");
    b.extend([0u32, 4, 1, 1].into_iter().flat_map(u32::to_le_bytes));
    for (name, values) in [
        ("Default", &[1u32, 1, 103][..]),
        ("Cut-Extrude1", &[1]),
        ("Default", &[1, 1, 103, 1, 42, 1]),
        ("Default", &[0x80400080, 1]),
        ("Default", &[0, 0xbff00000, 1]),
        ("Default", &[0, 1]),
        ("Default", &[0]),
    ] {
        text(&mut b, name);
        b.extend(values.iter().flat_map(|x| x.to_le_bytes()));
    }
    b
}

#[test]
fn servo_block_visuals_name_the_cut_but_the_last_edit_is_its_sketch() {
    let (h, mut cm) = compound_config();
    let mut resolved = history(30, Block);
    let mut visual = visual(10000, 9);
    visual[321] = 96;
    visual.splice(322..322, [0; 192]);
    visual[823] = 0;
    let properties = &visual[280..835];
    cm[248..803].copy_from_slice(properties);
    let mut active = header(30, 2, Block);
    active.extend([0; 74]);
    active.extend(properties);
    let mut display = vec![0; 4605];
    display.extend(properties);
    let pos = find(&visual, &[31, 0, 0, 0, 131, 0, 0, 0]).unwrap();
    visual[pos] = 30;
    visual[pos + 4] = 150;
    let xml = xml10000().replace("-2143288960", "-2143289216");
    let mut keywords = vec![0x86];
    keywords.extend(catalog(30, true).as_bytes());
    let accepts = |v: &[u8], r: &[u8], xml: &str, info: &[u8]| {
        let data = container::tests::package(&[
            ("swXmlContents/FEATURES", xml.as_bytes()),
            ("swXmlContents/KEYWORDS", &keywords),
            ("Contents/DisplayLists", &display),
            ("SwDocContentMgr/SwDocContentMgrInfo", info),
            ("ModelStamps", b"\x0b\0\0\0\x2a\0\0\0\x05\0\0\0"),
            ("_DL_VERSION_10000/DLUpdateStamp", b"\x2a\0\0\0\0\0"),
            ("Header2", &header(30, 0, Block)),
            ("Contents/Config-0", &active),
            ("Contents/Config-0-ResolvedFeatures", r),
            ("Contents/CMgr", &cm),
            ("Contents/CMgrHdr2", &h),
            ("ThirdPtyStore/VisualStates", v),
        ]);
        matches!(
            container::part_display(&data, eligible),
            Some((container::PartLayout::Block10000, _))
        )
    };
    let mut info = block_info();
    assert!(accepts(&visual, &resolved, &xml, &info));
    assert!(!accepts(&visual, &resolved, &xml10000(), &info));
    for j in [
        24,
        find(&info, &[160, 0, 0, 0]).unwrap(),
        find(&info, &[103, 0, 0, 0]).unwrap(),
    ] {
        info[j] ^= 1;
        assert!(!accepts(&visual, &resolved, &xml, &info));
        info[j] ^= 1;
    }
    visual[350] ^= 1;
    assert!(!accepts(&visual, &resolved, &xml, &info));
    visual[350] ^= 1;
    visual[pos + 4] = 160;
    assert!(!accepts(&visual, &resolved, &xml, &info));
    visual[pos + 4] = 150;
    for j in 0..8 {
        resolved.swap(1015 + j, 1094 + j);
    }
    assert!(!accepts(&visual, &resolved, &xml, &info));
}

#[test]
fn compound_gear_checks_last_edit_order_and_body_chain() {
    let (h, mut cm) = compound_config();
    let mut resolved = history(30, Gear);
    let visual = visual(10000, 10);
    let xml = xml10000().replace("-2143288960", "-2143289216");
    let accepts = |xml: &str, cm: &[u8], h: &[u8], r: &[u8], k: &str| {
        let mut keywords = vec![0x86];
        keywords.extend(k.as_bytes());
        let data = container::tests::package(&[
            ("swXmlContents/FEATURES", xml.as_bytes()),
            ("swXmlContents/KEYWORDS", &keywords),
            ("Contents/DisplayLists", b"mesh"),
            ("ModelStamps", b"\x0b\0\0\0\x2a\0\0\0\x05\0\0\0"),
            ("_DL_VERSION_10000/DLUpdateStamp", b"\x2a\0\0\0\0\0"),
            ("Header2", &header(30, 0, Gear)),
            ("Contents/Config-0", &header(30, 2, Gear)),
            ("Contents/Config-0-ResolvedFeatures", r),
            ("Contents/CMgr", cm),
            ("Contents/CMgrHdr2", h),
            ("ThirdPtyStore/VisualStates", &visual),
        ]);
        matches!(
            container::part_display(&data, eligible),
            Some((container::PartLayout::Gear10000, _))
        )
    };
    let k = catalog(30, true);
    assert!(accepts(&xml, &cm, &h, &resolved, &k));
    assert!(!accepts(&xml10000(), &cm, &h, &resolved, &k));
    assert!(!accepts(&xml, &cm, &h[..117], &resolved, &k));
    let conflicting = k.replace(r#"id="26""#, r#"id="26" DissectableChildren="27""#);
    assert!(!accepts(&xml, &cm, &h, &resolved, &conflicting));
    assert!(!accepts(
        &xml,
        &cm,
        &h,
        &resolved,
        &k.replace("Children=\"27\"", "Children=\"25\"")
    ));
    for i in [919, 930, 1346, 1402 + 84, 1402 + 166] {
        cm[i] ^= 1;
        assert!(!accepts(&xml, &cm, &h, &resolved, &k));
        cm[i] ^= 1;
    }
    // Same feature identities, first two in creation rather than edit order.
    for j in 0..8 {
        resolved.swap(699 + j, 778 + j);
    }
    assert!(!accepts(&xml, &cm, &h, &resolved, &k));
}
