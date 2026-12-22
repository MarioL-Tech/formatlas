//! Compact 9000 pairs and 10000 flat lists after an empty root part.
use super::super::{INSTANCE, Part, STRIPS, placement_record};
use super::{
    DMat3, DVec3, DisplayStates, Geometry, HashMap, HashSet, Join, LEAF, Layout, Mesh, NONE, Tree,
    check_surface, descriptor, empty_arrays, face_box, fields, find, packed, part, place,
    placement, string, take, uint, word,
};

fn root_placement(data: &mut &[u8], flat: &super::super::Layout) -> Option<()> {
    let [a, b] = flat.parts.as_slice() else {
        return None;
    };
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = -low;
    let mut sphere = |p: &Part| {
        let half = (p.bounds[1] - p.bounds[0]) * 0.5;
        let center = p.rotation * (p.bounds[0] + half) + p.translation;
        let extent = p.rotation.abs() * half;
        low = low.min(center - extent);
        high = high.max(center + extent);
        (center, half.length())
    };
    let (u, r) = sphere(a);
    let (v, s) = sphere(b);
    let distance = u.distance(v);
    if distance <= (r - s).abs()
        || !low.abs_diff_eq(flat.bounds[0], 1e-9)
        || !high.abs_diff_eq(flat.bounds[1], 1e-9)
    {
        return None;
    }
    let radius = (distance + r + s) * 0.5;
    let center = u + (v - u) * ((radius - r) / distance);
    let saved = placement_record(data, DMat3::IDENTITY, DVec3::ZERO, flat.bounds, center)?;
    ((saved - radius).abs() <= 1e-9).then_some(())
}

// In the longer list a part whose actual display fits inside the running
// sphere need not expand it. Still require the final sphere to enclose
// every placed part sphere, and independently check the full box union.
fn list_bounds(
    mut saved: &[u8],
    flat: &super::super::Layout,
    meshes: &HashMap<u64, (usize, Mesh)>,
) -> Option<()> {
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = -low;
    let mut spheres = Vec::new();
    let mut center = DVec3::ZERO;
    let mut radius = 0.;
    for p in &flat.parts {
        let half = (p.bounds[1] - p.bounds[0]) * 0.5;
        let c = p.rotation * (p.bounds[0] + half) + p.translation;
        let r = half.length();
        let extent = p.rotation.abs() * half;
        low = low.min(c - extent);
        high = high.max(c + extent);
        spheres.push((c, r));
        if spheres.len() == 1 {
            (center, radius) = (c, r);
            continue;
        }
        let outside =
            meshes.get(&p.model)?.1.vertices.iter().any(|&(v, _)| {
                (p.rotation * v.as_dvec3() + p.translation).distance(center) > radius
            });
        if outside {
            let d = center.distance(c);
            if d <= (radius - r).abs() {
                return None;
            }
            let next = (radius + d + r) * 0.5;
            center += (c - center) * ((next - radius) / d);
            radius = next;
        }
    }
    let actual = placement_record(
        &mut saved,
        DMat3::IDENTITY,
        DVec3::ZERO,
        flat.bounds,
        center,
    )?;
    (saved.is_empty()
        && (actual - radius).abs() <= 1e-9
        && low.abs_diff_eq(flat.bounds[0], 1e-9)
        && high.abs_diff_eq(flat.bounds[1], 1e-9)
        && spheres
            .iter()
            .all(|(c, r)| center.distance(*c) + r <= radius + 1e-9))
    .then_some(())
}

