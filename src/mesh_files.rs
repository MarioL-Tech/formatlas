use std::{
    fs::File,
    io::{BufReader, Cursor, Read, Seek},
    path::Path,
};

use glam::{DVec3, Vec3};

use crate::{
    loaders::{LoadResult, Mesh, read_bounded},
    step::LengthUnit,
};

const STL_INPUT_LIMIT: u64 = 192 * 1024 * 1024;
const OBJ_INPUT_LIMIT: u64 = 64 * 1024 * 1024;
const FACE_LIMIT: usize = 3_000_000;

/// Two-sided Möller–Trumbore. Returns the ray parameter in `[0, max_t)` and
/// the corresponding position on the triangle, all in the supplied space.
pub(crate) fn ray_triangle(
    origin: DVec3,
    direction: DVec3,
    [a, b, c]: [DVec3; 3],
    max_t: f64,
) -> Option<(f64, DVec3)> {
    let ab = b - a;
    let ac = c - a;
    let p = direction.cross(ac);
    let determinant = ab.dot(p);
    if determinant == 0.0 {
        return None;
    }
    let from_a = origin - a;
    let u = from_a.dot(p) / determinant;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = from_a.cross(ab);
    let v = direction.dot(q) / determinant;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = ac.dot(q) / determinant;
    (0.0..max_t).contains(&t).then(|| (t, a + ab * u + ac * v))
}

#[derive(Debug, PartialEq)]
pub struct TriangleMesh {
    /// Source coordinates, with any instance transforms already applied.
    pub triangles: Mesh,
    pub min: DVec3,
    pub max: DVec3,
    pub unit: LengthUnit,
}

impl TriangleMesh {
    fn new(triangles: Mesh, unit: LengthUnit) -> LoadResult<Self> {
        if triangles.is_empty() {
            return Err("No surface geometry was found.".into());
        }
        let mut min = DVec3::splat(f64::INFINITY);
        let mut max = DVec3::splat(f64::NEG_INFINITY);
        for point in triangles.iter().flatten().map(|point| point.as_dvec3()) {
            min = min.min(point);
            max = max.max(point);
        }
        if min == max {
            return Err("The mesh has no usable dimensions.".into());
        }
        Ok(Self {
            triangles,
            min,
            max,
            unit,
        })
    }

    pub fn normalized(&self, point: Vec3) -> Vec3 {
        ((point.as_dvec3() - self.center()) * self.scale().recip()).as_vec3()
    }

    pub fn center(&self) -> DVec3 {
        (self.max + self.min) * 0.5
    }

    /// Source units per normalized unit (half the bounding box diagonal).
    pub fn scale(&self) -> f64 {
        self.max.distance(self.min) * 0.5
    }
}

pub fn stl(path: &Path) -> LoadResult<TriangleMesh> {
    // At 50 bytes per triangle, a dense binary STL can be much larger than
    // an OBJ with the same triangle count. Read it without a second file-sized buffer.
    let mut input = File::open(path).map_err(|error| error.to_string())?;
    let length = input.metadata().map_err(|error| error.to_string())?.len();
    if length > STL_INPUT_LIMIT {
        return Err("This STL exceeds the viewer's 192 MiB input limit.".into());
    }
    // Check the declared binary count before decoding, using the same
    // exact-size discriminator as stl_io for headers that start with "solid".
    let mut header = [0; 84];
    if input.read_exact(&mut header).is_ok() {
        let declared = u32::from_le_bytes(header[80..].try_into().unwrap());
        if length == 84 + 50 * u64::from(declared) {
            return binary_stl(input, declared as usize);
        }
    }
    input.rewind().map_err(|error| error.to_string())?;
    let mut input = BufReader::new(input);
    let reader = stl_io::create_stl_reader(&mut input).map_err(|error| error.to_string())?;
    let mut triangles = Mesh::new();
    for triangle in reader {
        let triangle = triangle.map_err(|error| error.to_string())?;
        push(
            &mut triangles,
            triangle.vertices.map(|vertex| Vec3::from_array(vertex.0)),
        )?;
    }
    TriangleMesh::new(triangles, LengthUnit::Source)
}

