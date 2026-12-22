//! Version 9000: two distinct inline bodies after an empty root part.
//! The root sphere encloses the two placed part spheres, not the root box.
use super::super::{INSTANCE, Part, STRIPS, placement_record};
use super::{
    DMat3, DVec3, DisplayStates, Geometry, HashMap, HashSet, LEAF, Layout, Mesh, NONE, Tree,
    check_surface, empty_arrays, face_box, fields, find, packed, place, placement, string, take,
    uint, word,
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

fn body(data: &mut &[u8], part: &Part, prop: &mut Option<usize>) -> Option<Mesh> {
    let first = prop.is_none();
    *data = data.strip_prefix(b"\x37\x80\x01\0")?;
    if first {
        *data = data.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempBodyTessData_c")?;
    } else if word(data)? != 0x803b {
        return None;
    }
    let count = word(data)?;
    if !(1..=1024).contains(&count) {
        return None;
    }
    let mut mesh = Mesh::default();
    let mut ids = HashSet::new();
    let mut keys = HashSet::new();
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = -low;
    for i in 0..count {
        if first && i == 0 {
            *data = data.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempFaceTessData_c")?;
        } else if word(data)? != 0x803d {
            return None;
        }
        let start = mesh.vertices.len();
        let [lo, hi] = face_box(data, &mut mesh)?;
        low = low.min(lo);
        high = high.max(hi);
        // Compare in the table's binary32 precision, allowing only the
        // existing coordinate-plane residue. Do not move stored points.
        let min = lo.as_vec3().as_dvec3() - 1e-12;
        let max = hi.as_vec3().as_dvec3() + 1e-12;
        for &(p, _) in &mesh.vertices[start..] {
            if p.as_dvec3().cmplt(min).any() || p.as_dvec3().cmpgt(max).any() {
                return None;
            }
        }
        if word(data)? == 0 {
            return None;
        }
        let short = word(data)?;
        take(data, 24)?;
        empty_arrays(data)?;
        fields(data, &[0, 0, 0, 1, NONE])?;
        if word(data)? != 0 {
            return None;
        }
        let id = uint(data)?;
        if id == 0
            || id & 0xffff != short
            || !ids.insert(id)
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
        // Objects start immediately after class 0x3d. This compact
        // sequence has no intervening objects before the property class.
        *prop = Some(0x803e + count);
    } else if word(data)? != (*prop)? {
        return None;
    }
    if word(data)? != 0 {
        return None;
    }
    fields(data, &[1, 6])?;
    take(data, 4)?;
    fields(data, &[1, 0])?;
    super::property_names(data, 22)?;
    fields(data, &[0, 1, NONE])?;
    take(data, 4)?;
    fields(data, &[1, owner, 0, 0, 1, 0, NONE, 0, 0, 0, 1, 0])?;
    check_surface(&mesh)?;
    Some(mesh)
}

pub(super) fn decode(
    bytes: &[u8],
    tree: &Tree,
    layout: &Layout,
) -> Option<(Geometry, DisplayStates)> {
    let flat = &layout.flat;
    let start = find(bytes, LEAF)?;
    if [INSTANCE, STRIPS, super::GROUP]
        .iter()
        .any(|key| find(&bytes[..start], key).is_some())
    {
        return None;
    }
    let mut data = bytes.get(start.checked_sub(2)?..)?;
    if word(&mut data)? != 3 {
        return None;
    }
    data = data.strip_prefix(LEAF)?;
    if string(&mut data)? != flat.name {
        return None;
    }
    root_placement(&mut data, flat)?;
    // Empty root identity and part, not a third drawable prototype.
    const EMPTY: usize = 0xfffeff;
    fields(&mut data, &[EMPTY, 0])?;
    take(&mut data, 8)?;
    fields(
        &mut data,
        &[
            EMPTY, EMPTY, 0, 0, 6, 0, 0x408f4000, 1, 0, 1, NONE, 1, 0, 0, NONE, NONE, 0, EMPTY,
            EMPTY, EMPTY, 0, 0, 0, 1, 0, 0,
        ],
    )?;
    data = data.strip_prefix(b"\xff\xff\x01\0\x14\0uoTempPartTessData_c\0\0")?;
    fields(
        &mut data,
        &[0, 631170000, 0, 0, NONE, 0, NONE, 0, 0, 0, NONE, 0],
    )?;
    let mut prototypes = HashMap::new();
    let mut prop = None;
    for (i, (p, row)) in flat.parts.iter().zip(&tree.rows).enumerate() {
        if word(&mut data)? != 0x8035 || string(&mut data)? != format!("{}@{}", row.name, flat.name)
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
        )?;
        fields(&mut data, &[0, 0, 0, 1, 0, 0])?;
        let mesh = body(&mut data, p, &mut prop)?;
        if prototypes.insert(p.model, (0, mesh)).is_some() {
            return None;
        }
    }
    fields(&mut data, &[0, 0, 0, 0, 8, 0])?;
    if !data.is_empty() {
        return None;
    }
    let result = place(flat, tree, |id| Some(&prototypes.get(&id)?.1))?;
    packed(&result.0, flat, &prototypes)?;
    Some(result)
}
