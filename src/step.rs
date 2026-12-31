use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::loaders::{LoadResult, run_with_stdin, source_stamp};

mod components;
pub use components::Component;
pub(crate) use components::ComponentStyle;

const MAGIC: &[u8] = b"formatlas-mesh-v4\n";
const COLORS: &[u8] = b"formatlas-colors-v1\n";
const TRIANGLE_LIMIT: usize = 3_000_000;
const VERTEX_LIMIT: usize = 4_500_000;
const VERTEX_BYTES: usize = 6 * size_of::<f32>();
const BLOCK_BYTES: usize = 384 * 1024;
const VERTEX_BLOCK: usize = BLOCK_BYTES / VERTEX_BYTES;
const COLOR_BLOCK: usize = BLOCK_BYTES / 4;
const INDEX_BYTES: usize = size_of::<u32>();
const MAX_CACHE_BYTES: u64 = (VERTEX_LIMIT * (VERTEX_BYTES + 4)
    + TRIANGLE_LIMIT * 3 * INDEX_BYTES
    + 128
    + COLORS.len()
    + components::MAX_BYTES) as u64;
const CACHE_BUDGET: u64 = 512 * 1024 * 1024;
const CACHE_ENTRIES: usize = 16;
// v7 can omit the tree and occurrence colors above 4,096 rows.
const CACHE_PREFIX: &str = "step-v8-";

pub struct Geometry {
    pub vertices: Vec<[f32; 6]>,
    /// Optional per-vertex sRGB. Zero alpha denotes an unstyled face, not transparency.
    pub colors: Vec<[u8; 4]>,
    /// Normalized display limits for the cutaway slider, never for dimensions.
    pub display_bounds: [glam::Vec3; 2],
    pub indices: Vec<u32>,
    pub coarse: bool,
    pub units_per_normalized: f64,
    pub length_unit: LengthUnit,
    pub measure_source: Option<MeasureSource>,
    pub components: Vec<Component>,
}

#[derive(Clone)]
pub struct MeasureSource {
    pub path: PathBuf,
    pub format: Format,
    pub scale: f64,
    stamp: String,
}

