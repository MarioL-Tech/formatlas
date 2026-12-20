//! Read one visible, top-level saved shape. Never load a document into FreeCAD,
//! evaluate expressions, run Python proxies, or follow links.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read},
    path::Path,
};

use roxmltree::{Document, Node, ParsingOptions};
use tempfile::NamedTempFile;
use zip::ZipArchive;

use crate::loaders::LoadResult;

const MIB: u64 = 1024 * 1024;
const LIMIT: &str = "This FreeCAD file exceeds the preview limits.";
const INVALID: &str = "Invalid or incomplete FreeCAD document.";
const UNSUPPORTED: &str =
    "FreeCAD preview needs one visible saved part without groups or links. Export STEP instead.";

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
    match property(node, "Visibility").and_then(|v| v.attribute("value")) {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => Err(UNSUPPORTED.into()),
    }
}

fn select<'a>(doc: &'a Document<'_>) -> LoadResult<(&'a str, &'a str)> {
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
    let mut members = HashSet::new();
    let mut candidates = Vec::new();
    for obj in child(root, "ObjectData")
        .ok_or(INVALID)?
        .children()
        .filter(|n| n.has_tag_name("Object"))
    {
        let name = obj.attribute("name").ok_or(INVALID)?;
        let kind = types.remove(name).ok_or(INVALID)?;
        match kind {
            "App::Origin"
            | "App::Line"
            | "App::Plane"
            | "App::Point"
            | "Sketcher::SketchObject" => continue,
            "App::FeaturePython"
                if property(obj, "Shape").is_none() && property(obj, "Group").is_none() =>
            {
                continue;
            }
            "PartDesign::Body" => {
                // The body owns the final BREP. Its group also contains the
                // sketches, intermediate features and tip, not extra parts.
                for link in property(obj, "Group")
                    .ok_or(UNSUPPORTED)?
                    .children()
                    .filter(Node::is_element)
                {
                    members.insert(link.attribute("value").ok_or(INVALID)?);
                }
            }
            _ if kind.starts_with("Part::") || kind.starts_with("PartDesign::") => (),
            _ => return Err(UNSUPPORTED.into()),
        }
        if visible(obj)? {
            candidates.push((name, kind, obj));
        }
    }
    if !types.is_empty() {
        return Err(INVALID.into());
    }
    candidates.retain(|(name, _, _)| !members.contains(name));
    let [(name, kind, obj)] = candidates.as_slice() else {
        return Err(UNSUPPORTED.into());
    };
    if !kind.starts_with("Part::") && *kind != "PartDesign::Body" {
        return Err(UNSUPPORTED.into());
    }
    let file = property(*obj, "Shape")
        .filter(|s| s.has_tag_name("Part"))
        .and_then(|s| s.attribute("file"))
        .filter(|f| f.ends_with(".brp") && !f.contains(['/', '\\']))
        .ok_or(UNSUPPORTED)?;
    Ok((name, file))
}

pub fn saved_brep(path: &Path) -> LoadResult<NamedTempFile> {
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
    let (name, member) = select(&doc)?;
    if archive.index_for_name("GuiDocument.xml").is_some() {
        let gui = read_xml(&mut archive, "GuiDocument.xml")?;
        let gui = xml(&gui)?;
        let view = gui
            .descendants()
            .find(|v| v.has_tag_name("ViewProvider") && v.attribute("name") == Some(name));
        if let Some(view) = view
            && !visible(view)?
        {
            return Err(UNSUPPORTED.into());
        }
    }
    // Archive names are lookup keys only. Never use them as filesystem paths.
    let part = archive.by_name(member).map_err(|_| INVALID)?;
    if !part.is_file() || part.size() > 128 * MIB {
        return Err(LIMIT.into());
    }
    let mut tmp = NamedTempFile::new().map_err(|e| e.to_string())?;
    let len = io::copy(&mut part.take(128 * MIB + 1), &mut tmp).map_err(|e| e.to_string())?;
    if len > 128 * MIB {
        return Err(LIMIT.into());
    }
    Ok(tmp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, kind, step};
    use std::{fs, io::Write};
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
        assert!(saved_brep(file.path()).is_err());
        let missing = package(&[("Document.xml", doc.as_bytes())]);
        assert!(saved_brep(missing.path()).is_err());
        for invalid in [
            doc.replace("value=\"true\"", "value=\"false\""),
            doc.replace("Box.Shape.brp", "../other.brp"),
            doc.replace("Box.Shape.brp", "Box.Shape.bin"),
            doc.replace("Part::Feature", "App::Link"),
            doc.replace("Part::Feature", "App::Part"),
        ] {
            assert!(select(&xml(&invalid).unwrap()).is_err());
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
        assert_eq!(
            select(&xml(source).unwrap()).unwrap(),
            ("Body", "Body.Shape.brp")
        );
        let separate = source.replace("<Link value=\"Pad\"/>", "");
        assert!(select(&xml(&separate).unwrap()).is_err());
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
