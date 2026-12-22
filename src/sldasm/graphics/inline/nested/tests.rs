use super::*;
use crate::sldasm::tree::parse;

// Two placements of a two-child module. Its children deliberately reuse
// IDs and names from other branches. Only siblings must be distinct.
fn inventory() -> String {
    fixture(Profile::Nested)
}

fn fixture(profile: Profile) -> String {
    let mut files = String::new();
    let mut models = String::new();
    let (roster, columns): (&[(usize, &[usize])], _) = match profile {
        Profile::Pair => (&[(1, &[4, 5]), (4, &[]), (5, &[])], "2,1,"),
        Profile::Repeated => (&[(1, &[4, 5, 5]), (4, &[]), (5, &[])], "3,1,2,"),
        Profile::Nested => (
            &[
                (1, &[4, 5, 2, 3, 3, 5][..]),
                (2, &[6, 5, 5]),
                (3, &[7, 8]),
                (4, &[]),
                (5, &[]),
                (6, &[]),
                (7, &[]),
                (8, &[]),
            ],
            "6,4,3,1,2,5,",
        ),
    };
    let visible = "Yes,".repeat(roster[0].1.len());
    for &(model, targets) in roster {
        let (kind, ext, flags) = match (model, profile) {
            (1, Profile::Nested) => ("ASSEMBLY", "sldasm", "-2147221120"),
            (1..=3, _) => ("ASSEMBLY", "sldasm", "-2147221376"),
            (4, Profile::Pair) => ("PART", "sldprt", "-2143289344"),
            (4, Profile::Repeated) => ("PART", "sldprt", "-2143289216"),
            _ => ("PART", "sldprt", "-2143288960"),
        };
        files.push_str(&format!(
            r#"<swFile id="1{model}" swCreationTime="2{model}"
            swDocType="{kind}" swPath="Item{model}.{ext}"/>"#
        ));
        models.push_str(&format!(r#"<swModel id="{model}" swFileRef="1{model}" swName="Item{model}"
            swConfigurationFlags="{flags}" swConfigurationName="Default" swConfigurationId="0"
            swLastModifiedStamp="12" swBoundingBox="0 0 0 1 1 1" swAssemblyFeatureEffectedComponents="">"#));
        for (i, target) in targets.iter().enumerate() {
            let id = i + 1;
            models.push_str(&format!(
                r#"<swReference id="3{model}{id}" swModelRef="{target}"
              swName="Item{target}" swComponentName="Item{target}" swComponentReference=""
              swReferenceNumber="{id}" swID="{id}" swDisplayMode="6" swZone="NO"
              swHlrDisplayQuality="1" swEdgesInShadedMode="NO"
              swConfigurationName="Default" swConfigurationId="0"
              swTransform="1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1" swHidden="NO"
              swSuppressed="NO" swFlexible="NO" swIsVirtualComponent="NO" swExcludeFromBOM="NO"/>"#
            ));
        }
        models.push_str("</swModel>");
    }
    format!(
        r#"<swSolidWorks xmlns="http://www.solidworks.com/sw2003/schema" swVersion="14000">
        <swHeader>{files}</swHeader><swModelList>{models}</swModelList>
        <swConfigurationList><swConfiguration id="20" swName="Default" swReference="Item1" swID="0"
        swModelRef="1" swMostRecentConfiguration="YES" swConfigurationNeedsUpdate="NO">
        <swDisplayStateList swCompNameList="{columns}">
        <swDisplayState swDisplayStateName="Display State-1" swShowState="{visible}"/>
        </swDisplayStateList></swConfiguration></swConfigurationList></swSolidWorks>"#
    )
}

#[test]
fn compact_inventories_bind_flags_and_visibility_to_the_placement_list() {
    for (profile, models, first) in [
        (Profile::Pair, vec![4, 5], "-2143289344"),
        (Profile::Repeated, vec![4, 5, 5], "-2143289216"),
    ] {
        let xml = fixture(profile);
        let tree = parse(xml.as_bytes()).unwrap();
        let flat = &tree.inline.as_ref().unwrap().flat;
        assert_eq!(
            flat.parts.iter().map(|p| p.model).collect::<Vec<_>>(),
            models
        );
        assert_eq!(flat.states, [(STATE.to_owned(), vec![true; models.len()])]);
        for changed in [
            xml.replace(first, "-2143288960"),
            xml.replace("-2147221376", "-2147221120"),
            xml.replacen("Yes,", "No,", 1),
            xml.replacen(r#"swID="2" swDisplayMode"#, r#"swID="1" swDisplayMode"#, 1),
        ] {
            let tree = parse(changed.as_bytes()).unwrap();
            assert_eq!(tree.rows.len(), models.len());
            assert!(tree.inline.is_none());
        }
    }
}

#[test]
fn nested_inventory_requires_unambiguous_siblings_and_a_single_visible_state() {
    let xml = inventory();
    let tree = parse(xml.as_bytes()).unwrap();
    let layout = tree.inline.as_ref().unwrap();
    assert_eq!(layout.flat.parts.len(), 13);
    assert_eq!(layout.flat.states, [(STATE.to_owned(), vec![true; 10])]);
    for (from, to) in [
        ("Yes,Yes,", "Yes,No,"),
        (r#"swHidden="NO""#, r#"swHidden="YES""#),
        (r#"swSuppressed="NO""#, r#"swSuppressed="YES""#),
        (r#"swCreationTime="27""#, r#"swCreationTime="28""#),
        (r#"swID="2" swDisplayMode"#, r#"swID="1" swDisplayMode"#),
        (r#"swReferenceNumber="3""#, r#"swReferenceNumber="2""#),
    ] {
        let changed = xml.replace(from, to);
        assert_ne!(changed, xml);
        let tree = parse(changed.as_bytes()).unwrap();
        assert_eq!(tree.rows.len(), 13);
        assert!(tree.inline.is_none(), "{from}");
    }
}

#[test]
fn repeated_groups_own_only_their_placed_children() {
    let tree = parse(inventory().as_bytes()).unwrap();
    let layout = &tree.inline.as_ref().unwrap().flat;
    let leaves = graphics::Layout {
        name: layout.name.clone(),
        bounds: layout.bounds,
        states: layout.states.clone(),
        parts: layout
            .parts
            .iter()
            .zip(&tree.rows)
            .filter(|(_, r)| !r.assembly)
            .map(|(p, _)| p.clone())
            .collect(),
    };
    let prototype = Mesh {
        vertices: [glam::Vec3::ZERO, glam::Vec3::X, glam::Vec3::Y]
            .map(|p| (p, glam::Vec3::Z))
            .to_vec(),
        indices: vec![0, 1, 2],
    };
    let (mesh, _) = place(&leaves, &tree, |_| Some(&prototype)).unwrap();
    let rows = mesh.components;
    assert_eq!(rows[0].indices, 0..30);
    assert_eq!(rows[3].indices, 6..15);
    assert_eq!(rows[7].indices, 15..21);
    assert_eq!(rows[10].indices, 21..27);
    assert_eq!(rows[8].name, rows[11].name);
    assert_eq!(rows[8].indices, 15..18);
    assert_eq!(rows[11].indices, 21..24);
    assert_eq!(rows[11].depth, 2);
    assert_eq!(rows[13].depth, 1);
    assert!(mesh.measure_source.is_none());
}

#[test]
fn enclosure_uses_all_children_and_the_transformed_box() {
    let part = |translation| Part {
        model: 1,
        id: 1,
        stamp: 1,
        configuration_id: 0,
        translation,
        rotation: DMat3::IDENTITY,
        bounds: [-DVec3::ONE, DVec3::ONE],
    };
    let middle = part(DVec3::ZERO);
    let left = part(-DVec3::X * 4.);
    let right = part(DVec3::X * 4.);
    let up = part(DVec3::Y * 3.);
    let bounds = [DVec3::new(-5., -1., -1.), DVec3::new(5., 4., 1.)];
    let s = Sphere::from_box(middle.bounds);
    let children = [(&middle, s), (&left, s), (&right, s), (&up, s)];
    let saved = enclosure(bounds, &children).unwrap();
    assert_eq!(saved.center, Sphere::from_box(bounds).center);
    assert!(enclosure(bounds, &children[..3]).is_none());
    let small = Sphere {
        center: DVec3::ZERO,
        radius: 1.,
    };
    let children = [
        (&middle, small),
        (&left, small),
        (&right, small),
        (&up, small),
    ];
    let saved = enclosure(bounds, &children).unwrap();
    assert_eq!(saved.center, DVec3::ZERO);
    assert_eq!(saved.radius, 5.);
}
