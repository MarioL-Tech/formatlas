//! Display lines only. Never feed these segments back into picking or dimensions.
use super::{CadMesh, Range, Vec3};
use crate::loaders::LoadResult;

const MEMORY: &str = "Not enough memory to prepare display edges.";
const POSITION_SAMPLE: usize = 8192;

// Also called on both sides of each comparison in the sort fallback.
#[inline(always)]
fn position_key(p: Vec3) -> [u32; 3] {
    p.to_array().map(|x| if x == 0. { 0 } else { x.to_bits() })
}

// Expanded triangle lists typically repeat each point several times.
// Reuse the sort buffer as a table of original indices. Hashes choose
// slots only: a match still requires identical coordinates.
fn match_positions(slots: &mut [u32], ids: &mut [u32], point: impl Fn(u32) -> Vec3) -> bool {
    use std::hash::{BuildHasher, RandomState};
    let hash = RandomState::new();
    let mut budget = slots.len();
    let mut repeated = false;
    for (i, id) in ids.iter_mut().enumerate() {
        // Avoid filling the table on meshes of disconnected triangles.
        if i == POSITION_SAMPLE && !repeated {
            return false;
        }
        let p = point(i as u32);
        let mut slot = hash.hash_one(position_key(p)) as usize % slots.len();
        while slots[slot] != u32::MAX && point(slots[slot]) != p {
            // Bound total collision work before reverting to sorting.
            if budget == 0 {
                return false;
            }
            budget -= 1;
            slot = (slot + 1) % slots.len();
        }
        if slots[slot] == u32::MAX {
            slots[slot] = i as u32;
        } else {
            repeated = true;
        }
        *id = slots[slot];
    }
    true
}

// Different faces often have separate vertices at the same position.
// Compare compact IDs when sorting the much larger set of triangle edges.
// These IDs are for matching only; draws always use original indices.
fn position_ids(count: usize, expanded: bool, point: impl Fn(u32) -> Vec3) -> LoadResult<Vec<u32>> {
    let mut order = Vec::new();
    let mut ids = Vec::new();
    order.try_reserve_exact(count).map_err(|_| MEMORY)?;
    ids.try_reserve_exact(count).map_err(|_| MEMORY)?;
    ids.resize(count, 0);
    if expanded && count > POSITION_SAMPLE {
        order.resize(count, u32::MAX);
        if match_positions(&mut order, &mut ids, &point) {
            return Ok(ids);
        }
        order.clear();
    }
    order.extend(0..count as u32);
    let key = |&i: &u32| position_key(point(i));
    order.sort_unstable_by_key(key);
    for group in order.chunk_by(|a, b| key(a) == key(b)) {
        for &i in group {
            ids[i as usize] = group[0];
        }
    }
    Ok(ids)
}

// Group by the smaller endpoint in linear time, then sort each vertex's
// incident corners by the other endpoint. Never allocate a whole-model
// table per small leaf. The mesh budget bounds every corner offset to u32.
fn sorted_corners(
    range: Range<usize>,
    vertices: usize,
    key: impl Fn(u32) -> [u32; 2],
) -> LoadResult<Vec<u32>> {
    let mut corners = Vec::new();
    corners.try_reserve_exact(range.len()).map_err(|_| MEMORY)?;
    let items = range.start as u32..range.end as u32;
    if range.len() < vertices || range.len() < 8192 {
        corners.extend(items);
        corners.sort_unstable_by_key(|&i| key(i));
        return Ok(corners);
    }

    let mut offsets = Vec::new();
    offsets.try_reserve_exact(vertices).map_err(|_| MEMORY)?;
    offsets.resize(vertices, 0u32);
    for i in items.clone() {
        offsets[key(i)[0] as usize] += 1;
    }
    let mut sum = 0;
    for count in &mut offsets {
        let n = *count;
        *count = sum;
        sum += n;
    }
    corners.resize(range.len(), 0);
    for i in items {
        let next = &mut offsets[key(i)[0] as usize];
        corners[*next as usize] = i;
        *next += 1;
    }
    // The insertion cursors now point just past each bucket.
    let mut start = 0;
    for end in offsets {
        corners[start..end as usize].sort_unstable_by_key(|&i| key(i)[1]);
        start = end as usize;
    }
    Ok(corners)
}

#[derive(Default)]
pub(super) struct Edges {
    pub indices: Vec<u32>,
    parts: Vec<Part>,
}

struct Part {
    first_triangle_index: usize,
    lines: Range<usize>,
    creases_end: usize,
}

