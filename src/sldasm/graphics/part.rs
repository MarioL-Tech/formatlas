//! Selected older SLDPRT files: independently checked display strips or
//! a checked single-solid conversion, never a feature rebuild.
use std::{collections::HashSet, path::Path, process::Stdio};

use glam::{DVec3, Vec3};
use roxmltree::{Document, Node, ParsingOptions};

use super::{Mesh, faces, fields, find, geometry, material_names, numbers, string, uint, word};
use crate::{
    loaders::{self, LoadResult},
    sldasm::container,
    step::{self, Geometry, Preview},
};

pub(in crate::sldasm) mod history;

const INVALID: &str = "Could not verify the saved SOLIDWORKS mesh. Export STEP instead.";
const DISPLAY_CHECK: &str = "formatlas-display-check-v3 ";

pub(crate) fn open(path: &Path, stdin: Stdio) -> LoadResult<(Geometry, &'static str)> {
    let stamp = loaders::source_stamp(path).ok_or(INVALID)?;
    let display =
        container::part_display(&loaders::read_bounded(path, 64 * 1024 * 1024)?, eligible);
    let Some((layout, display)) = display else {
        let mesh = step::converted(path, stdin)?;
        let label = Preview::SolidWorks.label(mesh.coarse);
        return Ok((mesh, label));
    };

    use container::PartLayout::*;
    let (mode, version) = match layout {
        Sketch(10000) => ("--sketch-part=10000", 10000),
        Sketch(11000) => ("--sketch-part=11000", 11000),
        Gear10000 => ("--gear-part=10000", 10000),
        Block10000 => ("--block-part=10000", 10000),
        Chamfer11000 => ("--chamfer-part=11000", 11000),
        Imported10000 => ("--imported-part=10000", 10000),
        Legacy(10000) => ("--legacy-part=10000", 10000),
        Legacy(11000) => ("--legacy-part", 11000),
        Legacy(9000) => ("--check-display", 9000),
        _ => return Err(INVALID.into()),
    };
    let reply = loaders::run_with_stdin("formatlas-cad-preview", &["--watch", mode], path, stdin)?;
    if loaders::source_stamp(path).as_ref() != Some(&stamp) {
        return Err("The part changed. Reopen it to see the new version.".into());
    }
    preview(&display, &reply, version)
}

