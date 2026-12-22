//! One body per prototype. Face ownership, paired native edge IDs and
//! endpoint witnesses are independent of triangle-strip connectivity.
use super::super::{Endpoint, check_surface, empty_arrays, face_box, part, single_body};
use super::{
    DVec3, HashMap, HashSet, Mesh, NONE, Sphere, datums, fields, string, take, uint, vector, word,
};

struct Records {
    keys: HashSet<usize>,
    ids: HashSet<usize>,
    edges: HashMap<usize, Edge>,
    ends: Vec<usize>,
    low: DVec3,
    high: DVec3,
}

struct Edge {
    curve: usize,
    first: usize,
    second: Option<usize>,
    point: Option<DVec3>,
}

// Each pair of adjacent faces in this layout shares exactly one edge.
// Match the complete adjacency graph to actual triangle boundaries, not
// just the number of uses of each ID. Both uses must give the same
// endpoint, and it must be on that particular shared boundary.
fn boundaries(mesh: &Mesh, ends: &[usize], edges: &HashMap<usize, Edge>) -> Option<()> {
    let mut expected = HashMap::new();
    for edge in edges.values() {
        if expected
            .insert(
                (edge.first, edge.second?),
                edge.point.map(|q| part::key(q.as_vec3())),
            )
            .is_some()
        {
            return None;
        }
    }
    let mut seen = HashSet::new();
    let mut pending: HashMap<(Endpoint, Endpoint), usize> = HashMap::new();
    let mut start = 0;
    for (face, &end) in ends.iter().enumerate() {
        for t in mesh.indices[start..end].chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| part::key(mesh.vertices[i as usize].0));
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if let Some(other) = pending.remove(&(q, p)) {
                    if other != face {
                        let pair = (other, face);
                        if expected.get(&pair)?.is_none_or(|w| w == p || w == q) {
                            seen.insert(pair);
                        }
                    }
                } else if pending.insert((p, q), face).is_some() {
                    return None;
                }
            }
        }
        start = end;
    }
    (pending.is_empty() && seen.len() == expected.len()).then_some(())
}

fn real(data: &mut &[u8]) -> Option<f64> {
    let value = f64::from_le_bytes(take(data, 8)?.try_into().ok()?);
    value.is_finite().then_some(value)
}

impl Records {
    fn face(&mut self, data: &mut &[u8], mesh: &mut Mesh, owner: &mut Option<usize>) -> Option<()> {
        let start = mesh.vertices.len();
        let [low, high] = face_box(data, mesh)?;
        self.low = self.low.min(low);
        self.high = self.high.max(high);
        for &(p, _) in &mesh.vertices[start..] {
            if p.cmplt(low.as_vec3()).any() || p.cmpgt(high.as_vec3()).any() {
                return None;
            }
        }
        if uint(data)? > 1 || uint(data)? != 1 {
            return None;
        }
        take(data, 28)?;
        empty_arrays(data)?;
        fields(data, &[0; 4])?;
        let key = uint(data)?;
        let axis = vector(data)?;
        let kind = uint(data)?;
        let center = vector(data)?;
        let reserved = vector(data)?;
        let radius = real(data)?;
        if key == 0
            || !self.keys.insert(key)
            || (axis.length() - 1.).abs() > 1e-9
            || reserved != DVec3::ZERO
            || real(data)? != 0.
            || !match kind {
                4001 => center == DVec3::ZERO && radius == 0.,
                4002 | 4005 => radius > 0.,
                _ => false,
            }
        {
            return None;
        }
        let count = uint(data)?;
        if !(1..=256).contains(&count) {
            return None;
        }
        let mut local = HashMap::new();
        for _ in 0..count {
            let id = uint(data)?;
            let curve = uint(data)?;
            if id == 0 || !matches!(curve, 3001 | 3002) || local.insert(id, (curve, None)).is_some()
            {
                return None;
            }
        }
        let minor = real(data)?;
        if !(if kind == 4005 {
            minor > 0. && minor < radius
        } else {
            minor == 0.
        }) || uint(data)? != 1
        {
            return None;
        }
        let body = uint(data)?;
        if body == 0 || body != *owner.get_or_insert(body) || uint(data)? != 0 {
            return None;
        }
        let name = string(data)?;
        let witnesses = uint(data)?;
        if witnesses > count || uint(data)? != 0 {
            return None;
        }
        for _ in 0..witnesses {
            if local
                .get_mut(&uint(data)?)?
                .1
                .replace(vector(data)?)
                .is_some()
            {
                return None;
            }
        }
        let face = self.ends.len();
        self.ends.push(mesh.indices.len());
        for (id, (curve, point)) in local {
            if let Some(edge) = self.edges.get_mut(&id) {
                if edge.curve != curve || edge.point != point || edge.second.replace(face).is_some()
                {
                    return None;
                }
            } else {
                if curve == 3001 && point.is_none() {
                    return None;
                }
                self.edges.insert(
                    id,
                    Edge {
                        curve,
                        first: face,
                        second: None,
                        point,
                    },
                );
            }
        }
        fields(data, &[1, NONE])?;
        if word(data)? != 0 {
            return None;
        }
        let id = uint(data)?;
        let feature = uint(data)?;
        if id == 0 || !self.ids.insert(id) || feature == 0 || !surface(&name, feature) {
            return None;
        }
        fields(data, &[0, key, 0])?;
        (string(data)? == name && uint(data)? == 0).then_some(())
    }
}

