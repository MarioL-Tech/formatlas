use std::{ops::Range, sync::OnceLock};

use glam::{DVec3, Vec3, Vec4};

use crate::{cad_renderer::explode, mesh_files::ray_triangle, step::Geometry};

const BATCH: usize = 3 * u64::BITS as usize;
const BATCHES: usize = 4;
const BLOCK: usize = BATCH * BATCHES;

// One immutable mesh per panel. Cache only original coordinates, not
// visibility or exploded positions, and build blocks on the pick worker.
#[derive(Default)]
pub(super) struct Bounds(OnceLock<Vec<OnceLock<Block>>>);

struct Block {
    bounds: [Vec3; 2],
    groups: OnceLock<Box<Groups>>,
}

// Group triangles by the octant of their first point, but bound all
// three points. A triangle can extend well outside its chosen octant.
// One bit per triangle lets us merge hits in the original draw order.
struct Groups {
    boxes: [[Vec3; 2]; 8],
    members: [[u64; BATCHES]; 8],
}

impl Groups {
    fn new(model: &Geometry, block: usize, center: Vec3) -> Self {
        let mut groups = Self {
            boxes: [[Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)]; 8],
            members: [[0; BATCHES]; 8],
        };
        let start = block * BLOCK;
        let end = start + BLOCK;
        let (triangles, _) = model.indices[start..end].as_chunks::<3>();
        for (i, &ids) in triangles.iter().enumerate() {
            let points = ids.map(|id| Vec3::from_slice(&model.vertices[id as usize]));
            let k = points[0].cmpgt(center).bitmask() as usize;
            groups.members[k][i / 64] |= 1 << (i % 64);
            let [low, high] = &mut groups.boxes[k];
            for point in points {
                *low = low.min(point);
                *high = high.max(point);
            }
        }
        groups
    }

    fn candidates(&self, transform: Vec4, origin: DVec3, direction: DVec3) -> [u64; BATCHES] {
        let mut bits = [0; BATCHES];
        for (i, &bounds) in self.boxes.iter().enumerate() {
            if bounds[0].x <= bounds[1].x && intersects(bounds, transform, origin, direction) {
                for (word, members) in bits.iter_mut().zip(self.members[i]) {
                    *word |= members;
                }
            }
        }
        bits
    }
}

impl Bounds {
    fn block(&self, model: &Geometry, block: usize) -> &Block {
        let boxes = self.0.get_or_init(|| {
            (0..model.indices.len().div_ceil(BLOCK))
                .map(|_| OnceLock::new())
                .collect()
        });
        boxes[block].get_or_init(|| {
            // Load XYZ and the first normal component together so the
            // min/max loop can use packed lanes. Never keep the normal.
            let mut low = Vec4::splat(f32::INFINITY);
            let mut high = -low;
            let end = ((block + 1) * BLOCK).min(model.indices.len());
            for &j in &model.indices[block * BLOCK..end] {
                let p = Vec4::from_slice(&model.vertices[j as usize]);
                low = low.min(p);
                high = high.max(p);
            }
            Block {
                bounds: [low.truncate(), high.truncate()],
                groups: OnceLock::new(),
            }
        })
    }
}

fn selected(mut mask: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let i = mask.trailing_zeros();
        mask &= mask - 1;
        Some(i as usize)
    })
}

fn intersects([low, high]: [Vec3; 2], transform: Vec4, origin: DVec3, ray: DVec3) -> bool {
    // Apply exactly the same binary32 operations as the triangle scan.
    // Include grazing rays and leave the final endpoint test to ray_triangle.
    let place = |p: Vec3| ((p + transform.truncate()) * transform.w).as_dvec3();
    let low = place(low) - 1e-10;
    let high = place(high) + 1e-10;
    let (mut near, mut far) = (0.0_f64, 1.0_f64);
    for i in 0..3 {
        if ray[i] == 0. {
            if origin[i] < low[i] || origin[i] > high[i] {
                return false;
            }
        } else {
            let a = (low[i] - origin[i]) / ray[i];
            let b = (high[i] - origin[i]) / ray[i];
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far {
                return false;
            }
        }
    }
    true
}

