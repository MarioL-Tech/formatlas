//! Inline assemblies with a single all-visible state and checked cache stamps.
//! Version 11000 allows repeated parts; compact 9000 and 10000 do not.
use super::{
    DMat3, DVec3, DisplayStates, Geometry, HashMap, HashSet, Mesh, Node, Row, Tree, closed,
    descriptor, face, fields, find, part, place, placement, string, take, uint, vector, word,
};
use crate::sldasm::container::Stamps;

mod nested;
mod pair;
mod unlinked;

#[derive(Debug)]
pub(in crate::sldasm) struct Layout {
    version: u32,
    unlinked: bool,
    flat: super::Layout,
    file: String,
    created: usize,
    modified: usize,
    part_times: Vec<usize>,
}

pub(in crate::sldasm) fn layout(
    root: Node<'_, '_>,
    config: Node<'_, '_>,
    objects: &HashMap<u64, Node<'_, '_>>,
    rows: &[Row],
    files: usize,
) -> Option<Layout> {
    if root.document().root_element().attribute("swVersion") == Some("14000") {
        return nested::layout(root, config, objects, rows, files);
    }
    let flat = super::layout(root, config, objects, rows)?;
    let [(state, mask)] = flat.states.as_slice() else {
        return None;
    };
    let version = root.document().root_element().attribute("swVersion")?;
    let link = config.attribute("swLinkDS");
    let unlinked = version == "11000" && link.is_none();
    let version = match version {
        "9000" if link.is_none() && rows.len() == 2 && files == 3 => 9000,
        "10000" if link.is_none() && (2..=10).contains(&rows.len()) && files == rows.len() + 1 => {
            10000
        }
        "11000" if unlinked && files == 6 && rows.len() == 5 => {
            unlinked::inventory(root, config, objects, rows, state)?;
            11000
        }
        "11000" if (3..=4).contains(&files) && link?.strip_suffix(',')? == state => 11000,
        _ => return None,
    };
    if !mask.iter().all(|&shown| shown)
        || config.attribute("swReference")? != flat.name
        || config.attribute("swID")? != "0"
        || flat.name.contains('@')
    {
        return None;
    }
    let file_of = |model: Node<'_, '_>| objects.get(&model.attribute("swFileRef")?.parse().ok()?);
    let root_file = file_of(root)?;
    let file = root_file.attribute("swPath")?.rsplit(['/', '\\']).next()?;
    let created = root_file.attribute("swCreationTime")?.parse().ok()?;
    let modified = root.attribute("swLastModifiedStamp")?.parse().ok()?;
    let mut roster = HashSet::new();
    let mut part_times = Vec::new();
    for (p, row) in flat.parts.iter().zip(rows) {
        let source = file_of(*objects.get(&p.model)?)?;
        let time = source.attribute("swCreationTime")?.parse().ok()?;
        if time == 0
            || p.stamp == 0
            || matches!(p.id, 0 | u32::MAX)
            || p.configuration_id != 0
            || !row.file.rsplit_once('.')?.1.eq_ignore_ascii_case("sldprt")
            || row.name.contains('^')
            || row.file.rsplit_once('.')?.0 != row.name.rsplit_once('-')?.0
        {
            return None;
        }
        roster.insert(source.id());
        part_times.push(time);
    }
    (roster.len() + 1 == files
        && created != 0
        && modified != 0
        && file.rsplit_once('.')?.1.eq_ignore_ascii_case("sldasm")
        && file.rsplit_once('.')?.0 == flat.name)
        .then(|| Layout {
            version,
            unlinked,
            flat,
            file: file.into(),
            created,
            modified,
            part_times,
        })
}

const GROUP: &[u8] = b"\xff\xff\x01\0\x1a\0uoTempSubAssemblySHDData_c";
const LEAF: &[u8] = b"\xff\xff\x01\0\x17\0uoTempAssemblySHDData_c";
const NONE: usize = u32::MAX as usize;

