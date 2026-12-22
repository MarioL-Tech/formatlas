//! One-body prototypes in the unlinked, flat 11000 display archive.
use super::super::{
    DVec3, Endpoint, HashMap, HashSet, Mesh, NONE, check_surface, descriptor, empty_arrays,
    face_box, fields, part, single_body, string, take, uint, vector, word,
};

struct Edge {
    kind: usize,
    first: usize,
    second: Option<usize>,
}

struct Records {
    ids: HashSet<usize>,
    keys: HashSet<usize>,
    edges: HashMap<usize, Edge>,
    ends: Vec<usize>,
    low: DVec3,
    high: DVec3,
}

fn real(data: &mut &[u8]) -> Option<f64> {
    let x = f64::from_le_bytes(take(data, 8)?.try_into().ok()?);
    x.is_finite().then_some(x)
}

fn box_coord(x: f32) -> f32 {
    // Same near-zero comparison as part::key. Do not edit the mesh.
    if x.abs() < 1e-12 { 0.0 } else { x }
}

impl Records {
    fn face(&mut self, data: &mut &[u8], mesh: &mut Mesh, owner: &mut Option<usize>) -> Option<()> {
        // The shared strip reader also serves much larger assemblies.
        // Apply the per-body triangle budget before it allocates.
        let mut header = *data;
        if uint(&mut header)? > 100_000 - mesh.indices.len() / 3 {
            return None;
        }
        let start = mesh.vertices.len();
        let [low, high] = face_box(data, mesh)?;
        self.low = self.low.min(low);
        self.high = self.high.max(high);
        let (lo, hi) = (low.as_vec3(), high.as_vec3());
        if !lo.is_finite()
            || !hi.is_finite()
            || mesh.vertices[start..].iter().any(|&(p, _)| {
                p.to_array()
                    .into_iter()
                    .zip(lo.to_array().into_iter().zip(hi.to_array()))
                    .any(|(x, (l, h))| box_coord(x) < box_coord(l) || box_coord(x) > box_coord(h))
            })
        {
            return None;
        }
        let flag = uint(data)?;
        fields(data, &[1])?;
        if word(data)? == 0 || word(data)? == 0 {
            return None;
        }
        if !matches!(
            (flag, uint(data)?, uint(data)?),
            (0, 0, 0) | (0, 1, 1) | (1, 0, 1)
        ) {
            return None;
        }
        take(data, 16)?; // Four opaque per-face words, not counts.
        empty_arrays(data)?;
        match uint(data)? {
            0 => (),
            1 => {
                for _ in 0..2 {
                    let values = descriptor(data, 4, 100, mesh.vertices.len() - start)?;
                    if values
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|&v| !f32::from_le_bytes(v).is_finite())
                    {
                        return None;
                    }
                }
            }
            _ => return None,
        }
        fields(data, &[0; 3])?;
        let key = uint(data)?;
        if matches!(key, 0 | NONE) || !self.keys.insert(key) {
            return None;
        }
        let axis = vector(data)?;
        let kind = uint(data)?;
        let center = vector(data)?;
        let auxiliary = vector(data)?;
        let major = real(data)?;
        let parameter = real(data)?;
        if (axis.length() - 1.).abs() > 1e-9
            || !match kind {
                4001 | 4006 | 4009 => {
                    center == DVec3::ZERO
                        && auxiliary == DVec3::ZERO
                        && major == 0.
                        && parameter == 0.
                }
                4002 | 4004 | 4005 => auxiliary == DVec3::ZERO && major > 0. && parameter == 0.,
                4003 => auxiliary != DVec3::ZERO && major > 0. && parameter > 0.,
                _ => false,
            }
        {
            return None;
        }
        let count = uint(data)?;
        if !(1..=256).contains(&count) {
            return None;
        }
        let face = self.ends.len();
        for _ in 0..count {
            let id = uint(data)?;
            let kind = uint(data)?;
            if matches!(id, 0 | NONE) || !matches!(kind, 3001..=3006) {
                return None;
            }
            if let Some(edge) = self.edges.get_mut(&id) {
                if edge.first == face || edge.kind != kind || edge.second.replace(face).is_some() {
                    return None;
                }
            } else {
                self.edges.insert(
                    id,
                    Edge {
                        kind,
                        first: face,
                        second: None,
                    },
                );
            }
        }
        let minor = real(data)?;
        if !(if kind == 4005 {
            minor > 0. && minor < major
        } else {
            minor == 0.
        }) {
            return None;
        }
        fields(data, &[1])?;
        let id = uint(data)?;
        if matches!(id, 0 | NONE) || *owner.get_or_insert(id) != id {
            return None;
        }
        fields(data, &[1, NONE])?;
        if word(data)? != 0 {
            return None;
        }
        let id = uint(data)?;
        let feature = uint(data)?;
        if matches!(id, 0 | NONE) || !self.ids.insert(id) || matches!(feature, 0 | NONE) {
            return None;
        }
        fields(data, &[0, key])?;
        self.ends.push(mesh.indices.len());
        Some(())
    }
}