fn surface(name: &str, feature: usize) -> bool {
    let mut matched = false;
    for line in name.lines() {
        let mut fields = line.split(',');
        if !matches!(
            fields.next(),
            Some(
                "moFromSktEntSurfIdRep_c"
                    | "moFromSktEnt3IntSurfIdRep_c"
                    | "moFilletSurfIdRep_c"
                    | "moEndFaceSurfIdRep_c"
                    | "moEndFace3IntSurfIdRep_c"
                    | "moMirPatternSurfIdRep_c"
            )
        ) {
            return false;
        }
        let Some(id) = fields.next().and_then(|s| s.parse::<usize>().ok()) else {
            return false;
        };
        matched |= id == feature;
    }
    matched
}

pub(super) fn read(
    data: &mut &[u8],
    bounds: [DVec3; 2],
    prop_class: &mut Option<usize>,
) -> Option<(Mesh, usize)> {
    let mut records = Records {
        keys: HashSet::new(),
        ids: HashSet::new(),
        edges: HashMap::new(),
        ends: Vec::new(),
        low: DVec3::splat(f64::INFINITY),
        high: DVec3::splat(f64::NEG_INFINITY),
    };
    let (mesh, count, owner) = single_body(data, prop_class, |data, mesh, owner| {
        records.face(data, mesh, owner)
    })?;
    if !records.low.abs_diff_eq(bounds[0], 1e-9)
        || !records.high.abs_diff_eq(bounds[1], 1e-9)
        || string(data)?.is_empty()
    {
        return None;
    }
    // The longer material record adds four strings. Only walk their
    // framing; appearance names and texture paths are never used.
    for gap in [26, 0, 72, 16, 81, 12, 76, 4, 0, 0, 92, 4, 8] {
        take(data, gap)?;
        string(data)?;
    }
    fields(data, &[0, 1, NONE, 0, 0])?;
    if uint(data)? == 0 {
        return None;
    }
    fields(data, &[1, owner, 0, 0, 1, 0, NONE])?;
    let sphere = Sphere::from_box(bounds);
    if !string(data)?.is_empty()
        || uint(data)? != 0
        || !vector(data)?.abs_diff_eq(sphere.center, 1e-9)
        || !vector(data)?.abs_diff_eq(bounds[1], 1e-9)
        || !vector(data)?.abs_diff_eq(bounds[0], 1e-9)
        || (real(data)? - sphere.radius).abs() > 1e-9
        || uint(data)? != 0
    {
        return None;
    }
    datums(data, false, false)?;
    check_surface(&mesh, None)?;
    boundaries(&mesh, &records.ends, &records.edges)?;
    Some((mesh, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn witnesses_belong_to_the_shared_boundary_not_just_one_face() {
        let mesh = Mesh {
            vertices: [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z]
                .map(|p| (p, Vec3::Z))
                .to_vec(),
            indices: vec![0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3],
        };
        let ends = [3, 6, 9, 12];
        let mut edges = HashMap::new();
        for (i, (a, b, point)) in [
            (0, 1, DVec3::X),
            (0, 2, DVec3::Y),
            (0, 3, DVec3::X),
            (1, 2, DVec3::Z),
            (1, 3, DVec3::X),
            (2, 3, DVec3::Y),
        ]
        .into_iter()
        .enumerate()
        {
            edges.insert(
                i,
                Edge {
                    curve: 3001,
                    first: a,
                    second: Some(b),
                    point: Some(point),
                },
            );
        }
        assert!(boundaries(&mesh, &ends, &edges).is_some());
        edges.get_mut(&0).unwrap().point = Some(DVec3::Y);
        assert!(boundaries(&mesh, &ends, &edges).is_none());
        edges.remove(&0);
        assert!(boundaries(&mesh, &ends, &edges).is_none());
    }
}
