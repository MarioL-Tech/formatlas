//! Optional saved graphics, not BREP. Format reference: cadmpeg's
//! SOLIDWORKS specification §§8, 11 (CC BY 4.0; see docs/solidworks.md).
//! Compact inline tables and selected separate FaceTessellations streams.
use std::collections::{HashMap, HashSet};

use glam::{DMat3, DMat4, DVec3, Vec3};
use roxmltree::Node;

use super::{
    DisplayStates,
    tree::{Row, Tree, label},
};
use crate::step::{Component, Geometry, LengthUnit};

const MAX_VERTICES: usize = 1_500_000;
const MAX_INDICES: usize = 3_000_000;
const MAX_PARTS: usize = 1024;

pub(super) mod inline;
pub(crate) mod part;
pub(super) mod split;
#[cfg(test)]
mod tests;

#[derive(Debug)]
pub(super) struct Layout {
    name: String,
    bounds: [DVec3; 2],
    parts: Vec<Part>,
    states: DisplayStates,
}

#[derive(Clone, Debug)]
struct Part {
    id: u32,
    model: u64,
    configuration_id: usize,
    stamp: usize,
    rotation: DMat3,
    translation: DVec3,
    bounds: [DVec3; 2],
}

fn numbers<const N: usize>(text: &str) -> Option<[f64; N]> {
    let mut fields = text.split_whitespace();
    let mut result = [0.0; N];
    for x in &mut result {
        *x = fields.next()?.parse::<f64>().ok()?;
    }
    (fields.next().is_none() && result.iter().all(|x| x.is_finite())).then_some(result)
}

fn bounds(node: Node<'_, '_>) -> Option<[DVec3; 2]> {
    let coords = numbers::<6>(node.attribute("swBoundingBox")?)?;
    let low = DVec3::from_slice(&coords);
    let high = DVec3::from_slice(&coords[3..]);
    (low.cmplt(high).all() && low.abs().max(high.abs()).max_element() <= 1e6).then_some([low, high])
}

// Display-state columns use swID, NOT the XML object id or row order.
fn states(config: Node<'_, '_>, parts: &[Part]) -> Option<DisplayStates> {
    let list = config.children().find(Node::is_element)?;
    let mut columns = HashMap::new();
    for (i, id) in list
        .attribute("swCompNameList")?
        .strip_suffix(',')?
        .split(',')
        .enumerate()
    {
        if i >= parts.len() || columns.insert(id.parse::<u32>().ok()?, i).is_some() {
            return None;
        }
    }
    if columns.len() != parts.len() {
        return None;
    }
    let mut result = Vec::new();
    for state in list.children().filter(Node::is_element) {
        let name = label(state.attribute("swDisplayStateName")?).ok()?;
        if state.tag_name().name() != "swDisplayState"
            || state.children().any(|child| child.is_element())
            || name.len() > 128
            || result.len() >= 16
            || result.iter().any(|(other, _)| name == other)
        {
            return None;
        }
        let mut flags = Vec::new();
        for field in state
            .attribute("swShowState")?
            .strip_suffix(',')?
            .split(',')
        {
            if flags.len() >= parts.len() {
                return None;
            }
            flags.push(match field {
                "Yes" => true,
                "No" => false,
                _ => return None,
            });
        }
        if flags.len() != parts.len() || !flags.contains(&true) {
            return None;
        }
        let mask = parts
            .iter()
            .map(|p| Some(flags[*columns.get(&p.id)?]))
            .collect::<Option<_>>()?;
        result.push((name.to_owned(), mask));
    }
    (!result.is_empty()).then_some(result)
}

