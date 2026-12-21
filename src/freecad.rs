//! Read saved shapes and rigid placements, without executing FreeCAD or
//! following references outside the archive.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read},
    path::Path,
};

use glam::{DQuat, DVec3};
use roxmltree::{Document, Node, ParsingOptions};
use tempfile::TempDir;
use zip::ZipArchive;

use crate::loaders::LoadResult;

const MIB: u64 = 1024 * 1024;
const LIMIT: &str = "This FreeCAD file exceeds the preview limits.";
const INVALID: &str = "Invalid or incomplete FreeCAD document.";
const UNSUPPORTED: &str = "Unsupported FreeCAD shape, placement or link. Export STEP instead.";

fn xml(source: &str) -> LoadResult<Document<'_>> {
    Document::parse_with_options(
        source,
        ParsingOptions {
            nodes_limit: 150_000,
            allow_dtd: false,
            ..Default::default()
        },
    )
    .map_err(|_| INVALID.into())
}

fn read_xml(archive: &mut ZipArchive<File>, name: &str) -> LoadResult<String> {
    let part = archive.by_name(name).map_err(|_| INVALID)?;
    let mut text = String::new();
    part.take(4 * MIB + 1)
        .read_to_string(&mut text)
        .map_err(|_| INVALID)?;
    if text.len() as u64 > 4 * MIB {
        return Err(LIMIT.into());
    }
    Ok(text)
}

fn child<'a>(node: Node<'a, '_>, tag: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|c| c.has_tag_name(tag))
}

fn property<'a>(node: Node<'a, '_>, name: &str) -> Option<Node<'a, 'a>> {
    child(node, "Properties")?
        .children()
        .find(|p| p.has_tag_name("Property") && p.attribute("name") == Some(name))?
        .first_element_child()
}

fn visible(node: Node<'_, '_>) -> LoadResult<bool> {
    // Never choose between conflicting saved visibility, group or link properties.
    let mut names = HashSet::new();
    for property in child(node, "Properties")
        .ok_or(INVALID)?
        .children()
        .filter(|p| p.has_tag_name("Property"))
    {
        if !names.insert(property.attribute("name").ok_or(INVALID)?) {
            return Err(INVALID.into());
        }
    }
    match property(node, "Visibility").and_then(|v| v.attribute("value")) {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => Err(UNSUPPORTED.into()),
    }
}

#[derive(Clone, Copy, Default)]
struct Placement {
    translation: DVec3,
    rotation: DQuat,
}

impl Placement {
    fn read(obj: Node<'_, '_>, name: &str) -> LoadResult<Self> {
        let p = property(obj, name)
            .filter(|p| p.has_tag_name("PropertyPlacement"))
            .ok_or(UNSUPPORTED)?;
        let number = |attr| {
            p.attribute(attr)?
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        };
        let [x, y, z, i, j, k, w] = ["Px", "Py", "Pz", "Q0", "Q1", "Q2", "Q3"].map(number);
        let rotation = DQuat::from_xyzw(
            i.ok_or(INVALID)?,
            j.ok_or(INVALID)?,
            k.ok_or(INVALID)?,
            w.ok_or(INVALID)?,
        );
        if (rotation.length_squared() - 1.0).abs() > 1e-8 {
            return Err(INVALID.into());
        }
        Ok(Self {
            translation: DVec3::new(x.ok_or(INVALID)?, y.ok_or(INVALID)?, z.ok_or(INVALID)?),
            rotation: rotation.normalize(),
        })
    }

    fn compose(self, local: Self) -> Self {
        Self {
            translation: self.translation + self.rotation * local.translation,
            rotation: self.rotation * local.rotation,
        }
    }
}

struct Part<'a> {
    name: String,
    member: &'a str,
    placement: Placement,
    replace: bool,
}

