"""Verify the display records of the supported SOLIDWORKS imported-part profile.

Inputs are parsed CADIR and already decompressed streams. Unknown spans in
this profile are skipped, not interpreted as geometry or followed as paths.
"""

import math
import re
from struct import error as StructError, pack, unpack


# Profile offsets in stream sections that this verifier does not decode.
_HEADER_SIZE = 2212
_HEADER_VISUAL_STAMP = 114
_RESOLVED_SELECTION_KEY = 699
_RESOLVED_FACE_HEADER = 5646
_DISPLAY_BODY = 4644
_FACE_COUNT = 35
_GROUP_COUNT = 8
_REFERENCE_COUNT = 45

_STREAMS = (
    b"modelstamps",
    b"header2",
    b"contents/config-0",
    b"config-0-featurebodies/localbodies",
    b"contents/displaylists",
    b"contents/config-0-resolvedfeatures",
    b"thirdptystore/visualstates",
)


def _require(condition, section):
    if not condition:
        raise ValueError(f"Invalid SOLIDWORKS imported-part {section}")


def _u32(*words):
    return pack(f"<{len(words)}I", *words)


def _tag(name):
    return b"\xff\xff" + pack("<HH", 1, len(name)) + name.encode("ascii")


def _text(text):
    data = text.encode("utf-16le")
    return b"\xff\xfe\xff" + pack("<B", len(data) // 2) + data


class _Cursor:
    def __init__(self, data, section, offset=0):
        self.data = data
        self.section = section
        self.offset = 0
        self.skip(offset)

    def skip(self, size):
        _require(0 <= size <= len(self.data) - self.offset, self.section)
        self.offset += size

    def take(self, size):
        start = self.offset
        self.skip(size)
        return self.data[start:self.offset]

    def expect(self, data):
        _require(self.take(len(data)) == data, self.section)

    def words(self, count):
        return unpack(f"<{count}I", self.take(4 * count))

    def text(self):
        self.expect(b"\xff\xfe\xff")
        size = self.take(1)[0]
        text = self.take(2 * size).decode("utf-16le")
        _require("\0" not in text, self.section)
        return text

    def end(self):
        _require(self.offset == len(self.data), self.section)


def _attributes(model, name, kind, arity):
    result = {}
    value_type = int if kind == "integer" else str
    for attribute in model["attributes"]:
        if attribute["name"] != name:
            continue
        entity = attribute["target"]["entity"]
        face = entity["value"]
        values = attribute["values"]
        _require(entity["kind"] == "face" and face not in result and len(values) == arity,
                 "face attributes")
        _require(all(v["kind"] == kind and type(v["value"]) is value_type for v in values),
                 "face attribute values")
        result[face] = tuple(v["value"] for v in values)
    return result


def _identities(doc):
    native = doc["native"]["sldprt"]
    feature, = (f for f in native["features"] if f.get("input_class") == "moBaseBody_c")
    name = feature["name"]
    _require(feature["suppressed"] is False and feature["ordinal"] == 23 and name
             and "\0" not in name and feature["properties"]["BaseBodyTrailerName"] == name,
             "imported feature")
    source_id = feature["source_id"]
    _require(type(source_id) is str and re.fullmatch(r"[1-9][0-9]{0,9}", source_id), "feature ID")
    owner = int(source_id)
    _require(owner <= 0xffffffff, "feature ID")
    configuration, = native["configurations"]
    config_name = configuration["name"]
    _require(configuration["source_index"] == 0 and config_name and "\0" not in config_name,
             "configuration ID")

    body, = doc["geometry"]["bodies"]
    body_id = body["id"]
    block_id = re.search(r"@block@[0-9]+\+([0-9]{1,10})\Z", body_id)
    _require(body["kind"] == "solid" and block_id is not None, "imported body ID")
    first_face_id = int(block_id[1])
    model = doc["model"]
    product, = model["product_definitions"]
    _require(product["bodies"] == [body_id], "product body binding")
    faces = {f["id"] for f in doc["geometry"]["faces"]}
    _require(len(doc["geometry"]["faces"]) == len(faces) == _FACE_COUNT, "face IDs")

    ids = _attributes(model, "FACE_ID_2001.field2", "integer", 5)
    record_ids = _attributes(model, "FACE_ID_2001.field3", "integer", 2)
    native_keys = _attributes(model, "SWEntUnchanged.field0", "integer", 1)
    labels = _attributes(model, "SW_INTERNAL_BODY_NAME.field0", "string", 1)
    _require(faces == ids.keys() == record_ids.keys() == native_keys.keys()
             and labels.keys() <= faces and len(labels) == _GROUP_COUNT, "face attribute coverage")
    stamp, = {v[2] for v in ids.values()}
    _require(0 < stamp <= 0xffffffff and set(ids.values()) == {
        (77, owner, stamp, 0, i) for i in range(_FACE_COUNT)
    }, "face attribute IDs")
    _require(all(record_ids[f] == (first_face_id + ids[f][4], 0) for f in faces)
             and first_face_id + _FACE_COUNT - 1 <= 0xffffffff, "face record IDs")

    native_by_face = {ids[f][4]: key for f, (key,) in native_keys.items()}
    _require(len(set(native_by_face.values())) == _FACE_COUNT
             and all(0 < key <= 0xffffffff for key in native_by_face.values()), "native face keys")
    label_by_face = {}
    for face, (label,) in labels.items():
        _require(re.fullmatch(r"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}", label),
                 "body-name attribute")
        label_by_face[ids[face][4]] = _text(label)
    _require(len({label.lower() for label in label_by_face.values()}) == _GROUP_COUNT,
             "body-name attribute uniqueness")

    meshes = {}
    for tess in model["tessellations"]:
        face, = tess["of"]["faces"]
        local = ids[face][4]
        _require(tess["of"]["body"] == body_id and local not in meshes
                 and tess["mesh"]["kind"] == "shaded_strips", "tessellation binding")
        meshes[local] = tess["mesh"]["strips"]
    _require(meshes.keys() == native_by_face.keys(), "tessellation coverage")
    return name, owner, _u32(owner, stamp), config_name, meshes, native_by_face, label_by_face


def _paired_headers(stamps, header, config, resolved):
    created, _modified, root = unpack("<III", stamps)
    config_cursor = _Cursor(config, "configuration header")
    config_cursor.expect(_tag("moPart_c") + _u32(4912))
    _require(len(header) == _HEADER_SIZE and header.startswith(_tag("moHeader_c"))
             and header[-138:-104] == _u32(root, 0, 0, created) + bytes(18), "standalone header")
    embedded = config_cursor.take(len(header))
    config_cursor.expect(_u32(0, 10000))
    # The embedded header shifts the low byte of each class reference by 2.
    shifted = [i for i, (a, b) in enumerate(zip(header, embedded)) if a != b]
    _require(len(shifted) == 54 and all(header[i+1:i+2] == b"\x80"
                                      and embedded[i] == header[i] + 2 for i in shifted),
             "paired headers")
    stamp = header[_HEADER_VISUAL_STAMP:_HEADER_VISUAL_STAMP+4]
    _require(stamp != bytes(4) and header.count(stamp) == 23 and resolved.count(stamp) == 1,
             "visual feature stamp")
    return created, stamp


def _local_bodies(data, name):
    c = _Cursor(data, "LocalBodies framing")
    c.expect(_u32(1) + _text(name) + bytes(5))
    remaining = len(data) - c.offset
    c.expect(pack("<IBI", remaining - 4, 0, remaining - 9))
    c.skip(16)  # Opaque body identifier.
    decoded_size, payload_size = c.words(2)
    _require(decoded_size and payload_size, "LocalBodies payload lengths")
    c.skip(payload_size)
    c.expect(bytes(8))
    c.end()


def _coordinates(strips, field):
    scale = 1000 if field == "position" else 1
    result = bytearray()
    for strip in strips:
        for vertex in strip:
            point = vertex[field]
            components = tuple(point[axis] for axis in "xyz")
            _require(all(type(x) in (int, float) and math.isfinite(x) for x in components),
                     "display strip coordinate encoding")
            result += pack("<3f", *(x / scale for x in components))
    return result


def _display(data, name, owner, meshes, native_keys):
    c = _Cursor(data, "display lists", _DISPLAY_BODY)
    c.expect(_tag("uoTempBodyTessData_c") + pack("<H", _FACE_COUNT) + _tag("uoTempFaceTessData_c"))
    keys = {}
    for local in range(_FACE_COUNT):
        strips = meshes[local]
        sizes = [len(strip) for strip in strips]
        _require(sizes and min(sizes) >= 3, "display strip sizes")
        count, vertices = len(sizes), sum(sizes)
        edges = 2 * (vertices - count)
        c.expect(_u32(vertices - 2*count, count))
        for size, variant, n, field in (
            (4, 8, count, "length"), (12, 100, vertices, "position"),
            (12, 100, vertices, "normal"), (4, 8, edges, None),
            (4, 8, count, "edges"), (1, 8, edges, None),
        ):
            c.expect(_u32(size, variant, 2, n))
            _require(n * size <= len(data) - c.offset, "display array size")
            if field == "length":
                c.expect(_u32(*sizes))
            elif field == "edges":
                c.expect(_u32(*(2*n - 2 for n in sizes)))
            elif field is None:
                c.skip(n * size)  # Native edge payloads are not CADIR strips.
            else:
                c.expect(_coordinates(strips, field))
        c.expect(_u32(0, 0, 1))
        c.skip(88)
        c.expect(_u32(native_keys[local]))
        c.skip(102)
        key, actual_owner, reserved, _ = c.words(4)
        _require(key and key not in keys and actual_owner == owner and reserved == 0, "display keys")
        keys[key] = local
        if local + 1 < _FACE_COUNT:
            c.expect(b"\x38\x80")
    c.expect(_u32(0, 102, 0, 1, 0xffffffff) + _tag("uoBodyPropInfo_c") + bytes(2)
             + _u32(1, 6, 0, 1, 0) + _text(name) + _u32(1, 0xffffffff))
    return keys


# Common first-face classes and the object-table references for later faces.
_SURFACE_REF = _tag("moSimpleSurfIdRep_c") + bytes(2) + _tag("moFR_c")
_FACE_UNIT = b"\x05\x80" + bytes(7) + _u32(102, 102) + bytes(29)
_VISUAL_NEXT_FACE = pack("<4H", 0x801d, 0, 0x801f, 0x22)
_RESOLVED_NEXT_FACE = pack("<4H", 0x80f6, 0, 0x80f8, 0xfa)


def _face_header(c, flags):
    present, reserved, objects, actual_flags, key = c.words(5)
    _require((present, reserved, actual_flags) == (1, 0, flags)
             and 2 <= objects <= _REFERENCE_COUNT + 1, "face-reference header")
    binding = c.take(8)
    c.expect(binding + bytes(2))
    return objects - 1, key, binding


def _face_sequence(c, count, key, next_face):
    local_ids = []
    for i in range(count):
        if i:
            c.expect(next_face)
        c.expect(key)
        local, = c.words(1)
        _require(local < _FACE_COUNT, "face-reference ID sequence")
        local_ids.append(local)
    c.expect(bytes(16))
    return tuple(local_ids)


def _path_state(config_name, created):
    return (b"\x02\0\0" + _u32(created) + _text("") * 2 + b"\0T\0r" + bytes(13)
            + _text(config_name) + bytes(8) + b"L\0o\0")


def _resolved(data, name, feature_key, labels, state):
    c = _Cursor(data, "resolved selection", _RESOLVED_SELECTION_KEY)
    c.expect(feature_key + _tag("moSelectionSetFolder_c"))
    _require(data.count(feature_key) == _REFERENCE_COUNT + 1, "resolved feature references")
    c = _Cursor(data, "resolved face paths", _RESOLVED_FACE_HEADER - len(_tag("moFaceRef_c")))
    c.expect(_tag("moFaceRef_c"))
    groups = {}
    owners = set()
    for i in range(_GROUP_COUNT):
        if i:
            c.expect(pack("<HHI", 0x80f1, 0x806e, 2) + bytes(40) + pack("<H", 0x80f4))
        count, key, binding = _face_header(c, 768 if i else 512)
        _require(key == 0 and (i == 0 or binding == shared_binding), "resolved face binding")
        shared_binding = binding
        if i:
            c.expect(_RESOLVED_NEXT_FACE)
        else:
            c.expect(_SURFACE_REF + pack("<3H", 0x8041, 0x44, 0x45) + state)
        seq = _face_sequence(c, count, feature_key, _RESOLVED_NEXT_FACE)
        _require(seq[0] in labels and seq[0] not in owners, "resolved face group owner")
        label = labels[seq[0]]
        c.expect(label)
        _require(data.count(label) == 1, "resolved body-name uniqueness")
        groups[seq] = label
        owners.add(seq[0])
    c.expect(bytes(18) + _text("") + _u32(1) + _text(name) + _u32(0))
    c.end()
    _require(sum(map(len, groups)) == _REFERENCE_COUNT, "resolved reference count")
    return groups, shared_binding


def _visual(data, stamp, feature_key, state, config_name, groups, binding, keys):
    c = _Cursor(data, "visual face paths")
    c.expect(_u32(10000, 0) + _tag("visStateKeyData_c") + _u32(5, 0, 1, 0, 1, 1, 1, 1)
             + _text(f"<{config_name}>_Display State 1") + _u32(0, 0, 0, 0, 13)
             + _tag("moCompHolder_c") + _tag("moUnitComponent_c") + bytes(43) + _u32(1, 1, 2)
             + _tag("visStateVisualPropertiesAttribute_c") + _u32(1) + _tag("moVisualProperties_c"))
    for gap in (12, 0, 72, 16, 81, 12, 76, 8, 8):
        c.skip(gap)
        c.text()
    c.expect(_u32(0, 1, 0xffffffff, 0) + _tag("visStateVisualStateAttribute_c")
             + _u32(1, 1, 6, 1, 0) + _tag("moCompFeature_c"))
    feature_suffix = {
        5: b"\x07\x80" + _u32(1) + bytes(2) + b"\x0c\0",
        4: b"\x10\0\x0b\x80" + _u32(1, 0, 6, 1, 0),
    }
    for feature in (5, 4, 3, 2):
        if feature != 5:
            c.expect(b"\x0d\x80")
        c.expect(b"\x05\x80" + bytes(43) + _u32(feature) + stamp + _u32(1, 1, 2))
        c.expect(feature_suffix.get(feature, b"\x10\0\x13\0"))
    c.expect(_tag("moCompFace_c") + _FACE_UNIT + _tag("moFaceRef_c"))

    groups = groups.copy()
    refs = {}
    index = 25  # First face's index in the visual object table.
    for i in range(_GROUP_COUNT):
        if i:
            c.expect(b"\x18\x80" + _FACE_UNIT + b"\x1b\x80")
        count, key, actual_binding = _face_header(c, 512)
        _require(actual_binding == binding, "visual face binding")
        if i:
            c.expect(_VISUAL_NEXT_FACE)
        else:
            c.expect(_SURFACE_REF + _tag("moExtObject_c") + _tag("moCStringHandle_c"))
            path = c.text()
            c.expect(b"\x23\x80")
            # This is a stored Windows name; do not resolve or access it.
            stem = path.rsplit("\\", 1)[-1].split(".", 1)[0]
            _require(stem and c.text() == stem, "stored face path name")
            c.expect(state)
        seq = _face_sequence(c, count, feature_key, _VISUAL_NEXT_FACE)
        _require(seq in groups and keys.get(key) == seq[0], "visual face-reference join")
        refs[groups.pop(seq)] = index
        index += 2 * count + (3 if i else 11)
        c.expect(pack("<IIIHH", 1, 1, 2, 16, 12))
    _require(not groups and data.count(feature_key) == _REFERENCE_COUNT, "visual reference count")
    c.expect(_u32(0, _GROUP_COUNT))
    for _ in range(_GROUP_COUNT):
        label = _text(c.text())
        _require(label in refs and data.count(label) == 1, "visual body-name table")
        c.expect(pack("<H", refs.pop(label)))
    c.end()


def verify(doc, streams):
    """Return None on a successful match; raise ValueError on an invalid profile."""
    try:
        stamps, header, config, local, display, resolved, visual = (
            streams[name] for name in _STREAMS
        )
        _require(all(type(data) is bytes for data in
                     (stamps, header, config, local, display, resolved, visual)), "stream types")
        name, owner, feature_key, config_name, meshes, native_keys, labels = _identities(doc)
        created, stamp = _paired_headers(stamps, header, config, resolved)
        _local_bodies(local, name)
        keys = _display(display, name, owner, meshes, native_keys)
        state = _path_state(config_name, created)
        groups, binding = _resolved(resolved, name, feature_key, labels, state)
        _visual(visual, stamp, feature_key, state, config_name, groups, binding, keys)
    except (AttributeError, IndexError, KeyError, OverflowError, StructError, TypeError):
        raise ValueError("Invalid SOLIDWORKS imported-part data") from None
    except UnicodeError:
        raise ValueError("Invalid SOLIDWORKS imported-part text framing") from None
