//! Imported SOLIDWORKS assemblies with separate FaceTessellations storage.
//! Only one rigid, untransformed subassembly containing one visible part.
//! All three inventories (outer XML, embedded child XML, graphics) must agree.
use super::{
    Component, DMat3, DMat4, DVec3, DisplayStates, Geometry, HashMap, HashSet, Mesh, Node, Row,
    STRIPS, Tree, bounds, face, find, geometry, label, numbers, placement, string, take, uint,
    word,
};
use crate::sldasm::{container::Split, tree};

#[derive(Debug)]
pub(in crate::sldasm) struct Layout {
    root: String,
    state: String,
    bounds: [DVec3; 2],
    stamps: Vec<usize>,
    ids: Vec<usize>,
}

// This layout has one display-state column per document, not a global ID
// space: a parent and its child may reuse the same swID.
pub(in crate::sldasm) fn layout(
    root: Node<'_, '_>,
    config: Node<'_, '_>,
    objects: &HashMap<u64, Node<'_, '_>>,
    rows: &[Row],
) -> Option<Layout> {
    if !(1..=2).contains(&rows.len()) || root.attribute("swConfigurationId")? != "0" {
        return None;
    }
    let extent = bounds(root)?;
    let mut stamps = vec![root.attribute("swLastModifiedStamp")?.parse().ok()?];
    let mut ids = Vec::new();
    let mut model = root;
    for (depth, row) in rows.iter().enumerate() {
        let reference = model.children().find(Node::is_element)?;
        let target = *objects.get(&reference.attribute("swModelRef")?.parse().ok()?)?;
        let matrix = DMat4::from_cols_array(&numbers(reference.attribute("swTransform")?)?);
        if model.children().filter(Node::is_element).count() != 1
            || !model
                .attribute("swAssemblyFeatureEffectedComponents")?
                .is_empty()
            || row.depth != depth
            || row.assembly != (depth + 1 < rows.len())
            || row.suppressed
            || row.hidden
            || row.flexible
            || row.virtual_part
            || row.name.contains('@')
            || matrix != DMat4::IDENTITY
            || bounds(target)? != extent
            || reference.attribute("swConfigurationId")? != "0"
            || reference.attribute("swConfigurationName")? != row.configuration
            || reference.attribute("swName")? != row.file.rsplit_once('.')?.0
        {
            return None;
        }
        stamps.push(target.attribute("swLastModifiedStamp")?.parse().ok()?);
        ids.push(reference.attribute("swID")?.parse().ok()?);
        model = target;
    }
    let list = config.children().find(Node::is_element)?;
    let state = list.children().find(Node::is_element)?;
    if list.attribute("swCompNameList")? != format!("{},", ids[0])
        || state.children().any(|child| child.is_element())
        || list.children().filter(Node::is_element).count() != 1
        || !state.has_tag_name("swDisplayState")
        || state.attribute("swShowState")? != "Yes,"
    {
        return None;
    }
    Some(Layout {
        root: label(root.attribute("swName")?).ok()?.into(),
        state: label(state.attribute("swDisplayStateName")?).ok()?.into(),
        bounds: extent,
        stamps,
        ids,
    })
}

// Read the current saved part's identity only. Imported feature history
// may mention other files, but no such reference is opened or evaluated.
fn part_identity(xml: &[u8], part: &Row, stamp: usize) -> Option<()> {
    let doc = tree::document(xml).ok()?;
    let root = doc.root_element();
    let objects = tree::objects(root).ok()?;
    let mut configs = root
        .descendants()
        .filter(|n| n.has_tag_name("swConfiguration"));
    let config = configs.next()?;
    let model = objects.get(&config.attribute("swModelRef")?.parse().ok()?)?;
    let file = objects.get(&model.attribute("swFileRef")?.parse().ok()?)?;
    (configs.next().is_none()
        && root.attribute("swVersion")? == "17000"
        && config.parent_element()?.has_tag_name("swConfigurationList")
        && model.parent_element()?.has_tag_name("swModelList")
        && file.parent_element()?.has_tag_name("swHeader")
        && config.attribute("swMostRecentConfiguration")? == "YES"
        && config.attribute("swConfigurationNeedsUpdate")? == "NO"
        && config.attribute("swID")? == "0"
        && config.attribute("swName")? == part.configuration
        && model.has_tag_name("swModel")
        && model.attribute("swConfigurationId")? == "0"
        && model.attribute("swConfigurationName")? == part.configuration
        && model
            .attribute("swLastModifiedStamp")?
            .parse::<usize>()
            .ok()?
            == stamp
        && file.has_tag_name("swFile")
        && file.attribute("swDocType")? == "PART"
        && file
            .attribute("swPath")?
            .rsplit(['/', '\\'])
            .next()?
            .eq_ignore_ascii_case(&part.file))
    .then_some(())
}

