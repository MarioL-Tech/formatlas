//! Display lines only. Never feed these segments back into picking or dimensions.
use super::{CadMesh, Range, Vec3};
use crate::loaders::LoadResult;

const MEMORY: &str = "Not enough memory to prepare display edges.";
const POSITION_SAMPLE: usize = 8192;

// Check between phases, leaves and batches, never inside a comparison.
// In particular a sort already in progress must finish before we stop.
fn checkpoint(i: usize, cancelled: impl Fn() -> bool) -> LoadResult<()> {
    if i.is_multiple_of(8192) && cancelled() {
        return Err("Closed model.".into());
    }
    Ok(())
}

// Also called on both sides of each comparison in the sort fallback.
#[inline(always)]
fn position_key(p: Vec3) -> [u32; 3] {
    p.to_array().map(|x| if x == 0. { 0 } else { x.to_bits() })
}

// Both expanded triangles and indexed CAD faces can repeat positions
// at normal seams. The indices alone don't tell us how often.
// Reuse the sort buffer as a table of original indices. Hashes choose
// slots only: a match still requires identical coordinates.
fn match_positions(
    slots: &mut [u32],
    ids: &mut [u32],
    expanded: bool,
    point: impl Fn(u32) -> Vec3,
    cancelled: impl Fn() -> bool + Copy,
) -> LoadResult<bool> {
    use std::hash::{BuildHasher, RandomState};
    let hash = RandomState::new();
    let mut budget = slots.len();
    let mut repeats = 0;
    let mut previous = u32::MAX;
    // Expanded lists usually repeat most points. For indexed meshes
    // require frequent non-adjacent matches: mostly unique points can
    // exhaust the probe budget, and sorted runs are cheap to sort.
    let minimum = if expanded { 1 } else { POSITION_SAMPLE / 3 };
    for (i, id) in ids.iter_mut().enumerate() {
        checkpoint(i, cancelled)?;
        if i == POSITION_SAMPLE && repeats < minimum {
            return Ok(false);
        }
        let p = point(i as u32);
        let mut slot = hash.hash_one(position_key(p)) as usize % slots.len();
        while slots[slot] != u32::MAX && point(slots[slot]) != p {
            // Bound total collision work before reverting to sorting.
            if budget == 0 {
                return Ok(false);
            }
            budget -= 1;
            slot = (slot + 1) % slots.len();
        }
        if slots[slot] == u32::MAX {
            slots[slot] = i as u32;
        } else if expanded || previous != slots[slot] {
            repeats += 1;
        }
        *id = slots[slot];
        previous = *id;
    }
    Ok(true)
}

