//! Version 14000, one all-visible state. XML transforms are parent-local;
//! the display stores full occurrence paths with world-space transforms.
use super::super::{self as graphics, Part, STRIPS, bounds, occurrence, placement_record, states};
use super::{
    DMat3, DVec3, DisplayStates, GROUP, Geometry, HashMap, HashSet, LEAF, Layout, Mesh, NONE, Node,
    Row, Tree, fields, find, identity_prefix, packed, place, string, take, uint, vector, word,
};
use crate::sldasm::container::Visuals;

mod body;
#[cfg(test)]
mod tests;
mod visual;
pub(super) use visual::unlinked_state;

const STATE: &str = "Display State-1";
const CONFIG: &str = "Default";

// Keep the three observed combinations separate: the header tag, feature
// records, display settings and configuration flags must agree.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Pair,
    Repeated,
    Nested,
}

impl Profile {
    fn for_rows(rows: &[Row]) -> Option<Self> {
        match (rows.len(), rows.iter().filter(|r| r.assembly).count()) {
            (2, 0) => Some(Self::Pair),
            (3, 0) => Some(Self::Repeated),
            (13, 3) => Some(Self::Nested),
            _ => None,
        }
    }

    fn header_tag(self) -> usize {
        match self {
            Self::Pair => 2,
            Self::Repeated => 4,
            Self::Nested => 13,
        }
    }

    fn flags(self, i: usize, assembly: bool, flags: &str) -> bool {
        match self {
            Self::Nested => matches!(
                (assembly, flags),
                (true, "-2147221376") | (false, "-2143288960" | "-2143289216")
            ),
            Self::Pair if i == 0 => flags == "-2143289344",
            Self::Repeated if i == 0 => flags == "-2143289216",
            _ => flags == "-2143288960",
        }
    }
}