fn directory(bytes: &[u8], path: &str, stamp: usize, faces: &[u8]) -> Option<[u8; 12]> {
    let mut d = bytes;
    if [uint(&mut d)?, uint(&mut d)?, uint(&mut d)?, uint(&mut d)?] != [2, 1, 1, 2]
        || string(&mut d)? != path
        || uint(&mut d)? != stamp
        || take(&mut d, 16)? != [0; 16]
        || take(&mut d, 8)? != faces.get(4..12)?
        || string(&mut d)? != "000-000-001"
        || uint(&mut d)? != 0
        || uint(&mut d)? != 1
    {
        return None;
    }
    d.try_into().ok()
}

const GROUP: &[u8] = b"\xff\xff\x01\0\x1a\0uoTempSubAssemblySHDData_c";
const LEAF: &[u8] = b"\xff\xff\x01\0\x17\0uoTempAssemblySHDData_c";
const BODY: &[u8] =
    b"\xff\xff\x01\0\x14\0uoTempPartTessData_c\x01\0\xff\xff\x01\0\x14\0uoTempBodyTessData_c";

// After the initial class declaration, consume records sequentially;
// never look for a class reference inside a name or an opaque property.
fn instance<'a>(
    mut data: &'a [u8],
    layout: &Layout,
    index: usize,
    path: &str,
    config: &str,
    file: &str,
) -> Option<&'a [u8]> {
    if string(&mut data)? != path {
        return None;
    }
    placement(&mut data, DMat3::IDENTITY, DVec3::ZERO, layout.bounds)?;
    if string(&mut data)? != config
        || uint(&mut data)? != 0
        || uint(&mut data)? != layout.stamps[index]
    {
        return None;
    }
    take(&mut data, 4)?;
    let name = string(&mut data)?;
    let saved = string(&mut data)?;
    if index == 0 {
        if !name.is_empty() || !saved.is_empty() {
            return None;
        }
    } else if name != file.rsplit_once('.')?.0
        || !saved.rsplit(['/', '\\']).next()?.eq_ignore_ascii_case(file)
    {
        return None;
    }
    take(&mut data, 32)?;
    let none = u32::MAX as usize;
    let id = if index == 0 {
        none
    } else {
        layout.ids[index - 1]
    };
    if uint(&mut data)? != (if index == 0 { none } else { 0 })
        || uint(&mut data)? != (if index == 2 { 33 } else { 1 })
        || take(&mut data, 8)? != [0; 8]
        || uint(&mut data)? != id
        || uint(&mut data)? != none
        || uint(&mut data)? != 0
        || !string(&mut data)?.is_empty()
        || !string(&mut data)?.is_empty()
    {
        return None;
    }
    string(&mut data)?;
    if string(&mut data)? != config {
        return None;
    }
    Some(data)
}

fn group_state<'a>(mut data: &'a [u8], state: &str, root: bool) -> Option<&'a [u8]> {
    take(&mut data, 852)?;
    if string(&mut data)? != state {
        return None;
    }
    let end: &[u8] = if root {
        b"\0\0\xff\xff\xff\xff\0\0\0\0\0\0\0\0\0\0\0\0\xff\xff\xff\xff\0\0\0\0"
    } else {
        b"\0\0\xff\xff\xff\xff\x01\0"
    };
    data.strip_prefix(end)
}