fn preview(display: &[u8], reply: &[u8], version: u32) -> LoadResult<(Geometry, &'static str)> {
    if version == 10000 || (version == 11000 && !reply.starts_with(DISPLAY_CHECK.as_bytes())) {
        let mesh = step::decode(reply)?;
        let label = Preview::SolidWorks.label(mesh.coarse);
        return Ok((mesh, label));
    }
    let mesh = decode(display, reply, version).ok_or(INVALID)?;
    Ok((mesh, "SOLIDWORKS · Experimental saved mesh · Not a solid"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::sldasm) struct Feature {
    id: usize,
    created: usize,
}

// One named Default state. The remaining records are
// appearance and feature references, not extra bodies. Verify the whole
// list, including repeated object references; never open material paths.
pub(in crate::sldasm) fn read_state(
    mut data: &[u8],
    version: u32,
) -> Option<(container::PartLayout, Vec<Feature>)> {
    fields(&mut data, &[version as usize, 0])?;
    data = data.strip_prefix(b"\xff\xff\x01\0\x11\0visStateKeyData_c")?;
    fields(&mut data, &[5, 0, 1, 0, 1, 1, 1, 1])?;
    if string(&mut data)? != "<Default>_Display State 1" {
        return None;
    }
    fields(&mut data, &[0; 4])?;
    let count = uint(&mut data)?;
    // Candidate only. Its eight face components need the original
    // LocalBodies attributes and display tables, checked in the helper.
    if (version, count) == (10000, 13) {
        return Some((container::PartLayout::Imported10000, vec![]));
    }
    let mut layout = match (version, count) {
        (10000, 6 | 7) => container::PartLayout::Legacy(version),
        (10000, 8 | 9) | (11000, 11) => container::PartLayout::Sketch(version),
        (10000, 10) => container::PartLayout::Gear10000,
        (11000, 12) => container::PartLayout::Chamfer11000,
        _ => return None,
    };
    let unit = |input: &mut &[u8]| {
        *input = input.strip_prefix(&[0; 43])?;
        if version == 11000 {
            fields(input, &[u32::MAX as usize; 4])?;
            fields(input, &[0, 0])?;
        }
        Some(())
    };
    data = data
        .strip_prefix(b"\xff\xff\x01\0\x0e\0moCompHolder_c\xff\xff\x01\0\x11\0moUnitComponent_c")?;
    unit(&mut data)?;
    fields(&mut data, &[1, 1, 2])?;
    data = data.strip_prefix(b"\xff\xff\x01\0\x23\0visStateVisualPropertiesAttribute_c")?;
    data = data.strip_prefix(b"\x01\0\0\0\xff\xff\x01\0\x14\0moVisualProperties_c")?;
    if version == 11000 {
        for gap in [12, 0, 156, 42, 16, 81, 12, 76, 8, 8] {
            super::take(&mut data, gap)?;
            string(&mut data)?;
        }
        fields(&mut data, &[0, 0, u32::MAX as usize, 0, 0])?;
    } else {
        let appearance = data.len();
        material_names(&mut data, 12)?;
        // The block carries the same appearance record in three other
        // streams. Check those copies and the cut reference separately.
        if count == 9 && appearance - data.len() == 513 && data.starts_with(&[0; 8]) {
            fields(&mut data, &[0, 0, u32::MAX as usize, 0])?;
            layout = container::PartLayout::Block10000;
        } else {
            fields(&mut data, &[0, 1, u32::MAX as usize, 0])?;
        }
    }
    data = data.strip_prefix(b"\xff\xff\x01\0\x1e\0visStateVisualStateAttribute_c")?;
    fields(&mut data, &[1, 1, 6, 1, 0])?;
    data = data.strip_prefix(b"\xff\xff\x01\0\x0f\0moCompFeature_c")?;
    // One holder, the model features, then four references
    // numbered 5 through 2. Only the last model feature defines the
    // second state attribute; later entries refer back to either one.
    let features = count - 5;
    let mut references = Vec::with_capacity(count - 1);
    let mut previous = usize::MAX;
    for i in 0..count - 1 {
        if i != 0 && word(&mut data)? != 0x800d {
            return None;
        }
        if word(&mut data)? != 0x8005 {
            return None;
        }
        unit(&mut data)?;
        let id = uint(&mut data)?;
        let created = uint(&mut data)?;
        if id >= previous || (i >= features && id != count - i) || created == 0 {
            return None;
        }
        references.push(Feature { id, created });
        previous = id;
        fields(&mut data, &[1, 1, 2])?;
        if i == 0 {
            data = data.strip_prefix(b"\x07\x80\x01\0\0\0\0\0")?;
        } else if word(&mut data)? != 16 {
            return None;
        }
        if i + 1 == features {
            if word(&mut data)? != 0x800b {
                return None;
            }
            fields(&mut data, &[1, 0, 6, 1, 0])?;
        } else {
            let reference = if i <= features { 12 } else { 15 + 2 * features };
            if word(&mut data)? != reference {
                return None;
            }
        }
    }
    (data == [0; 8]).then_some((layout, references))
}

fn eligible(xml: &[u8]) -> Option<container::PartStamp> {
    let doc = Document::parse_with_options(
        std::str::from_utf8(xml).ok()?,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 64,
            ..Default::default()
        },
    )
    .ok()?;
    let root = doc.root_element();
    let mut nodes = root.descendants().filter(Node::is_element);
    for name in [
        "swSolidWorks",
        "swHeader",
        "swFile",
        "swModelList",
        "swModel",
        "swConfigurationList",
        "swConfiguration",
        "swExtFeatureList",
    ] {
        if !nodes
            .next()?
            .has_tag_name(("http://www.solidworks.com/sw2003/schema", name))
        {
            return None;
        }
    }
    let mut sections = root.children().filter(Node::is_element);
    let mut single = || {
        let section = sections.next()?;
        if section.attribute("swObjCount")? != "1" {
            return None;
        }
        section.first_element_child()
    };
    let file = single()?;
    let model = single()?;
    let state = single()?;
    let external = sections.next()?;
    let path = file.attribute("swPath")?;
    let name = model.attribute("swName")?;
    let stem = path
        .rsplit(['/', '\\'])
        .next()?
        .rsplit_once('.')
        .filter(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("sldprt"))
        .map(|(stem, _)| stem);
    let mut compound_path = None;
    let version = match root.attribute("swVersion")? {
        "9000" => 9000,
        "10000" => {
            let stem = stem?;
            // A short model name may omit the extension, but do not
            // ignore any directory when matching a qualified model path.
            if state.attribute("swReference")? != stem {
                return None;
            }
            match model.attribute("swConfigurationFlags")? {
                "-2143288960" if name == path || (!path.contains(['/', '\\']) && name == stem) => {}
                // This flag is also used on other layouts. Require matching
                // visual, configuration and history records before dispatch.
                "-2143289216" if name == path => compound_path = Some(path.to_owned()),
                _ => return None,
            }
            10000
        }
        "11000" => 11000,
        _ => return None,
    };
    let created = file.attribute("swCreationTime")?.parse().ok()?;
    let modified = model.attribute("swLastModifiedStamp")?.parse().ok()?;
    (created != 0
        && modified != 0
        && nodes.next().is_none()
        && root.attribute("swObjCount")? == "3"
        && external.attribute("swObjCount")? == "0"
        && file.attribute("swDocType")? == "PART"
        && file.attribute("id")? == "3"
        && model.attribute("id")? == "2"
        && model.attribute("swFileRef")? == "3"
        && (version == 10000 || name == path)
        && model.attribute("swConfigurationId")? == "0"
        && model.attribute("swConfigurationName")? == "Default"
        && state.attribute("id")? == "1"
        && state.attribute("swModelRef")? == "2"
        && state.attribute("swID")? == "0"
        && state.attribute("swName")? == "Default"
        && state.attribute("swMostRecentConfiguration")? == "YES"
        && state.attribute("swConfigurationNeedsUpdate")? == "NO")
        .then_some(container::PartStamp {
            version,
            created,
            modified,
            compound_path,
            sketch_candidate: version == 11000
                && model.attribute("swConfigurationFlags") == Some("-2143289216")
                && stem.is_some()
                && state.attribute("swReference") == stem,
        })
}

fn face_checks<'a>(
    records: &'a [u8],
    tag: &[u8; 2],
    expected: usize,
    mut lines: std::str::Lines<'_>,
) -> Option<(Mesh, &'a [u8])> {
    // Same cap as FACE_LIMIT in the helper, bounding the all-pairs search.
    if !(1..=512).contains(&expected) {
        return None;
    }
    let mut native = Vec::with_capacity(expected);
    for _ in 0..expected {
        let coords = numbers::<6>(lines.next()?)?;
        let low = DVec3::from_slice(&coords);
        let high = DVec3::from_slice(&coords[3..]);
        if !low.cmple(high).all() {
            return None;
        }
        native.push([low, high]);
    }
    if lines.next().is_some() {
        return None;
    }

    let mut keys = HashSet::new();
    let mut matched = HashSet::new();
    faces(records, expected, tag, |mut meta, vertices| {
        let [low, high] = super::face_bounds(&mut meta)?;
        super::take(&mut meta, 8)?;
        // SWEntUnchanged keys are local to the part, not face ordinals.
        let id = uint(&mut meta)?;
        if id == 0 || !keys.insert(id) {
            return None;
        }
        // Native faces aren't in display order. Don't resolve an ambiguous
        // box by eliminating a match used by an earlier strip table.
        let [min_mm, max_mm] = [low, high].map(|p| p * 1000.);
        let mut candidates = native
            .iter()
            .enumerate()
            .filter(|(_, [lo, hi])| min_mm.abs_diff_eq(*lo, 1e-6) && max_mm.abs_diff_eq(*hi, 1e-6));
        if !matched.insert(candidates.next()?.0) || candidates.next().is_some() {
            return None;
        }
        // The enclosure is binary64, but positions were stored as binary32.
        let low = comparison(low.as_vec3());
        let high = comparison(high.as_vec3());
        vertices
            .iter()
            .all(|&(p, _)| {
                let p = comparison(p);
                p.cmpge(low).all() && p.cmple(high).all()
            })
            .then_some(())
    })
}