// A single corner can straddle two face tables by two binary32 steps
// on one axis. Only consider the unique point outside its rounded face
// box, with a second copy inside another face. Require exactly two
// reciprocal edge pairs and the same packed position (checked in packed).
fn corner(mesh: &Mesh, point: glam::Vec3, starts: &[usize]) -> Option<Join> {
    let a = part::key(point);
    let mut other = None;
    for &(p, _) in &mesh.vertices {
        let b = part::key(p);
        if a == b || p.as_dvec3().distance(point.as_dvec3()) > 1e-15 {
            continue;
        }
        let mut diff = a.iter().zip(b).filter(|(x, y)| **x != *y);
        let (&x, y) = diff.next()?;
        if x.abs_diff(y) > 2 || diff.next().is_some() || other.replace(b).is_some_and(|k| k != b) {
            return None;
        }
    }
    let b = other?;
    // The corner has three incident faces. Two agree exactly, the
    // third has only the alternate endpoint, never both.
    let mut faces = [0, 0];
    for range in starts.windows(2) {
        let mut incident = [false, false];
        for &(p, _) in &mesh.vertices[range[0]..range[1]] {
            let key = part::key(p);
            incident[0] |= key == a;
            incident[1] |= key == b;
        }
        match incident {
            [true, true] => return None,
            [true, false] => faces[0] += 1,
            [false, true] => faces[1] += 1,
            _ => (),
        }
    }
    if faces != [2, 1] {
        return None;
    }
    let mut edges = HashSet::new();
    for t in mesh.indices.as_chunks::<3>().0 {
        let [u, v, w] = t.map(|i| part::key(mesh.vertices[i as usize].0));
        for (x, y) in [(u, v), (v, w), (w, u)] {
            if [x, y].iter().any(|&p| p == a || p == b)
                && !edges.remove(&(y, x))
                && !edges.insert((x, y))
            {
                return None;
            }
        }
    }
    (edges.len() == 4
        && edges.iter().all(|&(x, y)| {
            (x == a && edges.contains(&(y, b)))
                || (x == b && edges.contains(&(y, a)))
                || (y == a && edges.contains(&(b, x)))
                || (y == b && edges.contains(&(a, x)))
        }))
    .then_some((a, b))
}

fn attributes(data: &mut &[u8], count: usize, list: bool) -> Option<()> {
    match uint(data)? {
        0 => (),
        1 if list => {
            for _ in 0..2 {
                for bytes in descriptor(data, 4, 100, count)?.as_chunks::<4>().0 {
                    if !f32::from_le_bytes(*bytes).is_finite() {
                        return None;
                    }
                }
            }
        }
        _ => return None,
    }
    fields(data, &[0, 0, 1, NONE])
}

