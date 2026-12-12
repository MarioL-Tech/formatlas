use std::{io::Cursor, path::Path};

use glam::{DVec3, Vec3};

use crate::loaders::{LoadResult, Mesh, read_bounded};

const INPUT_LIMIT: u64 = 32 * 1024 * 1024;
const FACE_LIMIT: usize = 300_000;

pub fn stl(path: &Path) -> LoadResult<Mesh> {
    let mut input = Cursor::new(read_bounded(path, INPUT_LIMIT)?);
    let reader = stl_io::create_stl_reader(&mut input).map_err(|error| error.to_string())?;
    let mut triangles = Mesh::new();
    for triangle in reader {
        let triangle = triangle.map_err(|error| error.to_string())?;
        push(
            &mut triangles,
            triangle.vertices.map(|vertex| Vec3::from_array(vertex.0)),
        )?;
    }
    normalize(triangles)
}

pub fn obj(path: &Path) -> LoadResult<Mesh> {
    let mut input = Cursor::new(read_bounded(path, INPUT_LIMIT)?);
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
    normalize(triangles)
}

fn push(mesh: &mut Mesh, triangle: [Vec3; 3]) -> LoadResult<()> {
    if mesh.len() == FACE_LIMIT {
        return Err("This mesh exceeds the viewer's triangle limit.".into());
    }
    if !triangle.iter().all(|point| point.is_finite()) {
        return Err("The mesh has an invalid coordinate.".into());
    }
    mesh.push(triangle);
    Ok(())
}

fn normalize(mut mesh: Mesh) -> LoadResult<Mesh> {
    if mesh.is_empty() {
        return Err("No surface geometry was found.".into());
    }
    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = DVec3::splat(f64::NEG_INFINITY);
    for point in mesh.iter().flatten().map(|point| point.as_dvec3()) {
        min = min.min(point);
        max = max.max(point);
    }
    let span = max.distance(min);
    if span <= 0.0 {
        return Err("The mesh has no usable dimensions.".into());
    }
    let center = (max + min) * 0.5;
    for point in mesh.iter_mut().flatten() {
        *point = ((point.as_dvec3() - center) * (2.0 / span)).as_vec3();
    }
    Ok(mesh)
}

pub mod three_mf;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_ascii_and_binary_stl() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("triangle.stl");
        std::fs::write(&source, b"solid test\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 5 0 0\nvertex 0 8 0\nendloop\nendfacet\nendsolid test\n").unwrap();
        let expected = stl(&source).unwrap();
        assert_eq!(expected.len(), 1);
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
            "mtllib absent.mtl\nv 0 0 0\nv 4 0 0\nv 4 2 0\nv 0 2 0\nf 1 2 3 4\n",
        )
        .unwrap();
        let mesh = obj(&source).unwrap();
        assert_eq!(mesh.len(), 2);
        assert!(mesh.iter().flatten().all(|point| point.length() <= 1.001));
    }
}
