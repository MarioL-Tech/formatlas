use super::*;
use crate::sldasm::tree::parse;

fn xml() -> String {
    let mut files = String::new();
    let mut models = String::new();
    let mut refs = String::new();
    for i in 1..=5 {
        files.push_str(&format!(
            r#"<swFile id="1{i}" swCreationTime="2{i}"
          swDocType="PART" swPath="Part{i}.sldprt"/>"#
        ));
        models.push_str(&format!(
            r#"<swModel id="2{i}" swFileRef="1{i}" swName="Part{i}"
            swConfigurationFlags="-2143289088" swConfigurationName="Default" swConfigurationId="0"
            swLastModifiedStamp="12" swBoundingBox="-1 -1 -1 1 1 1"/>"#
        ));
        refs.push_str(&format!(
            r#"<swReference id="3{i}" swModelRef="2{i}" swName="Part{i}"
            swReferenceNumber="1" swID="{i}" swDisplayMode="6" swZone="NO"
            swHlrDisplayQuality="1" swEdgesInShadedMode="NO"
            swConfigurationName="Default" swConfigurationId="0"
            swTransform="1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1" swHidden="NO"
            swSuppressed="NO" swFlexible="NO" swIsVirtualComponent="NO" swExcludeFromBOM="NO"/>"#
        ));
    }
    format!(
        r#"<swSolidWorks xmlns="http://www.solidworks.com/sw2003/schema" swVersion="11000">
        <swHeader><swFile id="10" swCreationTime="91" swDocType="ASSEMBLY" swPath="Fixture.sldasm"/>{files}</swHeader>
        <swModelList><swModel id="20" swFileRef="10" swName="Fixture" swConfigurationFlags="-2147221120"
        swConfigurationName="Default" swConfigurationId="0" swLastModifiedStamp="104"
        swBoundingBox="-1 -1 -1 1 1 1" swAssemblyFeatureEffectedComponents="">{refs}</swModel>{models}</swModelList>
        <swConfigurationList><swConfiguration id="40" swName="Default" swReference="Fixture" swID="0"
        swModelRef="20" swMostRecentConfiguration="YES" swConfigurationNeedsUpdate="NO">
        <swDisplayStateList swCompNameList="4,2,1,3,5,">
        <swDisplayState swDisplayStateName="Display State-1" swShowState="Yes,Yes,Yes,Yes,Yes,"/>
        </swDisplayStateList></swConfiguration></swConfigurationList></swSolidWorks>"#
    )
}