pub(super) fn layout(
    root: Node<'_, '_>,
    config: Node<'_, '_>,
    objects: &HashMap<u64, Node<'_, '_>>,
    rows: &[Row],
    files: usize,
) -> Option<Layout> {
    let name = root.attribute("swName")?;
    let profile = Profile::for_rows(rows)?;
    let (documents, root_flags, direct, leaves) = match profile {
        Profile::Nested => (8, "-2147221120", 6, 10),
        _ => (3, "-2147221376", rows.len(), rows.len()),
    };
    if files != documents
        || config.attribute("swName")? != CONFIG
        || config.attribute("swID")? != "0"
        || config.attribute("swReference")? != name
        || config.has_attribute("swLinkDS")
        || root.attribute("swConfigurationId")? != "0"
        || root.attribute("swConfigurationFlags")? != root_flags
        || !root
            .attribute("swAssemblyFeatureEffectedComponents")?
            .is_empty()
        || name.contains(['^', '@', '/', '\\'])
    {
        return None;
    }
    let file_of = |model: Node<'_, '_>| objects.get(&model.attribute("swFileRef")?.parse().ok()?);
    let source = file_of(root)?;
    let file = source.attribute("swPath")?.rsplit(['/', '\\']).next()?;
    let created = source.attribute("swCreationTime")?.parse().ok()?;
    let modified = root.attribute("swLastModifiedStamp")?.parse().ok()?;
    if created == 0 || modified == 0 || !file.eq_ignore_ascii_case(&format!("{name}.sldasm")) {
        return None;
    }
    let mut roster = HashMap::new();
    let mut parts = Vec::new();
    let mut part_times = Vec::new();
    let mut top = Vec::new();
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for reference in root.children().filter(Node::is_element) {
        let model = *objects.get(&reference.attribute("swModelRef")?.parse().ok()?)?;
        let mut children = 0;
        // Scope IDs and instance labels to this placement, not to the
        // child definition shared by both copies of a subassembly.
        let parent = parts.len() + 1;
        for (index, node) in std::iter::once(reference)
            .chain(model.children().filter(Node::is_element))
            .enumerate()
        {
            let row = rows.get(parts.len())?;
            let part = occurrence(node, row, objects)?;
            let target = *objects.get(&part.model)?;
            let src = file_of(target)?;
            let time = src.attribute("swCreationTime")?.parse().ok()?;
            let (stem, ext) = row.file.rsplit_once('.')?;
            let scope = if index == 0 { 0 } else { parent };
            if !ids.insert((scope, part.id))
                || !names.insert((scope, row.name.to_ascii_lowercase()))
                || row.depth != usize::from(index != 0)
                || row.excluded
                || row.name.contains('^')
                || row.configuration != CONFIG
                || part.configuration_id != 0
                || matches!(part.id, 0 | u32::MAX)
                || part.stamp == 0
                || time == 0
                || time == created
                || node.attribute("swDisplayMode")? != "6"
                || node.attribute("swHlrDisplayQuality")? != "1"
                || !node.attribute("swComponentReference")?.is_empty()
                || !profile.flags(
                    parts.len(),
                    row.assembly,
                    target.attribute("swConfigurationFlags")?,
                )
                || node.attribute("swZone")? != "NO"
                || node.attribute("swEdgesInShadedMode")? != "NO"
                || stem != target.attribute("swName")?
                || node.attribute("swComponentName")? != stem
                || !ext.eq_ignore_ascii_case(if row.assembly { "sldasm" } else { "sldprt" })
                || row.assembly
                    && (index != 0
                        || !target
                            .attribute("swAssemblyFeatureEffectedComponents")?
                            .is_empty())
                || *roster.entry(time).or_insert((part.model, src.id())) != (part.model, src.id())
            {
                return None;
            }
            if index == 0 {
                top.push(part.clone());
            } else {
                children += 1;
            }
            parts.push(part);
            part_times.push(time);
        }
        if !matches!(children, 0 | 2 | 3) {
            return None;
        }
    }
    if parts.len() != rows.len()
        || top.len() != direct
        || (profile == Profile::Repeated && top[1].model != top[2].model)
        || roster.len() + 1 != files
        || roster
            .values()
            .map(|(_, id)| id)
            .collect::<HashSet<_>>()
            .len()
            != roster.len()
        || states(config, &top)? != [(STATE.to_owned(), vec![true; direct])]
    {
        return None;
    }
    Some(Layout {
        version: 14000,
        unlinked: false,
        file: file.into(),
        created,
        modified,
        part_times,
        flat: graphics::Layout {
            name: name.into(),
            bounds: bounds(root)?,
            parts,
            states: vec![(STATE.into(), vec![true; leaves])],
        },
    })
}

#[derive(Clone, Copy)]
struct Sphere {
    center: DVec3,
    radius: f64,
}

impl Sphere {
    fn from_box([low, high]: [DVec3; 2]) -> Self {
        Self {
            center: (low + high) * 0.5,
            radius: low.distance(high) * 0.5,
        }
    }

    fn include(&mut self, other: Self) {
        let distance = self.center.distance(other.center);
        if distance + self.radius <= other.radius {
            *self = other;
        } else if distance + other.radius > self.radius {
            let radius = (distance + self.radius + other.radius) * 0.5;
            self.center += (other.center - self.center) * ((radius - self.radius) / distance);
            self.radius = radius;
        }
    }
}

// Independently require the exact transformed box union. For the sphere
// compare the tighter of the box diagonal and an enclosing sphere seeded
// by the two most distant centers. Never try subsets until one matches.
fn enclosure(bounds: [DVec3; 2], children: &[(&Part, Sphere)]) -> Option<Sphere> {
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = -low;
    let mut placed = Vec::new();
    for (p, sphere) in children {
        let center = p.rotation * ((p.bounds[0] + p.bounds[1]) * 0.5) + p.translation;
        let extent = p.rotation.abs() * ((p.bounds[1] - p.bounds[0]) * 0.5);
        low = low.min(center - extent);
        high = high.max(center + extent);
        placed.push(Sphere {
            center: p.rotation * sphere.center + p.translation,
            radius: sphere.radius,
        });
    }
    if !low.abs_diff_eq(bounds[0], 1e-9) || !high.abs_diff_eq(bounds[1], 1e-9) {
        return None;
    }
    let mut pair = None;
    let mut span = 0.;
    for (i, a) in placed.iter().enumerate() {
        for b in &placed[..i] {
            let distance = a.center.distance(b.center);
            if distance > span {
                pair = Some((*a, *b));
                span = distance;
            }
        }
    }
    let (mut enclosing, other) = pair?;
    enclosing.include(other);
    for child in placed {
        enclosing.include(child);
    }
    let diagonal = Sphere::from_box(bounds);
    Some(if diagonal.radius < enclosing.radius {
        diagonal
    } else {
        enclosing
    })
}