fn occurrence(
    reference: Node<'_, '_>,
    row: &Row,
    objects: &HashMap<u64, Node<'_, '_>>,
) -> Option<Part> {
    let model = reference.attribute("swModelRef")?.parse().ok()?;
    let target = objects.get(&model)?;
    if row.suppressed
        || row.hidden
        || row.flexible
        || row.virtual_part
        || row.name.contains('@')
        || target.attribute("swName")? != reference.attribute("swName")?
        || reference.attribute("swConfigurationName")? != row.configuration
        || reference.attribute("swConfigurationId")? != target.attribute("swConfigurationId")?
    {
        return None;
    }
    let matrix = DMat4::from_cols_array(&numbers(reference.attribute("swTransform")?)?);
    let rotation = DMat3::from_mat4(matrix);
    if matrix.row(3) != glam::DVec4::W
        || !(rotation.transpose() * rotation).abs_diff_eq(DMat3::IDENTITY, 1e-9)
        || (rotation.determinant() - 1.).abs() > 1e-9
    {
        return None;
    }
    Some(Part {
        id: reference.attribute("swID")?.parse().ok()?,
        model,
        configuration_id: target.attribute("swConfigurationId")?.parse().ok()?,
        stamp: target.attribute("swLastModifiedStamp")?.parse().ok()?,
        rotation,
        translation: matrix.w_axis.truncate(),
        bounds: bounds(*target)?,
    })
}

pub(super) fn layout(
    root: Node<'_, '_>,
    config: Node<'_, '_>,
    objects: &HashMap<u64, Node<'_, '_>>,
    rows: &[Row],
) -> Option<Layout> {
    if rows.is_empty()
        || rows.len() > MAX_PARTS
        || !root
            .attribute("swAssemblyFeatureEffectedComponents")?
            .is_empty()
    {
        return None;
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut parts = Vec::new();
    for (reference, row) in root.children().filter(Node::is_element).zip(rows) {
        let part = occurrence(reference, row, objects)?;
        if row.assembly || !ids.insert(part.id) || !names.insert(&row.name) {
            return None;
        }
        parts.push(part);
    }
    if parts.len() != rows.len() {
        return None;
    }
    Some(Layout {
        name: label(root.attribute("swName")?).ok()?.to_owned(),
        bounds: bounds(root)?,
        states: states(config, &parts)?,
        parts,
    })
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    input.split_off(..n)
}

fn word(input: &mut &[u8]) -> Option<usize> {
    Some(u16::from_le_bytes(take(input, 2)?.try_into().ok()?) as usize)
}

fn uint(input: &mut &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(take(input, 4)?.try_into().ok()?) as usize)
}

fn vector(input: &mut &[u8]) -> Option<DVec3> {
    let mut v = DVec3::ZERO;
    for x in v.as_mut() {
        *x = f64::from_le_bytes(take(input, 8)?.try_into().ok()?);
    }
    v.is_finite().then_some(v)
}

fn string(input: &mut &[u8]) -> Option<String> {
    *input = input.strip_prefix(b"\xff\xfe\xff")?;
    let n = *input.split_off_first()?;
    if n == 255 {
        return None;
    }
    let units = take(input, 2 * n as usize)?
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    String::from_utf16(&units).ok()
}

fn fields(data: &mut &[u8], expected: &[usize]) -> Option<()> {
    for &value in expected {
        if uint(data)? != value {
            return None;
        }
    }
    Some(())
}

// Skip appearance values by their framing. Never resolve texture paths.
fn material_names(data: &mut &[u8], first_gap: usize) -> Option<()> {
    for gap in [first_gap, 0, 72, 16, 81, 12, 76, 8, 8] {
        take(data, gap)?;
        string(data)?;
    }
    Some(())
}

// Every display object must independently agree with the XML instance.
// Rigid transforms use metres; columns are the images of the local axes.
fn placement(
    input: &mut &[u8],
    rotation: DMat3,
    translation: DVec3,
    bounds: [DVec3; 2],
) -> Option<()> {
    let radius = placement_record(
        input,
        rotation,
        translation,
        bounds,
        (bounds[0] + bounds[1]) * 0.5,
    )?;
    ((radius - (bounds[1] - bounds[0]).length() * 0.5).abs() <= 1e-9).then_some(())
}