// Different faces often have separate vertices at the same position.
// Compare compact IDs when sorting the much larger set of triangle edges.
// These IDs are for matching only; draws always use original indices.
fn position_ids(
    count: usize,
    expanded: bool,
    point: impl Fn(u32) -> Vec3,
    cancelled: impl Fn() -> bool + Copy,
) -> LoadResult<Vec<u32>> {
    checkpoint(0, cancelled)?;
    let mut order = Vec::new();
    let mut ids = Vec::new();
    order.try_reserve_exact(count).map_err(|_| MEMORY)?;
    ids.try_reserve_exact(count).map_err(|_| MEMORY)?;
    ids.resize(count, 0);
    if count > POSITION_SAMPLE {
        order.resize(count, u32::MAX);
        if match_positions(&mut order, &mut ids, expanded, &point, cancelled)? {
            return Ok(ids);
        }
        order.clear();
    }
    order.extend(0..count as u32);
    checkpoint(0, cancelled)?;
    let key = |&i: &u32| position_key(point(i));
    order.sort_unstable_by_key(key);
    for (i, group) in order.chunk_by(|a, b| key(a) == key(b)).enumerate() {
        checkpoint(i, cancelled)?;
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
    cancelled: impl Fn() -> bool + Copy,
) -> LoadResult<Vec<u32>> {
    checkpoint(0, cancelled)?;
    let mut corners = Vec::new();
    corners.try_reserve_exact(range.len()).map_err(|_| MEMORY)?;
    let items = range.start as u32..range.end as u32;
    if range.len() < vertices || range.len() < 8192 {
        corners.extend(items);
        // Most assembly leaves fit here. Resolve both endpoints once
        // per corner instead of chasing indices on every comparison.
        // Keep scratch below 64 KiB and skip allocation for tiny leaves.
        let mut keys = Vec::new();
        if (32..8192).contains(&range.len()) && keys.try_reserve_exact(range.len()).is_ok() {
            keys.extend(corners.iter().map(|&i| {
                let [a, b] = key(i);
                (u64::from(a) << 32) | u64::from(b)
            }));
            corners.sort_unstable_by_key(|&i| keys[i as usize - range.start]);
        } else {
            corners.sort_unstable_by_key(|&i| key(i));
        }
        return Ok(corners);
    }

    let mut offsets = Vec::new();
    offsets.try_reserve_exact(vertices).map_err(|_| MEMORY)?;
    offsets.resize(vertices, 0u32);
    for i in items.clone() {
        checkpoint(i as usize, cancelled)?;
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
        checkpoint(i as usize, cancelled)?;
        let next = &mut offsets[key(i)[0] as usize];
        corners[*next as usize] = i;
        *next += 1;
    }
    // The insertion cursors now point just past each bucket.
    let mut start = 0;
    for (i, end) in offsets.into_iter().enumerate() {
        checkpoint(i, cancelled)?;
        corners[start..end as usize].sort_unstable_by_key(|&i| key(i)[1]);
        start = end as usize;
    }
    Ok(corners)
}

#[derive(Default)]
pub(super) struct Edges {
    pub indices: Vec<u32>,
    parts: Vec<Part>,
    // Build scratch only. Drained before the index buffer is published.
    wire_only: Vec<u32>,
}

struct Part {
    first_triangle_index: usize,
    creases: Range<usize>,
    wire_only: Range<usize>,
}

impl Edges {
    pub fn build(mesh: &CadMesh, cancelled: impl Fn() -> bool + Copy) -> LoadResult<Self> {
        let mut edges = Self::default();
        match mesh {
            CadMesh::Step(g) => {
                let point = |index: u32| Vec3::from_slice(&g.vertices[index as usize]);
                let index = |i: u32| g.indices[i as usize];
                let ids = position_ids(
                    g.vertices.len(),
                    g.vertices.len() == g.indices.len(),
                    point,
                    cancelled,
                )?;
                if g.components.is_empty() {
                    edges.add(0..g.indices.len(), index, point, &ids, false, cancelled)?;
                } else {
                    // Coincident edges in different placements must remain
                    // independent when one placement is hidden or selected.
                    for (i, row) in g.components.iter().enumerate() {
                        if g.components
                            .get(i + 1)
                            .is_none_or(|next| next.depth <= row.depth)
                        {
                            edges.add(row.indices.clone(), index, point, &ids, false, cancelled)?;
                        }
                    }
                }
            }
            CadMesh::Triangles(g) => {
                let count = g.triangles.len() * 3;
                let point = |i: u32| g.triangles[i as usize / 3][i as usize % 3];
                let ids = position_ids(count, true, point, cancelled)?;
                edges.add(0..count, |i| i, point, &ids, true, cancelled)?;
            }
        }
        edges.finish(cancelled)?;
        edges.indices.shrink_to_fit();
        Ok(edges)
    }

    // Keep both streams in leaf order. One visible run can then draw its
    // creases together, even when every part also has smooth wire lines.
    fn finish(&mut self, cancelled: impl Fn() -> bool + Copy) -> LoadResult<()> {
        checkpoint(0, cancelled)?;
        let offset = self.indices.len();
        if offset == 0 {
            self.indices = std::mem::take(&mut self.wire_only);
        } else {
            let extra = std::mem::take(&mut self.wire_only);
            self.indices
                .try_reserve_exact(extra.len())
                .map_err(|_| MEMORY)?;
            for chunk in extra.chunks(8192) {
                checkpoint(0, cancelled)?;
                self.indices.extend_from_slice(chunk);
            }
        }
        for part in &mut self.parts {
            part.wire_only.start += offset;
            part.wire_only.end += offset;
        }
        Ok(())
    }

    fn add(
        &mut self,
        range: Range<usize>,
        index: impl Fn(u32) -> u32,
        point: impl Fn(u32) -> Vec3,
        ids: &[u32],
        show_triangles: bool,
        cancelled: impl Fn() -> bool + Copy,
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
        let corners = sorted_corners(range.clone(), ids.len(), key, cancelled)?;
        let start = self.indices.len();
        let wire_start = self.wire_only.len();
        for (i, group) in corners.chunk_by(|&a, &b| key(a) == key(b)).enumerate() {
            checkpoint(i, cancelled)?;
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
            let dst = if crease {
                &mut self.indices
            } else {
                &mut self.wire_only
            };
            dst.try_reserve(2).map_err(|_| MEMORY)?;
            dst.extend([a, b]);
        }
        self.parts.push(Part {
            first_triangle_index: range.start,
            creases: start..self.indices.len(),
            wire_only: wire_start..self.wire_only.len(),
        });
        Ok(())
    }

    pub fn pass(&self) -> LinePass<'_> {
        LinePass(&self.parts)
    }
}

