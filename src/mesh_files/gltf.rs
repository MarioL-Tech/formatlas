//! Static glTF 2.0 geometry. Never resolve a file path or fetch a URI.
use std::{borrow::Cow, path::Path};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use glam::{Mat4, Quat, Vec3, Vec4};
use gltf::{
    binary::Glb,
    json::{
        self, Root,
        accessor::{ComponentType, GenericComponentType, Type},
        mesh::{Mode, Semantic},
        validation::Checked::Valid,
    },
};

use super::{
    FACE_LIMIT, LengthUnit, LoadResult, Mesh, TriangleMesh, push, read_bounded,
    triangle_limit_error,
};

const JSON_LIMIT: usize = 16 * 1024 * 1024;
const INVALID: &str = "Invalid or incomplete glTF geometry.";
const STATIC: &str =
    "Only static glTF 2.0 triangle meshes without required extensions are supported.";
const EMBEDDED: &str =
    "Use a GLB or glTF with one embedded buffer. External buffers are not opened.";

pub fn open(path: &Path) -> LoadResult<TriangleMesh> {
    let binary = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"));
    let bytes = read_bounded(
        path,
        if binary {
            128 * 1024 * 1024
        } else {
            JSON_LIMIT as u64
        },
    )?;
    if !binary {
        return decode(&bytes, None);
    }
    // Check before the GLB reader subtracts the header size.
    if bytes.len() < 12 || bytes[8..12] != (bytes.len() as u32).to_le_bytes() {
        return Err(INVALID.into());
    }
    let glb = Glb::from_slice(&bytes).map_err(|_| INVALID)?;
    let bin = glb.bin.as_deref().ok_or(EMBEDDED)?;
    if glb.json.len() % 4 != 0
        || bin.len() % 4 != 0
        || glb.json.len() + bin.len() + 28 != bytes.len()
    {
        return Err(INVALID.into());
    }
    decode(&glb.json, Some(bin))
}

// gltf-json 1.4 narrows unsigned integers to u32 when reading indices.
// Reject oversized integers before a missing node can alias a real one.
fn fits_indices(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match value {
        Value::Array(values) => values.iter().all(fits_indices),
        Value::Object(fields) => fields.values().all(fits_indices),
        Value::Number(n) => n.as_u64().is_none_or(|v| v <= u32::MAX as u64),
        _ => true,
    }
}

fn decode(metadata: &[u8], bin: Option<&[u8]>) -> LoadResult<TriangleMesh> {
    // Bound structural overhead separately from embedded base64 data.
    if metadata.len() > JSON_LIMIT
        || metadata
            .iter()
            .filter(|&&b| matches!(b, b'{' | b'[' | b','))
            .count()
            > 500_000
    {
        return Err("The glTF scene description is too large.".into());
    }
    let value = serde_json::from_slice(metadata).map_err(|_| INVALID)?;
    if !fits_indices(&value) {
        return Err(INVALID.into());
    }
    let root: Root = serde_json::from_value(value).map_err(|_| INVALID)?;
    if root.asset.version != "2.0"
        || root
            .asset
            .min_version
            .as_deref()
            .is_some_and(|v| v != "2.0")
        || !root.extensions_required.is_empty()
        || root.extensions_used.iter().any(|e| {
            matches!(
                e.as_str(),
                "EXT_mesh_gpu_instancing" | "KHR_node_visibility"
            )
        })
        || !root.animations.is_empty()
        || !root.skins.is_empty()
    {
        return Err(STATIC.into());
    }
    let [buffer] = root.buffers.as_slice() else {
        return Err(EMBEDDED.into());
    };
    let data = match (bin, buffer.uri.as_deref()) {
        (Some(bytes), None) => Cow::Borrowed(bytes),
        (None, Some(uri)) => {
            let encoded = uri
                .strip_prefix("data:application/octet-stream;base64,")
                .or_else(|| uri.strip_prefix("data:application/gltf-buffer;base64,"))
                .ok_or(EMBEDDED)?;
            Cow::Owned(STANDARD.decode(encoded).map_err(|_| INVALID)?)
        }
        _ => return Err(EMBEDDED.into()),
    };
    let len = usize::try_from(buffer.byte_length.0).map_err(|_| INVALID)?;
    let padding = data.get(len..).ok_or(INVALID)?;
    let max_padding = if bin.is_some() { 3 } else { 0 };
    if padding.len() > max_padding || padding.iter().any(|&b| b != 0) {
        return Err(INVALID.into());
    }
    let scene = match root.scene {
        Some(index) => root.get(index).ok_or(INVALID)?,
        None if root.scenes.len() == 1 => &root.scenes[0],
        None => return Err("This glTF has no unambiguous default scene.".into()),
    };
    // Rotate glTF's Y-up frame to the viewer's Z-up frame, preserving handedness.
    let up = Mat4::from_cols(Vec4::X, Vec4::Z, -Vec4::Y, Vec4::W);
    let mut pending: Vec<_> = scene.nodes.iter().map(|&id| (id, up)).collect();
    let mut visited = vec![false; root.nodes.len()];
    let mut triangles = Mesh::new();
    while let Some((id, parent)) = pending.pop() {
        let node = root.get(id).ok_or(INVALID)?;
        if visited[id.value()] || node.skin.is_some() || node.weights.is_some() {
            return Err(INVALID.into());
        }
        visited[id.value()] = true;
        let world = parent * transform(node)?;
        if !world.is_finite() {
            return Err(INVALID.into());
        }
        if let Some(mesh) = node.mesh {
            let mesh = root.get(mesh).ok_or(INVALID)?;
            if mesh.primitives.is_empty() || mesh.weights.is_some() {
                return Err(INVALID.into());
            }
            for primitive in &mesh.primitives {
                append(&root, &data[..len], primitive, world, &mut triangles)?;
            }
        }
        if let Some(children) = &node.children {
            pending.extend(children.iter().map(|&child| (child, world)));
        }
    }
    TriangleMesh::new(triangles, LengthUnit::Meters)
}