fn binary_stl(mut input: impl Read, count: usize) -> LoadResult<TriangleMesh> {
    if count > FACE_LIMIT {
        return Err(triangle_limit_error());
    }
    let mut triangles = Mesh::with_capacity(count);
    let mut batch = vec![0_u8; 50 * count.min(1024)];
    while triangles.len() < count {
        batch.truncate(50 * (count - triangles.len()));
        input
            .read_exact(&mut batch)
            .map_err(|error| error.to_string())?;
        for record in batch.as_chunks::<50>().0 {
            // Skip the stored normal and attribute bytes, as in the
            // iterator path. Only the three ordered corners define the mesh.
            let point = |start: usize| {
                let f = |i: usize| f32::from_le_bytes(record[i..i + 4].try_into().unwrap());
                Vec3::new(f(start), f(start + 4), f(start + 8))
            };
            push(&mut triangles, [point(12), point(24), point(36)])?;
        }
    }
    TriangleMesh::new(triangles, LengthUnit::Source)
}

pub fn obj(path: &Path) -> LoadResult<TriangleMesh> {
    let bytes = read_bounded(path, OBJ_INPUT_LIMIT)?;
    check_obj_faces(&bytes)?;
    let mut input = Cursor::new(bytes);
    let options = tobj::LoadOptions {
        triangulate: true,
        single_index: true,
        ignore_points: true,
        ignore_lines: true,
    };
    // Load geometry only. Do not follow material or texture paths.
    let (objects, _) = tobj::load_obj_buf(&mut input, &options, |_| {
        Ok((Vec::new(), Default::default()))
    })
    .map_err(|error| error.to_string())?;
    let mut triangles = Mesh::new();
    for object in objects {
        for indices in object.mesh.indices.chunks_exact(3) {
            let mut triangle = [Vec3::ZERO; 3];
            for (point, &index) in triangle.iter_mut().zip(indices) {
                let i = (index as usize)
                    .checked_mul(3)
                    .ok_or("Invalid OBJ vertex index.")?;
                let coords = object
                    .mesh
                    .positions
                    .get(i..i + 3)
                    .ok_or("Invalid OBJ vertex index.")?;
                *point = Vec3::new(coords[0], coords[1], coords[2]);
            }
            push(&mut triangles, triangle)?;
        }
    }
    TriangleMesh::new(triangles, LengthUnit::Source)
}

fn check_obj_faces(bytes: &[u8]) -> LoadResult<()> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Only UTF-8 OBJ files are supported.")?;
    let mut triangles = 0;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if matches!(words.next(), Some("f" | "l")) {
            // tobj triangulates face and line statements with three or more
            // indices before returning anything to the caller.
            triangles += words.count().saturating_sub(2);
            if triangles > FACE_LIMIT {
                return Err(triangle_limit_error());
            }
        }
    }
    Ok(())
}

fn triangle_limit_error() -> String {
    format!("This mesh exceeds the viewer's {FACE_LIMIT}-triangle limit.")
}

fn push(mesh: &mut Mesh, triangle: [Vec3; 3]) -> LoadResult<()> {
    if mesh.len() == FACE_LIMIT {
        return Err(triangle_limit_error());
    }
    if !triangle.iter().all(|point| point.is_finite()) {
        return Err("The mesh has an invalid coordinate.".into());
    }
    mesh.push(triangle);
    Ok(())
}

