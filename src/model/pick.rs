use std::ops::Range;

use glam::{Vec3, Vec4};

use crate::{cad_renderer::explode, mesh_files::ray_triangle, step::Geometry};

/// Pick the leaf whose visible triangle is nearest along the viewport ray.
pub(super) fn occurrence(
    model: &Geometry,
    visible: Option<&[Range<usize>]>,
    origin: Vec3,
    direction: Vec3,
    plane: Vec4,
    placements: Option<&[explode::Placement]>,
) -> Option<usize> {
    if model.components.is_empty() {
        return None;
    }
    let (origin, direction) = (origin.as_dvec3(), direction.as_dvec3());
    let all = 0..model.indices.len();
    let mut closest = 1.0;
    let mut element = None;
    let ranges = visible.unwrap_or(std::slice::from_ref(&all));
    for (range, transform) in ranges
        .iter()
        .flat_map(|r| explode::pieces(r.clone(), placements))
    {
        let (triangles, _) = model.indices[range.clone()].as_chunks::<3>();
        for (i, &triangle) in triangles.iter().enumerate() {
            let vertices = triangle.map(|index| {
                let [x, y, z, ..] = model.vertices[index as usize];
                ((Vec3::new(x, y, z) + transform.truncate()) * transform.w).as_dvec3()
            });
            let Some((t, point)) = ray_triangle(origin, direction, vertices, closest) else {
                continue;
            };
            if plane.dot(point.as_vec3().extend(1.0)) > 0.0 {
                continue;
            }
            closest = t;
            element = Some(range.start + i * 3);
        }
    }
    let element = element?;
    // Parents precede their children and contain their ranges, so the last
    // containing row is the leaf occurrence, not an assembly group.
    model
        .components
        .iter()
        .rposition(|row| row.indices.contains(&element))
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
            visible,
            Vec3::new(x, 0.0, 2.0),
            -4.0 * Vec3::Z,
            plane,
            None,
        )
    }

    #[test]
    fn selects_nearest_triangle_from_either_side() {
        let [a, b, c] = triangle(0.0, 0.5);
        let model = geometry(&[triangle(0.0, -0.5), [a, c, b]]);
        assert_eq!(click(&model, 0.0, None, Vec4::ZERO), Some(2));
        assert_eq!(
            occurrence(
                &model,
                None,
                -2.0 * Vec3::Z,
                4.0 * Vec3::Z,
                Vec4::ZERO,
                None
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
    fn exploded_picks_follow_separated_instances_and_visibility() {
        let mut model = geometry(&[triangle(0., 0.), triangle(0., 0.)]);
        // Even shared vertex slots can belong to separately placed occurrences.
        model.indices.copy_within(0..3, 3);
        let placements = explode::spread_for_test(&model, 0);
        let pick = |x, visible| {
            occurrence(
                &model,
                visible,
                Vec3::new(x, 0., 2.),
                -4. * Vec3::Z,
                Vec4::ZERO,
                Some(&placements),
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
    fn blank_clicks_miss_and_ray_excludes_the_far_endpoint() {
        let mut model = geometry(&[triangle(0.0, 0.0)]);
        assert_eq!(click(&model, 1.0, None, Vec4::ZERO), None);
        for (z, expected) in [(0.0, Some(1)), (-1.0, None), (4.0, None)] {
            assert_eq!(
                occurrence(&model, None, z * Vec3::Z, -4.0 * Vec3::Z, Vec4::ZERO, None),
                expected
            );
        }
        model.components.clear();
        assert_eq!(click(&model, 0.0, None, Vec4::ZERO), None);
    }
}
