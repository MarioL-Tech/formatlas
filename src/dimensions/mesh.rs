//! Pick a displayed triangle, then measure its stored vertices, not the
//! interpolated cursor hit. Never use this path for a tessellated CAD model.
use glam::{DVec3, Vec3};

use super::{Marks, Ray, Reading, Reference, Tool, number};
use crate::{loaders::LoadResult, mesh_files::TriangleMesh};

pub(super) fn bounds(mesh: &TriangleMesh) -> Reading {
    let [x, y, z] = (mesh.max - mesh.min).to_array().map(number);
    let unit = mesh.unit.label();
    Reading {
        text: format!("X {x} × Y {y} × Z {z} {unit}"),
        label: Some(format!("{x} × {y} × {z} {unit}")),
        marks: Marks::Bounds([mesh.min, mesh.max].map(|p| mesh.normalized(p.as_vec3()))),
    }
}

pub(super) fn pick(
    mesh: &TriangleMesh,
    tool: Tool,
    ray: Ray,
    snap: f32,
    first: Option<Vec3>,
) -> LoadResult<Reading> {
    let (triangle, hit) = front_triangle(mesh, ray).ok_or("Click just inside the mesh.")?;
    let tolerance = f64::from(snap) * mesh.scale();
    let unit = mesh.unit.label();
    if tool == Tool::Vertices {
        let distance = |p: &Vec3| hit.distance(p.as_dvec3());
        let vertex = triangle
            .into_iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .filter(|p| distance(p) <= tolerance)
            .ok_or("Click closer to a mesh vertex.")?;
        let at = mesh.normalized(vertex);
        let Some(first) = first else {
            return Ok(Reading {
                text: "Click the second mesh vertex".into(),
                label: None,
                marks: Marks::FirstVertex { vertex, at },
            });
        };
        let length = number(first.as_dvec3().distance(vertex.as_dvec3()));
        return Ok(Reading {
            text: format!("Vertex distance: {length} {unit}"),
            label: Some(format!("{length} {unit}")),
            marks: Marks::Between([mesh.normalized(first), at]),
        });
    }
    let [a, b, c] = triangle;
    let (_, edge, point) = [[a, b], [b, c], [c, a]]
        .into_iter()
        .map(|edge @ [a, b]| {
            let ab = b.as_dvec3() - a.as_dvec3();
            let t = ((hit - a.as_dvec3()).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            let point = a.as_dvec3() + ab * t;
            (point.distance(hit), edge, point)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|(distance, _, _)| *distance <= tolerance)
        .ok_or("Click closer to a triangle edge.")?;
    let delta = edge[1].as_dvec3() - edge[0].as_dvec3();
    let edge = edge.map(|p| mesh.normalized(p));
    let at = ((point - mesh.center()) / mesh.scale()).as_vec3();
    if tool == Tool::Angle {
        let reference = Reference {
            at,
            direction: delta.normalize(),
            edge: Some(edge),
        };
        return Ok(Reading {
            text: "Click the second triangle edge".into(),
            label: None,
            marks: Marks::AngleReference(reference),
        });
    }
    let length = number(delta.length());
    Ok(Reading {
        text: format!("Triangle edge: {length} {unit}"),
        label: Some(format!("{length} {unit}")),
        marks: Marks::Edge {
            at,
            path: edge.to_vec(),
        },
    })
}

fn front_triangle(mesh: &TriangleMesh, Ray(origin, direction): Ray) -> Option<([Vec3; 3], DVec3)> {
    let origin = mesh.center() + origin.as_dvec3() * mesh.scale();
    let ray = direction.as_dvec3() * mesh.scale();
    let mut closest = 1.0;
    let mut hit = None;
    // Two-sided Möller–Trumbore. This scan runs in a worker only on clicks.
    for &triangle in &mesh.triangles {
        let [a, b, c] = triangle.map(|p| p.as_dvec3());
        let ab = b - a;
        let ac = c - a;
        let p = ray.cross(ac);
        let determinant = ab.dot(p);
        if determinant == 0.0 {
            continue;
        }
        let from_a = origin - a;
        let u = from_a.dot(p) / determinant;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = from_a.cross(ab);
        let v = ray.dot(q) / determinant;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = ac.dot(q) / determinant;
        if (0.0..closest).contains(&t) {
            closest = t;
            hit = Some((triangle, a + ab * u + ac * v));
        }
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh_files;

    #[test]
    fn clicks_select_front_mesh_vertices_and_edges_in_source_units() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("two-layers.obj");
        // A 3-4-5 triangle over a larger triangle with the opposite winding.
        let data =
            "v 10 20 0\nv 16 20 0\nv 10 28 0\nv 10 20 3\nv 13 20 3\nv 10 24 3\nf 1 3 2\nf 4 5 6\n";
        std::fs::write(&file, data).unwrap();
        let mesh = mesh_files::obj(&file).unwrap();
        let pick_at = |x: f32, y: f32, tool, first| {
            let origin = mesh.normalized(Vec3::new(10.0 + x, 20.0 + y, 3.0));
            let ray = Ray(origin.with_z(2.0), -Vec3::Z * 4.0);
            pick(&mesh, tool, ray, 0.02, first)
        };
        let first = pick_at(2.94, 0.02, Tool::Vertices, None).unwrap();
        let Marks::FirstVertex { vertex, .. } = first.marks else {
            panic!()
        };
        assert_eq!(vertex, Vec3::new(13.0, 20.0, 3.0));
        let second = pick_at(0.01, 3.95, Tool::Vertices, Some(vertex)).unwrap();
        assert_eq!(second.text, "Vertex distance: 5 source units");
        assert_eq!(
            pick_at(1.0, 0.01, Tool::Edge, None).unwrap().text,
            "Triangle edge: 3 source units"
        );
        let angle_reference = |x, y| {
            let reading = pick_at(x, y, Tool::Angle, None).unwrap();
            let Marks::AngleReference(reference) = reading.marks else {
                panic!()
            };
            reference
        };
        let angle = Reading::angle(angle_reference(1.0, 0.01), angle_reference(0.01, 2.0));
        assert_eq!(angle.text, "Angle: 90°");
        assert_eq!(bounds(&mesh).text, "X 6 × Y 8 × Z 3 source units");
        assert!(pick_at(1.0, 1.0, Tool::Edge, None).is_err());
        assert!(pick_at(1.0, 1.0, Tool::Vertices, None).is_err());
        assert!(pick_at(7.0, 0.0, Tool::Vertices, None).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), data);
    }

    #[test]
    #[ignore = "requires formatlas-3mf-mesh on PATH"]
    fn measures_placed_build_in_declared_units() {
        let mesh =
            mesh_files::three_mf::open("tests/fixtures/component-build.3mf".as_ref()).unwrap();
        assert_eq!(bounds(&mesh).text, "X 12 × Y 3 × Z 4 cm");
    }
}