fn identity_prefix(
    data: &mut &[u8],
    config: &str,
    file: &str,
    stamp: usize,
    time: usize,
    id: usize,
    assembly: bool,
) -> Option<()> {
    let root = id == NONE;
    let name = file.rsplit_once('.')?.0;
    if string(data)? != config {
        return None;
    }
    fields(data, &[0, stamp, time])?;
    if string(data)? != (if root { "" } else { name })
        || string(data)?.rsplit(['/', '\\']).next()? != file
    {
        return None;
    }
    fields(
        data,
        &[0, 0, 6, 0, 0x408f4000, 1, 0, usize::from(!assembly)],
    )?;
    fields(data, &[if root { NONE } else { 0 }, 1, 0, 0, id, NONE, 0])?;
    (string(data)?.is_empty() && string(data)?.is_empty() && string(data)? == name).then_some(())
}

fn identity(
    data: &mut &[u8],
    config: &str,
    file: &str,
    stamp: usize,
    time: usize,
    id: usize,
    first: bool,
) -> Option<()> {
    identity_prefix(data, config, file, stamp, time, id, id == NONE)?;
    if string(data)? != config {
        return None;
    }
    fields(data, &[0, 0, 0, 1, 0, 0, 0, 0])?;
    let kind = if id == NONE {
        0
    } else if first {
        4
    } else {
        3
    };
    fields(data, &[usize::from(first), kind, 0])?;
    (word(data)? == 0).then_some(())
}

fn face_box(data: &mut &[u8], mesh: &mut Mesh) -> Option<[DVec3; 2]> {
    face(data, mesh, false)?;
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

fn empty_arrays(data: &mut &[u8]) -> Option<()> {
    fields(data, &[1])?;
    descriptor(data, 8, 100, 0)?;
    fields(data, &[1])?;
    descriptor(data, 12, 100, 0)?;
    descriptor(data, 12, 100, 0)?;
    Some(())
}

// Each strip table has its own double-precision enclosure and a counted
// list of edge references. Walk that list rather than scanning for a tag.
fn face_record(
    data: &mut &[u8],
    mesh: &mut Mesh,
    ids: &mut HashSet<usize>,
    keys: &mut HashSet<usize>,
    body: &mut Option<usize>,
) -> Option<()> {
    let start = mesh.vertices.len();
    let [low, high] = face_box(data, mesh)?;
    if uint(data)? > 1 || uint(data)? != 1 {
        return None;
    }
    for &(p, _) in &mesh.vertices[start..] {
        let p = p.as_dvec3();
        if p.cmplt(low - 1e-8).any() || p.cmpgt(high + 1e-8).any() {
            return None;
        }
    }
    take(data, 28)?;
    empty_arrays(data)?;
    fields(data, &[0; 4])?;
    let key = uint(data)?;
    take(data, 92)?;
    let count = uint(data)?;
    if !(1..=256).contains(&count) {
        return None;
    }
    take(data, 8 * count)?;
    fields(data, &[0, 0, 1])?;
    let owner = uint(data)?;
    fields(data, &[1, NONE])?;
    if owner == 0 || owner != *body.get_or_insert(owner) || word(data)? != 0 {
        return None;
    }
    let id = uint(data)?;
    (id != 0
        && ids.insert(id)
        && uint(data)? != 0
        && uint(data)? == 0
        && key != 0
        && keys.insert(key)
        && uint(data)? == key)
        .then_some(())
}

fn prototype(data: &mut &[u8], prop_class: &mut Option<usize>) -> Option<(Mesh, usize)> {
    let mut ids = HashSet::new();
    let mut keys = HashSet::new();
    let (mesh, count, owner) = single_body(data, prop_class, |data, mesh, body| {
        face_record(data, mesh, &mut ids, &mut keys, body)
    })?;
    property_names(data, 26)?;
    fields(data, &[0, 1, NONE, 0, 0])?;
    take(data, 4)?;
    fields(data, &[1, owner, 0, 0, 1, 0])?;
    check_surface(&mesh, None)?;
    Some((mesh, count))
}

fn single_body(
    data: &mut &[u8],
    prop_class: &mut Option<usize>,
    mut record: impl FnMut(&mut &[u8], &mut Mesh, &mut Option<usize>) -> Option<()>,
) -> Option<(Mesh, usize, usize)> {
    let first = prop_class.is_none();
    if first {
        *data = data.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempPartTessData_c\x01\0\xff\xff\x01\0\x14\0uoTempBodyTessData_c")?;
    } else {
        *data = data.strip_prefix(b"\x3a\x80\x01\0\x3c\x80")?;
    }
    let count = word(data)?;
    if !(1..=1024).contains(&count) {
        return None;
    }
    let mut mesh = Mesh::default();
    let mut body = None;
    for i in 0..count {
        if first && i == 0 {
            *data = data.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempFaceTessData_c")?;
        } else if word(data)? != 0x803e {
            return None;
        }
        record(data, &mut mesh, &mut body)?;
    }
    let owner = body?;
    fields(data, &[0, owner, 0, 1, NONE])?;
    if first {
        *data = data.strip_prefix(b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c")?;
        *prop_class = Some(0x3f + count);
    } else if word(data)? != 0x8000 + (*prop_class)? {
        return None;
    }
    if word(data)? != 0 {
        return None;
    }
    fields(data, &[1, 6, 0, 1, 0])?;
    Some((mesh, count, owner))
}

// Walk the framed body, material and texture strings. Ignore their
// appearance values; never treat the strings as paths to open.
fn property_names(data: &mut &[u8], first_gap: usize) -> Option<()> {
    if string(data)?.is_empty() {
        return None;
    }
    super::material_names(data, first_gap)
}

type Endpoint = [u32; 3];
type Join = (Endpoint, Endpoint);

fn endpoint(point: glam::Vec3, join: Option<Join>) -> Endpoint {
    let key = part::key(point);
    match join {
        Some((a, b)) if key == a => b,
        _ => key,
    }
}

fn check_surface(mesh: &Mesh, join: Option<Join>) -> Option<()> {
    if mesh.indices.len() > 300_000 {
        return None;
    }
    let endpoints: Vec<_> = mesh
        .vertices
        .iter()
        .map(|&(v, _)| endpoint(v, join))
        .collect();
    closed(mesh, &endpoints)?;
    let mut volume = 0.;
    let origin = mesh.vertices.first()?.0.as_dvec3();
    for t in mesh.indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].0.as_dvec3());
        let normal = (b - a).cross(c - a);
        if t.iter()
            .any(|&i| normal.dot(mesh.vertices[i as usize].1.as_dvec3()) <= 0.)
        {
            return None;
        }
        volume += (a - origin).dot(normal);
    }
    (volume > 0.).then_some(())
}

