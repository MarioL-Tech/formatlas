use std::path::Path;

use glam::Vec3;

use crate::{
    loaders::{LoadResult, run},
    step::LengthUnit,
};

use super::{FACE_LIMIT, TriangleMesh};

pub fn open(path: &Path) -> LoadResult<TriangleMesh> {
    let bytes = run("formatlas-3mf-mesh", &[], path)?;
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> LoadResult<TriangleMesh> {
    let rest = bytes
        .strip_prefix(b"formatlas-3mf-v2\n")
        .ok_or("No compatible 3MF mesh received. Rebuild the Formatlas 3MF helper.")?;
    let mut fields = rest.splitn(3, |&byte| byte == b'\n');
    let (Some(unit), Some(count), Some(payload)) = (fields.next(), fields.next(), fields.next())
    else {
        return Err("Invalid 3MF mesh header.".into());
    };
    let unit = match unit {
        b"um" => LengthUnit::Micrometers,
        b"mm" => LengthUnit::Millimeters,
        b"cm" => LengthUnit::Centimeters,
        b"m" => LengthUnit::Meters,
        b"in" => LengthUnit::Inches,
        b"ft" => LengthUnit::Feet,
        _ => return Err("Invalid 3MF mesh unit.".into()),
    };
    let count = str::from_utf8(count)
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| (1..=FACE_LIMIT).contains(n))
        .ok_or("Invalid 3MF triangle count.")?;
    if payload.len() != count * 36 {
        return Err("Invalid 3MF triangle data length.".into());
    }
    let mut mesh = Vec::with_capacity(count);
    for triangle in payload.chunks_exact(36) {
        let points: [Vec3; 3] = std::array::from_fn(|point| {
            let indices = std::array::from_fn(|axis| {
                let i = point * 12 + axis * 4;
                f32::from_le_bytes(triangle[i..i + 4].try_into().unwrap())
            });
            Vec3::from_array(indices)
        });
        if points.iter().any(|point| !point.is_finite()) {
            return Err("Invalid 3MF vertex.".into());
        }
        mesh.push(points);
    }
    TriangleMesh::new(mesh, unit)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        io::{Read, Write},
    };

    use glam::DVec3;
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

    use super::*;

    const COMPONENT_BUILD: &str = "tests/fixtures/component-build.3mf";

    #[test]
    #[ignore = "requires formatlas-3mf-mesh on PATH"]
    fn reads_3mf_build_and_nested_component_transforms() {
        let mesh = open(Path::new(COMPONENT_BUILD)).unwrap();
        assert_eq!(mesh.unit, LengthUnit::Centimeters);
        assert_eq!(mesh.triangles.len(), 8);
        assert_eq!(mesh.min, DVec3::new(0., 4., 0.));
        assert_eq!(mesh.max, DVec3::new(12., 7., 4.));
        assert_eq!(mesh.scale(), 6.5);
    }

    #[test]
    #[ignore = "requires formatlas-3mf-mesh on PATH"]
    fn reads_model_units_and_applies_nested_scaling_before_computing_bounds() {
        let mut original = ZipArchive::new(File::open(COMPONENT_BUILD).unwrap()).unwrap();
        let temp = tempfile::tempdir().unwrap();
        for (unit, expected) in [
            (" unit=\"millimeter\"", LengthUnit::Millimeters),
            ("", LengthUnit::Millimeters),
            (" unit=\"micron\"", LengthUnit::Micrometers),
            (" unit=\"meter\"", LengthUnit::Meters),
            (" unit=\"inch\"", LengthUnit::Inches),
            (" unit=\"foot\"", LengthUnit::Feet),
        ] {
            let path = temp.path().join("scaled.3mf");
            let mut scaled = ZipWriter::new(File::create(&path).unwrap());
            for i in 0..original.len() {
                let mut entry = original.by_index(i).unwrap();
                scaled
                    .start_file(entry.name(), SimpleFileOptions::default())
                    .unwrap();
                if entry.name() == "3D/3dmodel.model" {
                    let mut model = String::new();
                    entry.read_to_string(&mut model).unwrap();
                    let model = model
                        .replace(" unit=\"centimeter\"", unit)
                        .replace("0 1 0 -1 0 0 0 0 1 12 0 0", "0 2 0 -3 0 0 0 0 0.5 12 0 0")
                        .replace("1 0 0 0 1 0 0 0 1 0 4 0", "2 0 0 0 3 0 0 0 4 5 4 -1");
                    scaled.write_all(model.as_bytes()).unwrap();
                } else {
                    std::io::copy(&mut entry, &mut scaled).unwrap();
                }
            }
            scaled.finish().unwrap();

            let mesh = open(&path).unwrap();
            assert_eq!(mesh.unit, expected);
            assert_eq!(mesh.triangles.len(), 8);
            assert_eq!(mesh.min, DVec3::new(5., 4., -1.));
            assert_eq!(mesh.max, DVec3::new(29., 16., 15.));
            assert_eq!(mesh.center(), DVec3::new(17., 10., 7.));
            assert_eq!(mesh.scale(), 244_f64.sqrt());
            for placed_vertex in [
                Vec3::new(5., 4., 15.),
                Vec3::new(29., 16., -1.),
                Vec3::new(11., 4., -1.),
                Vec3::new(29., 4., 7.),
            ] {
                assert!(mesh.triangles.iter().flatten().any(|&p| p == placed_vertex));
            }
        }
    }

    #[test]
    #[ignore = "requires formatlas-3mf-mesh on PATH"]
    fn optional_metadata_does_not_change_geometry_but_required_extensions_are_checked() {
        let fixtures = Path::new("tests/fixtures");
        let base = open(&fixtures.join("component-build.3mf")).unwrap();
        for name in ["metadata.3mf", "attribute.3mf"] {
            assert_eq!(open(&fixtures.join(name)).unwrap(), base);
        }
        assert!(
            open(&fixtures.join("required.3mf"))
                .unwrap_err()
                .contains("required extension")
        );
    }

    #[test]
    fn validates_triangle_payload() {
        let header = b"formatlas-3mf-v2\nmm\n1\n";
        let mut bytes = header.to_vec();
        for value in [0_f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
            bytes.extend(value.to_le_bytes());
        }
        let mesh = decode(&bytes).unwrap();
        assert_eq!(mesh.unit, LengthUnit::Millimeters);
        assert_eq!(mesh.triangles, vec![[Vec3::ZERO, Vec3::X, Vec3::Y]]);
        assert!(decode(b"formatlas-3mf-v1\n1\n").is_err());
        let mut bad_unit = bytes.clone();
        bad_unit[b"formatlas-3mf-v2\n".len()] = b'?';
        assert!(decode(&bad_unit).is_err());
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        let end = bytes.len();
        bytes[end - 4..].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert!(decode(&bytes).is_err());
    }
}