fn face_ids(mut data: &[u8]) -> Option<Vec<usize>> {
    let count = word(&mut data)?;
    data = data.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempFaceTessData_c")?;
    let mut ids = Vec::new();
    let mut unique = HashSet::new();
    for i in 0..count {
        if i != 0 && word(&mut data)? != 0x803f {
            return None;
        }
        if uint(&mut data)? != 1 || uint(&mut data)? != u32::MAX as usize {
            return None;
        }
        // Inline or referenced visual properties.
        match word(&mut data)? {
            0x8034 => take(&mut data, 647)?,
            0x41 => take(&mut data, 8)?,
            _ => return None,
        };
        if uint(&mut data)? != 1
            || uint(&mut data)? != u32::MAX as usize
            || !matches!(uint(&mut data)?, 0 | 2)
        {
            return None;
        }
        let id = uint(&mut data)?;
        if id == 0 || !unique.insert(id) || uint(&mut data)? != 0 {
            return None;
        }
        ids.push(id);
        string(&mut data)?;
        if take(&mut data, 8)? != [0; 8] {
            return None;
        }
    }
    if ids.is_empty()
        || !data
            .get(20..)?
            .starts_with(b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c")
        || !data.ends_with(b"\x01\0\0\0\0\0\0\0")
        || find(data, BODY).is_some()
    {
        return None;
    }
    Some(ids)
}

fn table_id(mut meta: &[u8]) -> Option<usize> {
    if !meta.starts_with(b"\0\0\0\0\0\0\0\0\x01\0\0\0") {
        return None;
    }
    take(&mut meta, 168)?;
    super::descriptor(&mut meta, 12, 100, 0)?;
    match uint(&mut meta)? {
        0 => (),
        1 => {
            let count = uint(&mut meta.get(12..)?)?;
            for _ in 0..2 {
                super::descriptor(&mut meta, 4, 100, count)?;
            }
        }
        _ => return None,
    }
    if take(&mut meta, 12)? != [0; 12] {
        return None;
    }
    uint(&mut meta)
}

// Float positions from adjacent face tables can differ by a few nm.
// Match only unambiguous endpoints within 10 nm for the edge test.
fn endpoint_ids(mesh: &Mesh) -> Option<Vec<usize>> {
    const GAP: f64 = 1e-8;
    let mut cells: HashMap<_, Vec<(DVec3, usize)>> = HashMap::new();
    let mut ids = Vec::with_capacity(mesh.vertices.len());
    for &(p, _) in &mesh.vertices {
        let p = p.as_dvec3();
        let cell = (p / GAP).floor().as_i64vec3();
        let mut found = None;
        for i in 0..27 {
            let offset = glam::I64Vec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1);
            if let Some(entries) = cells.get(&(cell + offset)) {
                for &(q, id) in entries {
                    if p.distance_squared(q) <= GAP * GAP && found.replace(id).is_some() {
                        return None;
                    }
                }
            }
        }
        ids.push(found.unwrap_or_else(|| {
            cells.entry(cell).or_default().push((p, ids.len()));
            ids.len()
        }));
    }
    Some(ids)
}