fn transform(node: &json::Node) -> LoadResult<Mat4> {
    if let Some(matrix) = node.matrix {
        let m = Mat4::from_cols_array(&matrix);
        if node.translation.is_some()
            || node.scale.is_some()
            || node.rotation.is_some()
            || m.row(3) != Vec4::W
        {
            return Err(INVALID.into());
        }
        return Ok(m);
    }
    let rotation = Quat::from_array(node.rotation.unwrap_or_default().0);
    if !rotation.is_normalized() {
        return Err(INVALID.into());
    }
    Ok(Mat4::from_scale_rotation_translation(
        node.scale.unwrap_or([1.; 3]).into(),
        rotation,
        node.translation.unwrap_or_default().into(),
    ))
}

// Keep the validated view borrowed. An indexed instance may use just a few
// positions in a large shared buffer; don't expand the entire buffer per node.
struct Elements<'a> {
    bytes: &'a [u8],
    count: usize,
    stride: usize,
    width: usize,
}

impl<'a> Elements<'a> {
    fn new(
        root: &Root,
        data: &'a [u8],
        id: json::Index<json::Accessor>,
        kind: Type,
    ) -> LoadResult<Self> {
        use ComponentType::*;
        let accessor = root.get(id).ok_or(INVALID)?;
        if accessor.normalized || accessor.sparse.is_some() || accessor.type_ != Valid(kind) {
            return Err(STATIC.into());
        }
        let width = match (kind, accessor.component_type) {
            (Type::Vec3, Valid(GenericComponentType(F32))) => 12,
            (Type::Scalar, Valid(GenericComponentType(U8))) => 1,
            (Type::Scalar, Valid(GenericComponentType(U16))) => 2,
            (Type::Scalar, Valid(GenericComponentType(U32))) => 4,
            _ => return Err(STATIC.into()),
        };
        let view = root
            .get(accessor.buffer_view.ok_or(INVALID)?)
            .ok_or(INVALID)?;
        let stride = view.byte_stride.map_or(width, |s| s.0);
        let start = usize::try_from(view.byte_offset.unwrap_or_default().0).map_err(|_| INVALID)?;
        let len = usize::try_from(view.byte_length.0).map_err(|_| INVALID)?;
        let offset =
            usize::try_from(accessor.byte_offset.unwrap_or_default().0).map_err(|_| INVALID)?;
        let count = usize::try_from(accessor.count.0).map_err(|_| INVALID)?;
        let bytes = data
            .get(start..)
            .and_then(|b| b.get(..len))
            .and_then(|b| b.get(offset..))
            .ok_or(INVALID)?;
        let alignment = width.min(4);
        if view.buffer.value() != 0
            || stride < width
            || stride > 252
            || (kind == Type::Scalar && view.byte_stride.is_some())
            || !stride.is_multiple_of(alignment)
            || !start.is_multiple_of(alignment)
            || !offset.is_multiple_of(alignment)
            || count == 0
            || bytes.len() < width
            || count - 1 > (bytes.len() - width) / stride
        {
            return Err(INVALID.into());
        }
        Ok(Self {
            bytes,
            count,
            stride,
            width,
        })
    }

    fn get(&self, index: usize) -> LoadResult<&[u8]> {
        if index >= self.count {
            return Err(INVALID.into());
        }
        let start = index * self.stride;
        Ok(&self.bytes[start..start + self.width])
    }
}

