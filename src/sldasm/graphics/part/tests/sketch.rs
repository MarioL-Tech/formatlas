use super::*;

fn text(out: &mut Vec<u8>, value: &str) {
    out.extend([255, 254, 255, value.len() as u8]);
    out.extend(value.encode_utf16().flat_map(u16::to_le_bytes));
}

fn header(last: u8, offset: u8) -> Vec<u8> {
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
        if id == 0 {
            h.extend(b"\xff\xff\x01\0\x08\0moLogs_c\x01\0\xff\xff\x01\0\x09\0moStamp_c");
        } else {
            let modified = id >= 25 && id % 2 == 1;
            h.extend([8 + offset, 128, 1 + u8::from(modified), 0, 10 + offset, 128]);
        }
        h.extend([0; 6]);
        h.extend([id + 100, 0, 0, 0]);
        text(&mut h, "Created");
        if id >= 25 && id % 2 == 1 {
            h.extend([10 + offset, 128, 1, 0, 0, 0, 0, 0, 220, 0, 0, 0]);
            text(&mut h, "Modified");
        }
        h.extend([id, 0, 0, 0]);
        text(&mut h, &id.to_string());
    }
    let mut tail = [0; 262];
    tail[10] = 42;
    let handle = if last == 30 { 78 } else { 83 };
    tail[60..62].copy_from_slice(&[handle + offset, 128]);
    tail[124] = 5;
    tail[136] = 11;
    tail[158] = 4;
    tail[162] = last + 100;
    tail[166..168].copy_from_slice(&[6 + offset, 128]);
    h.extend(tail);
    h
}

fn history(last: u8) -> Vec<u8> {
    let (item, component) = if last == 30 { (198, 123) } else { (204, 128) };
    let mut h = vec![0; 394];
    h.extend(b"\xff\xff\x01\0\x11\0moHistoryFolder_c");
    h.resize(580, 0);
    h.extend([last - 24, 0]);
    for id in 25..=last {
        if id == 25 {
            h.extend(b"\xff\xff\x01\0\x17\0moHistoryFeatItemData_c");
        } else {
            h.extend([item, 128]);
        }
        h.extend([
            0, 0, 1, 0, 0, 0, 0, 0, 0, 64, 255, 255, 255, 255, 0, 0, 0, 0,
        ]);
        text(&mut h, "");
        if id == 25 {
            h.extend(b"\xff\xff\x01\0\x0f\0moCompFeature_c");
        } else {
            h.extend([item + 2, 128]);
        }
        h.extend([component, 128, 2, 0, 0, 0]);
        h.extend([0; 39]);
        h.extend([id, 0, 0, 0, id + 100, 0, 0, 0]);
    }
    h.extend(b"\xff\xff\x01\0\x16\0moSelectionSetFolder_c");
    h
}

#[test]
fn sketch_refs_must_match_both_logs_the_catalog_and_resolved_operations() {
    for last in [30u8, 32] {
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
                _ if id % 2 == 1 => "Sketch",
                _ => "Extrusion",
            };
            xml.push_str(&format!(r#"<{tag} id="{id}" Name="{id}"/>"#));
        }
        xml.push_str("</Keywords>");
        let mut refs = visual(10000, if last == 30 { 8 } else { 9 });
        let log = header(last, 0);
        let mut active = header(last, 2);
        let mut resolved = history(last);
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