fn surface(mut bytes: &[u8], ids: &[usize], layout: &Layout) -> Option<Geometry> {
    if uint(&mut bytes)? != 0 {
        return None;
    }
    take(&mut bytes, 8)?;
    if uint(&mut bytes)? != ids.len() {
        return None;
    }
    let mut mesh = Mesh::default();
    for (i, &id) in ids.iter().enumerate() {
        face(&mut bytes, &mut mesh, true)?;
        // Variable-size appearance metadata follows each table. The next
        // strip descriptor must be preceded by a complete extended header,
        // and the intervening footer must match this face ID and part stamp.
        let len = match find(bytes, STRIPS) {
            Some(off) if i + 1 < ids.len() => off.checked_sub(40)?,
            None if i + 1 == ids.len() => bytes.len(),
            _ => return None,
        };
        let meta = take(&mut bytes, len)?;
        if !(224..=16 * 1024).contains(&len)
            || table_id(meta)? != id
            || meta[len - 16..len - 4] != [0; 12]
            || uint(&mut meta.get(len - 4..)?)? != layout.stamps[2]
        {
            return None;
        }
    }

    let [low, high] = layout.bounds;
    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = -min;
    for &(p, _) in &mesh.vertices {
        min = min.min(p.as_dvec3());
        max = max.max(p.as_dvec3());
    }
    if !min.abs_diff_eq(low, 1e-6) || !max.abs_diff_eq(high, 1e-6) {
        return None;
    }
    super::closed(&mesh, &endpoint_ids(&mesh)?)?;
    // Tiny folded facets occur on curved faces in this saved display.
    // Preserve the exact strips and normals; reject substantial inversions.
    let mut folded = 0.;
    let mut volume = 0.;
    for t in mesh.indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].0.as_dvec3());
        let cross = (b - a).cross(c - a);
        volume += (a - min).dot(cross);
        if t.iter()
            .any(|&i| cross.dot(mesh.vertices[i as usize].1.as_dvec3()) <= 0.)
        {
            folded += cross.length();
        }
    }
    if volume <= 0. || folded > (high - low).length_squared() * 1e-6 {
        return None;
    }
    let vertices = mesh
        .vertices
        .into_iter()
        .map(|(p, n)| (p.as_dvec3(), n))
        .collect();
    geometry(vertices, mesh.indices, vec![], min, max)
}

pub(in crate::sldasm) fn decode(
    display: &[u8],
    tree: &Tree,
    split: &Split,
) -> Option<(Geometry, DisplayStates)> {
    let [parent, part] = tree.rows.as_slice() else {
        return None;
    };
    let layout = tree.split.as_ref()?;
    let child = tree::parse(&split.child_xml).ok()?;
    let [inner] = child.rows.as_slice() else {
        return None;
    };
    let sub = child.split.as_ref()?;
    if split.assembly != parent.file
        || split.part != part.file
        || inner.file != part.file
        || inner.name != part.name
        || sub.root != parent.file.rsplit_once('.')?.0
        || inner.configuration != part.configuration
        || child.configuration != parent.configuration
        || sub.stamps != layout.stamps[1..]
        || sub.ids != layout.ids[1..]
        || sub.bounds != layout.bounds
    {
        return None;
    }
    part_identity(&split.part_xml, part, layout.stamps[2])?;
    let group = format!("{}@{}", parent.name, layout.root);
    let path = format!("{group}/{}@{}", part.name, parent.file.rsplit_once('.')?.0);
    let key = directory(&split.directory, &path, layout.stamps[2], &split.faces)?;
    let start = find(display, GROUP)?;
    if !display[..start].ends_with(b"\x03\0") {
        return None;
    }
    let root = instance(
        &display[start + GROUP.len()..],
        layout,
        0,
        &layout.root,
        &tree.configuration,
        "",
    )?;
    let data = group_state(root, &layout.state, true)?;
    let group = instance(
        data.strip_prefix(b"\x36\x80")?,
        layout,
        1,
        &group,
        &parent.configuration,
        &parent.file,
    )?;
    let data = group_state(group, &sub.state, false)?;
    let mut leaf = instance(
        data.strip_prefix(LEAF)?,
        layout,
        2,
        &path,
        &part.configuration,
        &part.file,
    )?;
    take(&mut leaf, 174)?;
    if take(&mut leaf, 12)? != key || string(&mut leaf)?.is_empty() {
        return None;
    }
    let ids = face_ids(leaf.strip_prefix(BODY)?)?;
    let mut mesh = surface(&split.faces, &ids, layout)?;
    mesh.components = vec![
        Component {
            depth: 0,
            name: layout.root.clone(),
            indices: 0..mesh.indices.len(),
        },
        Component {
            depth: 1,
            name: parent.name.clone(),
            indices: 0..mesh.indices.len(),
        },
        Component {
            depth: 2,
            name: part.name.clone(),
            indices: 0..mesh.indices.len(),
        },
    ];
    Some((mesh, vec![(layout.state.clone(), vec![true])]))
}