/// Pick the leaf whose visible triangle is nearest along the viewport ray.
pub(super) fn occurrence(
    model: &Geometry,
    bounds: &Bounds,
    visible: Option<&[Range<usize>]>,
    (origin, direction): (Vec3, Vec3),
    plane: Vec4,
    mut placements: Option<&[explode::Placement]>,
    mut cancelled: impl FnMut() -> bool,
) -> Option<usize> {
    if model.components.is_empty() {
        return None;
    }
    let (origin, direction) = (origin.as_dvec3(), direction.as_dvec3());
    // Gather a batch before testing rays so scattered vertex reads can
    // overlap instead of waiting on the preceding triangle's branches.
    let mut positions = [Vec3::ZERO; BATCH];
    let all = 0..model.indices.len();
    let mut scanned = 0;
    let mut closest = 1.0;
    let mut element = None;
    let ranges = visible.unwrap_or(std::slice::from_ref(&all));
    for (range, transform, limits) in ranges
        .iter()
        .flat_map(|r| explode::pick_pieces(r.clone(), &mut placements))
    {
        // Explosion already scanned each leaf. Reject misses before
        // building any shared blocks, including blocks spanning many parts.
        if let Some(bbox) = limits
            && !intersects(bbox, transform, origin, direction)
        {
            if cancelled() {
                return None;
            }
            continue;
        }
        // A block can straddle leaves. Bound the full block but only
        // scan the requested slice, with this leaf's transform.
        for block in range.start / BLOCK..range.end.div_ceil(BLOCK) {
            if cancelled() {
                return None;
            }
            let offset = range.start.max(block * BLOCK);
            let end = range.end.min((block + 1) * BLOCK);
            let mut candidates = [u64::MAX; BATCHES];
            if model.indices.len() >= BLOCK * 16 {
                let entry = bounds.block(model, block);
                let bbox = entry.bounds;
                if !intersects(bbox, transform, origin, direction) {
                    continue;
                }
                // Coherent meshes usually need only a few blocks. Pay for
                // finer bounds only on long scans, and only for full blocks
                // so a mask never crosses a visibility or placement boundary.
                scanned += end - offset;
                if scanned >= BLOCK * 64 && end - offset == BLOCK {
                    let groups = entry.groups.get_or_init(|| {
                        Box::new(Groups::new(model, block, (bbox[0] + bbox[1]) * 0.5))
                    });
                    candidates = groups.candidates(transform, origin, direction);
                }
            }
            for (batch, chunk) in model.indices[offset..end].chunks(BATCH).enumerate() {
                let bits = candidates[batch];
                if bits == 0 {
                    continue;
                }
                let mut test = |i: usize, triangle: [Vec3; 3]| {
                    let vertices =
                        triangle.map(|p| ((p + transform.truncate()) * transform.w).as_dvec3());
                    let Some((t, point)) = ray_triangle(origin, direction, vertices, closest)
                    else {
                        return;
                    };
                    if plane.dot(point.as_vec3().extend(1.0)) > 0.0 {
                        return;
                    }
                    closest = t;
                    element = Some(offset + batch * BATCH + i * 3);
                };
                if bits == u64::MAX {
                    let points = &mut positions[..chunk.len()];
                    for (p, &index) in points.iter_mut().zip(chunk) {
                        *p = Vec3::from_slice(&model.vertices[index as usize]);
                    }
                    let (triangles, _) = points.as_chunks::<3>();
                    for (i, &triangle) in triangles.iter().enumerate() {
                        test(i, triangle);
                    }
                } else {
                    let (triangles, _) = positions.as_chunks_mut::<3>();
                    let (ids, _) = chunk.as_chunks::<3>();
                    for i in selected(bits) {
                        triangles[i] =
                            ids[i].map(|j| Vec3::from_slice(&model.vertices[j as usize]));
                    }
                    for i in selected(bits) {
                        test(i, triangles[i]);
                    }
                }
            }
        }
    }
    let element = element?;
    // Leaves partition the index buffer in tree order. A group shares
    // its first leaf's start but precedes it, so take the last start <= hit.
    model
        .components
        .partition_point(|row| row.indices.start <= element)
        .checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step::{Component, LengthUnit};

    fn triangle(x: f32, z: f32) -> [Vec3; 3] {
        [
            Vec3::new(x - 0.75, -0.5, z),
            Vec3::new(x + 0.75, -0.5, z),
            Vec3::new(x, 0.5, z),
        ]
    }

    fn geometry(triangles: &[[Vec3; 3]]) -> Geometry {
        // Store vertices out of draw order so clicks must use the element buffer.
        let vertices = triangles
            .iter()
            .flatten()
            .rev()
            .map(|&Vec3 { x, y, z }| [x, y, z, 0.0, 0.0, 1.0])
            .collect::<Vec<_>>();
        let display_bounds = triangles.iter().flatten().fold(
            [Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)],
            |[min, max], &p| [min.min(p), max.max(p)],
        );
        let components = std::iter::once(Component {
            depth: 0,
            name: "Assembly".into(),
            indices: 0..vertices.len(),
        })
        .chain((0..vertices.len()).step_by(3).map(|start| Component {
            depth: 1,
            name: "Part".into(),
            indices: start..start + 3,
        }))
        .collect();
        Geometry {
            indices: (0..vertices.len() as u32).rev().collect(),
            vertices,
            display_bounds,
            coarse: false,
            units_per_normalized: 100.0,
            length_unit: LengthUnit::Millimeters,
            measure_source: None,
            colors: Vec::new(),
            components,
        }
    }

    fn click(
        model: &Geometry,
        x: f32,
        visible: Option<&[Range<usize>]>,
        plane: Vec4,
    ) -> Option<usize> {
        occurrence(
            model,
            &Bounds::default(),
            visible,
            (Vec3::new(x, 0.0, 2.0), -4.0 * Vec3::Z),
            plane,
            None,
            || false,
        )
    }

    #[test]
    fn partial_batches_preserve_row_offsets_and_first_hit_on_ties() {
        let mut triangles = vec![triangle(0., -0.5); 270];
        triangles[0] = triangle(0., 1.);
        triangles[67] = triangle(0., 0.5);
        triangles[68] = triangles[67];
        triangles[269] = triangle(0., 0.75);
        let model = geometry(&triangles);
        let pick = |end: usize| {
            let range = 3 * 4..3 * end;
            click(&model, 0., Some(std::slice::from_ref(&range)), Vec4::ZERO)
        };
        assert_eq!(pick(67), Some(5));
        assert_eq!(pick(69), Some(68));
        assert_eq!(pick(269), Some(68));
        assert_eq!(pick(270), Some(270));
    }

    #[test]
    fn block_bounds_use_only_indexed_positions_including_the_partial_tail() {
        let mut triangles = vec![triangle(0.0, 0.25); BLOCK / 3];
        triangles.push(triangle(0.125, -0.5));
        let mut model = geometry(&triangles);
        for (i, vertex) in model.vertices.iter_mut().enumerate() {
            vertex[3] = if i % 2 == 0 { -1.0 } else { 1.0 };
            vertex[5] = 0.0;
        }
        let cache = Bounds::default();
        assert_eq!(
            cache.block(&model, 0).bounds,
            [Vec3::new(-0.75, -0.5, 0.25), Vec3::new(0.75, 0.5, 0.25)]
        );
        assert_eq!(
            cache.block(&model, 1).bounds,
            [Vec3::new(-0.625, -0.5, -0.5), Vec3::new(0.875, 0.5, -0.5)]
        );
    }

    #[test]
    fn selects_nearest_triangle_from_either_side() {
        let [a, b, c] = triangle(0.0, 0.5);
        let model = geometry(&[triangle(0.0, -0.5), [a, c, b]]);
        assert_eq!(click(&model, 0.0, None, Vec4::ZERO), Some(2));
        assert_eq!(
            occurrence(
                &model,
                &Bounds::default(),
                None,
                (-2.0 * Vec3::Z, 4.0 * Vec3::Z),
                Vec4::ZERO,
                None,
                || false,
            ),
            Some(1)
        );
    }

    #[test]
    fn skips_clipped_fragments_and_hidden_occurrences() {
        let model = geometry(&[triangle(0.0, 0.0), triangle(0.0, -0.5)]);
        let plane = Vec4::new(1.0, 0.0, 1.0, -0.125);
        let front_only = std::slice::from_ref(&(0..3));
        let back_only = std::slice::from_ref(&(3..6));
        assert_eq!(click(&model, 0.125, None, plane), Some(1));
        assert_eq!(click(&model, 0.25, None, plane), Some(2));
        assert_eq!(click(&model, 0.25, Some(front_only), plane), None);
        assert_eq!(click(&model, 0.0, Some(back_only), Vec4::ZERO), Some(2));
        assert_eq!(click(&model, 0.0, Some(&[]), Vec4::ZERO), None);
    }

    #[test]
    fn selects_repeated_instances_by_leaf_row() {
        let mut model = geometry(&[triangle(-0.5, 0.0), triangle(0.5, 0.0)]);
        model.components = [
            (0, "Assembly", 0..6),
            (1, "Group", 0..3),
            (2, "Part", 0..3),
            (1, "Group", 3..6),
            (2, "Part", 3..6),
        ]
        .map(|(depth, name, indices)| Component {
            depth,
            name: name.into(),
            indices,
        })
        .into();
        assert_eq!(click(&model, -0.5, None, Vec4::ZERO), Some(2));
        assert_eq!(click(&model, 0.5, None, Vec4::ZERO), Some(4));
    }

    #[test]
    fn picks_inside_a_leaf_and_at_the_next_nested_boundary() {
        let mut model = geometry(&[triangle(0., 0.); 5]);
        model.components = [
            (0, 0..15),
            (1, 0..12),
            (2, 0..6),
            (2, 6..12),
            (3, 6..12),
            (1, 12..15),
        ]
        .map(|(depth, indices)| Component {
            depth,
            name: "Repeated".into(),
            indices,
        })
        .into();
        for (i, owner) in [2, 2, 4, 4, 5].into_iter().enumerate() {
            let range = i * 3..i * 3 + 3;
            let visible = Some(std::slice::from_ref(&range));
            assert_eq!(click(&model, 0., visible, Vec4::ZERO), Some(owner));
        }
    }

    #[test]
    fn exploded_bounds_keep_grazing_hits_and_skip_missed_blocks() {
        // Center minus half-width rounds above 0.1. A ray along the
        // left edge must still reach the exact triangle test.
        let edge = [
            Vec3::new(0.1, -0.5, 0.),
            Vec3::new(0.8, 0., 0.),
            Vec3::new(0.1, 0.5, 0.),
        ];
        let mut model = geometry(&[edge; 4096]);
        model.components.truncate(2);
        model.components[1].indices = 0..model.indices.len();
        let poses = explode::spread_for_test(&model, 0);
        let cache = Bounds::default();
        let pick = |x| {
            occurrence(
                &model,
                &cache,
                None,
                (Vec3::new(x, 0., 2.), -4. * Vec3::Z),
                Vec4::ZERO,
                Some(&poses),
                || false,
            )
        };
        assert_eq!(pick(0.), None);
        assert!(cache.0.get().is_none());
        assert_eq!(pick(0.1), Some(1));
    }

    #[test]
    fn cancelling_on_a_missed_exploded_part_discards_the_earlier_hit() {
        let model = geometry(&[triangle(0., 0.); 2]);
        let poses = explode::spread_for_test(&model, 0);
        let mut checks = 0;
        let result = occurrence(
            &model,
            &Bounds::default(),
            None,
            (Vec3::new(-0.5, 0., 2.), -4. * Vec3::Z),
            Vec4::ZERO,
            Some(&poses),
            || {
                checks += 1;
                checks == 2
            },
        );
        assert_eq!(checks, 2);
        assert_eq!(result, None);
    }

    #[test]
    fn exploded_picks_follow_separated_instances_and_visibility() {
        let mut model = geometry(&[triangle(0., 0.), triangle(0., 0.)]);
        // Even shared vertex slots can belong to separately placed occurrences.
        model.indices.copy_within(0..3, 3);
        let placements = explode::spread_for_test(&model, 0);
        let pick = |x, visible| {
            occurrence(
                &model,
                &Bounds::default(),
                visible,
                (Vec3::new(x, 0., 2.), -4. * Vec3::Z),
                Vec4::ZERO,
                Some(&placements),
                || false,
            )
        };
        assert_eq!(pick(-0.5, None), Some(1));
        assert_eq!(pick(0.5, None), Some(2));
        assert_eq!(pick(0., None), None);
        let second = std::slice::from_ref(&(3..6));
        assert_eq!(pick(-0.5, Some(second)), None);
        assert_eq!(pick(0.5, Some(second)), Some(2));
        assert_eq!(pick(0.5, Some(&[])), None);
        assert!(click(&model, 0., None, Vec4::ZERO).is_some());
    }

    #[test]
    fn scattered_blocks_keep_draw_order_and_bound_whole_triangles() {
        let last = 64 * BLOCK / 3 - 1;
        let mut triangles: Vec<_> = (0..=last)
            .map(|i| triangle(if i % 2 == 0 { -0.9 } else { 0.9 }, -0.75))
            .collect();
        // Two coplanar hits in opposite octants, across a batch boundary.
        // Neither first vertex is on the ray. A nearer hit can be clipped.
        triangles[last - 64] = triangle(0., 0.);
        triangles[last - 64].swap(0, 1);
        triangles[last - 63] = triangle(0., 0.);
        triangles[last] = triangle(0., 0.5);
        let model = geometry(&triangles);
        let bounds = Bounds::default();
        let pick = |visible, plane| {
            occurrence(
                &model,
                &bounds,
                visible,
                (2. * Vec3::Z, -4. * Vec3::Z),
                plane,
                None,
                || false,
            )
        };
        assert_eq!(pick(None, Vec4::ZERO), Some(last + 1));
        let block = bounds.0.get().unwrap().last().unwrap().get().unwrap();
        assert!(block.groups.get().is_some());
        assert_eq!(pick(None, Vec4::Z), Some(last - 63));
        let subset = (last - 63) * 3..last * 3;
        assert_eq!(
            pick(Some(std::slice::from_ref(&subset)), Vec4::ZERO),
            Some(last - 62)
        );
    }

    #[test]
    fn interrupted_pick_discards_partial_hit_and_stops_building_boxes() {
        let model = geometry(&vec![triangle(0., 0.); 4096]);
        let bounds = Bounds::default();
        let mut blocks = 0;
        let hit = occurrence(
            &model,
            &bounds,
            None,
            (2. * Vec3::Z, -4. * Vec3::Z),
            Vec4::ZERO,
            None,
            || {
                blocks += 1;
                blocks > 1
            },
        );
        assert_eq!(hit, None);
        assert_eq!(blocks, 2);
        let cache = bounds.0.get().unwrap();
        assert!(cache[0].get().is_some());
        assert!(cache[1..].iter().all(|b| b.get().is_none()));
        assert_eq!(click(&model, 0., None, Vec4::ZERO), Some(1));
    }

    #[test]
    fn cached_blocks_preserve_partial_ranges_clipping_and_transforms() {
        let mut triangles = vec![triangle(-0.25, 0.); 4097];
        triangles[4095] = triangle(0.25, 0.5);
        let mut model = geometry(&triangles);
        model.components.truncate(3);
        model.components[1].indices = 0..4095 * 3;
        model.components[2].indices = 4095 * 3..4097 * 3;
        let bounds = Bounds::default();
        let placements = explode::spread_for_test(&model, 0);
        let pick = |x, visible, plane, poses| {
            occurrence(
                &model,
                &bounds,
                visible,
                (Vec3::new(x, 0., 2.), -4. * Vec3::Z),
                plane,
                poses,
                || false,
            )
        };
        let second = std::slice::from_ref(&model.components[2].indices);
        assert_eq!(pick(0., Some(second), Vec4::ZERO, None), Some(2));
        let cache = bounds.0.get().unwrap();
        assert_eq!(cache.iter().filter(|b| b.get().is_some()).count(), 2);
        assert_eq!(pick(0., None, Vec4::Z, None), Some(1));
        assert_eq!(pick(0., Some(second), Vec4::Z, None), Some(2));
        assert_eq!(pick(-0.5, None, Vec4::ZERO, Some(&placements)), Some(1));
        assert_eq!(pick(0.5, None, Vec4::ZERO, Some(&placements)), Some(2));
        assert_eq!(pick(0., None, Vec4::ZERO, None), Some(2));
    }

    #[test]
    fn blank_clicks_miss_and_ray_excludes_the_far_endpoint() {
        let mut model = geometry(&[triangle(0.0, 0.0)]);
        assert_eq!(click(&model, 1.0, None, Vec4::ZERO), None);
        for (z, expected) in [(0.0, Some(1)), (-1.0, None), (4.0, None)] {
            assert_eq!(
                occurrence(
                    &model,
                    &Bounds::default(),
                    None,
                    (z * Vec3::Z, -4.0 * Vec3::Z),
                    Vec4::ZERO,
                    None,
                    || false,
                ),
                expected
            );
        }
        model.components.clear();
        assert_eq!(click(&model, 0.0, None, Vec4::ZERO), None);
    }
}
