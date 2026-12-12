use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use crate::loaders::{LoadResult, run};

const MAGIC: &[u8] = b"formatlas-mesh-v3\n";
const TRIANGLE_LIMIT: usize = 2_000_000;
const VERTEX_LIMIT: usize = 3_000_000;
const VERTEX_BYTES: usize = 6 * size_of::<f32>();
const INDEX_BYTES: usize = size_of::<u32>();
const MAX_CACHE_BYTES: u64 =
    (VERTEX_LIMIT * VERTEX_BYTES + TRIANGLE_LIMIT * 3 * INDEX_BYTES + 128) as u64;

pub struct Geometry {
    pub vertices: Vec<[f32; 6]>,
    pub indices: Vec<u32>,
    pub description: &'static str,
}

pub fn open(path: &Path) -> LoadResult<Geometry> {
    let cache = cache_path();
    open_with_cache(path, cache.as_deref(), || {
        run("formatlas-step-mesh", &[], path)
    })
}

fn cache_path() -> Option<PathBuf> {
    let root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(root.join("formatlas").join("step-v3.cache"))
}

fn source_stamp(path: &Path) -> Option<String> {
    let meta = fs::File::open(path).ok()?.metadata().ok()?;
    // ctime also detects replacement and in-place changes with restored mtime.
    Some(format!(
        "{} {} {} {} {}\n",
        meta.dev(),
        meta.ino(),
        meta.len(),
        meta.ctime(),
        meta.ctime_nsec()
    ))
}

fn open_with_cache(
    path: &Path,
    cache: Option<&Path>,
    import: impl FnOnce() -> LoadResult<Vec<u8>>,
) -> LoadResult<Geometry> {
    let stamp = cache.and_then(|_| source_stamp(path));
    if let Some((cache, stamp)) = cache.zip(stamp.as_ref())
        && let Some(mesh) = read_cache(cache, stamp)
        && source_stamp(path).as_ref() == Some(stamp)
    {
        return Ok(mesh);
    }

    let bytes = import()?;
    // OCCT may write diagnostics before the header; cache only the mesh.
    let start = bytes
        .windows(MAGIC.len())
        .position(|window| window == MAGIC)
        .ok_or("No compatible STEP mesh received. Rebuild the Formatlas STEP helper.")?;
    let encoded = &bytes[start..];
    let mesh = decode(encoded)?;
    if let Some((cache, stamp)) = cache.zip(stamp.as_ref())
        && source_stamp(path).as_ref() == Some(stamp)
    {
        let _ = write_cache(cache, stamp, encoded);
    }
    Ok(mesh)
}

fn read_cache(path: &Path, stamp: &str) -> Option<Geometry> {
    let mut file = fs::File::open(path).ok()?;
    let mut header = vec![0; stamp.len()];
    file.read_exact(&mut header).ok()?;
    if header != stamp.as_bytes() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_CACHE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_CACHE_BYTES {
        return None;
    }
    decode(&bytes).ok()
}

fn write_cache(path: &Path, stamp: &str, encoded: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().expect("cache lives in a directory");
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(stamp.as_bytes())?;
    file.write_all(encoded)?;
    file.persist(path)?;
    Ok(())
}