fn placement_record(
    input: &mut &[u8],
    rotation: DMat3,
    translation: DVec3,
    [low, high]: [DVec3; 2],
    center: DVec3,
) -> Option<f64> {
    let axes = match input.split_off_first()? {
        0 => DMat3::IDENTITY,
        1 => DMat3::from_cols(vector(input)?, vector(input)?, vector(input)?),
        _ => return None,
    };
    if !axes.abs_diff_eq(rotation, 1e-9)
        || !vector(input)?.abs_diff_eq(translation, 1e-9)
        || take(input, 8)? != 1f64.to_le_bytes()
        || *input.split_off_first()? != 0
        || !vector(input)?.abs_diff_eq(center, 1e-9)
        || !vector(input)?.abs_diff_eq(high, 1e-9)
        || !vector(input)?.abs_diff_eq(low, 1e-9)
    {
        return None;
    }
    let radius = f64::from_le_bytes(take(input, 8)?.try_into().ok()?);
    (radius.is_finite() && word(input)? == 0).then_some(radius)
}

// Skip descriptive strings by their framing, never by searching for the
// next apparent mesh. Compare the saved path as a basename only.
fn identity(input: &mut &[u8], part: &Part, row: &Row) -> Option<()> {
    if string(input)? != row.configuration || uint(input)? != 0 || uint(input)? != part.stamp {
        return None;
    }
    take(input, 4)?; // timestamp
    let name = string(input)?;
    let file = string(input)?;
    if name != row.name.rsplit_once('-')?.0 || file.rsplit(['/', '\\']).next()? != row.file {
        return None;
    }
    take(input, 32)?;
    if uint(input)? != part.configuration_id
        || uint(input)? != 1
        || take(input, 8)? != [0; 8]
        || uint(input)? != part.id as usize
        || uint(input)? != u32::MAX as usize
        || uint(input)? != 0
        || !string(input)?.is_empty()
        || !string(input)?.is_empty()
    {
        return None;
    }
    string(input)?; // description
    if uint(input)? != 0 {
        return None;
    }
    match uint(input)? {
        0 => (),
        1 => {
            if string(input)? != format!("{name}.Part") {
                return None;
            }
            let count = uint(input)?;
            if count > 256 {
                return None;
            }
            for _ in 0..count {
                string(input)?;
            }
        }
        _ => return None,
    }
    *input = input.strip_prefix(b"\0\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0")?;
    Some(())
}

#[derive(Default)]
struct Mesh {
    vertices: Vec<(Vec3, Vec3)>,
    indices: Vec<u32>,
}

// The strip decoder checks its leading normal. For layouts requiring
// consistent winding, check all three corners both before and after packing.
fn checked_normal(vertices: [(Vec3, Vec3); 3]) -> Option<DVec3> {
    let [a, b, c] = vertices.map(|(p, _)| p.as_dvec3());
    let normal = (b - a).cross(c - a);
    vertices
        .iter()
        .all(|(_, n)| normal.dot(n.as_dvec3()) > 0.)
        .then_some(normal)
}

fn check_packed_normals(geometry: &Geometry) -> Option<()> {
    for triangle in geometry.indices.as_chunks::<3>().0 {
        checked_normal(triangle.map(|i| {
            let v = &geometry.vertices[i as usize];
            (Vec3::from_slice(v), Vec3::from_slice(&v[3..]))
        }))?;
    }
    Some(())
}

fn descriptor<'a>(
    input: &mut &'a [u8],
    width: usize,
    kind: usize,
    count: usize,
) -> Option<&'a [u8]> {
    if uint(input)? != width || uint(input)? != kind || uint(input)? != 2 || uint(input)? != count {
        return None;
    }
    take(input, width.checked_mul(count)?)
}

fn point(bytes: &[u8]) -> Vec3 {
    Vec3::from_array(std::array::from_fn(|i| {
        let j = 4 * i;
        f32::from_le_bytes([bytes[j], bytes[j + 1], bytes[j + 2], bytes[j + 3]])
    }))
}

// Check edge pairing and connectivity with the format's comparison keys,
// never altering the coordinates used for display or integration.
fn closed<K: Copy + Eq + std::hash::Hash>(mesh: &Mesh, keys: &[K]) -> Option<()> {
    let mut edges = HashMap::new();
    let triangles = mesh.indices.as_chunks::<3>().0;
    for (i, t) in triangles.iter().enumerate() {
        let [u, v, w] = t.map(|j| keys[j as usize]);
        for edge in [(u, v), (v, w), (w, u)] {
            if edge.0 == edge.1 || edges.insert(edge, i).is_some() {
                return None;
            }
        }
    }
    let mut visited = vec![false; triangles.len()];
    let mut pending = vec![0];
    while let Some(i) = pending.pop() {
        if std::mem::replace(visited.get_mut(i)?, true) {
            continue;
        }
        let [u, v, w] = triangles[i].map(|j| keys[j as usize]);
        for reverse in [(v, u), (w, v), (u, w)] {
            pending.push(*edges.get(&reverse)?);
        }
    }
    (!visited.contains(&false)).then_some(())
}