// Construction planes, origin, axes, points and coordinate systems.
// Consume these by type and count; none are tessellation objects.
fn datums(data: &mut &[u8], assembly: bool, root: bool) -> Option<()> {
    let count = uint(data)?;
    if count != if root { 21 } else { 4 } {
        return None;
    }
    let mut ids = HashSet::new();
    for i in 0..count {
        let tag = uint(data)?;
        let name = string(data)?;
        let id = uint(data)?;
        if id == 0 || !ids.insert(id) || name.is_empty() || name.contains(['/', '\\']) {
            return None;
        }
        fields(data, &[0, usize::from(i < 3)])?;
        match (i, tag) {
            (0..=2, 3) => {
                if id != i + 2 + usize::from(assembly) {
                    return None;
                }
                take(data, 200)?;
                fields(data, &[3, 1])?;
            }
            (3, 0) if id == 5 + usize::from(assembly) => {}
            (4..=8, 2) => {
                take(data, 112)?;
            }
            (9..=14, 1) => {
                vector(data)?;
            }
            (15..=20, 4) => {
                take(data, 84)?;
                fields(data, &[3, 1])?;
                vector(data)?;
            }
            _ => return None,
        }
    }
    Some(())
}

fn pose(
    data: &mut &[u8],
    rotation: DMat3,
    translation: DVec3,
    bounds: [DVec3; 2],
    sphere: Sphere,
) -> Option<()> {
    let radius = placement_record(data, rotation, translation, bounds, sphere.center)?;
    ((radius - sphere.radius).abs() <= 1e-9).then_some(())
}

fn details(data: &mut &[u8], kind: usize) -> Option<()> {
    if string(data)? != CONFIG {
        return None;
    }
    fields(data, &[0, 0, 0, 1, 0, 0, 0, 0, 0, kind, 0, 0])?;
    if word(data)? != 0 || !string(data)?.is_empty() || uint(data)? != 0 {
        return None;
    }
    Some(())
}

// Walk the environment before accepting the first assembly class. Its
// objects occupy archive slots too: 40 line fonts, one ambient light,
// three directional lights and a material. Ignore appearance values.
pub(super) fn environment(
    data: &mut &[u8],
    nested: bool,
    rows: usize,
    unlinked: bool,
) -> Option<()> {
    fields(data, &[1, 1])?;
    take(data, 80)?; // checked against the root placement below
    if take(data, 8)? != 1000_f64.to_le_bytes() {
        return None;
    }
    *data = data.strip_prefix(b"\xff\xff\x01\0\x10\0uiUserModelEnv_c")?;
    for gap in [0, 168, 104, 80] {
        take(data, gap)?;
        string(data)?;
    }
    take(data, 16)?;
    *data = data.strip_prefix(b"\xff\xff\x01\0\x0f\0uiLineFontMgr_c")?;
    if word(data)? != 40 {
        return None;
    }
    for i in 0..40 {
        string(data)?;
        if i == 0 {
            *data = data.strip_prefix(b"\xff\xff\x01\0\x0c\0uiLFConfig_c")?;
        } else if word(data)? != 0x8005 {
            return None;
        }
        string(data)?;
        take(data, 8)?;
    }
    take(data, if unlinked { 42 } else { 50 })?;
    if uint(data)? != if nested { 2 } else { 1 } {
        return None;
    }
    let gaps: &[usize] = if nested {
        &[0, 16, 68, 4, 16, 140, 156]
    } else {
        &[0, 16, 68, 156]
    };
    for &gap in gaps {
        take(data, gap)?;
        string(data)?;
    }
    fields(data, &[1, 3, 1])?;
    if word(data)? != 0 {
        return None;
    }
    if unlinked {
        super::unlinked::styles(data, rows)?;
    } else {
        if word(data)? != rows + 1 {
            return None;
        }
        // One fixed style record per occurrence including the root.
        for _ in 0..=rows {
            fields(data, &[60, 9, 15, 15, 0, 0, 0])?;
            if word(data)? != 0xbf80 {
                return None;
            }
            fields(data, &[99, 0, 0])?;
        }
    }
    fields(data, &[1, 1])?;
    if word(data)? != 4 {
        return None;
    }
    for light in 0..4 {
        match light {
            0 => *data = data.strip_prefix(b"\xff\xff\x01\0\x10\0moAmbientLight_c")?,
            1 => *data = data.strip_prefix(b"\xff\xff\x01\0\x12\0moDirectionLight_c")?,
            _ if word(data)? == 0x8030 => {}
            _ => return None,
        }
        take(data, 44)?;
        string(data)?;
        string(data)?;
        take(data, if light == 0 { 40 } else { 72 })?;
    }
    *data = data.strip_prefix(b"\xff\xff\x01\0\x14\0moVisualProperties_c")?;
    let gaps: &[usize] = if unlinked {
        &[12, 0, 72, 12, 8]
    } else {
        &[12, 0, 72, 8, 4, 8]
    };
    for &gap in gaps {
        take(data, gap)?;
        string(data)?;
    }
    fields(data, &[0, 0, NONE, 0, 0])
}

