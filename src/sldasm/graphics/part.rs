//! Selected older SLDPRT files: display saved strips only after independent
//! checks against the stored body. This never relaxes solid conversion.
use std::{collections::HashMap, path::Path, process::Stdio};

use glam::{DVec3, Vec3};
use roxmltree::{Document, Node, ParsingOptions};

use super::{Mesh, faces, find, geometry, numbers, word};
use crate::{
    loaders::{self, LoadResult},
    sldasm::container,
    step::{self, Geometry, Preview},
};

const INVALID: &str = "Could not verify the saved SOLIDWORKS mesh. Export STEP instead.";

pub(crate) fn open(path: &Path, stdin: Stdio) -> LoadResult<(Geometry, &'static str)> {
    let stamp = loaders::source_stamp(path).ok_or(INVALID)?;
    let display =
        container::part_display(&loaders::read_bounded(path, 64 * 1024 * 1024)?, eligible);
    let Some(display) = display else {
        let mesh = step::converted(path, stdin)?;
        let label = Preview::SolidWorks.label(mesh.coarse);
        return Ok((mesh, label));
    };

    let reply = loaders::run_with_stdin(
        "formatlas-cad-preview",
        &["--watch", "--check-display"],
        path,
        stdin,
    )?;
    if loaders::source_stamp(path).as_ref() != Some(&stamp) {
        return Err("The part changed. Reopen it to see the new version.".into());
    }
    let mesh = decode(&display, &reply).ok_or(INVALID)?;
    Ok((mesh, "SOLIDWORKS · Experimental saved mesh · Not a solid"))
}

fn eligible(xml: &[u8]) -> bool {
    fn check(xml: &[u8]) -> Option<bool> {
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
        Some(
            nodes.next().is_none()
                && root.attribute("swVersion")? == "11000"
                && root.attribute("swObjCount")? == "3"
                && external.attribute("swObjCount")? == "0"
                && file.attribute("swDocType")? == "PART"
                && file.attribute("id")? == "3"
                && model.attribute("id")? == "2"
                && model.attribute("swFileRef")? == "3"
                && model.attribute("swName")? == file.attribute("swPath")?
                && model.attribute("swConfigurationId")? == "0"
                && model.attribute("swConfigurationName")? == "Default"
                && state.attribute("id")? == "1"
                && state.attribute("swModelRef")? == "2"
                && state.attribute("swID")? == "0"
                && state.attribute("swName")? == "Default"
                && state.attribute("swMostRecentConfiguration")? == "YES"
                && state.attribute("swConfigurationNeedsUpdate")? == "NO",
        )
    }
    check(xml) == Some(true)
}