// The assembly box can include extra space. The saved radius must match
// either its half-diagonal or the furthest placed part-box corner.
fn root_placement(data: &mut &[u8], flat: &super::Layout) -> Option<()> {
    let [low, high] = flat.bounds;
    let center = (low + high) * 0.5;
    let radius = super::placement_record(data, DMat3::IDENTITY, DVec3::ZERO, flat.bounds, center)?;
    let mut furthest = 0_f64;
    for part in &flat.parts {
        let b = part.bounds;
        for i in 0..8 {
            let local = DVec3::new(b[i & 1].x, b[(i >> 1) & 1].y, b[i >> 2].z);
            let world = part.rotation * local + part.translation;
            if world.cmplt(low - 1e-9).any() || world.cmpgt(high + 1e-9).any() {
                return None;
            }
            furthest = furthest.max(world.distance(center));
        }
    }
    ((radius - furthest).abs() <= 1e-9 || (radius - high.distance(center)).abs() <= 1e-9)
        .then_some(())
}

// The same prototype may be placed far from the origin. Require the
// packed positions to preserve the original endpoint equivalence classes
// and winding. Comparison keys never replace the displayed coordinates.
fn packed(
    geometry: &Geometry,
    flat: &super::Layout,
    prototypes: &HashMap<u64, (usize, Mesh)>,
    joins: &HashMap<u64, Join>,
) -> Option<()> {
    let mut placed = geometry.vertices.iter();
    for p in &flat.parts {
        let join = joins.get(&p.model).copied();
        let mut corner = None;
        let mut forward = HashMap::new();
        let mut reverse = HashMap::new();
        for &(point, _) in &prototypes.get(&p.model)?.1.vertices {
            let local = endpoint(point, join);
            let position = glam::Vec3::from_slice(placed.next()?);
            if join.is_some_and(|(_, b)| local == b) && *corner.get_or_insert(position) != position
            {
                return None;
            }
            let world = part::key(position);
            if *forward.entry(local).or_insert(world) != world
                || *reverse.entry(world).or_insert(local) != local
            {
                return None;
            }
        }
    }
    for t in geometry.indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]]
            .map(|i| glam::Vec3::from_slice(&geometry.vertices[i as usize]).as_dvec3());
        let normal = (b - a).cross(c - a);
        for &i in t {
            let n = glam::Vec3::from_slice(&geometry.vertices[i as usize][3..]);
            if normal.dot(n.as_dvec3()) <= 0. {
                return None;
            }
        }
    }
    Some(())
}