pub(super) struct LinePass<'a>(&'a [Part]);

impl LinePass<'_> {
    // Visibility, highlight and placement ranges arrive in leaf order.
    pub fn ranges(
        &mut self,
        triangles: Range<usize>,
        wire: bool,
    ) -> impl Iterator<Item = Range<usize>> + use<> {
        let parts = super::take_leaves(&mut self.0, &triangles, |p| p.first_triangle_index);
        let mut creases = 0..0;
        let mut extra = 0..0;
        if let (Some(a), Some(b)) = (parts.first(), parts.last()) {
            creases = a.creases.start..b.creases.end;
            if wire {
                if creases.end == a.wire_only.start {
                    creases.end = b.wire_only.end;
                } else {
                    extra = a.wire_only.start..b.wire_only.end;
                }
            }
        }
        [creases, extra].into_iter().filter(|r| !r.is_empty())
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
        Edges::build(&CadMesh::Triangles(mesh), || false).unwrap()
    }

    #[test]
    fn cancellation_discards_work_even_after_emitting_lines() {
        use std::cell::Cell;
        let mesh = CadMesh::Triangles(TriangleMesh {
            triangles: vec![[Vec3::ZERO, Vec3::X, Vec3::Y]; 6000],
            min: DVec3::ZERO,
            max: DVec3::ONE,
            unit: LengthUnit::Source,
        });
        let visits = Cell::new(0);
        let edges = Edges::build(&mesh, || {
            visits.set(visits.get() + 1);
            false
        })
        .unwrap();
        assert_eq!(edges.indices.len(), 6);
        assert!(visits.get() > 10);
        for stop in 1..=visits.get() {
            let count = Cell::new(0);
            let result = Edges::build(&mesh, || {
                count.set(count.get() + 1);
                count.get() >= stop
            });
            assert!(result.is_err());
            assert_eq!(count.get(), stop);
        }
    }

    #[test]
    fn stopping_position_lookup_does_not_start_the_fallback_sort() {
        use std::cell::Cell;
        let reads = Cell::new(0);
        let point = |_| {
            reads.set(reads.get() + 1);
            Vec3::ZERO
        };
        let result = position_ids(100_000, true, point, || reads.get() > 0);
        assert!(result.is_err());
        assert!(reads.get() < 20_000);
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
        let ids = position_ids(POSITION_SAMPLE * 2, true, point, || false).unwrap();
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
        for expanded in [false, true] {
            let ids = position_ids(count, expanded, point, || false).unwrap();
            assert_eq!(ids[..3], ids[POSITION_SAMPLE..]);
        }
        // Even a completely occupied table must stop probing.
        assert!(!match_positions(&mut [0; 8], &mut [0; 8], true, point, || false).unwrap());
    }

    #[test]
    fn indexed_lookup_prefers_scattered_repeats_to_adjacent_runs() {
        let n = POSITION_SAMPLE * 2;
        for scattered in [false, true] {
            // With just two keys even a hash collision cannot exhaust
            // the probe budget on the scattered path.
            let point = |i: u32| Vec3::X * (if scattered { i % 2 } else { i / 2 }) as f32;
            let mut slots = vec![u32::MAX; n];
            let mut ids = vec![0; n];
            assert_eq!(
                match_positions(&mut slots, &mut ids, false, point, || false).unwrap(),
                scattered
            );
            if scattered {
                assert!(ids.chunks_exact(2).all(|group| group == [0, 1]));
            }
        }
    }

    #[test]
    fn large_leaf_sort_preserves_all_corners_and_orders_both_endpoints() {
        for (len, vertices) in [(8190, 100), (8193, 8194), (8193, 8193), (12000, 100)] {
            let range = 21..21 + len;
            let key = |i: u32| [if i.is_multiple_of(7) { 3 } else { 0 }, 4 + i % 96];
            let mut corners = sorted_corners(range.clone(), vertices, key, || false).unwrap();
            assert!(corners.windows(2).all(|p| key(p[0]) <= key(p[1])));
            corners.sort_unstable();
            assert!(corners.into_iter().eq(range.map(|i| i as u32)));
        }
    }

    #[test]
    fn small_leaf_sort_reads_each_corner_key_once() {
        let range = 30_000..30_744;
        // Distinct IDs can share their low 16 bits, and both endpoints
        // matter. Keep absolute corner numbers even for a later leaf.
        let key = |i: u32| [(i % 7) << 16, (12 << 16) + i % 19];
        let reads = std::cell::Cell::new(0);
        let mut corners = sorted_corners(
            range.clone(),
            1_000_000,
            |i| {
                reads.set(reads.get() + 1);
                key(i)
            },
            || false,
        )
        .unwrap();
        assert_eq!(reads.get(), range.len());
        assert!(corners.windows(2).all(|p| key(p[0]) <= key(p[1])));
        corners.sort_unstable();
        assert!(corners.into_iter().eq(range.map(|i| i as u32)));
    }

    #[test]
    fn duplicated_vertices_do_not_turn_a_flat_diagonal_into_a_crease() {
        let edges = pair(Vec3::X + Vec3::Y);
        assert_eq!(edges.pass().ranges(0..6, false).next(), Some(0..8));
        assert_eq!(edges.pass().ranges(0..6, true).next(), Some(0..10));
        assert!(matches!(&edges.indices[8..], [1, 2] | [3, 4]));
    }

    #[test]
    fn retain_sharp_bends_but_not_smooth_facets() {
        let bend = |height| pair(Vec3::new(1., 1., height));
        assert_eq!(bend(0.1).pass().ranges(0..6, false).next(), Some(0..8));
        assert_eq!(bend(1.).pass().ranges(0..6, false).next(), Some(0..10));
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
                || false,
            )
            .unwrap();
        assert_eq!(edges.pass().ranges(0..12, false).next(), Some(0..14));
        assert_eq!(edges.pass().ranges(0..12, true).next(), Some(0..14));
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
                    || false,
                )
                .unwrap();
        }
        edges.finish(|| false).unwrap();
        assert!(edges.pass().ranges(0..12, true).eq(std::iter::once(0..18)));
        assert!(edges.pass().ranges(0..12, false).eq(std::iter::once(0..16)));
        assert!(edges.pass().ranges(0..6, true).eq(std::iter::once(0..8)));
        assert!(edges.pass().ranges(6..12, true).eq(std::iter::once(8..18)));
    }

    #[test]
    fn closing_during_wire_packing_stops_before_the_next_chunk() {
        let mut edges = Edges {
            indices: vec![1, 2],
            wire_only: vec![3; 8194],
            ..Default::default()
        };
        let visits = std::cell::Cell::new(0);
        let result = edges.finish(|| {
            visits.set(visits.get() + 1);
            visits.get() == 3
        });
        assert!(result.is_err());
        assert_eq!(edges.indices.len(), 8194);
    }

    #[test]
    fn smooth_only_parts_do_not_borrow_crease_indices() {
        let mut edges = Edges {
            wire_only: vec![0, 1, 2, 3],
            parts: vec![
                Part {
                    first_triangle_index: 0,
                    creases: 0..0,
                    wire_only: 0..2,
                },
                Part {
                    first_triangle_index: 6,
                    creases: 0..0,
                    wire_only: 2..4,
                },
            ],
            ..Default::default()
        };
        edges.finish(|| false).unwrap();
        assert_eq!(edges.indices, [0, 1, 2, 3]);
        assert!(edges.pass().ranges(0..12, false).next().is_none());
        assert!(edges.pass().ranges(6..12, true).eq(std::iter::once(2..4)));
    }

    #[test]
    fn batched_creases_and_extra_wire_lines_keep_leaf_boundaries() {
        let mut edges = Edges::default();
        let ids = (0..16).collect::<Vec<_>>();
        for i in 0..4 {
            let points = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::new(1., 1., 0.1)];
            edges
                .add(
                    6 * i..6 * i + 6,
                    |k| (i * 4) as u32 + [0, 1, 2, 2, 1, 3][k as usize % 6],
                    |k| points[k as usize % 4],
                    &ids,
                    false,
                    || false,
                )
                .unwrap();
        }
        edges.finish(|| false).unwrap();
        assert!(edges.pass().ranges(0..24, false).eq(std::iter::once(0..32)));
        assert!(edges.pass().ranges(0..24, true).eq(std::iter::once(0..40)));
        assert!(edges.pass().ranges(6..18, false).eq(std::iter::once(8..24)));
        assert!(edges.pass().ranges(6..18, true).eq([8..24, 34..38]));
        for i in 0..4 {
            let lines = edges.pass().ranges(6 * i..6 * i + 6, true);
            assert!(
                lines
                    .flat_map(|r| &edges.indices[r])
                    .all(|k| *k as usize / 4 == i)
            );
        }
    }

    #[test]
    fn line_pass_skips_gaps_and_restarts_with_all_leaves() {
        let mut edges = Edges::default();
        for i in 0..100 {
            edges.parts.push(Part {
                first_triangle_index: 3 * i,
                creases: 4 * i..4 * i + 4,
                wire_only: 400 + 2 * i..402 + 2 * i,
            });
        }
        for wire in [true, false] {
            let mut pass = edges.pass();
            for leaves in [0..1, 1..2, 3..4, 20..20, 20..37, 54..72, 99..100] {
                let (a, b) = (leaves.start, leaves.end);
                let mut lines = pass.ranges(3 * a..3 * b, wire);
                if a < b {
                    assert_eq!(lines.next(), Some(4 * a..4 * b));
                    if wire {
                        assert_eq!(lines.next(), Some(400 + 2 * a..400 + 2 * b));
                    }
                }
                assert_eq!(lines.next(), None);
                assert_eq!(pass.0.len(), 100 - b);
            }
        }
    }

    #[test]
    fn large_indexed_copies_match_normal_seams_inside_each_leaf_only() {
        let copies = POSITION_SAMPLE / 6 + 1;
        let mut mesh = Geometry {
            vertices: Vec::new(),
            indices: Vec::new(),
            display_bounds: [Vec3::ZERO, Vec3::ONE],
            coarse: false,
            units_per_normalized: 1.,
            length_unit: LengthUnit::Millimeters,
            measure_source: None,
            colors: Vec::new(),
            components: Vec::new(),
        };
        for i in 0..copies {
            // Three triangles in a square. Two slots for the same
            // boundary point, with different normals across the seam.
            let points = [
                Vec3::ZERO,
                Vec3::X,
                Vec3::Y,
                Vec3::X + Vec3::Y,
                Vec3::X,
                Vec3::X * 0.5,
            ];
            mesh.vertices
                .extend(points.map(|p| [p.x, p.y, p.z, 0., 0., 1.]));
            mesh.vertices[6 * i + 4][3] = 0.5;
            mesh.indices
                .extend([0, 5, 2, 5, 1, 2, 2, 4, 3].map(|k| k + 6 * i as u32));
            mesh.components.push(Component {
                name: String::new(),
                depth: 1,
                indices: 9 * i..9 * (i + 1),
            });
        }
        let edges = Edges::build(&CadMesh::Step(mesh), || false).unwrap();
        for i in 0..copies {
            for wire in [false, true] {
                let mut lines = edges.pass().ranges(9 * i..9 * (i + 1), wire);
                let ids = &edges.indices[lines.next().unwrap()];
                assert_eq!(ids.len(), 10);
                assert!(ids.iter().all(|&id| id as usize / 6 == i));
                assert!(lines.next().is_none());
            }
        }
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
        let edges = Edges::build(&CadMesh::Step(mesh), || false).unwrap();
        assert_eq!(edges.pass().ranges(0..9, true).next(), Some(0..16));
        assert_eq!(edges.pass().ranges(3..3, true).next(), None);
        assert_eq!(edges.pass().ranges(3..9, true).next(), Some(6..16));
        assert_eq!(edges.pass().ranges(3..9, false).next(), Some(6..16));
        assert_eq!(edges.pass().ranges(0..3, false).next(), Some(0..6));
        assert!(edges.indices[..6].iter().all(|&id| id < 3));
        assert!(edges.indices[6..].contains(&3));
    }
}
