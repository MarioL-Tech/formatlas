use super::*;
use crate::sldasm::tree::parse;

mod inline_tests;
mod split_tests;

// Original synthetic display records: one quad strip reused at three
// different positions. The saved visibility columns are not in row order.
fn xml() -> String {
    let mut references = String::new();
    for i in 1..=3 {
        let x = i - 1;
        references.push_str(&format!(
            r#"
            <swReference id="2{i}" swModelRef="4" swName="Tile" swReferenceNumber="{i}"
             swID="{i}" swConfigurationName="Thin" swConfigurationId="7"
             swHidden="NO" swSuppressed="NO" swFlexible="NO" swIsVirtualComponent="NO"
             swExcludeFromBOM="NO" swTransform="1 0 0 0 0 1 0 0 0 0 1 0 {x} 0 0 1"/>"#
        ));
    }
    format!(
        r#"<swSolidWorks xmlns="http://www.solidworks.com/sw2003/schema" swVersion="9000">
        <swHeader><swFile id="1" swPath="Grid.sldasm" swDocType="ASSEMBLY"/>
         <swFile id="2" swPath="Tile.sldprt" swDocType="PART"/></swHeader>
        <swModelList>
         <swModel id="3" swFileRef="1" swName="Grid" swConfigurationName="Main"
          swBoundingBox="0 0 0 3 1 1" swAssemblyFeatureEffectedComponents="">{references}</swModel>
         <swModel id="4" swFileRef="2" swName="Tile" swConfigurationName="Thin"
          swLastModifiedStamp="95" swConfigurationId="7" swBoundingBox="0 0 0 1 1 1"/>
        </swModelList>
        <swConfigurationList><swConfiguration id="5" swModelRef="3" swName="Main"
         swMostRecentConfiguration="YES" swConfigurationNeedsUpdate="NO">
         <swDisplayStateList swCompNameList="2,3,1,">
          <swDisplayState swDisplayStateName="Ends" swShowState="No,Yes,Yes,"/>
         </swDisplayStateList>
        </swConfiguration></swConfigurationList></swSolidWorks>"#
    )
}

fn text(b: &mut Vec<u8>, value: &str) {
    b.extend([255, 254, 255, value.len() as u8]);
    b.extend(value.encode_utf16().flat_map(u16::to_le_bytes));
}

fn pose(b: &mut Vec<u8>, name: &str, x: f64, width: f64) {
    text(b, name);
    b.push(0);
    b.extend([x, 0., 0., 1.].into_iter().flat_map(f64::to_le_bytes));
    b.push(0);
    b.extend(
        [
            width / 2.,
            0.5,
            0.5,
            width,
            1.,
            1.,
            0.,
            0.,
            0.,
            (width * width + 2.).sqrt() / 2.,
        ]
        .into_iter()
        .flat_map(f64::to_le_bytes),
    );
    b.extend([0; 2]);
}