pub(in crate::sldasm) fn decode(
    bytes: &[u8],
    tree: &Tree,
    layout: &Layout,
    stamps: &Stamps,
) -> Option<(Geometry, DisplayStates)> {
    let flat = &layout.flat;
    if stamps.version != layout.version
        || stamps.created != layout.created
        || stamps.modified != layout.modified
        || stamps.root == 0
    {
        return None;
    }
    if matches!(layout.version, 9000 | 10000) {
        return pair::decode(bytes, tree, layout);
    }
    if layout.version == 14000 {
        return nested::decode(bytes, tree, layout, stamps.visuals.as_ref()?);
    }
    let (mut data, stamp) = if layout.unlinked {
        let stamp = unlinked::check(tree, layout, stamps)?;
        let mut data = bytes;
        nested::environment(&mut data, false, tree.rows.len(), true)?;
        (data, Some(stamp))
    } else {
        let start = find(bytes, GROUP)?;
        (bytes.get(start.checked_sub(2)?..)?, None)
    };
    let start = bytes.len() - data.len();
    if word(&mut data)? != flat.parts.len() + 1
        || [LEAF, super::STRIPS, b"\x38\x80\xff\xfe\xff"]
            .iter()
            .any(|tag| find(&bytes[..start], tag).is_some())
    {
        return None;
    }
    data = data.strip_prefix(GROUP)?;
    if string(&mut data)? != flat.name {
        return None;
    }
    if layout.unlinked {
        unlinked::root(&mut data, bytes, layout)?;
    } else {
        root_placement(&mut data, flat)?;
        identity(
            &mut data,
            &tree.configuration,
            &layout.file,
            stamps.root,
            4,
            NONE,
            false,
        )?;
    }
    if word(&mut data)? != 0 {
        return None;
    }
    fields(&mut data, &[NONE, 0, 0, 0, NONE, 0])?;
    let mut prototypes = HashMap::new();
    let mut prop_class = None;
    // In this MFC sequence the part class is 0x3a, its first object
    // 0x3b. Later objects follow the counted faces and property records.
    let mut object = 0x3b;
    let mut repeated = false;
    for (i, (p, row)) in flat.parts.iter().zip(&tree.rows).enumerate() {
        let first = i == 0;
        if first {
            data = data.strip_prefix(LEAF)?;
        } else if word(&mut data)? != 0x8038 {
            return None;
        }
        if string(&mut data)? != format!("{}@{}", row.name, flat.name) {
            return None;
        }
        placement(&mut data, p.rotation, p.translation, p.bounds)?;
        if let Some(stamp) = stamp {
            unlinked::leaf(&mut data, row, p, layout.part_times[i], first)?;
            let mesh = unlinked::prototype(&mut data, &mut prop_class, stamp, p.bounds)?;
            if prototypes.insert(p.model, (0, mesh)).is_some() {
                return None;
            }
        } else {
            identity(
                &mut data,
                &row.configuration,
                &row.file,
                p.stamp,
                layout.part_times[i],
                p.id as usize,
                first,
            )?;
            if let Some(&(alias, _)) = prototypes.get(&p.model) {
                if word(&mut data)? != alias {
                    return None;
                }
                repeated = true;
            } else {
                if repeated || prototypes.len() >= 3 {
                    return None;
                }
                let (mesh, count) = prototype(&mut data, &mut prop_class)?;
                prototypes.insert(p.model, (object, mesh));
                object += count + if first { 8 } else { 5 };
            }
        }
        fields(&mut data, &[NONE, 0, 0, 0, 1, 0])?;
    }
    fields(&mut data, &[0, 0, 0, 0, 3, 0, 0])?;
    if !data.is_empty() {
        return None;
    }
    let result = place(flat, tree, |id| Some(&prototypes.get(&id)?.1))?;
    packed(&result.0, flat, &prototypes, &HashMap::new())?;
    Some(result)
}