// Both face encodings have six descriptors. Reconcile all redundant counts,
// including the per-strip edge lists, before returning the mesh.
fn face(input: &mut &[u8], mesh: &mut Mesh, extended: bool) -> Option<()> {
    let triangles = uint(input)?;
    let strips = uint(input)?;
    if extended
        && (uint(input)? != 1
            || take(input, 8)? != [0; 8]
            || uint(input)? == 0
            || take(input, 16)? != [0; 16])
    {
        return None;
    }
    if strips == 0 || strips > triangles || triangles > MAX_INDICES / 3 {
        return None;
    }
    let count = triangles + 2 * strips;
    let edges = 2 * (count - strips);
    let index_limit = if extended { 300_000 } else { MAX_INDICES };
    if mesh.vertices.len() + count > MAX_VERTICES
        || mesh.indices.len() + 3 * triangles > index_limit
    {
        return None;
    }
    let mut lengths = descriptor(input, 4, 8, strips)?;
    let xyz = descriptor(input, 12, 100, count)?;
    let normals = descriptor(input, 12, 100, count)?;
    let list_b = descriptor(input, 4, 8, edges)?;
    let mut list_c = descriptor(input, 4, 8, strips)?;
    descriptor(input, 1, 8, edges)?;
    if list_b
        .chunks_exact(4)
        .any(|x| !f32::from_le_bytes(x.try_into().unwrap()).is_finite())
    {
        return None;
    }
    let mut base = mesh.vertices.len();
    let end = base + count;
    for (p, n) in xyz.chunks_exact(12).zip(normals.chunks_exact(12)) {
        let (p, n) = (point(p), point(n));
        if !p.is_finite() || !(0.999..=1.001).contains(&n.length_squared()) {
            return None;
        }
        mesh.vertices.push((p, n));
    }
    for _ in 0..strips {
        let length = uint(&mut lengths)?;
        if length < 3 || length > end - base || uint(&mut list_c)? != length * 2 - 2 {
            return None;
        }
        for k in 0..length - 2 {
            let i = base + k;
            let (a, b) = if k % 2 == 0 { (i, i + 1) } else { (i + 1, i) };
            let (origin, normal) = mesh.vertices[i];
            let u = mesh.vertices[i + 1].0.as_dvec3() - origin.as_dvec3();
            let v = mesh.vertices[i + 2].0.as_dvec3() - origin.as_dvec3();
            let dot = u.cross(v).dot(normal.as_dvec3());
            // Split graphics are checked for tiny folded display facets
            // against the size of the whole part in split::surface.
            if dot == 0. || (!extended && (dot > 0.) != (a == i)) {
                return None;
            }
            mesh.indices.extend([a as u32, b as u32, (i + 2) as u32]);
        }
        base += length;
    }
    (base == end).then_some(())
}

fn face_bounds(data: &mut &[u8]) -> Option<[DVec3; 2]> {
    fields(data, &[0, 0, 1])?;
    let center = vector(data)?;
    let high = vector(data)?;
    let low = vector(data)?;
    let radius = f64::from_le_bytes(take(data, 8)?.try_into().ok()?);
    if !high.cmpge(low).all()
        || !center.abs_diff_eq((low + high) * 0.5, 1e-9)
        || !radius.is_finite()
        || (radius - (high - low).length() * 0.5).abs() > 1e-9
    {
        return None;
    }
    Some([low, high])
}

const STRIPS: &[u8] = b"\x04\0\0\0\x08\0\0\0\x02\0\0\0";
const INSTANCE: &[u8] = b"\x35\x80\xff\xfe\xff";

fn find(bytes: &[u8], key: &[u8]) -> Option<usize> {
    bytes.windows(key.len()).position(|s| s == key)
}