fn quad(b: &mut Vec<u8>) {
    b.extend(b"\x37\x80\x01\0\xff\xff\x01\0\x14\0uoTempBodyTessData_c");
    b.extend(b"\x01\0\xff\xff\x01\0\x14\0uoTempFaceTessData_c");
    b.extend([2u32, 1].into_iter().flat_map(u32::to_le_bytes));
    for (i, (width, kind, count)) in [
        (4u32, 8, 1),
        (12, 100, 4),
        (12, 100, 4),
        (4, 8, 6),
        (4, 8, 1),
        (1, 8, 6),
    ]
    .into_iter()
    .enumerate()
    {
        b.extend(
            [width, kind, 2, count]
                .into_iter()
                .flat_map(u32::to_le_bytes),
        );
        match i {
            0 => b.extend(4u32.to_le_bytes()),
            2 => b.extend(
                [0f32, 0., 1.]
                    .repeat(4)
                    .into_iter()
                    .flat_map(f32::to_le_bytes),
            ),
            4 => b.extend(6u32.to_le_bytes()),
            1 => b.extend(
                [0., 0., 0., 1., 0., 0., 0., 1., 0., 1., 1., 0.]
                    .into_iter()
                    .flat_map(f32::to_le_bytes),
            ),
            _ => b.extend(vec![0; (width * count) as usize]),
        }
    }
    let at = b.len();
    b.extend([0; 242]);
    b[at + 8] = 1;
    b.extend(b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c");
}

fn display() -> Vec<u8> {
    let mut b = b"\x04\0\xff\xff\x01\0\x17\0uoTempAssemblySHDData_c".to_vec();
    pose(&mut b, "Grid", 0., 3.);
    b.extend([0; 120]);
    b.extend(b"\xff\xff\x01\0\x14\0uoTempPartTessData_c");
    b.extend([0; 50]);
    for i in 1..=3u32 {
        b.extend(b"\x35\x80");
        pose(&mut b, &format!("Tile-{i}@Grid"), f64::from(i - 1), 1.);
        text(&mut b, "Thin");
        b.extend([0u32, 95, 0].into_iter().flat_map(u32::to_le_bytes));
        text(&mut b, "Tile");
        text(&mut b, r"C:\Example\Tile.sldprt");
        b.extend([0; 32]);
        b.extend(
            [7, 1, 0, 0, i, u32::MAX, 0]
                .into_iter()
                .flat_map(u32::to_le_bytes),
        );
        for _ in 0..3 {
            text(&mut b, "");
        }
        b.extend([0u32, 0, 0, 1, 0, 0].into_iter().flat_map(u32::to_le_bytes));
        if i == 1 {
            quad(&mut b);
        }
        b.extend(if i == 1 { 0u16 } else { 58u16 }.to_le_bytes());
        b.extend([255; 4]);
        b.extend([0; 20]);
    }
    b.extend([0u32, 0, 0, 0, 3, 0].into_iter().flat_map(u32::to_le_bytes));
    b
}

#[test]
fn places_shared_strips_and_joins_visibility_by_occurrence_id() {
    let tree = parse(xml().as_bytes()).unwrap();
    let (mesh, states) = decode(&display(), &tree).unwrap();
    assert_eq!(states, [("Ends".to_string(), vec![true, false, true])]);
    assert!(mesh.measure_source.is_none());
    assert_eq!(mesh.vertices.len(), 12);
    assert_eq!(mesh.components[0].indices, 0..18);
    assert_eq!(mesh.components[2].indices, 6..12);
    assert_eq!(&mesh.indices[12..], &[8, 9, 10, 10, 9, 11]);
    let dx = mesh.vertices[8][0] - mesh.vertices[0][0];
    assert!((f64::from(dx) * mesh.units_per_normalized - 2.).abs() < 1e-6);
}

#[test]
fn menu_reports_the_selected_copy_in_each_saved_display_state() {
    let source = xml().replace(
        "</swDisplayStateList>",
        r#"<swDisplayState swDisplayStateName="Middle" swShowState="Yes,No,No,"/>
        </swDisplayStateList>"#,
    );
    let tree = parse(source.as_bytes()).unwrap();
    let (_, states) = decode(&display(), &tree).unwrap();
    assert_eq!(states.len(), 2);
    let label = |i: usize, selected| {
        let (name, mask) = &states[i];
        crate::sldasm::state_label(name, mask, &tree.rows, selected)
    };
    assert_eq!(label(0, None), "Ends\n2/3 visible");
    assert_eq!(label(0, Some(1)), "Ends\n2/3 visible · Row #2 hidden");
    assert_eq!(label(1, Some(1)), "Middle\n1/3 visible · Row #2 shown");
    assert_eq!(label(1, Some(2)), "Middle\n1/3 visible · Row #3 hidden");
    assert!(tree.rows.iter().all(|row| !row.hidden));
}

#[test]
fn inventory_selection_follows_the_occurrence_not_the_visibility_column() {
    let tree = parse(xml().as_bytes()).unwrap();
    let mesh = decode(&display(), &tree).unwrap();
    let saved = crate::sldasm::Saved {
        tree,
        image: None,
        mesh: Some(mesh),
    };
    let mut assembly = saved.view(&eframe::egui::Context::default(), true);
    let view = assembly.mesh.as_mut().unwrap();
    let mut selected = Some(1); // Tile-2, hidden in the first visibility column.
    view.choose_state(0, &mut selected);
    assert_eq!(view.model.selected_component(), Some(2));
    assert!(selected.is_none());
    let browse = &mut assembly.browse;
    browse.query.push_str("Tile-1");
    selected = view.enter_structure(&assembly.tree, browse);
    assert_eq!(selected, Some(1));
    assert!(browse.query.is_empty());
    browse.query.push_str("Tile-2");
    view.choose_state(0, &mut selected);
    assert_eq!(view.enter_structure(&assembly.tree, browse), Some(1));
    assert_eq!(browse.query, "Tile-2");
    view.choose_state(0, &mut selected);
    assert!(view.model.selected_component().is_none());
    view.model
        .apply_saved_visibility(&[true, false, true], Some(0));
    assert_eq!(view.enter_structure(&assembly.tree, browse), None);
}

#[test]
fn refuses_inconsistent_graphics_without_losing_structure() {
    for (from, to) in [
        ("2,3,1,", "2,3,2,"),
        ("2,3,1,", "2,3,9,"),
        ("No,Yes,Yes,", "Yes,No,"),
        ("No,Yes,Yes,", "No,No,No,"),
        ("No,Yes,Yes,", "No,Maybe,Yes,"),
        ("9000", "17000"),
        ("95", "94"),
        ("Tile.sldprt", "Other.sldprt"),
        ("swFlexible=\"NO\"", "swFlexible=\"YES\""),
        ("swHidden=\"NO\"", "swHidden=\"YES\""),
        (
            "swIsVirtualComponent=\"NO\"",
            "swIsVirtualComponent=\"YES\"",
        ),
        ("swSuppressed=\"NO\"", "swSuppressed=\"YES\""),
        (
            "swConfigurationNeedsUpdate=\"NO\"",
            "swConfigurationNeedsUpdate=\"YES\"",
        ),
        ("1 0 0 0 0 1", "-1 0 0 0 0 1"),
        ("2 0 0 1\"", "3 0 0 1\""),
    ] {
        let changed = xml().replacen(from, to, 1);
        assert_ne!(changed, xml());
        let tree = parse(changed.as_bytes()).unwrap();
        assert_eq!(tree.rows.len(), 3);
        assert!(decode(&display(), &tree).is_none(), "{from} -> {to}");
    }
}

#[test]
fn rejects_partial_or_damaged_graphics() {
    let tree = parse(xml().as_bytes()).unwrap();
    let b = display();
    for n in 0..b.len() {
        assert!(decode(&b[..n], &tree).is_none());
    }
    let start = find(&b, STRIPS).unwrap();
    for at in [
        0,
        start - 36,
        start - 8,
        start - 4,
        start,
        start + 16,
        start + 20,
        start + 110,
        start + 148,
        start + 204,
        b.len() - 50,
    ] {
        let mut bad = b.clone();
        bad[at] ^= 1;
        assert!(decode(&bad, &tree).is_none(), "offset {at}");
    }
    for at in [start + 36, start + 100, start + 164] {
        let mut bad = b.clone();
        bad[at..at + 4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode(&bad, &tree).is_none());
    }
}