fn decode(data: &[u8], reply: &[u8], version: u32) -> Option<Geometry> {
    let mut lines = std::str::from_utf8(reply).ok()?.lines();
    let line = lines.next()?.strip_prefix(DISPLAY_CHECK)?;
    let (storage, line) = line.split_once(' ')?;
    if storage.parse::<u32>().ok()? != version {
        return None;
    }
    let (count, values) = line.split_once(' ')?;
    let expected = count.parse::<usize>().ok()?;
    let checks = numbers::<8>(values)?;
    let (prefix, tag): (&[u8], &[u8; 2]) = match version {
        9000 => (
            b"\xff\xfe\xff\0\0\0\0\0\0\0\0\0\xff\xff\xff\xff\x01\0",
            b"\x37\x80",
        ),
        11000 => (b"\xff\xff\xff\xff\0\0\0\0\0\0\0\0\x01\0", b"\x38\x80"),
        _ => return None,
    };
    let body = b"\xff\xff\x01\0\x14\0uoTempBodyTessData_c";
    let at = find(data, body)?;
    if !data[..at].ends_with(prefix) {
        return None;
    }
    let mut records = &data[at + body.len()..];
    if word(&mut records)? != expected
        || find(records, body).is_some()
        || find(&data[..at], super::STRIPS).is_some()
    {
        return None;
    }
    records = records.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempFaceTessData_c")?;
    let (mesh, tail) = face_checks(records, tag, expected, lines)?;
    let prop = find(tail, b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c")?;
    let standard_end = tail.ends_with(b"\x03\0\0\0\0\0\0\0");
    let valid_footer = match version {
        9000 => prop == 242 && standard_end,
        11000 => {
            (352..=4096).contains(&prop) && (standard_end || tail.ends_with(b"\x08\0\0\0\0\0\0\0"))
        }
        _ => false,
    };
    if !valid_footer {
        return None;
    }
    checked(mesh, checks)
}

// Ignore roundoff at coordinate planes only for the enclosure and edge
// comparisons, never for drawing or volume.
fn comparison(p: Vec3) -> Vec3 {
    Vec3::from_array(p.to_array().map(|x| if x.abs() < 1e-12 { 0. } else { x }))
}

pub(super) fn key(p: Vec3) -> [u32; 3] {
    comparison(p).to_array().map(f32::to_bits)
}

fn checked(mesh: Mesh, [volume, area, x0, y0, z0, x1, y1, z1]: [f64; 8]) -> Option<Geometry> {
    if mesh.indices.len() > 300_000 || mesh.indices.is_empty() || volume <= 0. || area <= 0. {
        return None;
    }
    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = -min;
    for &(p, _) in &mesh.vertices {
        min = min.min(p.as_dvec3());
        max = max.max(p.as_dvec3());
    }
    if !(min * 1000.).abs_diff_eq(DVec3::new(x0, y0, z0), 0.001)
        || !(max * 1000.).abs_diff_eq(DVec3::new(x1, y1, z1), 0.001)
    {
        return None;
    }

    let keys: Vec<_> = mesh.vertices.iter().map(|&(p, _)| key(p)).collect();
    super::closed(&mesh, &keys)?;
    let mut six_volume = 0.;
    let mut double_area = 0.;
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let vertices = triangle.map(|i| mesh.vertices[i as usize]);
        let cross = super::checked_normal(vertices)?;
        double_area += cross.length();
        six_volume += (vertices[0].0.as_dvec3() - min).dot(cross);
    }
    // Approximate display triangles must agree with the original properties
    // within 0.1%. This tolerance is NOT used for the solid reader.
    let area_mm2 = double_area * 1e6 / 2.;
    let volume_mm3 = six_volume * 1e9 / 6.;
    if (area_mm2 / area - 1.).abs() > 0.001 || (volume_mm3 / volume - 1.).abs() > 0.001 {
        return None;
    }
    let packed = geometry(
        mesh.vertices
            .into_iter()
            .map(|(p, n)| (p.as_dvec3(), n))
            .collect(),
        mesh.indices,
        vec![],
        min,
        max,
    )?;
    super::check_packed_normals(&packed)?;
    Some(packed)
}

