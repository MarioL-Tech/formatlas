use glam::{DVec3, Vec3};

/// Selected on the exact CAD model. The point and optional visible edge are
/// in normalized display coordinates; direction is a double-precision
/// unit tangent (edge) or normal (plane).
#[derive(Clone, Copy)]
pub(super) struct Reference {
    pub at: Vec3,
    pub direction: DVec3,
    pub edge: Option<[Vec3; 2]>,
}

pub(super) struct Angle {
    pub references: [Reference; 2],
    pub degrees: f64,
    pub origin: Vec3,
    pub arc: [Vec3; 25],
}

impl Angle {
    pub fn between(first: Reference, second: Reference) -> Self {
        let a = first.direction;
        let b = second.direction;
        // Compare lines in the relevant measuring plane. For two faces, draw
        // directions lying in the faces instead of displaying their normals.
        let (u, v) = match (first.edge.is_some(), second.edge.is_some()) {
            (true, true) => (a, b),
            (false, false) => {
                let axis = a.cross(b);
                let axis = if axis.length_squared() < 1e-24 {
                    a.any_orthonormal_vector()
                } else {
                    axis.normalize()
                };
                (axis.cross(a).normalize(), axis.cross(b).normalize())
            }
            (true, false) => line_plane(a, b),
            (false, true) => line_plane(b, a),
        };
        let v = if u.dot(v) < 0.0 { -v } else { v };
        let radians = u.cross(v).length().atan2(u.dot(v).clamp(0.0, 1.0));
        let tangent = (v - u * u.dot(v))
            .try_normalize()
            .unwrap_or_else(|| u.any_orthonormal_vector());
        // The arc is a display guide, not an assertion that the objects
        // physically intersect at its origin (e.g. for skew edges).
        let origin = first.at.lerp(second.at, 0.5);
        let arc = std::array::from_fn(|i| {
            let t = radians * i as f64 / 24.0;
            origin + (u * t.cos() + tangent * t.sin()).as_vec3() * 0.18
        });
        Self {
            references: [first, second],
            degrees: radians.to_degrees(),
            origin,
            arc,
        }
    }
}

fn line_plane(line: DVec3, normal: DVec3) -> (DVec3, DVec3) {
    let projected = line - normal * line.dot(normal);
    let in_plane = if projected.length_squared() < 1e-24 {
        normal.any_orthonormal_vector()
    } else {
        projected.normalize()
    };
    (line, in_plane)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(direction: DVec3, is_edge: bool) -> Reference {
        Reference {
            at: Vec3::ZERO,
            direction,
            edge: is_edge.then_some([Vec3::ZERO, Vec3::X]),
        }
    }

    #[test]
    fn measures_smaller_angles_for_exact_lines_planes_and_mixed_references() {
        let tilted = DVec3::new(0.5, 0.0, 3.0_f64.sqrt() * 0.5);
        for (reference_a, reference_b, expected) in [
            (reference(DVec3::Z, false), reference(tilted, false), 30.0),
            (reference(DVec3::Z, true), reference(-tilted, true), 30.0),
            (reference(tilted, true), reference(DVec3::Z, false), 60.0),
            (reference(DVec3::Z, false), reference(DVec3::Z, true), 90.0),
            (reference(DVec3::Z, false), reference(-DVec3::Z, false), 0.0),
        ] {
            let angle = Angle::between(reference_a, reference_b);
            assert!(
                (angle.degrees - expected).abs() < 1e-12,
                "{}",
                angle.degrees
            );
            assert!(angle.arc.iter().all(|point| point.is_finite()));
        }
    }
}