pub(super) fn decode(
    bytes: &[u8],
    tree: &Tree,
    layout: &Layout,
    visuals: &Visuals,
) -> Option<(Geometry, DisplayStates)> {
    let rows = &tree.rows;
    let profile = Profile::for_rows(rows)?;
    if visuals.header_tag != profile.header_tag() {
        return None;
    }
    let nested = profile == Profile::Nested;
    let local = &layout.flat;
    let mut paths = Vec::new();
    let mut chains: Vec<Vec<(usize, String, usize)>> = Vec::new();
    let mut groups = Vec::new();
    let mut spheres = Vec::new();
    let mut top = Vec::new();
    let mut world = Vec::new();
    let mut group = None;
    for (i, (row, p)) in rows.iter().zip(&local.parts).enumerate() {
        let mut placed = p.clone();
        let (prefix, owner, time, mut chain) = if row.depth == 0 {
            group = row.assembly.then_some(i);
            (
                String::new(),
                local.name.as_str(),
                layout.created,
                Vec::new(),
            )
        } else {
            let j = group?;
            let parent = &local.parts[j];
            placed.rotation = parent.rotation * p.rotation;
            placed.translation = parent.rotation * p.translation + parent.translation;
            (
                format!("{}/", paths[j]),
                rows[j].file.rsplit_once('.')?.0,
                layout.part_times[j],
                chains[j].clone(),
            )
        };
        paths.push(format!("{prefix}{}@{owner}", row.name));
        chain.push((p.id as usize, row.name.clone(), time));
        chains.push(chain);
        groups.push(row.assembly);
        let sphere = if row.assembly {
            let children = local.parts[i + 1..]
                .iter()
                .zip(&rows[i + 1..])
                .take_while(|(_, r)| r.depth == 1)
                .map(|(child, _)| (child, Sphere::from_box(child.bounds)))
                .collect::<Vec<_>>();
            enclosure(p.bounds, &children)?
        } else {
            Sphere::from_box(p.bounds)
        };
        if row.depth == 0 {
            top.push((p, sphere));
        }
        spheres.push(sphere);
        world.push(placed);
    }
    let mut owners = HashMap::from([(layout.created, layout.file.as_str())]);
    for (row, &time) in rows.iter().zip(&layout.part_times) {
        if row.assembly {
            owners.insert(time, row.file.as_str());
        }
    }
    visual::check(&visuals.data, &chains, &groups, &owners, profile)?;
    let root = enclosure(local.bounds, &top)?;
    let mut data = bytes;
    environment(&mut data, nested, rows.len(), false)?;
    let start = bytes.len() - data.len();
    if word(&mut data)? != rows.len() + 1
        || [LEAF, STRIPS, b"\x38\x80\xff\xfe\xff"]
            .iter()
            .any(|tag| find(&bytes[..start], tag).is_some())
    {
        return None;
    }
    data = data.strip_prefix(GROUP)?;
    if string(&mut data)? != local.name {
        return None;
    }
    pose(&mut data, DMat3::IDENTITY, DVec3::ZERO, local.bounds, root)?;
    let end = bytes.len() - data.len() - 2;
    if bytes[8..88] != bytes[end - 80..end] {
        return None;
    }
    identity_prefix(
        &mut data,
        CONFIG,
        &layout.file,
        layout.modified,
        0,
        NONE,
        true,
    )?;
    details(&mut data, 0)?;
    datums(&mut data, true, nested)?;
    if word(&mut data)? != 0 {
        return None;
    }
    fields(&mut data, &[NONE, 0, 0, 0, NONE, 0])?;

    let mut prototypes: HashMap<u64, (usize, Mesh)> = HashMap::new();
    let mut prop_class = None;
    // CArchive: 0x36 is the group class, 0x37 the root, 0x38
    // the leaf class. The first prototype defines four more classes.
    let mut object = 0x39;
    let mut parent = 0;
    let mut children = Vec::new();
    for (i, (row, p)) in rows.iter().zip(&world).enumerate() {
        let first = i == 0;
        if first {
            if row.assembly {
                return None;
            }
            data = data.strip_prefix(LEAF)?;
        } else if word(&mut data)? != if row.assembly { 0x8036 } else { 0x8038 } {
            return None;
        }
        if string(&mut data)? != paths[i] {
            return None;
        }
        pose(&mut data, p.rotation, p.translation, p.bounds, spheres[i])?;
        identity_prefix(
            &mut data,
            CONFIG,
            &row.file,
            p.stamp,
            layout.part_times[i],
            p.id as usize,
            row.assembly,
        )?;
        let first_in_group = first || rows[i - 1].assembly;
        details(&mut data, if first_in_group { 1 } else { 3 })?;
        if row.assembly {
            let count = rows[i + 1..].iter().take_while(|r| r.depth == 1).count();
            datums(&mut data, true, false)?;
            if word(&mut data)? != 0 || uint(&mut data)? != NONE || word(&mut data)? != count {
                return None;
            }
            parent = object;
            object += 1;
            continue;
        }
        if row.depth == 1 {
            children.push(object);
        }
        if uint(&mut data)? != 0 {
            return None;
        }
        if let Some((alias, _)) = prototypes.get(&p.model) {
            if word(&mut data)? != *alias {
                return None;
            }
            object += 1;
        } else {
            let alias = object + if first { 2 } else { 1 };
            let (mesh, faces) = body::read(&mut data, p.bounds, &mut prop_class)?;
            prototypes.insert(p.model, (alias, mesh));
            object += faces + if first { 9 } else { 5 };
        }
        if uint(&mut data)? != NONE || word(&mut data)? != 0 || word(&mut data)? != parent {
            return None;
        }
        fields(&mut data, &[0, 0, 1, 0])?;
        if parent != 0 && rows.get(i + 1).is_none_or(|next| next.depth == 0) {
            if word(&mut data)? != 0 {
                return None;
            }
            fields(&mut data, &[0, 0, NONE, 0])?;
            for id in children.drain(..) {
                if word(&mut data)? != id {
                    return None;
                }
            }
            parent = 0;
        }
    }
    fields(&mut data, &[0, 0, 0, 0, 8, 0, 0, 1, 0])?;
    if !data.is_empty() || prototypes.len() != if nested { 5 } else { 2 } {
        return None;
    }
    let leaves = graphics::Layout {
        name: local.name.clone(),
        bounds: local.bounds,
        states: local.states.clone(),
        parts: world
            .into_iter()
            .zip(rows)
            .filter_map(|(p, r)| (!r.assembly).then_some(p))
            .collect(),
    };
    let result = place(&leaves, tree, |id| Some(&prototypes.get(&id)?.1))?;
    packed(&result.0, &leaves, &prototypes, &HashMap::new())?;
    Some(result)
}