#[cfg(test)]
mod tests {
    use super::*;

    mod sketch;

    const XML: &str = r#"<swSolidWorks xmlns="http://www.solidworks.com/sw2003/schema" swVersion="11000" swObjCount="3">
        <swHeader swObjCount="1"><swFile id="3" swDocType="PART" swPath="T.sldprt" swCreationTime="11"/></swHeader>
        <swModelList swObjCount="1"><swModel id="2" swFileRef="3" swName="T.sldprt" swLastModifiedStamp="42"
          swConfigurationName="Default" swConfigurationId="0"/></swModelList>
        <swConfigurationList swObjCount="1"><swConfiguration id="1" swID="0" swModelRef="2"
          swName="Default" swMostRecentConfiguration="YES" swConfigurationNeedsUpdate="NO"/></swConfigurationList>
        <swExtFeatureList swObjCount="0"/></swSolidWorks>"#;

    #[test]
    fn only_a_current_single_part_can_request_display_checks() {
        assert_eq!(eligible(XML.as_bytes()).unwrap().version, 11000);
        assert_eq!(
            eligible(XML.replace("11000", "9000").as_bytes())
                .unwrap()
                .version,
            9000
        );
        for (old, new) in [
            ("11000", "17000"),
            ("\"42\"", "\"0\""),
            ("PART", "ASSEMBLY"),
            ("NO", "YES"),
            ("swFileRef=\"3\"", "swFileRef=\"4\""),
            ("swObjCount=\"1\"", "swObjCount=\"2\""),
            ("</swModelList>", "<swModel/></swModelList>"),
        ] {
            assert!(
                eligible(XML.replacen(old, new, 1).as_bytes()).is_none(),
                "{old}"
            );
        }
    }