fn body(
    data: &mut &[u8],
    part: &Part,
    prop: &mut Option<usize>,
    list: bool,
    face_ids: &mut HashSet<usize>,
) -> Option<(Mesh, Option<Join>)> {
    let first = prop.is_none();
    let offset = usize::from(list);
    if word(data)? != 0x8037 + offset || word(data)? != 1 {
        return None;
    }
    if first {
        *data = data.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempBodyTessData_c")?;
    } else if word(data)? != 0x803b + offset {
        return None;
    }
    let count = word(data)?;
    if !(1..=1024).contains(&count) {
        return None;
    }
    let mut mesh = Mesh::default();
    if !list {
        face_ids.clear();
    }
    let mut local_ids = HashSet::new();
    let mut outside = None;
    let mut starts = Vec::with_capacity(count + 1);
    let mut keys = HashSet::new();
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = -low;
    for i in 0..count {
        if first && i == 0 {
            *data = data.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempFaceTessData_c")?;
        } else if word(data)? != 0x803d + offset {
            return None;
        }
        let start = mesh.vertices.len();
        starts.push(start);
        let [lo, hi] = face_box(data, &mut mesh)?;
        low = low.min(lo);
        high = high.max(hi);
        // Compare in binary32 precision. Never move stored points.
        let min = lo.as_vec3().as_dvec3() - 1e-12;
        let max = hi.as_vec3().as_dvec3() + 1e-12;
        for &(p, _) in &mesh.vertices[start..] {
            if (p.as_dvec3().cmplt(min).any() || p.as_dvec3().cmpgt(max).any())
                && (!list
                    || p.as_dvec3().distance(p.as_dvec3().clamp(min, max)) > 1e-9
                    || outside.replace((p, i)).is_some_and(|old| old != (p, i)))
            {
                return None;
            }
        }
        let flags = (uint(data)?, uint(data)?);
        if flags.0 > 1 || flags.1 > 1 || (!list && flags.1 != 1) {
            return None;
        }
        let stamp = word(data)?;
        if stamp == 0 || (list && stamp > part.stamp) {
            return None;
        }
        let local = word(data)?;
        if list {
            // These are part-local IDs, not the low words of the
            // assembly-wide IDs in the face trailers as in version 9000.
            if local == 0 || !local_ids.insert(local) {
                return None;
            }
            if !matches!(
                (flags, uint(data)?, uint(data)?),
                ((0, _), 1, 1) | ((1, _), 0, 1) | ((0, 1), 0, 0 | 1)
            ) {
                return None;
            }
            take(data, 16)?;
        } else {
            take(data, 24)?;
        }
        empty_arrays(data)?;
        attributes(data, mesh.vertices.len() - start, list)?;
        if word(data)? != 0 {
            return None;
        }
        let id = uint(data)?;
        if id == 0
            || (!list && id & 0xffff != local)
            || !face_ids.insert(id)
            || uint(data)? == 0
            || uint(data)? != 0
        {
            return None;
        }
        let key = uint(data)?;
        if key == 0 || !keys.insert(key) {
            return None;
        }
    }
    if !low.abs_diff_eq(part.bounds[0], 1e-9) || !high.abs_diff_eq(part.bounds[1], 1e-9) {
        return None;
    }
    fields(data, &[0])?;
    let owner = uint(data)?;
    if owner == 0 {
        return None;
    }
    fields(data, &[0, 1, NONE])?;
    if first {
        *data = data.strip_prefix(b"\xff\xff\x01\0\x10\0uoBodyPropInfo_c")?;
        // The property class follows all instances of the face class.
        *prop = Some(0x803e + offset + count);
    } else if word(data)? != (*prop)? {
        return None;
    }
    if word(data)? != 0 {
        return None;
    }
    fields(data, &[1, 6])?;
    if list {
        let flag = uint(data)?;
        if flag > 1 {
            return None;
        }
        fields(data, &[1 - flag, 0])?;
    } else {
        take(data, 4)?;
        fields(data, &[1, 0])?;
    }
    super::property_names(data, 22)?;
    fields(data, &[0])?;
    let style = uint(data)?;
    if style != 1 && !(list && style == 0) {
        return None;
    }
    fields(data, &[NONE])?;
    if list {
        fields(data, &[0])?;
    }
    take(data, 4)?;
    fields(data, &[1, owner, 0, 0, 1, 0, NONE, 0, 0, 0, 1, 0])?;
    starts.push(mesh.vertices.len());
    let join = match outside {
        Some((p, _)) => Some(corner(&mesh, p, &starts)?),
        None => None,
    };
    check_surface(&mesh, join)?;
    Some((mesh, join))
}