fn shape_file<'a>(obj: Node<'a, '_>) -> LoadResult<&'a str> {
    property(obj, "Shape")
        .filter(|s| s.has_tag_name("Part"))
        .and_then(|s| s.attribute("file"))
        .filter(|f| f.ends_with(".brp") && !f.contains(['/', '\\']))
        .ok_or_else(|| UNSUPPORTED.into())
}

// Only direct, unscaled internal links to a standalone saved feature. A
// LinkTransform=false occurrence replaces the BREP's own top-level location.
fn link<'a>(obj: Node<'a, '_>) -> LoadResult<(&'a str, bool)> {
    let value = |key| property(obj, key)?.attribute("value");
    let target = property(obj, "LinkedObject").ok_or(UNSUPPORTED)?;
    let scale = property(obj, "ScaleVector").ok_or(UNSUPPORTED)?;
    if !target.has_tag_name("XLink")
        || target.attribute("file") != Some("")
        || target
            .attributes()
            .any(|a| !matches!(a.name(), "file" | "stamp" | "name"))
        || target.children().any(|n| n.is_element())
        || value("ElementCount") != Some("0")
        || !property(obj, "ElementList")
            .is_some_and(|n| n.attribute("count") == Some("0") && n.first_element_child().is_none())
        || value("VisibilityList") != Some("")
        || value("LinkCopyOnChange") != Some("0")
        || value("LinkExecute") != Some("")
        || value("Scale").and_then(|v| v.parse::<f64>().ok()) != Some(1.0)
        || ["valueX", "valueY", "valueZ"]
            .iter()
            .any(|&axis| scale.attribute(axis).and_then(|v| v.parse::<f64>().ok()) != Some(1.0))
    {
        return Err(UNSUPPORTED.into());
    }
    let replace = match value("LinkTransform") {
        Some("false") => true,
        Some("true") => false,
        _ => return Err(UNSUPPORTED.into()),
    };
    Ok((target.attribute("name").ok_or(INVALID)?, replace))
}