impl Edges {
    pub fn build(mesh: &CadMesh) -> LoadResult<Self> {
        let mut edges = Self::default();
        match mesh {
            CadMesh::Step(g) => {
                let point = |index: u32| Vec3::from_slice(&g.vertices[index as usize]);
                let index = |i: u32| g.indices[i as usize];
                let ids =
                    position_ids(g.vertices.len(), g.vertices.len() == g.indices.len(), point)?;
                if g.components.is_empty() {
                    edges.add(0..g.indices.len(), index, point, &ids, false)?;
                } else {
                    // Coincident edges in different placements must remain
                    // independent when one placement is hidden or selected.
                    for (i, row) in g.components.iter().enumerate() {
                        if g.components
                            .get(i + 1)
                            .is_none_or(|next| next.depth <= row.depth)
                        {
                            edges.add(row.indices.clone(), index, point, &ids, false)?;
                        }
                    }
                }
            }
            CadMesh::Triangles(g) => {
                let count = g.triangles.len() * 3;
                let point = |i: u32| g.triangles[i as usize / 3][i as usize % 3];
                let ids = position_ids(count, true, point)?;
                edges.add(0..count, |i| i, point, &ids, true)?;
            }
        }
        edges.indices.shrink_to_fit();
        Ok(edges)
    }

    fn add(
        &mut self,
        range: Range<usize>,
        index: impl Fn(u32) -> u32,
        point: impl Fn(u32) -> Vec3,
        ids: &[u32],
        show_triangles: bool,
    ) -> LoadResult<()> {
        // Sort corner numbers, not copies of the vertex data. Match exact
        // positions (including +/- zero) even across separate normal seams.
        let endpoints = |i| [index(i), index(if i % 3 == 2 { i - 2 } else { i + 1 })];
        let key = |i| {
            let [a, b] = endpoints(i).map(|id| ids[id as usize]);
            if a < b { [a, b] } else { [b, a] }
        };
        let normal = |i: u32| {
            let first = i - i % 3;
            let [a, b, c] = [first, first + 1, first + 2].map(|j| point(index(j)).as_dvec3());
            (b - a).cross(c - a).normalize_or_zero()
        };
        let corners = sorted_corners(range.clone(), ids.len(), key)?;
        let start = self.indices.len();
        let mut creases_end = start;
        for group in corners.chunk_by(|&a, &b| key(a) == key(b)) {
            let [a, b] = endpoints(group[0]);
            if point(a) == point(b) {
                continue;
            }
            // Flat CAD faces can have thousands of internal diagonals.
            // Keep those only for triangle files, where they are selectable
            // mesh edges. Neither angle is a modeling tolerance.
            let crease = match group {
                [i, j] => {
                    let cosine = normal(*i).dot(normal(*j));
                    if !show_triangles && cosine >= 0.01_f64.to_radians().cos() {
                        continue;
                    }
                    cosine < 30_f64.to_radians().cos()
                }
                _ => true,
            };
            let end = self.indices.len();
            self.indices.try_reserve(2).map_err(|_| MEMORY)?;
            self.indices.extend([a, b]);
            if crease {
                self.indices.swap(creases_end, end);
                self.indices.swap(creases_end + 1, end + 1);
                creases_end += 2;
            }
        }
        self.parts.push(Part {
            first_triangle_index: range.start,
            lines: start..self.indices.len(),
            creases_end,
        });
        Ok(())
    }