fn part_mesh(mut data: &[u8], first: bool) -> Option<Mesh> {
    // MFC class references in the tested compact archive layout. A body
    // declaration carries the face count; a face marker alone isn't enough.
    data = data.strip_prefix(b"\x37\x80\x01\0")?;
    let (body, tag): (&[u8], &[u8]) = if first {
        (
            b"\xff\xff\x01\0\x14\0uoTempBodyTessData_c",
            b"\xff\xff\x01\0\x14\0uoTempFaceTessData_c",
        )
    } else {
        (b"\x3b\x80", b"\x3d\x80")
    };
    data = data.strip_prefix(body)?;
    let count = word(&mut data)?;
    if count == 0 {
        return None;
    }
    data = data.strip_prefix(tag)?;
    let (mesh, data) = faces(data, count, b"\x3d\x80", |mut meta, _| {
        fields(&mut meta, &[0, 0, 1])
    })?;
    let prop: &[u8] = if first {
        b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c"
    } else {
        b"\xda\x81"
    };
    // The final face's metadata has two known lengths before the body properties.
    if ![242, 250]
        .iter()
        .any(|&at| data.get(at..).is_some_and(|tail| tail.starts_with(prop)))
    {
        return None;
    }
    Some(mesh)
}

fn faces<'a>(
    mut data: &'a [u8],
    count: usize,
    tag: &[u8; 2],
    mut check: impl FnMut(&[u8], &[(Vec3, Vec3)]) -> Option<()>,
) -> Option<(Mesh, &'a [u8])> {
    let mut mesh = Mesh::default();
    for index in 0..count {
        if index > 0 {
            let next = find(data, STRIPS)?;
            if next < 224 || data.get(next - 10..next - 8)? != tag {
                return None;
            }
            data = &data[next - 8..];
        }
        let start = mesh.vertices.len();
        face(&mut data, &mut mesh, false)?;
        check(data, &mesh.vertices[start..])?;
    }
    // Never accept a short count with unconsumed face tables.
    find(data, STRIPS).is_none().then_some((mesh, data))
}

pub(super) fn decode(bytes: &[u8], tree: &Tree) -> Option<(Geometry, DisplayStates)> {
    let layout = tree.graphics.as_ref()?;
    let root_tag = b"\xff\xff\x01\0\x17\0uoTempAssemblySHDData_c";
    // In this layout a fixed root footer follows the last instance.
    let bytes = bytes.strip_suffix(b"\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x03\0\0\0\0\0\0\0")?;
    let at = find(bytes, root_tag)?;
    let mut root = bytes.get(at.checked_sub(2)?..)?;
    if word(&mut root)? != layout.parts.len() + 1 {
        return None;
    }
    root = root.strip_prefix(root_tag)?;
    if string(&mut root)? != layout.name || find(root, root_tag).is_some() {
        return None;
    }
    placement(&mut root, DMat3::IDENTITY, DVec3::ZERO, layout.bounds)?;
    let mut offsets = root
        .windows(INSTANCE.len())
        .enumerate()
        .filter_map(|(i, w)| (w == INSTANCE).then_some(i))
        .take(layout.parts.len() + 1)
        .collect::<Vec<_>>();
    // The root has an empty part record, never an extra mesh.
    if offsets.len() != layout.parts.len()
        || offsets.first() != Some(&196)
        || !root
            .get(120..)?
            .starts_with(b"\xff\xff\x01\0\x14\0uoTempPartTessData_c")
    {
        return None;
    }
    offsets.push(root.len());
    let mut prototypes = HashMap::new();
    let mut aliases = HashMap::new();
    for (i, (part, row)) in layout.parts.iter().zip(&tree.rows).enumerate() {
        let mut data = root.get(offsets[i] + 2..offsets[i + 1])?;
        if string(&mut data)? != format!("{}@{}", row.name, layout.name) {
            return None;
        }
        placement(&mut data, part.rotation, part.translation, part.bounds)?;
        identity(&mut data, part, row)?;
        let (payload, tail) = data.split_at_checked(data.len().checked_sub(26)?)?;
        if tail[2..18] != *b"\xff\xff\xff\xff\0\0\0\0\0\0\0\0\0\0\0\0" {
            return None;
        }
        let alias = u16::from_le_bytes([tail[0], tail[1]]);
        // Use the independently matched model for ownership, not the
        // opaque MFC object index. Require a consistent one-to-one mapping
        // between repeated model IDs and non-inline object references.
        match prototypes.entry(part.model) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                if alias != 0 {
                    return None;
                }
                slot.insert((part_mesh(payload, i == 0)?, None, &tail[18..]));
            }
            std::collections::hash_map::Entry::Occupied(slot) => {
                let item = slot.into_mut();
                if !(58..0x8000).contains(&alias)
                    || item.2 != &tail[18..]
                    || !payload.is_empty()
                    || *item.1.get_or_insert(alias) != alias
                    || *aliases.entry(alias).or_insert(part.model) != part.model
                {
                    return None;
                }
            }
        }
    }
    place(layout, tree, |id| Some(&prototypes.get(&id)?.0))
}