pub mod gltf;
pub mod three_mf;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_an_stl_over_both_previous_limits() {
        use std::{io::BufWriter, iter};
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("large.stl");
        let triangle = stl_io::Triangle {
            normal: stl_io::Vector([0.0, 0.0, 1.0]),
            vertices: [[0.0; 3], [5.0, 0.0, 0.0], [0.0, 8.0, 0.0]].map(stl_io::Vector),
        };
        let count = 680_000;
        {
            let mut output = BufWriter::new(File::create(&source).unwrap());
            stl_io::write_stl(&mut output, iter::repeat_n(&triangle, count)).unwrap();
        }
        assert!(source.metadata().unwrap().len() > 32 * 1024 * 1024);
        assert_eq!(stl(&source).unwrap().triangles.len(), count);
    }

    #[test]
    fn binary_batches_keep_corner_order_and_check_the_partial_batch() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("batches.stl");
        let count = 1025_u32;
        let mut bytes = vec![0; 80];
        bytes[..6].copy_from_slice(b"solid ");
        bytes.extend(count.to_le_bytes());
        let mut expected = Vec::new();
        for i in 0..count {
            let x = i as f32 - 512.;
            let corners = [
                Vec3::new(x, -0.0, 0.125),
                Vec3::new(x + 0.25, -2., 1.),
                Vec3::new(x, 3., -4.),
            ];
            expected.push(corners);
            bytes.extend([0xff; 12]); // Stored normals do not define the geometry.
            for corner in corners {
                bytes.extend(corner.to_array().into_iter().flat_map(f32::to_le_bytes));
            }
            bytes.extend([0xaa, 0x55]);
        }
        std::fs::write(&source, &bytes).unwrap();
        let mesh = stl(&source).unwrap();
        assert_eq!(mesh.triangles, expected);
        assert_eq!(mesh.triangles[1024][0].y.to_bits(), (-0.0_f32).to_bits());
        assert_eq!(mesh.min, DVec3::new(-512., -2., -4.));
        assert_eq!(mesh.max, DVec3::new(512.25, 3., 1.));
        assert_eq!(mesh.unit, LengthUnit::Source);
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        let end = bytes.len();
        assert!(binary_stl(&bytes[84..end - 1], count as usize).is_err());
        bytes[end - 6..end - 2].copy_from_slice(&f32::NAN.to_le_bytes());
        std::fs::write(&source, bytes).unwrap();
        assert!(stl(&source).is_err());
    }

    #[test]
    fn rejects_an_over_budget_binary_stl_before_reading_triangles() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("oversized.stl");
        let count = (FACE_LIMIT + 1) as u32;
        let mut file = File::create(&source).unwrap();
        file.write_all(&[0; 80]).unwrap();
        file.write_all(&count.to_le_bytes()).unwrap();
        file.set_len(84 + u64::from(count) * 50).unwrap();
        assert_eq!(stl(&source).unwrap_err(), triangle_limit_error());
    }

    #[test]
    fn loads_ascii_and_binary_stl() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("triangle.stl");
        std::fs::write(&source, b"solid test\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 5 0 0\nvertex 0 8 0\nendloop\nendfacet\nendsolid test\n").unwrap();
        let expected = stl(&source).unwrap();
        assert_eq!(expected.unit, LengthUnit::Source);
        assert_eq!(expected.min, DVec3::ZERO);
        assert_eq!(expected.max, DVec3::new(5., 8., 0.));
        assert_eq!(
            expected.triangles,
            vec![[Vec3::ZERO, Vec3::new(5., 0., 0.), Vec3::new(0., 8., 0.)]]
        );
        let triangle = stl_io::Triangle {
            normal: stl_io::Vector([0.0, 0.0, 1.0]),
            vertices: [[0.0; 3], [5.0, 0.0, 0.0], [0.0, 8.0, 0.0]].map(stl_io::Vector),
        };
        let mut output = std::fs::File::create(&source).unwrap();
        stl_io::write_stl(&mut output, [triangle].iter()).unwrap();
        assert_eq!(stl(&source).unwrap(), expected);
    }

    #[test]
    fn loads_and_triangulates_obj_without_loading_material_files() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("quad.obj");
        std::fs::write(
            &source,
            "mtllib absent.mtl\nv 10 -4 5\nv 16 -4 5\nv 16 4 5\nv 10 4 5\nf 1 2 3 4\n",
        )
        .unwrap();
        let mesh = obj(&source).unwrap();
        assert_eq!(mesh.triangles.len(), 2);
        assert_eq!(mesh.unit, LengthUnit::Source);
        assert_eq!(mesh.min, DVec3::new(10., -4., 5.));
        assert_eq!(mesh.max, DVec3::new(16., 4., 5.));
        assert_eq!(mesh.center(), DVec3::new(13., 0., 5.));
        assert_eq!(mesh.scale(), 5.);
        for (x, y) in [(10., -4.), (16., -4.), (16., 4.), (10., 4.)] {
            let raw = Vec3::new(x, y, 5.);
            assert!(mesh.triangles.iter().flatten().any(|&point| point == raw));
            let normalized = Vec3::new((x - 13.) / 5., y / 5., 0.);
            assert!(mesh.normalized(raw).abs_diff_eq(normalized, 1e-6));
        }
    }
}