#[test]
fn unlinked_inventory_needs_one_current_all_visible_default() {
    let src = xml();
    assert!(parse(src.as_bytes()).unwrap().inline.unwrap().unlinked);
    for (from, to) in [
        ("Yes,", "No,"),
        ("4,2,1,3,5,", "4,2,1,2,5,"),
        ("-2143289088", "-2143289216"),
        ("Display State-1", "Other"),
        (r#"swHidden="NO""#, r#"swHidden="YES""#),
        (r#"swSuppressed="NO""#, r#"swSuppressed="YES""#),
        (r#"swDisplayMode="6""#, r#"swDisplayMode="5""#),
        (
            r#"swConfigurationNeedsUpdate="NO""#,
            r#"swConfigurationNeedsUpdate="YES""#,
        ),
        (r#"swID="0""#, r#"swID="0" swLinkDS="Display State-1,""#),
    ] {
        let changed = src.replacen(from, to, 1);
        assert_ne!(src, changed);
        let tree = parse(changed.as_bytes()).unwrap();
        assert_eq!(tree.rows.len(), 5);
        assert!(tree.inline.is_none(), "{from}");
    }
}

#[test]
fn enclosing_pair_accounts_for_radii_and_all_other_parts() {
    let tree = parse(xml().as_bytes()).unwrap();
    let mut parts = tree.inline.unwrap().flat.parts;
    // The farthest centers (0, 10) are not the limiting pair (0, 9).
    parts[0].translation.x = 0.;
    parts[1].translation.x = 10.;
    parts[2].translation.x = 9.;
    parts[2].bounds = [-DVec3::splat(2.), DVec3::splat(2.)];
    let bounds = [DVec3::new(-1., -2., -2.), DVec3::new(11., 2., 2.)];
    let (c, r) = enclosure(&parts, bounds).unwrap();
    assert!((r - (9. + 3. * 3f64.sqrt()) * 0.5).abs() < 1e-12);
    assert!((c.x - r + 3f64.sqrt()).abs() < 1e-12);
    assert!(enclosure(&parts, [bounds[0], bounds[1] + DVec3::X]).is_none());
    parts[3].translation.y = 1.;
    parts[4].translation.y = -1.;
    assert!(enclosure(&parts, bounds).is_none());
}

fn class(b: &mut Vec<u8>, name: &str) {
    b.extend([255, 255, 1, 0, name.len() as u8, 0]);
    b.extend(name.as_bytes());
}
fn text(b: &mut Vec<u8>, value: &str) {
    b.extend([255, 254, 255, value.len() as u8]);
    b.extend(value.encode_utf16().flat_map(u16::to_le_bytes));
}
fn fields32(b: &mut Vec<u8>, values: &[u32]) {
    b.extend(values.iter().flat_map(|x| x.to_le_bytes()));
}

#[test]
fn visual_context_order_is_independent_but_every_binding_must_match() {
    let tree = parse(xml().as_bytes()).unwrap();
    let layout = tree.inline.as_ref().unwrap();
    let mut b = Vec::new();
    fields32(&mut b, &[11000, 0]);
    class(&mut b, "visStateKeyData_c");
    fields32(&mut b, &[5, 0, 1, 0, 1, 1, 1, 1]);
    text(&mut b, "Display State-1");
    fields32(&mut b, &[0, 0, 0, 5]);
    let mut bindings = Bindings::new();
    let mut changes = vec![];
    for id in (1u8..=5).rev() {
        let byte = 40 + id;
        bindings.insert(id as usize, (byte, [0, id as usize, 0]));
        if id == 5 {
            class(&mut b, "moContextChainComponent_c");
            b.extend([0; 2]);
            class(&mut b, "moReferenceChain_c");
            b.extend([1, 0]);
            class(&mut b, "moExtFeatureList_c");
            fields32(&mut b, &[1]);
            class(&mut b, "moExtFeature_c");
            class(&mut b, "moCStringHandle_c");
            text(&mut b, "");
            b.extend([11, 128]);
            text(&mut b, "Fixture");
        } else {
            b.extend([
                3, 128, 0, 0, 5, 128, 1, 0, 7, 128, 1, 0, 0, 0, 9, 128, 12, 0, 13, 0,
            ]);
        }
        b.extend([3, 0, 0]);
        changes.push(b.len());
        fields32(&mut b, &[91]);
        for _ in 0..3 {
            text(&mut b, "");
        }
        fields32(&mut b, &[u32::MAX]);
        changes.extend([b.len(), b.len() + 1, b.len() + 11]);
        b.push(byte);
        fields32(&mut b, &[id as u32]);
        b.extend([11, 128]);
        text(&mut b, &format!("Part{id}-1"));
        b.extend([0, 0]);
        fields32(&mut b, &[u32::MAX, 0]);
        text(&mut b, "");
        fields32(&mut b, &[u32::MAX, 203]);
        if id == 5 {
            class(&mut b, "moExtObject_c");
        } else {
            b.extend([15, 128]);
        }
        b.extend([12, 0, 13, 0, 3, 0, 0]);
        fields32(&mut b, &[91]);
        text(&mut b, "");
        text(&mut b, "");
        b.extend([0; 9]);
        fields32(&mut b, &[1, u32::MAX]);
        text(&mut b, "");
        changes.push(b.len() + 8);
        fields32(&mut b, &[u32::MAX, 0, id as u32, 0, 1, 1, 3]);
        if id == 5 {
            class(&mut b, "visStateVisualPropertiesAttribute_c");
            b.extend([1, 0, 0, 0, 0, 0]);
            class(&mut b, "visStateVisualStateAttribute_c");
            changes.push(b.len() + 4);
            fields32(&mut b, &[1, 1, 6, 0, 1]);
            class(&mut b, "visStateDisplayStateAttribute_c");
            fields32(&mut b, &[1]);
            text(&mut b, "<Default>_Display State 1");
            fields32(&mut b, &[1]);
        } else {
            changes.extend([b.len(), b.len() + 2, b.len() + 4]);
            b.extend([18, 0, 20, 0, 22, 0]);
        }
    }
    fields32(&mut b, &[3]);
    for id in (3..=5).rev() {
        if id == 5 {
            class(&mut b, "moCompFeature_c");
            class(&mut b, "moUnitComponent_c");
        } else {
            b.extend([47, 128, 49, 128]);
        }
        b.extend([0; 43]);
        b.extend([255; 16]);
        b.extend([0; 8]);
        fields32(&mut b, &[id, 87, 1, 1, 2]);
        b.extend([18, 0]);
        if id == 5 {
            b.extend([19, 128]);
            fields32(&mut b, &[1, 0, 6, 1, 0]);
        } else {
            b.extend([51, 0]);
        }
    }
    b.extend([0; 8]);
    let verify = |data: &[u8]| nested::unlinked_state(data, layout, &tree, bindings.clone());
    assert_eq!(verify(&b), Some(()));
    for at in changes {
        b[at] ^= 1;
        assert_eq!(verify(&b), None, "offset {at}");
        b[at] ^= 1;
    }
    assert_eq!(verify(&b[..b.len() - 1]), None);
    b.push(0);
    assert_eq!(verify(&b), None);
}