fn place<'a>(
    layout: &Layout,
    tree: &Tree,
    prototype: impl Fn(u64) -> Option<&'a Mesh>,
) -> Option<(Geometry, DisplayStates)> {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut components = vec![Component {
        depth: 0,
        name: layout.name.clone(),
        indices: 0..0,
    }];
    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = -min;
    // The placement list is in leaf order. Groups occupy their own row
    // but their index range covers exactly the following placed children.
    let mut parts = layout.parts.iter();
    let mut parent = 0;
    for row in &tree.rows {
        if row.depth == 0 {
            parent = 0;
        }
        if row.assembly {
            if row.depth != 0 {
                return None;
            }
            parent = components.len();
            components.push(Component {
                depth: 1,
                name: row.name.clone(),
                indices: indices.len()..indices.len(),
            });
            continue;
        }
        if row.depth != usize::from(parent != 0) {
            return None;
        }
        let part = parts.next()?;
        let mesh = prototype(part.model)?;
        let base = vertices.len();
        if base + mesh.vertices.len() > MAX_VERTICES
            || indices.len() + mesh.indices.len() > MAX_INDICES
        {
            return None;
        }
        for &(p, n) in &mesh.vertices {
            let p = p.as_dvec3();
            if p.cmplt(part.bounds[0] - 1e-6).any() || p.cmpgt(part.bounds[1] + 1e-6).any() {
                return None;
            }
            let world = part.rotation * p + part.translation;
            min = min.min(world);
            max = max.max(world);
            vertices.push((world, (part.rotation * n.as_dvec3()).as_vec3()));
        }
        let start = indices.len();
        indices.extend(mesh.indices.iter().map(|x| *x + base as u32));
        components[parent].indices.end = indices.len();
        components.push(Component {
            depth: row.depth + 1,
            name: row.name.clone(),
            indices: start..indices.len(),
        });
    }
    components[0].indices.end = indices.len();
    if parts.next().is_some() || components.iter().any(|c| c.indices.is_empty()) {
        return None;
    }
    if min.cmplt(layout.bounds[0] - 1e-6).any() || max.cmpgt(layout.bounds[1] + 1e-6).any() {
        return None;
    }
    Some((
        geometry(vertices, indices, components, min, max)?,
        layout.states.clone(),
    ))
}

fn geometry(
    vertices: Vec<(DVec3, Vec3)>,
    indices: Vec<u32>,
    components: Vec<Component>,
    min: DVec3,
    max: DVec3,
) -> Option<Geometry> {
    let half = (max - min) * 0.5;
    let scale = half.length();
    if !scale.is_finite() || !(1e-9..=1e6).contains(&scale) {
        return None;
    }
    let extent = (half / scale).as_vec3();
    let vertices = vertices
        .into_iter()
        .map(|(p, n)| {
            let v = ((p - min - half) / scale).as_vec3();
            [v.x, v.y, v.z, n.x, n.y, n.z]
        })
        .collect();
    Some(Geometry {
        vertices,
        indices,
        components,
        display_bounds: [-extent, extent],
        coarse: false,
        length_unit: LengthUnit::Meters,
        units_per_normalized: scale,
        measure_source: None,
        colors: Vec::new(),
    })
}