    fn xml10000() -> String {
        XML.replace("11000", "10000")
            .replace(
                "swLastModifiedStamp",
                r#"swConfigurationFlags="-2143288960" swLastModifiedStamp"#,
            )
            .replace(
                "swMostRecentConfiguration",
                r#"swReference="T" swMostRecentConfiguration"#,
            )
    }

    #[test]
    fn short_part_names_require_the_same_configuration_reference() {
        let xml = xml10000();
        assert_eq!(eligible(xml.as_bytes()).unwrap().version, 10000);
        let short = xml.replace(r#"swName="T.sldprt""#, r#"swName="T""#);
        assert!(eligible(short.as_bytes()).is_some());
        for bad in [
            short.replace("T.sldprt", "prefix/T.sldprt"),
            short.replace("T.sldprt", "T.sldasm"),
            short.replace(r#"swReference="T""#, r#"swReference="Other""#),
            short.replace("10000", "11000"),
            short.replace("-2143288960", "0"),
        ] {
            assert!(eligible(bad.as_bytes()).is_none());
        }
    }

    fn single_state(data: &[u8], version: u32) -> Option<container::PartLayout> {
        Some(read_state(data, version)?.0)
    }

    fn visual(version: u32, count: u32) -> Vec<u8> {
        fn words(data: &mut Vec<u8>, values: &[u32]) {
            data.extend(values.iter().flat_map(|x| x.to_le_bytes()));
        }
        let mut v = vec![];
        let mut unit = vec![0; 43];
        if version == 11000 {
            unit.extend([255; 16]);
            unit.extend([0; 8]);
        }
        words(&mut v, &[version, 0]);
        v.extend(b"\xff\xff\x01\0\x11\0visStateKeyData_c");
        words(&mut v, &[5, 0, 1, 0, 1, 1, 1, 1]);
        v.extend(b"\xff\xfe\xff\x19");
        v.extend(
            "<Default>_Display State 1"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        words(&mut v, &[0, 0, 0, 0, count]);
        v.extend(b"\xff\xff\x01\0\x0e\0moCompHolder_c\xff\xff\x01\0\x11\0moUnitComponent_c");
        v.extend(&unit);
        words(&mut v, &[1, 1, 2]);
        v.extend(b"\xff\xff\x01\0\x23\0visStateVisualPropertiesAttribute_c\x01\0\0\0\xff\xff\x01\0\x14\0moVisualProperties_c");
        let gaps: &[usize] = if version == 11000 {
            &[12, 0, 156, 42, 16, 81, 12, 76, 8, 8]
        } else {
            &[12, 0, 72, 16, 81, 12, 76, 8, 8]
        };
        for &gap in gaps {
            v.extend(vec![0; gap]);
            v.extend(b"\xff\xfe\xff\0");
        }
        if version == 11000 {
            words(&mut v, &[0, 0, u32::MAX, 0, 0]);
        } else {
            words(&mut v, &[0, 1, u32::MAX, 0]);
        }
        v.extend(b"\xff\xff\x01\0\x1e\0visStateVisualStateAttribute_c");
        words(&mut v, &[1, 1, 6, 1, 0]);
        v.extend(b"\xff\xff\x01\0\x0f\0moCompFeature_c");
        let first = 25 + count - 6;
        for id in (25..=first).rev().chain((2..=5).rev()) {
            if id != first {
                v.extend(b"\x0d\x80");
            }
            v.extend(b"\x05\x80");
            v.extend(&unit);
            // Leave room between sketch IDs for their extrusions.
            let key = if id > 25 && count != 10 {
                25 + 2 * (id - 25)
            } else {
                id
            };
            words(&mut v, &[key, key + 100, 1, 1, 2]);
            if id == first {
                v.extend(b"\x07\x80\x01\0\0\0\0\0");
            } else {
                v.extend([16, 0]);
            }
            if id == 25 {
                v.extend(b"\x0b\x80");
                words(&mut v, &[1, 0, 6, 1, 0]);
            } else {
                v.extend([if id >= 5 { 12 } else { (5 + 2 * count) as u8 }, 0]);
            }
        }
        v.extend([0; 8]);
        v
    }

    #[test]
    fn imported_candidate_needs_the_expected_version_and_a_complete_checked_mesh() {
        let v = visual(10000, 13);
        assert_eq!(
            single_state(&v, 10000),
            Some(container::PartLayout::Imported10000)
        );
        assert!(single_state(&v, 11000).is_none());
        assert!(single_state(&visual(10000, 12), 10000).is_none());
        assert!(preview(&[], b"formatlas-display-check-v3 10000 35 ", 10000).is_err());
    }

    #[test]
    fn single_state_requires_all_feature_links_and_one_default() {
        let v = visual(10000, 6);
        assert_eq!(
            single_state(&v, 10000),
            Some(container::PartLayout::Legacy(10000))
        );
        for i in [31, 63, 69, 133, v.len() - 12, v.len() - 10, v.len() - 1] {
            let mut bad = v.clone();
            bad[i] ^= 1;
            assert!(single_state(&bad, 10000).is_none());
        }
        assert!(single_state(&v[..v.len() - 1], 10000).is_none());
    }

    #[test]
    fn sketch_conversion_needs_matching_configuration_headers_and_state() {
        use container::PartLayout::{Legacy, Sketch};
        let xml = XML
            .replace(
                "swLastModifiedStamp",
                r#"swConfigurationFlags="-2143289216" swLastModifiedStamp"#,
            )
            .replace(
                "swMostRecentConfiguration",
                r#"swReference="T" swMostRecentConfiguration"#,
            );
        let mut header = b"\xff\xff\x01\0\x0a\0moHeader_c".to_vec();
        let start = header.len();
        header.extend([0; 150]);
        header[start] = 5;
        header[start + 12] = 11;
        header[start + 34] = 4;
        let state = visual(11000, 11);
        let read = |xml: &str, main: &[u8], config: &[u8], state: &[u8]| {
            let data = container::tests::package(&[
                ("swXmlContents/FEATURES", xml.as_bytes()),
                ("Contents/DisplayLists", b"mesh"),
                ("ModelStamps", b"\x0b\0\0\0\x2a\0\0\0\x05\0\0\0"),
                ("_DL_VERSION_11000/DLUpdateStamp", b"\x2a\0\0\0\0\0"),
                ("Header2", main),
                ("Contents/Config-0-ModelHeader", config),
                ("ThirdPtyStore/VisualStates", state),
            ]);
            container::part_display(&data, eligible).unwrap().0
        };
        assert_eq!(read(&xml, &header, &header, &state), Sketch(11000));
        let chamfer = visual(11000, 12);
        assert_eq!(
            read(&xml, &header, &header, &chamfer),
            container::PartLayout::Chamfer11000
        );
        assert_eq!(read(XML, &header, &header, &chamfer), Legacy(11000));
        assert!(single_state(&visual(11000, 13), 11000).is_none());
        assert_eq!(read(XML, &header, &header, &state), Legacy(11000));
        assert_eq!(
            read(&xml, &header, &header, &visual(10000, 9)),
            Legacy(11000)
        );
        for i in [0, start, start + 12, start + 34] {
            let mut bad = header.clone();
            bad[i] ^= 1;
            assert_eq!(read(&xml, &header, &bad, &state), Legacy(11000));
            assert_eq!(read(&xml, &bad, &bad, &state), Legacy(11000));
        }
    }

    #[test]
    fn extended_states_bind_the_layout_and_all_feature_handles() {
        for (version, count) in [(10000, 8), (10000, 9), (11000, 11)] {
            let v = visual(version, count);
            assert_eq!(
                single_state(&v, version),
                Some(container::PartLayout::Sketch(version))
            );
            assert!(single_state(&v, 21000 - version).is_none());
            assert_eq!(
                single_state(&visual(version, 10), version),
                (version == 10000).then_some(container::PartLayout::Gear10000)
            );
            for i in [31, 69, 133, v.len() - 12, v.len() - 10, v.len() - 1] {
                let mut bad = v.clone();
                bad[i] ^= 1;
                assert!(single_state(&bad, version).is_none());
            }
        }
    }

    #[test]
    fn only_symmetric_solid_routes_can_receive_geometry_instead_of_properties() {
        let mut bytes = b"formatlas-mesh-v4\n1 3 detail mm 1\n".to_vec();
        for point in [Vec3::ZERO, Vec3::X, Vec3::Y] {
            for v in [point, Vec3::Z] {
                bytes.extend(v.to_array().into_iter().flat_map(f32::to_le_bytes));
            }
        }
        bytes.extend([0u32, 1, 2].into_iter().flat_map(u32::to_le_bytes));
        let (mesh, label) = preview(&[], &bytes, 11000).unwrap();
        assert_eq!(label, Preview::SolidWorks.label(false));
        assert!(
            preview(
                &[],
                b"formatlas-display-check-v3 10000 6 24 52 -1 -2 -3 1 1 1",
                10000
            )
            .is_err()
        );
        assert!(mesh.measure_source.is_none());
        assert!(
            preview(&[], &bytes, 10000)
                .unwrap()
                .0
                .measure_source
                .is_none()
        );
        assert!(preview(&[], &bytes, 9000).is_err());
        bytes.pop();
        assert!(preview(&[], &bytes, 11000).is_err());
    }

    fn tetrahedron(older: bool) -> Vec<u8> {
        tetrahedron_with_rotation(older, false)
    }

    fn tetrahedron_with_rotation(older: bool, rotate: bool) -> Vec<u8> {
        let mut bytes = if older {
            b"\xff\xfe\xff\0\0\0\0\0\0\0\0\0\xff\xff\xff\xff\x01\0".to_vec()
        } else {
            b"\xff\xff\xff\xff\0\0\0\0\0\0\0\0\x01\0".to_vec()
        };
        bytes.extend(b"\xff\xff\x01\0\x14\0uoTempBodyTessData_c");
        bytes.extend(b"\x04\0\xff\xff\x01\0\x14\0uoTempFaceTessData_c");
        let (o, x, y, z) = (Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z);
        for (i, [a, b, c]) in [[o, y, x], [o, x, z], [o, z, y], [x, y, z]]
            .into_iter()
            .enumerate()
        {
            if i > 0 {
                bytes.extend(if older { b"\x37\x80" } else { b"\x38\x80" });
            }
            let positions = [a, b, c].map(|p| {
                if rotate {
                    Vec3::new(1. - p.x, 1. - p.y, p.z)
                } else {
                    p
                }
            });
            let [u, v, w] = positions;
            let normal = (v - u).cross(w - u).normalize();
            bytes.extend(
                [1u32, 1, 4, 8, 2, 1, 3]
                    .into_iter()
                    .flat_map(u32::to_le_bytes),
            );
            for points in [positions, [normal; 3]] {
                bytes.extend([12u32, 100, 2, 3].into_iter().flat_map(u32::to_le_bytes));
                for p in points {
                    bytes.extend(p.to_array().into_iter().flat_map(f32::to_le_bytes));
                }
            }
            bytes.extend(
                [4u32, 8, 2, 4, 0, 0, 0, 0, 4, 8, 2, 1, 4, 1, 8, 2, 4, 0]
                    .into_iter()
                    .flat_map(u32::to_le_bytes),
            );
            bytes.extend([0u32, 0, 1].into_iter().flat_map(u32::to_le_bytes));
            let low = a.min(b).min(c).as_dvec3();
            let high = a.max(b).max(c).as_dvec3();
            for v in [(low + high) * 0.5, high, low] {
                bytes.extend(v.to_array().into_iter().flat_map(f64::to_le_bytes));
            }
            bytes.extend(((high - low).length() * 0.5).to_le_bytes());
            bytes.extend([0, 1, i as u32 + 1].into_iter().flat_map(u32::to_le_bytes));
            bytes.extend(vec![0; if older { 138 } else { 296 }]);
        }
        bytes.extend(b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c\x03\0\0\0\0\0\0\0");
        bytes
    }

    // Deliberately not in the order of the four saved strip tables.
    const TETRA: &str =
        "formatlas-display-check-v3 11000 4 166666666.667 2366025.404 0 0 0 1000 1000 1000
0 0 0 1000 1000 1000
0 0 0 0 1000 1000
0 0 0 1000 0 1000
0 0 0 1000 1000 0";

    #[test]
    fn saved_strips_must_stay_on_their_own_faces() {
        for (older, version) in [(true, 9000), (false, 11000)] {
            let reply = TETRA.replace("11000", &version.to_string());
            let data = tetrahedron(older);
            assert!(decode(&data, reply.as_bytes(), version).is_some());
            // Rotate the triangles 180 degrees about the box center, leaving
            // the face records untouched. All whole-body checks still agree.
            let data = tetrahedron_with_rotation(older, true);
            assert!(decode(&data, reply.as_bytes(), version).is_none());
        }
    }

    #[test]
    fn saved_face_boxes_require_a_complete_one_to_one_match() {
        let data = tetrahedron(false);
        let (prefix, _) = TETRA.rsplit_once('\n').unwrap();
        for reply in [
            prefix.to_owned(),
            format!("{TETRA}\n0 0 0 1 1 0"),
            format!("{prefix}\n0 0 0 1000 1000 1000"),
            format!("{prefix}\n0 0 0 1000 1000 0.000002"),
            format!("{prefix}\n0 0 0 1000 1000 NaN"),
            format!("{prefix}\n0 0 0 1000 1000 -0.0000001"),
        ] {
            assert!(decode(&data, reply.as_bytes(), 11000).is_none());
        }
        let at = find(&data, super::super::STRIPS).unwrap() - 8;
        let mut first = &data[at..];
        super::super::face(&mut first, &mut Mesh::default(), false).unwrap();
        let key = data.len() - first.len() + 100;
        assert_eq!(data[key], 1);
        for id in [0, 2] {
            let mut changed = data.clone();
            changed[key] = id;
            assert!(decode(&changed, TETRA.as_bytes(), 11000).is_none());
        }
    }

    #[test]
    fn saved_strips_require_agreement_at_every_corner() {
        for (older, version) in [(true, 9000), (false, 11000)] {
            let reply = TETRA.replace("11000", &version.to_string());
            let data = tetrahedron(older);
            // First face is in the XY plane, pointing down. Change one
            // unit normal without touching the positions or properties.
            let normal = find(&data, super::super::STRIPS).unwrap() + 20 + 52 + 16;
            for corner in [1, 2, 0] {
                let at = normal + 12 * corner;
                let mut changed = data.clone();
                assert_eq!(super::super::point(&changed[at..at + 12]), -Vec3::Z);
                changed[at + 8..at + 12].copy_from_slice(&1f32.to_le_bytes());
                assert!(decode(&changed, reply.as_bytes(), version).is_none());
            }
        }
    }

    #[test]
    fn saved_strip_subdivision_must_survive_display_packing() {
        // Split both faces along OX. The short segment pairs exactly
        // in source coordinates but can disappear after centering.
        let split = |distance: f32| {
            let (o, x, y, z) = (Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z);
            let p = x * distance;
            let mut mesh = Mesh::default();
            for [a, b, c] in [
                [o, y, p],
                [p, y, x],
                [o, p, z],
                [p, x, z],
                [o, z, y],
                [x, y, z],
            ] {
                let normal = (b - a).cross(c - a).normalize();
                for position in [a, b, c] {
                    mesh.indices.push(mesh.vertices.len() as u32);
                    mesh.vertices.push((position, normal));
                }
            }
            checked(
                mesh,
                [166666666.667, 2366025.404, 0., 0., 0., 1000., 1000., 1000.],
            )
        };
        assert!(split(1e-5).is_some());
        assert!(split(1e-9).is_none());
    }

    #[test]
    fn compares_saved_strips_with_independent_solid_properties() {
        let source = TETRA;
        let data = tetrahedron(false);
        let older = tetrahedron(true);
        let old_reply = source.replace("11000", "9000");
        assert!(decode(&older, old_reply.as_bytes(), 9000).is_some());
        assert!(decode(&older, source.as_bytes(), 9000).is_none());
        assert!(decode(&data, old_reply.as_bytes(), 9000).is_none());
        assert!(decode(&older, source.as_bytes(), 11000).is_none());
        let g = decode(&data, source.as_bytes(), 11000).unwrap();
        assert_eq!(g.indices.len(), 12);
        assert!(g.components.is_empty() && g.measure_source.is_none());
        for (from, to) in [
            ("v3", "v2"),
            (" 4 ", " 5 "),
            ("166666666", "167666666"),
            ("2366025", "2360000"),
            ("1000", "999.99"),
            ("1000", "NaN"),
        ] {
            assert!(decode(&data, source.replacen(from, to, 1).as_bytes(), 11000).is_none());
        }
        for i in [0, data.len() / 2, data.len() - 1] {
            assert!(decode(&data[..i], source.as_bytes(), 11000).is_none());
        }
        // A tiny crack still passes area, volume and bounding-box tolerance.
        let mut gap = data;
        let p = find(&gap, super::super::STRIPS).unwrap() + 36;
        gap[p..p + 4].copy_from_slice(&0.0000001f32.to_le_bytes());
        assert!(decode(&gap, source.as_bytes(), 11000).is_none());
    }
}