pub(super) fn decode(
    bytes: &[u8],
    tree: &Tree,
    layout: &Layout,
) -> Option<(Geometry, DisplayStates)> {
    let flat = &layout.flat;
    let list = layout.version == 10000;
    let start = find(bytes, LEAF)?;
    if [INSTANCE, STRIPS, super::GROUP]
        .iter()
        .any(|key| find(&bytes[..start], key).is_some())
        || (list && find(&bytes[..start], b"\x36\x80\xff\xfe\xff").is_some())
    {
        return None;
    }
    let mut data = bytes.get(start.checked_sub(2)?..)?;
    if word(&mut data)? != flat.parts.len() + 1 {
        return None;
    }
    data = data.strip_prefix(LEAF)?;
    if string(&mut data)? != flat.name {
        return None;
    }
    let saved = if list {
        // Identity axes, translation, scale, flags, sphere and box.
        Some(take(&mut data, 116)?)
    } else {
        root_placement(&mut data, flat)?;
        None
    };
    // Empty root identity and part, not a drawable prototype.
    const EMPTY: usize = 0xfffeff;
    fields(&mut data, &[EMPTY, 0])?;
    if list {
        fields(&mut data, &[101, 0])?;
    } else {
        take(&mut data, 8)?;
    }
    fields(
        &mut data,
        &[
            EMPTY, EMPTY, 0, 0, 6, 0, 0x408f4000, 1, 0, 1, NONE, 1, 0, 0, NONE, NONE, 0, EMPTY,
            EMPTY, EMPTY, 0, 0, 0, 1, 0, 0,
        ],
    )?;
    if list {
        fields(&mut data, &[0, 0])?;
    }
    data = data.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempPartTessData_c\0\0")?;
    fields(
        &mut data,
        &[
            0,
            if list { 631132200 } else { 631170000 },
            0,
            0,
            NONE,
            0,
            NONE,
            0,
            0,
            0,
            NONE,
            0,
        ],
    )?;
    let mut prototypes = HashMap::new();
    let mut joins = HashMap::new();
    let mut face_ids = HashSet::new();
    let mut prop = None;
    for (i, (p, row)) in flat.parts.iter().zip(&tree.rows).enumerate() {
        if word(&mut data)? != 0x8035 + usize::from(list)
            || string(&mut data)? != format!("{}@{}", row.name, flat.name)
        {
            return None;
        }
        placement(&mut data, p.rotation, p.translation, p.bounds)?;
        super::identity_prefix(
            &mut data,
            &row.configuration,
            &row.file,
            p.stamp,
            layout.part_times[i],
            p.id as usize,
            false,
        )?;
        fields(&mut data, &[0, 0, 0, 1, 0, 0])?;
        if list {
            fields(&mut data, &[0, 0])?;
        }
        let (mesh, join) = body(&mut data, p, &mut prop, list, &mut face_ids)?;
        if let Some(pair) = join {
            joins.insert(p.model, pair);
        }
        if prototypes.insert(p.model, (0, mesh)).is_some() {
            return None;
        }
    }
    if let Some(saved) = saved {
        list_bounds(saved, flat, &prototypes)?;
        fields(&mut data, &[0, 0, 0, 0, 3, 0, 0])?;
    } else {
        fields(&mut data, &[0, 0, 0, 0, 8, 0])?;
    }
    if !data.is_empty() {
        return None;
    }
    let result = place(flat, tree, |id| Some(&prototypes.get(&id)?.1))?;
    packed(&result.0, flat, &prototypes, &joins)?;
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn comparison_only_corner_requires_three_faces_and_two_reciprocal_pairs() {
        let a = Vec3::new(4e-9, 0., 0.);
        let b = Vec3::new(a.x.next_up().next_up(), 0., 0.);
        let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
        let mut mesh = Mesh::default();
        for [u, v, w] in [[a, y, x], [a, x, z], [b, z, y], [x, y, z]] {
            let n = (v - u).cross(w - u).normalize();
            mesh.vertices.extend([u, v, w].map(|p| (p, n)));
        }
        mesh.indices.extend(0..12);
        let starts = [0, 3, 6, 9, 12];
        let join = corner(&mesh, a, &starts).unwrap();
        assert!(check_surface(&mesh, None).is_none());
        assert!(check_surface(&mesh, Some(join)).is_some());
        assert_ne!(mesh.vertices[0].0, mesh.vertices[6].0);
        assert!(corner(&mesh, a, &[0, 6, 9, 12]).is_none());
        mesh.indices.swap(7, 8);
        assert!(corner(&mesh, a, &starts).is_none());
        mesh.indices.swap(7, 8);
        mesh.vertices[6].0.x = b.x.next_up();
        assert!(corner(&mesh, a, &starts).is_none());
    }
}