fn select<'a>(doc: &'a Document<'_>, gui: Option<&Document<'_>>) -> LoadResult<Vec<Part<'a>>> {
    let root = doc.root_element();
    if !root.has_tag_name("Document") || root.attribute("SchemaVersion") != Some("4") {
        return Err(UNSUPPORTED.into());
    }
    let mut types = HashMap::new();
    for obj in child(root, "Objects")
        .ok_or(INVALID)?
        .children()
        .filter(|n| n.has_tag_name("Object"))
    {
        let kind = obj.attribute("type").ok_or(INVALID)?;
        if types
            .insert(obj.attribute("name").ok_or(INVALID)?, kind)
            .is_some()
        {
            return Err(INVALID.into());
        }
    }
    let mut views = HashMap::new();
    if let Some(gui) = gui {
        for view in gui.descendants().filter(|v| v.has_tag_name("ViewProvider")) {
            if views
                .insert(view.attribute("name").ok_or(INVALID)?, view)
                .is_some()
            {
                return Err(INVALID.into());
            }
        }
    }
    let mut history = HashSet::new();
    let mut sketches = HashSet::new();
    let mut parents = HashMap::new();
    let mut placements = HashMap::new();
    let mut objects = HashMap::new();
    let mut candidates = Vec::new();
    for obj in child(root, "ObjectData")
        .ok_or(INVALID)?
        .children()
        .filter(|n| n.has_tag_name("Object"))
    {
        let name = obj.attribute("name").ok_or(INVALID)?;
        let kind = types.remove(name).ok_or(INVALID)?;
        if name.is_empty() || name.len() > 192 || name.chars().any(char::is_control) {
            return Err(INVALID.into());
        }
        match kind {
            "App::Origin" | "App::Line" | "App::Plane" | "App::Point" => continue,
            "Sketcher::SketchObject" => {
                sketches.insert(name);
                continue;
            }
            "App::FeaturePython"
                if property(obj, "Shape").is_none() && property(obj, "Group").is_none() =>
            {
                continue;
            }
            "App::Part" | "PartDesign::Body" => {
                if kind == "App::Part" {
                    placements.insert(name, Placement::read(obj, "Placement")?);
                }
                // The body owns the final BREP. Its group also contains the
                // sketches, intermediate features and tip, not extra parts.
                let group = property(obj, "Group")
                    .filter(|n| n.has_tag_name("LinkList"))
                    .ok_or(UNSUPPORTED)?;
                let mut count = 0usize;
                for member in group.children().filter(Node::is_element) {
                    if !member.has_tag_name("Link") {
                        return Err(UNSUPPORTED.into());
                    }
                    let id = member.attribute("value").ok_or(INVALID)?;
                    if kind == "PartDesign::Body" {
                        if !history.insert(id) {
                            return Err(INVALID.into());
                        }
                    } else if parents.insert(id, name).is_some() {
                        return Err(INVALID.into());
                    }
                    count += 1;
                }
                if let Some(n) = group.attribute("count")
                    && n.parse::<usize>().ok() != Some(count)
                {
                    return Err(INVALID.into());
                }
            }
            "App::Link" => (),
            _ if kind.starts_with("Part::") || kind.starts_with("PartDesign::") => (),
            _ => return Err(UNSUPPORTED.into()),
        }
        let shown = visible(obj)?
            && views
                .get(name)
                .copied()
                .map(visible)
                .transpose()?
                .unwrap_or(true);
        objects.insert(name, (kind, obj, shown));
        candidates.push(name);
    }
    if !types.is_empty()
        || history
            .iter()
            .any(|id| !objects.contains_key(id) && !sketches.contains(id))
    {
        return Err(INVALID.into());
    }
    if parents
        .keys()
        .any(|id| !objects.contains_key(id) || history.contains(id))
    {
        return Err(INVALID.into());
    }
    let mut parts = Vec::new();
    for name in candidates {
        let (kind, obj, mut shown) = objects[name];
        if history.contains(name) {
            if matches!(kind, "App::Part" | "App::Link" | "PartDesign::Body") {
                return Err(INVALID.into());
            }
            continue;
        }
        let mut placement = Placement::default();
        let mut replace = false;
        let mut source = obj;
        if kind == "App::Link" {
            let (id, reset) = link(obj)?;
            let Some(&("Part::Feature", target, _)) = objects.get(id) else {
                return Err(UNSUPPORTED.into());
            };
            if parents.contains_key(id) || history.contains(id) {
                return Err(UNSUPPORTED.into());
            }
            source = target;
            replace = reset;
            placement = Placement::read(obj, "LinkPlacement")?;
        }
        // A saved BREP already carries its own local Placement. Only
        // prepend ancestors, from the nearest parent outwards.
        let mut path = vec![name];
        let mut current = name;
        while let Some(&parent) = parents.get(current) {
            if path.len() > 32 {
                return Err(INVALID.into());
            }
            shown &= objects[parent].2;
            placement = placements[parent].compose(placement);
            path.push(parent);
            current = parent;
        }
        if !shown || kind == "App::Part" {
            continue;
        }
        if !kind.starts_with("Part::") && !matches!(kind, "PartDesign::Body" | "App::Link") {
            return Err(UNSUPPORTED.into());
        }
        if parts.len() >= 128 {
            return Err(LIMIT.into());
        }
        path.reverse();
        parts.push(Part {
            name: path.join(" / "),
            member: shape_file(source)?,
            placement,
            replace,
        });
    }
    if parts.is_empty() {
        return Err(UNSUPPORTED.into());
    }
    Ok(parts)
}