type Segment = (Endpoint, Endpoint);
type FacePair = (usize, usize);

// A native edge is either an open chain or (for kind 3002) a loop. A
// face pair must not hide an extra disconnected contour or branching.
fn contour(kind: usize, segments: Vec<Segment>) -> Option<()> {
    if kind == 3001 && segments.len() != 1 {
        return None;
    }
    let seed = segments.first()?.0;
    let mut next = HashMap::new();
    let mut incoming = HashSet::new();
    for (a, b) in segments {
        if next.insert(a, b).is_some() || !incoming.insert(b) {
            return None;
        }
    }
    let mut starts = next.keys().filter(|a| !incoming.contains(*a));
    let start = match starts.next() {
        Some(&start) if starts.next().is_none() => start,
        None if kind == 3002 => seed,
        _ => return None,
    };
    let mut end = start;
    while let Some(b) = next.remove(&end) {
        end = b;
    }
    next.is_empty().then_some(())
}

#[test]
fn shared_boundary_is_one_chain_or_one_circular_loop() {
    let [a, b, c, d, e] = [1, 2, 3, 4, 5].map(|i| [i, 0, 0]);
    assert_eq!(contour(3001, vec![(a, b)]), Some(()));
    assert_eq!(contour(3001, vec![(a, b), (b, c)]), None);
    assert_eq!(contour(3006, vec![(b, c), (a, b)]), Some(()));
    assert_eq!(contour(3002, vec![(a, b), (b, c), (c, a)]), Some(()));
    assert_eq!(contour(3006, vec![(a, b), (b, c), (c, a)]), None);
    assert_eq!(contour(3002, vec![(a, b), (c, d)]), None);
    assert_eq!(contour(3002, vec![(a, b), (b, c), (b, d)]), None);
    assert_eq!(contour(3002, vec![(a, b), (b, c), (c, a), (d, e)]), None);
}

// Even when every edge is paired, two disconnected fans can touch at
// one point. Each vertex link must consist of exactly one cycle.
fn vertex_links(triangles: impl Iterator<Item = [Endpoint; 3]>) -> Option<()> {
    let mut seeds = HashMap::new();
    let mut next = HashMap::new();
    for [a, b, c] in triangles {
        for (center, from, to) in [(a, b, c), (b, c, a), (c, a, b)] {
            seeds.entry(center).or_insert(from);
            if next.insert((center, from), to).is_some() {
                return None;
            }
        }
    }
    for (center, seed) in seeds {
        let mut from = seed;
        loop {
            from = next.remove(&(center, from))?;
            if from == seed {
                break;
            }
        }
    }
    next.is_empty().then_some(())
}

