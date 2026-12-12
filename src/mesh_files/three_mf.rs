use std::path::Path;

use glam::Vec3;

use crate::{
    loaders::{LoadResult, Mesh, run},
    mesh_files,
};

const TRIANGLE_LIMIT: usize = 3_000_000;

pub fn open(path: &Path) -> LoadResult<Mesh> {
    let bytes = run("formatlas-3mf-mesh", &[], path)?;
    mesh_files::normalize(decode(&bytes)?)
}

fn decode(bytes: &[u8]) -> LoadResult<Mesh> {
    let rest = bytes
        .strip_prefix(b"formatlas-3mf-v1\n")
        .ok_or("Invalid 3MF mesh header.")?;
    let end = rest
        .iter()
        .position(|&byte| byte == b'\n')
        .ok_or("Invalid 3MF mesh header.")?;
    let count = str::from_utf8(&rest[..end])
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| (1..=TRIANGLE_LIMIT).contains(n))
        .ok_or("Invalid 3MF triangle count.")?;
    let payload = &rest[end + 1..];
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
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires formatlas-3mf-mesh on PATH"]
    fn reads_3mf_build_and_nested_component_transforms() {
        let path = Path::new("tests/fixtures/component-build.3mf");
        let bytes = run("formatlas-3mf-mesh", &[], path).unwrap();
        let mesh = decode(&bytes).unwrap();
        assert_eq!(mesh.len(), 8);
        let (min, max) = mesh.iter().flatten().copied().fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(min, max), p| (min.min(p), max.max(p)),
        );
        assert_eq!(min, Vec3::new(0., 4., 0.));
        assert_eq!(max, Vec3::new(12., 7., 4.));
        assert_eq!(open(path).unwrap().len(), 8);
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
        let mut bytes = b"formatlas-3mf-v1\n1\n".to_vec();
        for value in [0_f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
            bytes.extend(value.to_le_bytes());
        }
        assert_eq!(
            decode(&bytes).unwrap(),
            vec![[Vec3::ZERO, Vec3::X, Vec3::Y]]
        );
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        let end = bytes.len();
        bytes[end - 4..].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert!(decode(&bytes).is_err());
    }
}