impl MeasureSource {
    pub fn verify(&self) -> LoadResult<()> {
        if source_stamp(&self.path).as_ref() != Some(&self.stamp) {
            return Err("The CAD file changed. Reopen it before measuring.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LengthUnit {
    Micrometers,
    Millimeters,
    Centimeters,
    Meters,
    Inches,
    Feet,
    Source,
}

impl LengthUnit {
    pub fn label(self) -> &'static str {
        match self {
            Self::Micrometers => "µm",
            Self::Millimeters => "mm",
            Self::Centimeters => "cm",
            Self::Meters => "m",
            Self::Inches => "in",
            Self::Feet => "ft",
            Self::Source => "source units",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Step,
    Iges,
    Brep,
    FreeCad,
}

impl Format {
    pub fn options(self) -> &'static [&'static str] {
        match self {
            Self::Step => &[],
            Self::Iges => &["--iges"],
            Self::Brep => &["--brep"],
            Self::FreeCad => &["--freecad"],
        }
    }

    pub fn label(self, coarse: bool) -> &'static str {
        match (self, coarse) {
            (Self::Step, false) => "STEP surfaces",
            (Self::Step, true) => "STEP · Coarse preview",
            (Self::Iges, false) => "IGES surfaces",
            (Self::Iges, true) => "IGES · Coarse preview",
            (Self::Brep, false) => "BREP surfaces",
            (Self::Brep, true) => "BREP · Coarse preview",
            (Self::FreeCad, false) => "FreeCAD · Saved shape preview",
            (Self::FreeCad, true) => "FreeCAD · Coarse saved shape preview",
        }
    }
}

#[cfg(test)]
pub fn open(path: &Path, format: Format) -> LoadResult<Geometry> {
    let (reader, _tab) = std::io::pipe().map_err(|error| error.to_string())?;
    open_tab(path, format, reader.into())
}

pub fn open_tab(path: &Path, format: Format, stdin: std::process::Stdio) -> LoadResult<Geometry> {
    let import = |path: &Path| {
        let mut options = vec!["--watch"];
        options.extend_from_slice(format.options());
        run_with_stdin("formatlas-step-mesh", &options, path, stdin)
    };
    if format == Format::FreeCad {
        // The helper sees numbered saved BREPs and rigid placements, not
        // the document. No CAD measurement source or STEP cache entry.
        let (dir, names) = crate::freecad::saved_breps(path)?;
        let mut mesh = decode(&import(dir.path())?)?;
        if mesh.components.len() != names.len() + 1 {
            return Err("Incomplete FreeCAD component table.".into());
        }
        for (i, (row, name)) in mesh.components[1..].iter_mut().zip(names).enumerate() {
            if row.depth != 1 || row.name != i.to_string() {
                return Err("Unexpected FreeCAD component order.".into());
            }
            row.name = name;
        }
        if mesh.components.len() == 2 {
            mesh.components.clear();
        }
        return Ok(mesh);
    }
    // Keep the existing STEP cache scoped to STEP. A hard-linked file can
    // have aliases with different extensions and must not bypass parsing.
    let cache = if format == Format::Step {
        cache_dir()
    } else {
        None
    };
    let before = source_stamp(path);
    let mut mesh = open_with_cache(path, cache.as_deref(), || import(path))?;
    if let Some(stamp) = before.filter(|stamp| source_stamp(path).as_ref() == Some(stamp)) {
        mesh.measure_source = Some(MeasureSource {
            path: std::path::absolute(path).map_err(|error| error.to_string())?,
            format,
            scale: mesh.units_per_normalized,
            stamp,
        });
    }
    Ok(mesh)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Preview {
    Alibre,
    Catia,
    Inventor,
    InventorAssembly,
    Nx,
    Fusion,
    SolidCraft,
    SolidWorks,
}

impl Preview {
    pub fn label(self, coarse: bool) -> &'static str {
        match (self, coarse) {
            (Self::Alibre, false) => "Alibre · Experimental saved solid preview",
            (Self::Alibre, true) => "Alibre · Experimental saved solid preview (coarse)",
            (Self::Catia, _) => "CATIA · One saved mesh · Not a solid",
            (Self::Inventor, false) => "Inventor · Experimental conversion · Geometry only",
            (Self::Inventor, true) => "Inventor · Experimental conversion (coarse) · Geometry only",
            (Self::InventorAssembly, _) => "Inventor · Saved assembly mesh · Not live parts",
            (Self::Nx, _) => "NX · Saved display mesh · Not a solid",
            (Self::Fusion, false) => "Fusion · Experimental conversion · Hidden bodies may appear",
            (Self::Fusion, true) => {
                "Fusion · Experimental conversion (coarse) · Hidden bodies may appear"
            }
            (Self::SolidCraft, false) => "SolidCraft · Experimental saved cache preview",
            (Self::SolidCraft, true) => "SolidCraft · Experimental saved cache preview (coarse)",
            (Self::SolidWorks, false) => "SOLIDWORKS · Experimental saved solid preview",
            (Self::SolidWorks, true) => "SOLIDWORKS · Experimental saved solid preview (coarse)",
        }
    }
}

// A conversion is neither the original CAD geometry nor a cacheable STEP file.
pub fn converted(path: &Path, stdin: std::process::Stdio) -> LoadResult<Geometry> {
    open_with_cache(path, None, || {
        run_with_stdin("formatlas-cad-preview", &["--watch"], path, stdin)
    })
}

fn cache_dir() -> Option<PathBuf> {
    let root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(root.join("formatlas"))
}

fn cache_entry(dir: &Path, stamp: &str) -> PathBuf {
    let key = stamp.trim_end().replace(' ', "-");
    dir.join(format!("{CACHE_PREFIX}{key}.cache"))
}

fn open_with_cache(
    path: &Path,
    cache: Option<&Path>,
    import: impl FnOnce() -> LoadResult<Vec<u8>>,
) -> LoadResult<Geometry> {
    let stamp = cache.and_then(|_| source_stamp(path));
    if let Some((cache, stamp)) = cache.zip(stamp.as_ref())
        && let Some(mesh) = read_cache(&cache_entry(cache, stamp), stamp)
        && source_stamp(path).as_ref() == Some(stamp)
    {
        return Ok(mesh);
    }

    let bytes = import()?;
    // OCCT may write diagnostics before the header; cache only the mesh.
    let start = bytes
        .windows(MAGIC.len())
        .position(|window| window == MAGIC)
        .ok_or("No compatible CAD mesh received. Rebuild the Formatlas Open Cascade helper.")?;
    let encoded = &bytes[start..];
    let mesh = decode(encoded)?;
    if let Some((cache, stamp)) = cache.zip(stamp.as_ref())
        && source_stamp(path).as_ref() == Some(stamp)
    {
        let _ = store_cache(cache, stamp, encoded, CACHE_BUDGET, CACHE_ENTRIES);
    }
    Ok(mesh)
}

fn read_cache(path: &Path, stamp: &str) -> Option<Geometry> {
    let mut file = File::open(path).ok()?;
    let mut header = vec![0; stamp.len()];
    file.read_exact(&mut header).ok()?;
    if header != stamp.as_bytes() {
        return None;
    }
    let len = file
        .metadata()
        .ok()?
        .len()
        .checked_sub(stamp.len() as u64)?;
    if len > MAX_CACHE_BYTES {
        return None;
    }
    let mesh = decode_stream(BufReader::new(&file), len as usize).ok()?;
    // Use the opened file, not its path, in case another process replaces it.
    let _ = file.set_modified(SystemTime::now());
    Some(mesh)
}

fn store_cache(
    dir: &Path,
    stamp: &str,
    encoded: &[u8],
    budget: u64,
    limit: usize,
) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    // Serialize writes and eviction across windows, including older versions.
    // Reads don't need a lock: replacement is atomic and an open file remains readable after eviction.
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("step-v3.lock"))?;
    lock.lock()?;
    let path = cache_entry(dir, stamp);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(stamp.as_bytes())?;
    file.write_all(encoded)?;
    file.persist(&path)?;
    evict_cache(dir, &path, budget, limit)
}

fn evict_cache(dir: &Path, newest: &Path, budget: u64, limit: usize) -> std::io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_name().to_str().is_some_and(|name| {
                // Older meshes lack scale, assembly metadata or colors. Evict but never read them.
                name == "step-v3.cache"
                    || (name.starts_with(CACHE_PREFIX)
                        || name.starts_with("step-v7-")
                        || name.starts_with("step-v6-")
                        || name.starts_with("step-v5-")
                        || name.starts_with("step-v4-")
                        || name.starts_with("step-v3-"))
                        && name.ends_with(".cache")
            }) && entry.file_type().is_ok_and(|kind| kind.is_file())
        })
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            let path = entry.path();
            Some((
                path == newest,
                meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                path,
                meta.len(),
            ))
        })
        .collect();
    // Keep the new entry over equally recent ones on coarse-timestamp filesystems.
    entries.sort_unstable();
    let mut total: u64 = entries.iter().map(|entry| entry.3).sum();
    let mut count = entries.len();
    for (_, _, path, size) in entries {
        if total <= budget && count <= limit {
            break;
        }
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        total -= size;
        count -= 1;
    }
    Ok(())
}

