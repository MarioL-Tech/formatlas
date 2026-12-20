use glam::{DVec3, Vec3};

const ARC_RADIUS: f32 = 0.18;

/// Selected on the exact CAD model. The point and optional visible edge are
/// in normalized display coordinates; direction is a double-precision
/// unit tangent (edge) or normal (plane).
#[derive(Clone, Copy)]
pub(super) struct Reference {
    pub at: Vec3,
    pub direction: DVec3,
    pub edge: Option<[Vec3; 2]>,
}

#[derive(Clone)]
pub(super) struct Angle {
    pub references: [Reference; 2],
    pub degrees: f64,
    pub origin: Vec3,
    pub arc: [Vec3; 25],
}

impl Angle {
    pub fn between(first: Reference, second: Reference) -> Self {
        let (origin, radius, u, v) = shared_corner(first, second).unwrap_or_else(|| {
            // Skew edges and face picks need a detached direction guide.
            let (u, v) = directions(first, second);
            let v = if u.dot(v) < 0.0 { -v } else { v };
            (first.at.lerp(second.at, 0.5), ARC_RADIUS, u, v)
        });
        let radians = u.cross(v).length().atan2(u.dot(v));
        let tangent = (v - u * u.dot(v))
            .try_normalize()
            .unwrap_or_else(|| u.any_orthonormal_vector());
        let arc = std::array::from_fn(|i| {
            let t = radians * i as f64 / 24.0;
            origin + (u * t.cos() + tangent * t.sin()).as_vec3() * radius
        });
        Self {
            references: [first, second],
            degrees: radians.to_degrees(),
            origin,
            arc,
        }
    }
}

fn shared_corner(first: Reference, second: Reference) -> Option<(Vec3, f32, DVec3, DVec3)> {
    let a = first.edge?;
    let b = second.edge?;
    let length = a[0].distance(a[1]).min(b[0].distance(b[1]));
    // Allow rounding of normalized display coordinates, but never snap
    // across a significant fraction of a short edge.
    let tolerance = 1e-6_f32.min(length * 0.01);
    // Open Cascade sends the endpoints in increasing parameter order.
    // Pair each endpoint with the CAD tangent pointing into its edge.
    for (p, u) in [(a[0], first.direction), (a[1], -first.direction)] {
        for (q, v) in [(b[0], second.direction), (b[1], -second.direction)] {
            if p.distance(q) < tolerance {
                return Some((p.lerp(q, 0.5), ARC_RADIUS.min(length * 0.5), u, v));
            }
        }
    }
    None
}

fn directions(first: Reference, second: Reference) -> (DVec3, DVec3) {
    let a = first.direction;
    let b = second.direction;
    // Compare lines in the relevant measuring plane. For two faces, draw
    // directions lying in the faces instead of displaying their normals.
    match (first.edge.is_some(), second.edge.is_some()) {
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
            edge: is_edge.then_some([Vec3::ZERO, direction.as_vec3()]),
        }
    }

    #[test]
    fn arc_fits_inside_a_short_obtuse_corner() {
        let first = Reference {
            at: Vec3::X * 0.01,
            direction: -DVec3::X,
            edge: Some([Vec3::X * 0.02, Vec3::ZERO]),
        };
        let direction = DVec3::new(-0.5, 3.0_f64.sqrt() * 0.5, 0.0);
        let second = Reference {
            at: direction.as_vec3() * 0.6,
            direction,
            edge: Some([Vec3::ZERO, direction.as_vec3()]),
        };
        let angle = Angle::between(first, second);
        assert_eq!(angle.origin, Vec3::ZERO);
        assert!((angle.degrees - 120.0).abs() < 1e-12);
        assert!(angle.arc[0].abs_diff_eq(Vec3::X * 0.01, 1e-6));
        assert!(angle.arc[24].abs_diff_eq(direction.as_vec3() * 0.01, 1e-6));
    }

    #[test]
    fn skew_edges_keep_the_smaller_angle_between_picks() {
        let a = reference(DVec3::Z, true);
        let mut b = reference(DVec3::new(0.5, 0.0, -3.0_f64.sqrt() * 0.5), true);
        b.edge = b.edge.map(|ends| ends.map(|p| p + Vec3::Y));
        b.at = Vec3::Y;
        let angle = Angle::between(a, b);
        assert!((angle.degrees - 30.0).abs() < 1e-12);
        assert_eq!(angle.origin, Vec3::Y * 0.5);
    }

    #[test]
    fn measures_smaller_angles_for_exact_lines_planes_and_mixed_references() {
        let tilted = DVec3::new(0.5, 0.0, 3.0_f64.sqrt() * 0.5);
        for (reference_a, reference_b, expected) in [
            (reference(DVec3::Z, false), reference(tilted, false), 30.0),
            (reference(DVec3::Z, true), reference(tilted, true), 30.0),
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