fn decode(data: &[u8], reply: &[u8]) -> Option<Geometry> {
    let line = std::str::from_utf8(reply)
        .ok()?
        .strip_prefix("formatlas-display-check-v1 ")?;
    let (count, values) = line.split_once(' ')?;
    let expected = count.parse::<usize>().ok()?;
    let checks = numbers::<8>(values)?;
    let body = b"\xff\xff\xff\xff\0\0\0\0\0\0\0\0\x01\0\xff\xff\x01\0\x14\0uoTempBodyTessData_c";
    let at = find(data, body)?;
    let mut records = &data[at + body.len()..];
    if expected == 0
        || word(&mut records)? != expected
        || find(records, body).is_some()
        || find(&data[..at], super::STRIPS).is_some()
    {
        return None;
    }
    records = records.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempFaceTessData_c")?;
    let (mesh, tail) = faces(records, expected, b"\x38\x80")?;
    let prop = find(tail, b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c")?;
    if !(352..=4096).contains(&prop)
        || !(tail.ends_with(b"\x03\0\0\0\0\0\0\0") || tail.ends_with(b"\x08\0\0\0\0\0\0\0"))
    {
        return None;
    }
    checked(mesh, checks)
}

// Faces have separate vertex arrays. Only collapse near-zero roundoff at
// coordinate planes for the edge comparison, never for drawing or volume.
fn key(p: Vec3) -> [u32; 3] {
    p.to_array()
        .map(|x| if x.abs() < 1e-12 { 0 } else { x.to_bits() })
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

    let mut edges = HashMap::new();
    let mut six_volume = 0.;
    let mut double_area = 0.;
    for (i, t) in mesh.indices.chunks_exact(3).enumerate() {
        let [a, b, c] = [t[0], t[1], t[2]].map(|j| mesh.vertices[j as usize].0);
        let [u, v, w] = [a, b, c].map(key);
        for edge in [(u, v), (v, w), (w, u)] {
            if edge.0 == edge.1 || edges.insert(edge, i).is_some() {
                return None;
            }
        }
        let [a, b, c] = [a, b, c].map(|p| p.as_dvec3());
        let cross = (b - a).cross(c - a);
        double_area += cross.length();
        six_volume += (a - min).dot(cross);
    }
    // Approximate display triangles must agree with the original properties
    // within 0.1%. This tolerance is NOT used for the solid reader.
    let area_mm2 = double_area * 1e6 / 2.;
    let volume_mm3 = six_volume * 1e9 / 6.;
    if (area_mm2 / area - 1.).abs() > 0.001 || (volume_mm3 / volume - 1.).abs() > 0.001 {
        return None;
    }
    // Each edge needs one opposite and all triangles must be reachable.
    let mut visited = vec![false; mesh.indices.len() / 3];
    let mut pending = vec![0];
    while let Some(i) = pending.pop() {
        if std::mem::replace(&mut visited[i], true) {
            continue;
        }
        let t = &mesh.indices[3 * i..3 * i + 3];
        let [u, v, w] = [t[0], t[1], t[2]].map(|j| key(mesh.vertices[j as usize].0));
        for reverse in [(v, u), (w, v), (u, w)] {
            pending.push(*edges.get(&reverse)?);
        }
    }
    if visited.contains(&false) {
        return None;
    }
    geometry(
        mesh.vertices
            .into_iter()
            .map(|(p, n)| (p.as_dvec3(), n))
            .collect(),
        mesh.indices,
        vec![],
        min,
        max,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<swSolidWorks xmlns="http://www.solidworks.com/sw2003/schema" swVersion="11000" swObjCount="3">
        <swHeader swObjCount="1"><swFile id="3" swDocType="PART" swPath="T.sldprt"/></swHeader>
        <swModelList swObjCount="1"><swModel id="2" swFileRef="3" swName="T.sldprt"
          swConfigurationName="Default" swConfigurationId="0"/></swModelList>
        <swConfigurationList swObjCount="1"><swConfiguration id="1" swID="0" swModelRef="2"
          swName="Default" swMostRecentConfiguration="YES" swConfigurationNeedsUpdate="NO"/></swConfigurationList>
        <swExtFeatureList swObjCount="0"/></swSolidWorks>"#;

    #[test]
    fn only_a_current_single_part_can_request_display_checks() {
        assert!(eligible(XML.as_bytes()));
        for (old, new) in [
            ("11000", "17000"),
            ("PART", "ASSEMBLY"),
            ("NO", "YES"),
            ("swFileRef=\"3\"", "swFileRef=\"4\""),
            ("swObjCount=\"1\"", "swObjCount=\"2\""),
            ("</swModelList>", "<swModel/></swModelList>"),
        ] {
            assert!(!eligible(XML.replacen(old, new, 1).as_bytes()), "{old}");
        }
    }

    fn tetrahedron() -> Vec<u8> {
        let mut bytes =
            b"\xff\xff\xff\xff\0\0\0\0\0\0\0\0\x01\0\xff\xff\x01\0\x14\0uoTempBodyTessData_c"
                .to_vec();
        bytes.extend(b"\x04\0\xff\xff\x01\0\x14\0uoTempFaceTessData_c");
        let (o, x, y, z) = (Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z);
        for (i, [a, b, c]) in [[o, y, x], [o, x, z], [o, z, y], [x, y, z]]
            .into_iter()
            .enumerate()
        {
            if i > 0 {
                bytes.extend(b"\x38\x80");
            }
            let normal = (b - a).cross(c - a).normalize();
            bytes.extend(
                [1u32, 1, 4, 8, 2, 1, 3]
                    .into_iter()
                    .flat_map(u32::to_le_bytes),
            );
            for points in [[a, b, c], [normal; 3]] {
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
            bytes.extend([0; 388]);
        }
        bytes.extend(b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c\x03\0\0\0\0\0\0\0");
        bytes
    }

    #[test]
    fn compares_saved_strips_with_independent_solid_properties() {
        let source = "formatlas-display-check-v1 4 166666666.667 2366025.404 0 0 0 1000 1000 1000";
        let data = tetrahedron();
        let g = decode(&data, source.as_bytes()).unwrap();
        assert_eq!(g.indices.len(), 12);
        assert!(g.components.is_empty() && g.measure_source.is_none());
        for (from, to) in [
            ("v1", "v2"),
            (" 4 ", " 5 "),
            ("166666666", "167666666"),
            ("2366025", "2360000"),
            ("1000", "999.99"),
            ("1000", "NaN"),
        ] {
            assert!(decode(&data, source.replacen(from, to, 1).as_bytes()).is_none());
        }
        for i in [0, data.len() / 2, data.len() - 1] {
            assert!(decode(&data[..i], source.as_bytes()).is_none());
        }
        // A tiny crack still passes area, volume and bounding-box tolerance.
        let mut gap = data;
        let p = find(&gap, super::super::STRIPS).unwrap() + 36;
        gap[p..p + 4].copy_from_slice(&0.0000001f32.to_le_bytes());
        assert!(decode(&gap, source.as_bytes()).is_none());
    }
}