pub(crate) fn decode(bytes: &[u8]) -> LoadResult<Geometry> {
    decode_stream(bytes, bytes.len())
}

// Read the large arrays directly into their final storage. On a cache hit
// this avoids keeping a second, serialized mesh alive during validation.
fn decode_stream(mut input: impl BufRead, len: usize) -> LoadResult<Geometry> {
    const SIZE_ERROR: &str = "Unexpected STEP mesh data length.";
    let mut magic = [0; MAGIC.len()];
    input.read_exact(&mut magic).map_err(|_| SIZE_ERROR)?;
    let mut header = Vec::new();
    input
        .by_ref()
        .take(128)
        .read_until(b'\n', &mut header)
        .map_err(|_| SIZE_ERROR)?;
    if magic != MAGIC || header.last() != Some(&b'\n') {
        return Err("Invalid STEP mesh header.".into());
    }
    let mut fields = str::from_utf8(&header)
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
    let coarse = match fields.next() {
        Some("detail") => false,
        Some("preview") => true,
        _ => return Err("Invalid STEP mesh quality.".into()),
    };
    let length_unit = match fields.next() {
        Some("mm") => LengthUnit::Millimeters,
        Some("source") => LengthUnit::Source,
        _ => return Err("Invalid STEP mesh length unit.".into()),
    };
    let units_per_normalized = fields
        .next()
        .and_then(|field| field.parse::<f64>().ok())
        .filter(|&value| value.is_finite() && value > 0.0 && fields.next().is_none())
        .ok_or("Invalid STEP mesh length scale.")?;
    let tail = len
        .checked_sub(
            MAGIC.len() + header.len() + vertices * VERTEX_BYTES + triangles * 3 * INDEX_BYTES,
        )
        .filter(|&n| n <= COLORS.len() + vertices * 4 + components::MAX_BYTES)
        .ok_or(SIZE_ERROR)?;
    let mut vertex_data = vec![[0.0_f32; 6]; vertices];
    let mut indices = vec![0_u32; triangles * 3];
    // Scan each block while hot. Accumulate in file order across blocks
    // and report invalid vertices only after checking the optional tables.
    let mut valid = glam::BVec4A::TRUE;
    let mut low = glam::Vec4::INFINITY;
    let mut high = -low;
    for block in vertex_data.chunks_mut(VERTEX_BLOCK) {
        input
            .read_exact(bytemuck::cast_slice_mut(block))
            .map_err(|_| SIZE_ERROR)?;
        #[cfg(target_endian = "big")]
        for value in block.iter_mut().flatten() {
            *value = f32::from_bits(value.to_bits().swap_bytes());
        }
        for vertex in block {
            // Overlapping loads include all six position and normal lanes.
            let point = glam::Vec4::from_slice(vertex);
            let tail = glam::Vec4::from_slice(&vertex[2..]);
            valid &= point.is_finite_mask() & tail.is_finite_mask();
            low = low.min(point);
            high = high.max(point);
        }
    }
    input
        .read_exact(bytemuck::cast_slice_mut(&mut indices))
        .map_err(|_| SIZE_ERROR)?;
    #[cfg(target_endian = "big")]
    for index in &mut indices {
        *index = index.swap_bytes();
    }
    // The component table can also start here. Keep its prefix when
    // there is no color block, even with a one-byte input buffer.
    let mut table = vec![0; tail.min(COLORS.len())];
    input.read_exact(&mut table).map_err(|_| SIZE_ERROR)?;
    let (colors, remaining) = if table == COLORS {
        let remaining = tail
            .checked_sub(COLORS.len() + vertices * 4)
            .ok_or("Incomplete STEP colors.")?;
        let mut colors = vec![[0_u8; 4]; vertices];
        let mut invalid = false;
        for block in colors.chunks_mut(COLOR_BLOCK) {
            input
                .read_exact(bytemuck::cast_slice_mut(block))
                .map_err(|_| SIZE_ERROR)?;
            // Put alpha in the high byte on every host. Only zero (no
            // style) and opaque RGBA are valid. Reduce while the block is
            // hot, but let a short read in a later block take precedence.
            invalid |= block.iter().fold(false, |bad, &rgba| {
                bad | (1..0xff00_0000).contains(&u32::from_le_bytes(rgba))
            });
        }
        if invalid {
            return Err("Invalid STEP color.".into());
        }
        table.clear();
        (colors, remaining)
    } else {
        (Vec::new(), tail)
    };
    if remaining > components::MAX_BYTES {
        return Err(SIZE_ERROR.into());
    }
    let limit = remaining + 1 - table.len();
    table.reserve_exact(limit);
    input
        .take(limit as u64)
        .read_to_end(&mut table)
        .map_err(|_| SIZE_ERROR)?;
    if table.len() != remaining {
        return Err(SIZE_ERROR.into());
    }
    let components = components::decode(&table, triangles * 3)?;
    let vertices = vertex_data;
    if !valid.all() {
        return Err("Invalid STEP mesh vertex.".into());
    }
    // Reduce once rather than branching on each index in a valid mesh.
    if indices
        .iter()
        .copied()
        .max()
        .is_some_and(|index| index as usize >= vertices.len())
    {
        return Err("Invalid STEP mesh index.".into());
    }
    if !colors.is_empty()
        && indices.chunks_exact(3).any(|t| {
            let a = colors[t[0] as usize];
            colors[t[1] as usize] != a || colors[t[2] as usize] != a
        })
    {
        return Err("Inconsistent STEP face colors.".into());
    }
    Ok(Geometry {
        vertices,
        colors,
        display_bounds: [low.truncate(), high.truncate()],
        indices,
        coarse,
        units_per_normalized,
        length_unit,
        measure_source: None,
        components,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loaders::run;
    use glam::Vec3;

    const TEST_HEADER: &[u8] = b"formatlas-mesh-v4\n1 3 preview mm 12.5\n";

    fn triangle() -> Vec<u8> {
        let mut bytes = TEST_HEADER.to_vec();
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
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn native_output_spans_blocks_and_ends_before_the_component_table() {
        let (dir, _) = crate::freecad::saved_breps(Path::new("tests/fixtures/box.FCStd")).unwrap();
        let path = dir.path();
        // 101 identical boxes: 58,176 vertex bytes then 14,544 index bytes.
        // The second 32 KiB boundary falls inside the indices.
        for i in 1..101 {
            fs::copy(path.join("0.brp"), path.join(format!("{i}.brp"))).unwrap();
        }
        fs::write(
            path.join("placements"),
            format!("101\n{}", "1 0 0 0 0 0 0 1\n".repeat(101)),
        )
        .unwrap();
        let data = run("formatlas-step-mesh", &["--freecad"], path).unwrap();
        let mesh = decode(&data).unwrap();
        assert_eq!(mesh.components.len(), 102);
        assert_eq!(mesh.vertices.len(), 101 * 24);
        assert_eq!(mesh.indices.len(), 101 * 36);
        for (i, row) in mesh.components[1..].iter().enumerate() {
            assert_eq!(row.name, i.to_string());
            assert_eq!(row.indices, i * 36..(i + 1) * 36);
            assert_eq!(&mesh.vertices[i * 24..(i + 1) * 24], &mesh.vertices[..24]);
            for (j, &index) in mesh.indices[row.indices.clone()].iter().enumerate() {
                assert_eq!(index, mesh.indices[j] + (i * 24) as u32);
            }
        }
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn maps_nested_occurrences_to_placed_triangle_ranges_and_rejects_broken_links() {
        let path = Path::new("tests/fixtures/nested.step");
        let bytes = fs::read(path).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let load = || {
            open_with_cache(path, Some(dir.path()), || {
                run("formatlas-step-mesh", &[], path)
            })
        };
        let mesh = load().unwrap();
        let cached = open_with_cache(path, Some(dir.path()), || panic!("cache miss")).unwrap();
        for mesh in [&mesh, &cached] {
            let rows = &mesh.components;
            assert_eq!(rows.len(), 7);
            assert_eq!(rows[0].name, "Frame");
            assert_eq!(rows[1].name, "Left / Pair");
            assert_eq!(rows[4].name, "Right / Pair");
            assert_eq!(rows[1].indices, 0..72);
            assert_eq!(rows[4].indices, 72..144);
            for (i, min, max) in [
                (2, [0., 0., 0.], [8., 3., 2.]),
                (3, [11., 0., 4.], [14., 8., 6.]),
                (5, [22., 17., 10.], [30., 20., 12.]),
                (6, [16., 12., 14.], [19., 20., 16.]),
            ] {
                assert_eq!(rows[i].depth, 2);
                assert_eq!(rows[i].indices.len(), 36);
                let mut low = Vec3::splat(f32::INFINITY);
                let mut high = Vec3::splat(f32::NEG_INFINITY);
                let mut corners = std::collections::HashSet::new();
                for &index in &mesh.indices[rows[i].indices.clone()] {
                    let [x, y, z, ..] = mesh.vertices[index as usize];
                    let p = Vec3::new(x, y, z) * mesh.units_per_normalized as f32
                        + Vec3::new(15., 10., 8.);
                    low = low.min(p);
                    high = high.max(p);
                    assert!(p.abs_diff_eq(p.round(), 1e-5));
                    corners.insert(p.round().as_ivec3());
                }
                assert!(low.abs_diff_eq(min.into(), 1e-5));
                assert!(high.abs_diff_eq(max.into(), 1e-5));
                assert_eq!(corners.len(), 8);
            }
        }
        let broken = dir.path().join("broken.step");
        fs::write(
            &broken,
            std::str::from_utf8(&bytes)
                .unwrap()
                .replace("'Right','',#5,#31,", "'Right','',#5,#999999,"),
        )
        .unwrap();
        assert!(
            run("formatlas-step-mesh", &[], &broken)
                .unwrap_err()
                .contains("unresolved references")
        );
        for (marker, reason) in [
            (
                "#415 = EXTERNAL_SOURCE(IDENTIFIER('linked-Block.stp'));",
                "External STEP",
            ),
            (
                "#415 = INVISIBILITY((#416));\n#416 = STYLED_ITEM('color',(),#64);",
                "visibility",
            ),
        ] {
            let variant = std::str::from_utf8(&bytes)
                .unwrap()
                .replace("ENDSEC;\nEND-ISO", &format!("{marker}\nENDSEC;\nEND-ISO"));
            fs::write(&broken, variant).unwrap();
            let error = run("formatlas-step-mesh", &[], &broken).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    // The four nested leaves share solid #64. Face #387 is its local +Z cap.
    const FILLS: &str = "
#415 = COLOUR_RGB('',0.2,0.6,0.8);
#416 = FILL_AREA_STYLE_COLOUR('',#415);
#417 = FILL_AREA_STYLE('',(#416));
#418 = SURFACE_STYLE_FILL_AREA(#417);
#419 = SURFACE_SIDE_STYLE('',(#418));
#420 = SURFACE_STYLE_USAGE(.BOTH.,#419);
#421 = PRESENTATION_STYLE_ASSIGNMENT((#420));
#422 = STYLED_ITEM('',(#421),#64);
#423 = COLOUR_RGB('',1.,0.,0.);
#424 = FILL_AREA_STYLE_COLOUR('',#423);
#425 = FILL_AREA_STYLE('',(#424));
#426 = SURFACE_STYLE_FILL_AREA(#425);
#427 = SURFACE_SIDE_STYLE('',(#426));
#428 = SURFACE_STYLE_USAGE(.BOTH.,#427);
#429 = PRESENTATION_STYLE_ASSIGNMENT((#428));
#430 = OVER_RIDING_STYLED_ITEM('',(#429),#387,#422);
#431 = MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',(#430,#422),#394);
#432 = STYLED_ITEM('',(#421),#63);
#433 = MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',(#432),#394);
";

    fn styled_step(path: &Path, styles: &str) -> Geometry {
        let base = include_str!("../tests/fixtures/nested.step");
        let file = base.replace("ENDSEC;\nEND-ISO", &format!("{styles}ENDSEC;\nEND-ISO"));
        fs::write(path, file).unwrap();
        open_with_cache(path, path.parent(), || {
            run("formatlas-step-mesh", &[], path)
        })
        .unwrap()
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn step_fill_and_face_override_follow_all_placed_copies_and_cache() {
        let styles = FILLS;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("colors.step");
        let load = |styles: &str| styled_step(&path, styles);
        let plain = load("");
        let mesh = load(styles);
        let cached = open_with_cache(&path, Some(dir.path()), || panic!("cache miss")).unwrap();
        assert_eq!(mesh.vertices, plain.vertices);
        assert_eq!(mesh.indices, plain.indices);
        assert_eq!(mesh.colors, cached.colors);
        assert_eq!(mesh.colors.len(), 96);
        for i in [2, 3, 5, 6] {
            let style = cached.component_style(i).unwrap();
            assert_eq!(style.triangles, 12);
            assert_eq!(style.srgb, "Mixed");
            let mut caps = 0;
            for &index in &cached.indices[cached.components[i].indices.clone()] {
                let expected = if cached.vertices[index as usize][5] > 0.99 {
                    caps += 1;
                    [255, 0, 0, 255]
                } else {
                    [51, 153, 204, 255]
                };
                assert_eq!(cached.colors[index as usize], expected);
            }
            assert_eq!(caps, 6);
        }
        for invalid in [
            styles.replace(".BOTH.", ".POSITIVE."),
            styles.replace("1.,0.,0.", "1.5,0.,0."),
            styles.replace("#387,#422", "#387,#430"),
            styles.replace("(#430,#422)", "(#422,#422)"),
            styles.replace("(#420)", "(#420,#428)"),
            styles.replace("(#421),#63", "(#429),#63"),
            styles.replace("(#421),#63", "(#421),#36"),
        ] {
            let mesh = load(&invalid);
            assert!(mesh.colors.is_empty());
            assert_eq!(mesh.vertices, plain.vertices);
            assert_eq!(mesh.indices, plain.indices);
        }
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn step_context_colors_follow_a_local_link_through_both_parent_placements() {
        // #408 identifies Turned in Pair. #41 is its placement axis.
        let context = "
#434 = SHAPE_DEFINITION_REPRESENTATION(#408,#435);
#435 = SHAPE_REPRESENTATION('',(#41),#394);
#436 = PRESENTATION_STYLE_BY_CONTEXT((#437),#435);
#437 = SURFACE_STYLE_USAGE(.BOTH.,#438);
#438 = SURFACE_SIDE_STYLE('',(#439));
#439 = SURFACE_STYLE_FILL_AREA(#440);
#440 = FILL_AREA_STYLE('',(#441));
#441 = FILL_AREA_STYLE_COLOUR('',#442);
#442 = COLOUR_RGB('',0.4,0.2,0.8);
#443 = OVER_RIDING_STYLED_ITEM('',(#436),#64,#422);
#444 = MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',(#443),#394);
";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("context.step");
        let load = |s: &str| styled_step(&path, &format!("{s}{FILLS}"));
        let mesh = load(context);
        let cached = open_with_cache(&path, path.parent(), || panic!("cache miss")).unwrap();
        assert_eq!(mesh.colors, cached.colors);
        assert_eq!(mesh.colors.len(), 96);
        for i in [2, 3, 5, 6] {
            for &index in &mesh.indices[mesh.components[i].indices.clone()] {
                let expected = if mesh.vertices[index as usize][5] > 0.99 {
                    [255, 0, 0, 255]
                } else if i == 3 || i == 6 {
                    [102, 51, 204, 255]
                } else {
                    [51, 153, 204, 255]
                };
                assert_eq!(mesh.colors[index as usize], expected);
            }
        }
        for invalid in [
            context.replace("#408,#435", "#402,#435"),
            context.replace("(#41),#394", "(#37),#394"),
            context.replace("#64,#422", "#64,#430"),
            context.replace("#64,#422", "#387,#422"),
            context.replace("(#41),#394", "(#41),#45"),
            format!("{context}#445 = SHAPE_DEFINITION_REPRESENTATION(#402,#435);\n"),
        ] {
            let fallback = load(&invalid);
            assert!(fallback.colors.is_empty());
            assert_eq!(mesh.vertices, fallback.vertices);
            assert_eq!(mesh.indices, fallback.indices);
        }
    }

    #[test]
    fn decodes_indexed_mesh_and_rejects_bad_data() {
        let mut bytes = triangle();
        let mesh = decode(&bytes).unwrap();
        assert_eq!(mesh.vertices[1], [1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(mesh.indices, [0, 1, 2]);
        assert!(mesh.coarse);
        assert_eq!(mesh.length_unit, LengthUnit::Millimeters);
        assert_eq!(mesh.units_per_normalized, 12.5);
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        *bytes.last_mut().unwrap() = 0xff;
        assert!(decode(&bytes).is_err());
        let mut bytes = triangle();
        let start = TEST_HEADER.len();
        bytes[start..][..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode(&bytes).is_err());
        for (triangles, vertices) in [(TRIANGLE_LIMIT + 1, 3), (1, VERTEX_LIMIT + 1)] {
            let header = format!("formatlas-mesh-v4\n{triangles} {vertices} detail mm 1\n");
            assert_eq!(
                decode(header.as_bytes()).err().unwrap(),
                "This STEP mesh exceeds the viewer's mesh budget."
            );
        }
    }

    #[test]
    fn mesh_validation_checks_every_lane_but_bounds_only_use_xyz() {
        let mut bytes = triangle();
        for i in 0..18 {
            let start = TEST_HEADER.len() + i * 4;
            let old = bytes[start..start + 4].to_vec();
            for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
                bytes[start..start + 4].copy_from_slice(&bad.to_le_bytes());
                assert_eq!(decode(&bytes).err().unwrap(), "Invalid STEP mesh vertex.");
            }
            if i % 6 >= 3 {
                bytes[start..start + 4].copy_from_slice(&f32::MAX.to_le_bytes());
            } else {
                bytes[start..start + 4].copy_from_slice(&old);
            }
        }
        let mesh = decode(&bytes).unwrap();
        assert_eq!(mesh.display_bounds, [Vec3::ZERO, Vec3::new(1., 1., 0.)]);
        assert_eq!(mesh.vertices[2][3..], [f32::MAX; 3]);
    }

    #[test]
    fn vertex_blocks_share_bounds_and_keep_earlier_errors() {
        let count = VERTEX_BLOCK + 1;
        let mut bytes = format!("formatlas-mesh-v4\n1 {count} detail mm 1\n").into_bytes();
        let start = bytes.len();
        bytes.resize(start + count * VERTEX_BYTES, 0);
        bytes[start + 4..][..4].copy_from_slice(&1_f32.to_le_bytes());
        let last = start + VERTEX_BLOCK * VERTEX_BYTES;
        bytes[last - VERTEX_BYTES..][..4].copy_from_slice(&(-1_f32).to_le_bytes());
        bytes[last..][..4].copy_from_slice(&1_f32.to_le_bytes());
        for index in [0, VERTEX_BLOCK - 1, VERTEX_BLOCK] {
            bytes.extend((index as u32).to_le_bytes());
        }
        let mesh = decode(&bytes).unwrap();
        assert_eq!(mesh.display_bounds, [-Vec3::X, Vec3::new(1., 1., 0.)]);
        for offset in [last - 4, last + VERTEX_BYTES - 4] {
            bytes[offset..][..4].copy_from_slice(&f32::NAN.to_le_bytes());
            assert_eq!(decode(&bytes).err().unwrap(), "Invalid STEP mesh vertex.");
            bytes[offset..][..4].fill(0);
        }
    }

    #[test]
    fn mesh_index_limit_applies_to_every_corner_before_color_lookup() {
        let mut bytes = triangle();
        let indices = bytes.len() - 12;
        bytes.extend(COLORS);
        bytes.extend([12, 34, 56, 255].repeat(3));
        for i in 0..3 {
            let start = indices + i * 4;
            for bad in [3_u32, 1 << 31, u32::MAX] {
                bytes[start..start + 4].copy_from_slice(&bad.to_le_bytes());
                assert_eq!(decode(&bytes).err().unwrap(), "Invalid STEP mesh index.");
            }
            bytes[start..start + 4].copy_from_slice(&2_u32.to_le_bytes());
            assert!(decode(&bytes).is_ok());
        }
    }

    #[test]
    fn streamed_mesh_checks_exact_length_and_preserves_optional_tables() {
        let mut bytes = triangle();
        bytes.extend(COLORS);
        bytes.extend([12, 34, 56, 255].repeat(3));
        bytes.extend(b"formatlas-components-v1\n0\t0\tRoot\n1\t1\tPart\n");
        let len = bytes.len();
        for size in [1, 7, 37, 8192] {
            let input = || BufReader::with_capacity(size, bytes.as_slice());
            let mesh = decode_stream(input(), len).unwrap();
            assert_eq!(mesh.components[1].indices, 0..3);
            assert_eq!(mesh.colors, [[12, 34, 56, 255]; 3]);
            assert_eq!(mesh.indices, [0, 1, 2]);
            assert_eq!(mesh.display_bounds, [Vec3::ZERO, Vec3::new(1., 1., 0.)]);
            for wrong in [len - 1, len + 1, usize::MAX] {
                assert!(decode_stream(input(), wrong).is_err());
            }
        }
        for end in 0..len {
            assert!(decode_stream(&bytes[..end], len).is_err());
        }
        let mut oversized = bytes;
        oversized.splice(MAGIC.len()..MAGIC.len(), [b' '; 128]);
        assert!(decode(&oversized).is_err());
    }

    #[test]
    fn streamed_component_prefix_survives_without_colors_and_checks_eof() {
        let mut bytes = triangle();
        let offset = bytes.len();
        bytes.extend(b"formatlas-components-v1\n0\t0\tRoot\n1\t1\tPart\n");
        let read = |data: &[u8], len| decode_stream(BufReader::with_capacity(1, data), len);
        let mesh = read(&bytes, bytes.len()).unwrap();
        assert!(mesh.colors.is_empty());
        assert_eq!(mesh.components[1].name, "Part");
        for end in offset + 1..=offset + COLORS.len() {
            assert!(read(&bytes[..end], end).is_err());
        }
        bytes.truncate(offset);
        bytes.extend(COLORS);
        bytes.extend([10, 0, 10, 255].repeat(3));
        let end = bytes.len();
        let mesh = read(&bytes, end).unwrap();
        assert_eq!(mesh.colors, [[10, 0, 10, 255]; 3]);
        assert!(mesh.components.is_empty());
        bytes.push(0);
        assert!(read(&bytes, end).is_err());
        assert!(read(&bytes[..end], end + 1).is_err());
        assert!(read(&bytes, end + components::MAX_BYTES + 1).is_err());
    }

    #[test]
    fn color_blocks_check_unused_slots_and_keep_short_read_priority() {
        let count = COLOR_BLOCK + 1;
        let mut bytes = format!("formatlas-mesh-v4\n1 {count} detail mm 1\n").into_bytes();
        bytes.resize(bytes.len() + count * VERTEX_BYTES + 3 * INDEX_BYTES, 0);
        bytes.extend(COLORS);
        let start = bytes.len();
        bytes.resize(start + count * 4, 0);
        for i in [1, COLOR_BLOCK - 1, COLOR_BLOCK] {
            let offset = start + i * 4;
            for rgba in [[0, 0, 0, 255], [255; 4], [0; 4]] {
                bytes[offset..offset + 4].copy_from_slice(&rgba);
                assert_eq!(decode(&bytes).unwrap().colors[i], rgba);
            }
            for rgba in [[1, 0, 0, 0], [0, 0, 0, 1], [255, 255, 255, 254]] {
                bytes[offset..offset + 4].copy_from_slice(&rgba);
                assert!(matches!(decode(&bytes), Err(e) if e == "Invalid STEP color."));
            }
            bytes[offset..offset + 4].fill(0);
        }
        bytes[start] = 1;
        let short = &bytes[..bytes.len() - 1];
        assert!(
            matches!(decode_stream(short, bytes.len()), Err(e) if e == "Unexpected STEP mesh data length.")
        );
    }

    #[test]
    fn colors_require_complete_uniform_opaque_faces_or_an_unstyled_marker() {
        let mut bytes = triangle();
        assert!(decode(&bytes).unwrap().colors.is_empty());
        bytes.extend(COLORS);
        let marker = bytes.len();
        bytes.extend([12, 34, 56, 255].repeat(3));
        assert_eq!(decode(&bytes).unwrap().colors, [[12, 34, 56, 255]; 3]);
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        bytes[marker] = 13;
        assert!(decode(&bytes).is_err());
        for alpha in [0, 128] {
            bytes[marker..].copy_from_slice(&[12, 34, 56, alpha].repeat(3));
            assert!(decode(&bytes).is_err());
        }
        bytes[marker..].fill(0);
        assert_eq!(decode(&bytes).unwrap().colors, [[0; 4]; 3]);
    }

    #[test]
    fn validates_mesh_length_metadata() {
        let payload = triangle();
        let encoded = |unit_and_scale| {
            [
                format!("formatlas-mesh-v4\n1 3 detail {unit_and_scale}\n").as_bytes(),
                &payload[TEST_HEADER.len()..],
            ]
            .concat()
        };
        let mesh = decode(&encoded("source 5e-3")).unwrap();
        assert_eq!(mesh.length_unit, LengthUnit::Source);
        assert_eq!(mesh.units_per_normalized, 0.005);
        for invalid in [
            "", "mm", "mm NaN", "mm inf", "mm -1", "mm 0", "mm 1 2", "in 1",
        ] {
            assert!(decode(&encoded(invalid)).is_err(), "{invalid}");
        }
    }

    #[test]
    fn cache_reuses_unchanged_sources_and_reimports_changed_or_invalid_data() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("model.step");
        let cache = dir.path().join("cache");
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
        fs::write(
            cache_entry(&cache, &source_stamp(&source).unwrap()),
            "truncated",
        )
        .unwrap();
        open_with_cache(&source, Some(&cache), || {
            imports += 1;
            import()
        })
        .unwrap();
        assert_eq!(imports, 2);
    }

    #[test]
    fn alternating_step_files_does_not_repeat_import() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let a = dir.path().join("a.step");
        let b = dir.path().join("b.stp");
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();

        for (path, index) in [(&a, 1_u32), (&b, 2)] {
            let mut mesh = triangle();
            let end = mesh.len();
            mesh[end - 4..].copy_from_slice(&index.to_le_bytes());
            open_with_cache(path, Some(&cache), || Ok(mesh)).unwrap();
        }
        for (path, index) in [(&a, 1), (&b, 2), (&a, 1)] {
            let mesh =
                open_with_cache(path, Some(&cache), || panic!("existing mesh evicted")).unwrap();
            assert_eq!(mesh.indices[2], index);
        }
    }

    #[test]
    fn eviction_enforces_size_and_count_and_keeps_recently_opened_meshes() {
        use std::time::Duration;

        let [a, b, c] = ["1 1 1 1 1\n", "1 2 1 1 1\n", "1 3 1 1 1\n"];
        let mesh = triangle();
        let bytes = (a.len() + mesh.len()) as u64;
        // Exercise each limit independently.
        for (budget, limit) in [(2 * bytes, 10), (10 * bytes, 2)] {
            let dir = tempfile::tempdir().unwrap();
            let cache = dir.path();
            for (stamp, age) in [(a, 1), (b, 2)] {
                store_cache(cache, stamp, &mesh, budget, limit).unwrap();
                File::open(cache_entry(cache, stamp))
                    .unwrap()
                    .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(age))
                    .unwrap();
            }
            assert!(read_cache(&cache_entry(cache, a), a).is_some());
            fs::write(cache.join("unrelated.cache"), "keep").unwrap();
            store_cache(cache, c, &mesh, budget, limit).unwrap();
            assert!(cache_entry(cache, a).exists());
            assert!(!cache_entry(cache, b).exists());
            assert!(cache_entry(cache, c).exists());
            assert_eq!(fs::read(cache.join("unrelated.cache")).unwrap(), b"keep");
        }
    }

    #[test]
    fn pre_expansion_cache_cannot_mask_a_new_tree() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("assembly.step");
        fs::write(&source, "a").unwrap();
        let stamp = source_stamp(&source).unwrap();
        let key = stamp.trim_end().replace(' ', "-");
        let old = dir.path().join(format!("step-v7-{key}.cache"));
        fs::write(&old, [stamp.as_bytes(), &triangle()].concat()).unwrap();
        assert!(read_cache(&old, &stamp).unwrap().components.is_empty());
        let mut tree = triangle();
        tree.extend(b"formatlas-components-v1\n0\t0\tRoot\n1\t1\tPart\n");
        let fresh = open_with_cache(&source, Some(dir.path()), || Ok(tree)).unwrap();
        assert_eq!(fresh.components.len(), 2);
        let cached = open_with_cache(&source, Some(dir.path()), || panic!("cache miss")).unwrap();
        assert_eq!(cached.components.len(), 2);
        evict_cache(
            dir.path(),
            &cache_entry(dir.path(), &stamp),
            CACHE_BUDGET,
            1,
        )
        .unwrap();
        assert!(!old.exists());
    }

    #[test]
    fn previous_cache_payloads_are_never_reused() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("legacy.step");
        let cache = dir.path().join("cache");
        fs::write(&source, "a").unwrap();
        fs::create_dir(&cache).unwrap();
        let stamp = source_stamp(&source).unwrap();
        let old_mesh = [
            b"formatlas-mesh-v3\n1 3 preview\n".as_slice(),
            &triangle()[TEST_HEADER.len()..],
        ]
        .concat();
        let bytes = [stamp.as_bytes(), &old_mesh].concat();
        fs::write(cache.join("step-v3.cache"), &bytes).unwrap();
        fs::write(cache_entry(&cache, &stamp), bytes).unwrap();
        let old_helper = open_with_cache(&source, Some(&cache), || Ok(old_mesh));
        assert!(old_helper.is_err());
        open_with_cache(&source, Some(&cache), || Ok(triangle())).unwrap();
        let cached =
            open_with_cache(&source, Some(&cache), || panic!("missing new cache")).unwrap();
        assert_eq!(cached.units_per_normalized, 12.5);
    }

    #[test]
    #[ignore = "requires the native STEP helper on PATH"]
    fn opens_real_step_with_the_native_helper() {
        let path = fs::canonicalize("tests/fixtures/box.step").unwrap();
        let mesh = open_with_cache(&path, None, || run("formatlas-step-mesh", &[], &path)).unwrap();
        assert!(!mesh.coarse);
        assert_eq!(mesh.length_unit, LengthUnit::Millimeters);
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
        let dimensions = (bounds.1 - bounds.0).as_dvec3() * mesh.units_per_normalized;
        assert!(dimensions.abs_diff_eq(glam::DVec3::new(20.0, 10.0, 6.0), 1e-5));

        let text = fs::read_to_string(path).unwrap();
        let cm = tempfile::tempdir().unwrap();
        let path = cm.path().join("centimeter.step");
        fs::write(
            &path,
            text.replace("SI_UNIT(.MILLI.,.METRE.)", "SI_UNIT(.CENTI.,.METRE.)"),
        )
        .unwrap();
        let mesh_cm =
            open_with_cache(&path, None, || run("formatlas-step-mesh", &[], &path)).unwrap();
        assert_eq!(mesh_cm.length_unit, LengthUnit::Millimeters);
        assert!((mesh_cm.units_per_normalized - 10.0 * mesh.units_per_normalized).abs() < 1e-5);
    }
}