    // The visibility and highlight ranges always start/end at leaf boundaries.
    pub fn ranges(
        &self,
        triangles: Range<usize>,
        wire: bool,
    ) -> impl Iterator<Item = Range<usize>> {
        let first = self
            .parts
            .partition_point(|p| p.first_triangle_index < triangles.start);
        let last = self
            .parts
            .partition_point(|p| p.first_triangle_index < triangles.end);
        let parts = &self.parts[first..last];
        // All wire segments for a run of visible occurrences are contiguous.
        parts
            .iter()
            .take(if wire { 1 } else { parts.len() })
            .map(move |p| {
                p.lines.start..if wire {
                    parts[parts.len() - 1].lines.end
                } else {
                    p.creases_end
                }
            })
            .filter(|r| !r.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        mesh_files::TriangleMesh,
        step::{Component, Geometry, LengthUnit},
    };
    use glam::DVec3;

    fn pair(tip: Vec3) -> Edges {
        let mesh = TriangleMesh {
            triangles: vec![
                [Vec3::ZERO, Vec3::X, Vec3::Y],
                [Vec3::Y, Vec3::new(1., -0., 0.), tip],
            ],
            min: DVec3::ZERO,
            max: DVec3::ONE,
            unit: LengthUnit::Source,
        };
        Edges::build(&CadMesh::Triangles(mesh)).unwrap()
    }

    #[test]
    fn expanded_positions_keep_signed_zero_and_distinct_neighbors() {
        let points = [
            Vec3::new(1., -0., 0.),
            Vec3::X,
            Vec3::new(1.0_f32.next_up(), 0., 0.),
            Vec3::Y,
        ];
        let point = |i: u32| points[i as usize % points.len()];
        let ids = position_ids(POSITION_SAMPLE * 2, true, point).unwrap();
        for group in ids.chunks_exact(4) {
            assert_eq!(group[0], group[1]);
            assert_ne!(group[0], group[2]);
            assert_ne!(group[2], group[3]);
            for (&id, p) in group.iter().zip(points) {
                assert_eq!(point(id), p);
            }
        }
    }

    #[test]
    fn sparse_prefix_falls_back_without_losing_late_duplicates() {
        let count = POSITION_SAMPLE + 3;
        let point = |i: u32| Vec3::X * (i as usize % POSITION_SAMPLE) as f32;
        let ids = position_ids(count, true, point).unwrap();
        assert_eq!(ids, position_ids(count, false, point).unwrap());
        assert_eq!(ids[..3], ids[POSITION_SAMPLE..]);
        // Even a completely occupied table must stop probing.
        assert!(!match_positions(&mut [0; 8], &mut [0; 8], point));
    }

    #[test]
    fn large_leaf_sort_preserves_all_corners_and_orders_both_endpoints() {
        for (len, vertices) in [(8190, 100), (8193, 8194), (8193, 8193), (12000, 100)] {
            let range = 21..21 + len;
            let key = |i: u32| [if i.is_multiple_of(7) { 3 } else { 0 }, 4 + i % 96];
            let mut corners = sorted_corners(range.clone(), vertices, key).unwrap();
            assert!(corners.windows(2).all(|p| key(p[0]) <= key(p[1])));
            corners.sort_unstable();
            assert!(corners.into_iter().eq(range.map(|i| i as u32)));
        }
    }

    #[test]
    fn duplicated_vertices_do_not_turn_a_flat_diagonal_into_a_crease() {
        let edges = pair(Vec3::X + Vec3::Y);
        assert_eq!(edges.ranges(0..6, false).next(), Some(0..8));
        assert_eq!(edges.ranges(0..6, true).next(), Some(0..10));
        assert!(matches!(&edges.indices[8..], [1, 2] | [3, 4]));
    }

    #[test]
    fn retain_sharp_bends_but_not_smooth_facets() {
        let bend = |height| pair(Vec3::new(1., 1., height));
        assert_eq!(bend(0.1).ranges(0..6, false).next(), Some(0..8));
        assert_eq!(bend(1.).ranges(0..6, false).next(), Some(0..10));
    }

    #[test]
    fn shared_non_manifold_edge_is_drawn_once_and_zero_lengths_are_skipped() {
        let points = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z, -Vec3::Y];
        let mut edges = Edges::default();
        let corners = [0, 1, 2, 1, 0, 3, 0, 1, 4, 2, 2, 2];
        edges
            .add(
                0..corners.len(),
                |i| corners[i as usize],
                |i| points[i as usize],
                &[0, 1, 2, 3, 4],
                false,
            )
            .unwrap();
        assert_eq!(edges.ranges(0..12, false).next(), Some(0..14));
        assert_eq!(edges.ranges(0..12, true).next(), Some(0..14));
        assert!(edges.indices.chunks_exact(2).all(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn cad_wireframe_omits_planar_diagonals_but_keeps_shallow_bends() {
        let mut edges = Edges::default();
        for (start, height) in [(0, 0.), (6, 0.1)] {
            let points = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::new(1., 1., height)];
            edges
                .add(
                    start..start + 6,
                    |i| [0, 1, 2, 2, 1, 3][i as usize % 6],
                    |i| points[i as usize],
                    &[0, 1, 2, 3],
                    false,
                )
                .unwrap();
        }
        assert_eq!(edges.ranges(0..12, true).next(), Some(0..18));
        assert_eq!(
            edges.ranges(0..12, false).collect::<Vec<_>>(),
            [0..8, 8..16]
        );
    }

    #[test]
    fn indexed_copies_own_separate_lines_even_when_coincident() {
        let component = |depth, indices| Component {
            depth,
            indices,
            name: String::new(),
        };
        let mesh = Geometry {
            vertices: [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::ONE]
                .map(|p| [p.x, p.y, p.z, 0., 0., 1.])
                .to_vec(),
            indices: vec![0, 1, 2, 0, 1, 2, 2, 1, 3],
            display_bounds: [Vec3::ZERO, Vec3::ONE],
            coarse: false,
            units_per_normalized: 1.,
            length_unit: LengthUnit::Millimeters,
            measure_source: None,
            colors: Vec::new(),
            components: vec![
                component(0, 0..9),
                component(1, 0..3),
                component(1, 3..9),
                component(2, 3..9),
            ],
        };
        let edges = Edges::build(&CadMesh::Step(mesh)).unwrap();
        assert_eq!(edges.ranges(0..9, true).next(), Some(0..16));
        assert_eq!(edges.ranges(3..3, true).next(), None);
        assert_eq!(edges.ranges(3..9, true).next(), Some(6..16));
        assert_eq!(edges.ranges(3..9, false).next(), Some(6..16));
        assert_eq!(edges.ranges(0..3, false).next(), Some(0..6));
        assert!(edges.indices[..6].iter().all(|&id| id < 3));
        assert!(edges.indices[6..].contains(&3));
    }
}