#[test]
fn vertex_links_reject_two_closed_fans_at_one_point() {
    let [a, b, c, d, e, f, g] = [1, 2, 3, 4, 5, 6, 7].map(|i| [i, 0, 0]);
    let tetra = |b, c, d| [[a, b, c], [a, c, d], [a, d, b], [b, d, c]].into_iter();
    assert_eq!(vertex_links(tetra(b, c, d)), Some(()));
    assert_eq!(vertex_links(tetra(b, c, d).chain(tetra(e, f, g))), None);
}

// check_surface has already certified unique reciprocal oriented
// segments and a closed connected mesh. Cancel internal segments and
// require an exact bijection between face pairs and their native edges.
fn boundaries(mesh: &Mesh, records: &Records) -> Option<()> {
    let mut contours: HashMap<FacePair, (usize, Vec<Segment>)> = HashMap::new();
    for edge in records.edges.values() {
        if contours
            .insert((edge.first, edge.second?), (edge.kind, Vec::new()))
            .is_some()
        {
            return None;
        }
    }
    let mut pending = HashMap::new();
    let mut start = 0;
    for (face, &end) in records.ends.iter().enumerate() {
        for t in mesh.indices[start..end].as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| part::key(mesh.vertices[i as usize].0));
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if let Some(other) = pending.remove(&(q, p)) {
                    if other != face {
                        contours.get_mut(&(other, face))?.1.push((q, p));
                    }
                } else if pending.insert((p, q), face).is_some() {
                    return None;
                }
            }
        }
        start = end;
    }
    if !pending.is_empty() {
        return None;
    }
    for (kind, segments) in contours.into_values() {
        contour(kind, segments)?;
    }
    Some(())
}

fn properties(data: &mut &[u8], owner: usize, stamp: usize) -> Option<()> {
    if string(data)?.is_empty() {
        return None;
    }
    // The material mode word is at a fixed offset, not inferred from
    // strings or the position of the next record. Appearance payloads
    // are opaque; material and texture strings are never opened.
    fields(data, &[0, 1, NONE])?;
    take(data, 14)?;
    string(data)?;
    string(data)?;
    take(data, 48)?;
    let style = match uint(data)? {
        0 => {
            fields(data, &[1, 0, 1, 1, 1])?;
            string(data)?;
            1
        }
        1 => {
            take(data, 16)?;
            fields(data, &[0; 22])?;
            string(data)?;
            fields(data, &[0; 3])?;
            take(data, 30)?;
            string(data)?;
            0
        }
        _ => return None,
    };
    for gap in [16, 81, 12, 76, 8, 8] {
        take(data, gap)?;
        string(data)?;
    }
    fields(data, &[0, style, NONE, 0, 0, stamp, 1, owner, 0, 0, 1, 0])
}

pub(in crate::sldasm::graphics::inline) fn prototype(
    data: &mut &[u8],
    prop_class: &mut Option<usize>,
    stamp: usize,
    bounds: [DVec3; 2],
) -> Option<Mesh> {
    if stamp == 0 {
        return None;
    }
    let mut records = Records {
        ids: HashSet::new(),
        keys: HashSet::new(),
        edges: HashMap::new(),
        ends: Vec::new(),
        low: DVec3::splat(f64::INFINITY),
        high: DVec3::splat(f64::NEG_INFINITY),
    };
    let mut rest = *data;
    let mut class = *prop_class;
    let (mesh, _, owner) = single_body(&mut rest, &mut class, |data, mesh, owner| {
        records.face(data, mesh, owner)
    })?;
    if !records.low.abs_diff_eq(bounds[0], 1e-9) || !records.high.abs_diff_eq(bounds[1], 1e-9) {
        return None;
    }
    properties(&mut rest, owner, stamp)?;
    check_surface(&mesh, None)?;
    vertex_links(
        mesh.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|i| part::key(mesh.vertices[i as usize].0))),
    )?;
    boundaries(&mesh, &records)?;
    *data = rest;
    *prop_class = class;
    Some(mesh)
}