fn append(
    root: &Root,
    data: &[u8],
    primitive: &json::mesh::Primitive,
    world: Mat4,
    out: &mut Mesh,
) -> LoadResult<()> {
    if primitive.mode != Valid(Mode::Triangles) || primitive.targets.is_some() {
        return Err(STATIC.into());
    }
    let id = primitive
        .attributes
        .get(&Valid(Semantic::Positions))
        .ok_or(INVALID)?;
    let positions = Elements::new(root, data, *id, Type::Vec3)?;
    let indices = primitive
        .indices
        .map(|id| Elements::new(root, data, id, Type::Scalar))
        .transpose()?;
    let count = indices.as_ref().map_or(positions.count, |i| i.count);
    if count % 3 != 0 {
        return Err(INVALID.into());
    }
    if count / 3 > FACE_LIMIT - out.len() {
        return Err(triangle_limit_error());
    }
    let reflected = world.determinant() < 0.;
    for first in (0..count).step_by(3) {
        let mut triangle = [Vec3::ZERO; 3];
        for (i, point) in triangle.iter_mut().enumerate() {
            let mut index = first + i;
            if let Some(indices) = &indices {
                let mut bytes = [0; 4];
                bytes[..indices.width].copy_from_slice(indices.get(index)?);
                index = u32::from_le_bytes(bytes) as usize;
            }
            let xyz = positions.get(index)?;
            let position = Vec3::from_array(std::array::from_fn(|i| {
                f32::from_le_bytes(xyz[i * 4..][..4].try_into().unwrap())
            }));
            *point = world.transform_point3(position);
        }
        if reflected {
            triangle.swap(1, 2);
        }
        push(out, triangle)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use serde_json::{Value, json};

    fn boxes() -> (Value, Vec<u8>) {
        let glb = Glb::from_slice(include_bytes!("../../tests/fixtures/offset-boxes.glb")).unwrap();
        (
            serde_json::from_slice(&glb.json).unwrap(),
            glb.bin.unwrap().into_owned(),
        )
    }

    #[test]
    fn placed_boxes_in_both_containers_match_reference_bounds() {
        // Original fixture: indexed and unindexed boxes under a rotated
        // parent and a scaled matrix. Bounds independently checked in Blender.
        let mesh = open(Path::new("tests/fixtures/offset-boxes.glb")).unwrap();
        assert_eq!(mesh.unit, LengthUnit::Meters);
        assert_eq!(mesh.triangles.len(), 24);
        assert!(mesh.min.abs_diff_eq(DVec3::new(9., -28., 18.), 1e-5));
        assert!(mesh.max.abs_diff_eq(DVec3::new(16., -20., 27.), 1e-5));
        let (mut doc, bin) = boxes();
        doc["buffers"][0]["uri"] = json!(format!(
            "data:application/octet-stream;base64,{}",
            STANDARD.encode(bin)
        ));
        assert_eq!(decode(doc.to_string().as_bytes(), None).unwrap(), mesh);
    }

    #[test]
    fn never_resolves_external_buffers() {
        let (mut doc, _) = boxes();
        for uri in [
            Value::Null,
            json!("adjacent.bin"),
            json!("https://example.org/buffer.bin"),
        ] {
            doc["buffers"][0]["uri"] = uri;
            assert_eq!(
                decode(doc.to_string().as_bytes(), None).unwrap_err(),
                EMBEDDED
            );
        }
    }

    #[test]
    fn refuses_incomplete_unsupported_or_cyclic_scenes() {
        let (doc, mut bin) = boxes();
        for (path, value) in [
            ("/nodes/1/children", json!([0, 2, 3])),
            ("/nodes/1/children", json!([2, 2, 3])),
            ("/nodes/3/mesh", json!(5)),
            ("/nodes/3/mesh", json!(1u64 << 32)),
            ("/meshes/0/primitives/0/mode", json!(1)),
            ("/meshes/1/primitives/0/attributes/POSITION", json!(99)),
            ("/accessors/0/count", json!(u64::MAX)),
            ("/bufferViews/1/byteOffset", json!(u64::MAX)),
            ("/bufferViews/2/byteLength", json!(431)),
        ] {
            let mut bad = doc.clone();
            *bad.pointer_mut(path).unwrap() = value;
            assert!(
                decode(bad.to_string().as_bytes(), Some(&bin)).is_err(),
                "{path}"
            );
        }
        let mut required = doc.clone();
        required["extensionsRequired"] = json!(["EXT_example"]);
        assert_eq!(
            decode(required.to_string().as_bytes(), Some(&bin)).unwrap_err(),
            STATIC
        );
        bin[96] = 8; // First index is outside the eight indexed positions.
        assert!(decode(doc.to_string().as_bytes(), Some(&bin)).is_err());
    }

    #[test]
    fn reflected_instance_with_interleaved_positions_preserves_winding() {
        let (mut doc, bin) = boxes();
        doc["nodes"] = json!([{"mesh":0}, {"mesh":0,"scale":[-1,1,1]}]);
        doc["scenes"][0]["nodes"] = json!([0, 1]);
        let mut data = bin.clone();
        for xyz in bin[..96].chunks_exact(12) {
            data.extend([0; 4]);
            data.extend(xyz);
        }
        doc["buffers"][0]["byteLength"] = json!(data.len());
        doc["bufferViews"][0] =
            json!({"buffer":0, "byteOffset":bin.len(), "byteStride":16, "byteLength":128});
        doc["accessors"][0]["byteOffset"] = json!(4);
        let mesh = decode(doc.to_string().as_bytes(), Some(&data)).unwrap();
        assert_eq!(mesh.triangles.len(), 24);
        assert_eq!(mesh.min.x, -2.);
        assert_eq!(mesh.max.x, 2.);
        let [a, b, c] = mesh.triangles[0];
        assert_eq!(
            mesh.triangles[12],
            [a, c, b].map(|p| p * Vec3::new(-1., 1., 1.))
        );
    }
}