pub fn saved_breps(path: &Path) -> LoadResult<(TempDir, Vec<String>)> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > 128 * MIB {
        return Err(LIMIT.into());
    }
    let mut archive = ZipArchive::new(file).map_err(|_| INVALID)?;
    if archive.len() > 4096 {
        return Err(LIMIT.into());
    }
    let text = read_xml(&mut archive, "Document.xml")?;
    let doc = xml(&text)?;
    let gui = archive
        .index_for_name("GuiDocument.xml")
        .map(|_| read_xml(&mut archive, "GuiDocument.xml"))
        .transpose()?;
    let gui = gui.as_deref().map(xml).transpose()?;
    let parts = select(&doc, gui.as_ref())?;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut manifest = format!("{}\n", parts.len());
    let mut budget = 128 * MIB;
    let mut names = Vec::new();
    for (i, part) in parts.into_iter().enumerate() {
        // Only generated numbers are filesystem names. Repeated links
        // also count towards the total expanded geometry limit.
        let entry = archive.by_name(part.member).map_err(|_| INVALID)?;
        let size = entry.size();
        if !entry.is_file() || size == 0 || size > budget {
            return Err(LIMIT.into());
        }
        let mut file =
            File::create(dir.path().join(format!("{i}.brp"))).map_err(|e| e.to_string())?;
        if io::copy(&mut entry.take(size + 1), &mut file).map_err(|_| INVALID)? != size {
            return Err(INVALID.into());
        }
        budget -= size;
        let [x, y, z] = part.placement.translation.to_array();
        let [a, b, c, w] = part.placement.rotation.to_array();
        manifest.push_str(&format!(
            "{} {x} {y} {z} {a} {b} {c} {w}\n",
            u8::from(part.replace)
        ));
        names.push(part.name);
    }
    std::fs::write(dir.path().join("placements"), manifest).map_err(|e| e.to_string())?;
    Ok((dir, names))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, kind, step};
    use std::{fs, io::Write};
    use tempfile::NamedTempFile;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn package(parts: &[(&str, &[u8])]) -> NamedTempFile {
        let file = NamedTempFile::new().unwrap();
        let mut zip = ZipWriter::new(file);
        for &(name, data) in parts {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap()
    }

    fn box_file() -> &'static Path {
        Path::new("tests/fixtures/box.FCStd")
    }

    fn placement_variant(change: impl FnOnce(&str) -> String) -> NamedTempFile {
        let mut archive =
            ZipArchive::new(File::open("tests/fixtures/placements.FCStd").unwrap()).unwrap();
        let original = read_xml(&mut archive, "Document.xml").unwrap();
        let edited = change(&original);
        assert_ne!(original, edited);
        let mut block = Vec::new();
        let mut child = Vec::new();
        archive
            .by_name("Block.Shape.brp")
            .unwrap()
            .read_to_end(&mut block)
            .unwrap();
        archive
            .by_name("Child.Shape.brp")
            .unwrap()
            .read_to_end(&mut child)
            .unwrap();
        package(&[
            ("Document.xml", edited.as_bytes()),
            ("Block.Shape.brp", &block),
            ("Child.Shape.brp", &child),
        ])
    }

    #[test]
    fn limits_expanded_occurrences_and_rejects_duplicate_membership() {
        let many = |n| {
            let mut types = String::new();
            let mut data = String::new();
            for i in 0..n {
                types.push_str(&format!(r#"<Object type="Part::Feature" name="F{i}"/>"#));
                data.push_str(&format!(
                    r#"<Object name="F{i}"><Properties>
                    <Property name="Visibility"><Bool value="true"/></Property>
                    <Property name="Shape"><Part file="F{i}.brp"/></Property>
                    </Properties></Object>"#
                ));
            }
            format!(
                r#"<Document SchemaVersion="4"><Objects>{types}</Objects><ObjectData>{data}</ObjectData></Document>"#
            )
        };
        assert_eq!(select(&xml(&many(128)).unwrap(), None).unwrap().len(), 128);
        assert!(select(&xml(&many(129)).unwrap(), None).is_err());
        let repeated = placement_variant(|s| {
            s.replace(
                r#"<Link value="Child"/>"#,
                r#"<Link value="Child"/><Link value="Child"/>"#,
            )
            .replace(r#"<LinkList count="1">"#, r#"<LinkList count="2">"#)
        });
        assert!(saved_breps(repeated.path()).is_err());
    }

    #[test]
    fn refuses_ambiguous_freecad_assemblies() {
        for (original, bad) in [
            (r#"stamp="" name="Block""#, r#"stamp="" name="Missing""#),
            (r#"<XLink file="""#, r#"<XLink file="external.FCStd""#),
            (r#"<Link value="Child"/>"#, r#"<Link value="Parent"/>"#),
            (r#"<Link value="Child"/>"#, r#"<Link value="Missing"/>"#),
            (r#"valueX="1.0000000000000000""#, r#"valueX="2""#),
            (r#"Py="40.0000000000000000""#, r#"Py="NaN""#),
            (r#"Px="70.0000000000000000""#, r#"Px="inf""#),
            ("Child.Shape.brp", "Absent.Shape.brp"),
            (
                r#"<Property name="LinkTransform""#,
                r#"<Property name="LinkTransform"><Bool value="true"/></Property><Property name="LinkTransform""#,
            ),
        ] {
            let file = placement_variant(|s| s.replace(original, bad));
            assert!(saved_breps(file.path()).is_err(), "{bad}");
        }
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh"]
    fn places_freecad_groups_and_link_instances_like_freecad() {
        let path = Path::new("tests/fixtures/placements.FCStd");
        let original = fs::read(path).unwrap();
        let hidden = placement_variant(|s| {
            let (prefix, rest) = s.split_once(r#"<Object name="Parent""#).unwrap();
            format!(
                r#"{prefix}<Object name="Parent"{}"#,
                rest.replacen(r#"<Bool value="true"/>"#, r#"<Bool value="false"/>"#, 1)
            )
        });
        let composed = placement_variant(|s| {
            let (prefix, rest) = s.split_once(r#"<Property name="LinkTransform""#).unwrap();
            format!(
                r#"{prefix}<Property name="LinkTransform"{}"#,
                rest.replacen(r#"<Bool value="false"/>"#, r#"<Bool value="true"/>"#, 1)
            )
        });
        for (file, show_parent, compose) in [
            (path, true, false),
            (hidden.path(), false, false),
            (composed.path(), true, true),
        ] {
            let mesh = step::open(file, step::Format::FreeCad).unwrap();
            assert!(mesh.measure_source.is_none());
            let mut parts = vec![("Block", [0., -5., 0.], [10., 15., 5.])];
            if show_parent {
                parts.push(("Parent / Child", [0., 42., 0.], [11., 48., 4.]));
            }
            parts.push(if compose {
                ("Copy", [70., -5., -10.], [75., 15., 0.])
            } else {
                ("Copy", [70., 0., -20.], [75., 10., 0.])
            });
            let center = DVec3::new(
                37.5,
                if show_parent { 21.5 } else { 5. },
                if compose { -2.5 } else { -7.5 },
            );
            assert_eq!(mesh.components.len(), parts.len() + 1);
            let mut volume = 0.0;
            for (row, (name, min, max)) in mesh.components[1..].iter().zip(parts) {
                assert_eq!(row.name, name);
                assert_eq!(row.indices.len(), 36);
                let mut low = DVec3::splat(f64::INFINITY);
                let mut high = DVec3::splat(f64::NEG_INFINITY);
                for tri in mesh.indices[row.indices.clone()].as_chunks::<3>().0 {
                    let [a, b, c] = tri.map(|index| {
                        let point = glam::Vec3::from_slice(&mesh.vertices[index as usize])
                            .as_dvec3()
                            * mesh.units_per_normalized
                            + center;
                        low = low.min(point);
                        high = high.max(point);
                        point
                    });
                    volume += a.dot(b.cross(c)) / 6.;
                }
                assert!(low.abs_diff_eq(min.into(), 1e-4), "{name}: {low}");
                assert!(high.abs_diff_eq(max.into(), 1e-4), "{name}: {high}");
            }
            let expected = if show_parent { 2264.0 } else { 2000.0 };
            assert!((volume - expected).abs() < 0.01, "{volume}");
        }
        assert_eq!(fs::read(path).unwrap(), original);
    }

    #[test]
    fn rejects_hidden_missing_or_external_geometry() {
        let mut archive = ZipArchive::new(File::open(box_file()).unwrap()).unwrap();
        let doc = read_xml(&mut archive, "Document.xml").unwrap();
        let gui = read_xml(&mut archive, "GuiDocument.xml").unwrap();
        let hidden = gui.replace("value=\"true\"", "value=\"false\"");
        let file = package(&[
            ("Document.xml", doc.as_bytes()),
            ("GuiDocument.xml", hidden.as_bytes()),
            ("Box.Shape.brp", b"hidden"),
        ]);
        assert!(saved_breps(file.path()).is_err());
        let missing = package(&[("Document.xml", doc.as_bytes())]);
        assert!(saved_breps(missing.path()).is_err());
        for invalid in [
            doc.replace("value=\"true\"", "value=\"false\""),
            doc.replace("Box.Shape.brp", "../other.brp"),
            doc.replace("Box.Shape.brp", "Box.Shape.bin"),
            doc.replace("Part::Feature", "App::Link"),
            doc.replace("Part::Feature", "App::Part"),
        ] {
            assert!(select(&xml(&invalid).unwrap(), None).is_err());
        }
        assert!(xml("<!DOCTYPE x [<!ENTITY x 'expanded'>]><x>&x;</x>").is_err());
    }

    #[test]
    fn selects_final_body_not_tip_or_hidden_history() {
        let source = r#"<Document SchemaVersion="4">
          <Objects><Object type="PartDesign::Body" name="Body"/>
            <Object type="PartDesign::Pad" name="Pad"/></Objects>
          <ObjectData><Object name="Body"><Properties>
            <Property name="Visibility"><Bool value="true"/></Property>
            <Property name="Group"><LinkList><Link value="Pad"/></LinkList></Property>
            <Property name="Shape"><Part file="Body.Shape.brp"/></Property>
          </Properties></Object><Object name="Pad"><Properties>
            <Property name="Visibility"><Bool value="true"/></Property>
            <Property name="Shape"><Part file="Pad.Shape.brp"/></Property>
          </Properties></Object></ObjectData></Document>"#;
        let doc = xml(source).unwrap();
        let parts = select(&doc, None).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(
            (parts[0].name.as_str(), parts[0].member),
            ("Body", "Body.Shape.brp")
        );
        let separate = source.replace("<Link value=\"Pad\"/>", "");
        assert!(select(&xml(&separate).unwrap(), None).is_err());
        let missing = source.replace(
            r#"<Link value="Pad"/>"#,
            r#"<Link value="Pad"/><Link value="Missing"/>"#,
        );
        assert!(select(&xml(&missing).unwrap(), None).is_err());
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh"]
    fn renders_saved_box_without_source_changes_or_measurement_session() {
        let path = box_file();
        let original = fs::read(path).unwrap();
        let Some(Kind::Cad(step::Format::FreeCad)) = kind(path) else {
            panic!("not routed")
        };
        let mesh = step::open(path, step::Format::FreeCad).unwrap();
        assert!(mesh.measure_source.is_none());
        assert_eq!(mesh.indices.len(), 12 * 3);
        for (axis, expected) in [10.0, 20.0, 30.0].into_iter().enumerate() {
            let values = mesh.vertices.iter().map(|v| v[axis]);
            let width = values.clone().fold(f32::NEG_INFINITY, f32::max)
                - values.fold(f32::INFINITY, f32::min);
            assert!((f64::from(width) * mesh.units_per_normalized - expected).abs() < 1e-4);
        }
        assert_eq!(fs::read(path).unwrap(), original);
    }
}