fn decode(bytes: &[u8]) -> LoadResult<Geometry> {
    let body = bytes
        .strip_prefix(MAGIC)
        .ok_or("Invalid STEP mesh header.")?;
    let end = body
        .iter()
        .position(|&byte| byte == b'\n')
        .ok_or("Invalid STEP mesh header.")?;
    let (header, payload) = (&body[..end], &body[end + 1..]);
    let mut fields = str::from_utf8(header)
        .map_err(|_| "Invalid STEP mesh header.")?
        .split_ascii_whitespace();
    let mut count = || {
        fields
            .next()
            .and_then(|field| field.parse::<usize>().ok())
            .filter(|&value| value != 0)
            .ok_or("Invalid STEP mesh size.")
    };
    let triangles = count()?;
    let vertices = count()?;
    if triangles > TRIANGLE_LIMIT || vertices > VERTEX_LIMIT {
        return Err("This STEP mesh exceeds the viewer's mesh budget.".into());
    }
    let description = match (fields.next(), fields.next()) {
        (Some("detail"), None) => "STEP surfaces",
        (Some("preview"), None) => "STEP · Coarse preview",
        _ => return Err("Invalid STEP mesh quality.".into()),
    };
    let vertex_bytes = vertices * VERTEX_BYTES;
    if payload.len() != vertex_bytes + triangles * 3 * INDEX_BYTES {
        return Err("Unexpected STEP mesh data length.".into());
    }
    let (vertex_data, index_data) = payload.split_at(vertex_bytes);
    let vertices = vertex_data
        .chunks_exact(VERTEX_BYTES)
        .map(|bytes| {
            std::array::from_fn(|i| f32::from_le_bytes(bytes[i * 4..][..4].try_into().unwrap()))
        })
        .collect::<Vec<_>>();
    if vertices.iter().flatten().any(|value| !value.is_finite()) {
        return Err("Invalid STEP mesh vertex.".into());
    }
    let indices = index_data
        .chunks_exact(INDEX_BYTES)
        .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
        .collect::<Vec<_>>();
    if indices
        .iter()
        .any(|&index| index as usize >= vertices.len())
    {
        return Err("Invalid STEP mesh index.".into());
    }
    Ok(Geometry {
        vertices,
        indices,
        description,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    fn triangle() -> Vec<u8> {
        let mut bytes = b"formatlas-mesh-v3\n1 3 preview\n".to_vec();
        for [x, y] in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]] {
            for value in [x, y, 0.0, 0.0, 0.0, 1.0] {
                bytes.extend(value.to_le_bytes());
            }
        }
        for index in 0..3u32 {
            bytes.extend(index.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn decodes_indexed_mesh_and_rejects_bad_data() {
        let mut bytes = triangle();
        let mesh = decode(&bytes).unwrap();
        assert_eq!(mesh.vertices[1], [1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(mesh.indices, [0, 1, 2]);
        assert_eq!(mesh.description, "STEP · Coarse preview");
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        *bytes.last_mut().unwrap() = 0xff;
        assert!(decode(&bytes).is_err());
        let mut bytes = triangle();
        let start = b"formatlas-mesh-v3\n1 3 preview\n".len();
        bytes[start..][..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode(&bytes).is_err());
        for (triangles, vertices) in [(TRIANGLE_LIMIT + 1, 3), (1, VERTEX_LIMIT + 1)] {
            let header = format!("formatlas-mesh-v3\n{triangles} {vertices} detail\n");
            assert_eq!(
                decode(header.as_bytes()).err().unwrap(),
                "This STEP mesh exceeds the viewer's mesh budget."
            );
        }
    }

    #[test]
    fn cache_reuses_unchanged_sources_and_reimports_changed_or_invalid_data() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("model.step");
        let cache = dir.path().join("cache").join("step");
        fs::write(&source, "a").unwrap();
        let load = |import| open_with_cache(&source, Some(&cache), import).unwrap();
        let import = || Ok(triangle());
        load(import);
        open_with_cache(&source, Some(&cache), || panic!("cache miss")).unwrap();
        // Same size, new inode: cached geometry must not be used.
        let replacement = dir.path().join("replacement");
        fs::write(&replacement, "b").unwrap();
        fs::rename(replacement, &source).unwrap();
        let mut imports = 0;
        open_with_cache(&source, Some(&cache), || {
            imports += 1;
            import()
        })
        .unwrap();
        fs::write(&cache, "truncated").unwrap();
        open_with_cache(&source, Some(&cache), || {
            imports += 1;
            import()
        })
        .unwrap();
        assert_eq!(imports, 2);
    }

    #[test]
    #[ignore = "requires the native STEP helper on PATH"]
    fn opens_real_step_with_the_native_helper() {
        let path = fs::canonicalize("tests/fixtures/box.step").unwrap();
        let mesh = open_with_cache(&path, None, || run("formatlas-step-mesh", &[], &path)).unwrap();
        assert_eq!(mesh.description, "STEP surfaces");
        assert_eq!(mesh.indices.len(), 36);
        assert_eq!(mesh.vertices.len(), 24);
        let position = |index: u32| Vec3::from_slice(&mesh.vertices[index as usize][..3]);
        for triangle in mesh.indices.chunks_exact(3) {
            let (a, b, c) = (
                position(triangle[0]),
                position(triangle[1]),
                position(triangle[2]),
            );
            let normal = Vec3::from_slice(&mesh.vertices[triangle[0] as usize][3..]);
            assert!((b - a).cross(c - a).normalize().abs_diff_eq(normal, 1e-5));
        }
        let bounds = mesh
            .vertices
            .iter()
            .map(|v| Vec3::from_slice(&v[..3]))
            .fold(
                (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
                |(min, max), v| (min.min(v), max.max(v)),
            );
        assert!((bounds.0 + bounds.1).abs_diff_eq(Vec3::ZERO, 1e-5));
        assert!(
            (bounds.1 - bounds.0)
                .normalize()
                .abs_diff_eq(Vec3::new(20.0, 10.0, 6.0).normalize(), 1e-5)
        );
    }
}
