"""Read the Inventor DefaultScene mesh, never reconstruct linked parts."""

import bz2
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import re
import struct
import subprocess
import zlib

MIB = 1024 * 1024
IDENTITY = (1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.)
ERROR = "Could not verify the saved Inventor assembly mesh. Export STEP instead."


def require(ok):
    if not ok:
        raise ValueError(ERROR)


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    return tuple(a[i-2]*b[i-1] - a[i-1]*b[i-2] for i in range(3))


def sub(a, b):
    return tuple(x-y for x, y in zip(a, b))


def unique(rows, key):
    result = {row[key]: row for row in rows}
    require(len(result) == len(rows))
    return result


def check_report(doc, report):
    decode = report["decode_report"]
    primary = decode["identity"]["dialects"]["primary"]
    require(report["status"] == "ok" and report["refusal"] is None
            and doc["ir_version"] == "11" and doc["fragment"] is False
            and doc["source"]["identity"] == decode["identity"]
            and primary["dialect"] == "inventor:cfb3-rse31-meta8"
            and primary["declared"]["cfb_major_version"] == "3"
            and primary["admission"]["kind"] == "admitted"
            and doc["units"]["length"] == "millimeter")
    missing = []
    for loss in decode["losses"]:
        code = loss["code"]["value"]
        if not doc["model"]["occurrences"] and loss["severity"] == "warning":
            # Only the absence of the entire AmDc occurrence table can be
            # checked via insert paths. A partial transfer is still fatal.
            if (code["namespace"], code["code"], code.get("kind")) in (
                    ("inventor", "metadata.property-unmapped", "metadata_not_transferred"),
                    ("inventor", "assembly.constraint-path-native", "assembly_components_external")):
                continue
            if (code["namespace"], code["code"], code.get("kind")) == (
                    "decode", "record.undecoded", "decode_diagnostic"):
                match = re.fullmatch(
                    r"record inventor:assembly:instance#([1-9][0-9]{0,9}) given up: an assembly occurrence "
                    r"placement is not transferred: AmDc occurrence is missing or ambiguous; dropped=\[\]",
                    loss["message"])
                require(match)
                missing.append(int(match[1]))
                continue
        require(loss["severity"] == "warning" and code["namespace"] == "inventor"
                and code["code"] in ("rse.auxiliary-section-untyped", "rse.segment-pair-untyped",
                                     "assembly.component-external"))
    # CADIR v11 fails to round-trip design records even on these assemblies.
    # No design history or constraint is used to calculate a placement.
    for finding in report["check_report"]["findings"]:
        rule, message = finding["rule"], finding["message"]
        require((rule == "design.native-ref-does-not-resolve"
                 and re.fullmatch(r"native_ref \x60inventor:pmdc:(work-plane|feature-property)#[a-z0-9-]+\x60 does not resolve",
                                  message))
                or (rule == "inventor/validate.native-records" and message in (
                    'Inventor native namespace has missing arenas [] and unexpected arenas ["am_dc_constraints"]',
                    "Inventor assembly design scope does not match the typed assembly records")))
    return decode["coverage"], missing


def display_name(link):
    # Prefer the stored instance title over a possibly stale part name.
    name = re.sub(r"(?i)\.ipt:[0-9]+$", "", link["title"] or link["component_name"])
    require(0 < len(name) <= 128 and name.isprintable() and not set("/\\:").intersection(name))
    return name


def insert_states(storage, native):
    """Verify the unprojected DCx identities in the original AmDc stream."""
    meta, = (m for m in native["segment_meta"] if m["kind"] == "am_dc")
    token = meta["token"]
    require(re.fullmatch("[a-z0-9]{26}", token))
    bulk, = (b for b in native["segment_bulk"] if b["token"] == token)
    require(bulk["record_state"] == "framed" and 0 < bulk["expanded_len"] <= 4*MIB)
    raw = storage.openstream(["RSeStorage", "B"+token]).read()
    require(raw[16:18] == b"\x04\x01")
    decoder = zlib.decompressobj()
    try:
        data = decoder.decompress(raw[18:], bulk["expanded_len"]+1)
    except zlib.error as exc:
        raise ValueError(ERROR) from exc
    require(decoder.eof and not decoder.unused_data and len(data) == bulk["expanded_len"]
            and hashlib.sha256(data).hexdigest() == bulk["expanded_sha256"])
    rows = unique([r for r in native["rse_records"] if r["token"] == token], "ordinal")
    require(len(rows) == bulk["record_count"])

    def payload(row, size):
        start = row["payload_offset"]
        require(row["payload_len"] == size and 4 <= start <= len(data)-size)
        value = data[start:start+size]
        require(hashlib.sha256(value).hexdigest() == row["payload_sha256"])
        return value

    grounds = unique(native["assembly_groundings"], "record_ordinal")
    expected = {}
    for joint in native["am_dc_constraints"]:
        for side in joint["sides"]:
            key, = side["path"]
            expected[side["occurrence_ordinal"]] = key
    require(expected.keys() == grounds.keys())
    children = set()
    for ordinal, row in rows.items():
        if row["type_id"] != "a9efdc06d2113e2200000f9800000000":
            continue
        b = payload(row, 84)
        header, hid, nxt, flags, owner, node, s0, s1 = struct.unpack_from("<IHIIIIii", b)
        require((header, nxt, flags, s0, s1) == (0, 0, 0x200, -1, -1)
                and b[30:38] == struct.pack("<II", 0x30000002, 0)
                and b[42:58] == struct.pack("<4I", 0x30000002, 1, 1, 0)
                and b[72:] == struct.pack("<I6sH", 3, "DCx".encode("utf-16le"), 1))
        ground, child, mode, key = struct.unpack_from("<IIHI", b, 58)
        gi = ground-0x80000001
        require(mode == 512 and expected.pop(gi) == key and grounds[gi]["segment_token"] == token
                and rows[owner-0x80000001]["type_id"] == "634d8790d011f8d10008cabc0663dc09"
                and child not in children and rows[child-0x80000001]["type_id"] == "3b2b07cbd3116f656000f888cf29fbb0"
                and rows[gi]["type_id"] == "614d8790d011f8d10008cabc0663dc09")
        children.add(child)
        # The final reference points back to this identity. The preceding
        # word is not the occurrence ID (e.g. 5 instead of 6).
        state = payload(rows[gi], 34)
        require(state[:26] == struct.pack("<IH5I", 0, hid+2, grounds[gi]["next_reference"],
                                          grounds[gi]["flags"], owner, node+1, 0xffffffff)
                and state[30:] == struct.pack("<I", 0x80000001+ordinal))
    require(not expected)


def insert_chain(native, placements):
    """Recover identities from direct AmDc insert paths, not occurrence order.

    The stored transforms are witnesses, not a constraint solution. Support
    only a connected chain of opposed, equal-radius, zero-offset XY rims.
    """
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    constraints = native["am_dc_constraints"]
    require(2 <= len(placements) <= 64 and len(constraints) == len(placements)-1
            and len(grounds) == len(placements)
            and sum(g["flags"] == 0x2000200 for g in grounds.values()) == 1)
    owners = {}
    neighbors = {key: set() for key in placements}
    rims = {key: [] for key in placements}
    for joint in constraints:
        offset, = joint["holders"]
        require(joint["kind"] == 5 and joint["flags"] == 0x1c00200
                and joint["suppressed"] is False and joint["status"] == joint["bits"] == 0
                and offset["role"] == 3 and offset["value"] == offset["nominal"] == 0)
        pair = []
        for side in joint["sides"]:
            key, = side["path"]
            ordinal = side["occurrence_ordinal"]
            require(0 <= ordinal < 0x7fffffff and grounds[ordinal]["segment_token"] == joint["segment_token"]
                    and side["occurrence_reference"] == 0x80000001+ordinal
                    and owners.setdefault(ordinal, key) == key and len(rims[key]) < 2)
            circle = side["geometry"]
            centre, axis, radius = circle["centre"], circle["normal"], circle["radius"]
            require(circle["kind"] == "circle" and len(centre) == 3 and 1e-4 < radius < 1e5
                    and axis in ([0, 0, 1], [0, 0, -1])
                    and (centre, radius) not in rims[key])
            rims[key].append((centre, radius))
            point = placed(centre + axis, placements[key])
            pair.append((key, point[:3], point[3:], radius))
        (a, p, u, r), (b, q, v, s) = pair
        require(a != b and b not in neighbors[a] and r == s
                and math.dist(p, q) < 1e-8 and dot(u, v) < -1+1e-8)
        neighbors[a].add(b)
        neighbors[b].add(a)
    pending = [next(iter(placements))]
    seen = set()
    while pending:
        key = pending.pop()
        if key not in seen:
            seen.add(key)
            pending.extend(neighbors[key])
    require(seen == set(owners.values()) == placements.keys())
    return rims


def checked_matrix(placement):
    matrix = placement["transform"]
    require(placement["state"] == 1 and placement["graphics_state"] == 7 and placement["branch"] == 0
            and len(matrix) == 4 and all(len(row) == 4 for row in matrix)
            and matrix[3] == [0, 0, 0, 1])
    axes = [r[:3] for r in matrix[:3]]
    require(all(abs(dot(a, a)-1) < 1e-8 for a in axes)
            and abs(dot(cross(*axes[:2]), axes[2])-1) < 1e-8
            and all(abs(r[3]) < 1e6 for r in matrix))
    return tuple(x for row in matrix for x in row)


def insert_parts(native, references, links, placements, missing):
    # Some copied gears share a document ID. Require distinct reference
    # and database IDs and never resolve them by a name or path.
    require(len(references) == len(links) == len(missing)
            and len(unique(references.values(), "database_id")) == len(references)
            and set(missing) == placements.keys())
    matrices = {key: checked_matrix(value) for key, value in placements.items()}
    rims = insert_chain(native, matrices)
    # Cross-check the joined IDs against the independently numbered
    # graphics roster. Never assign a transform merely by list position.
    first = min(p["graphics_index"] for p in placements.values())
    parts = {}
    for i, link in enumerate(links.values()):
        key = link["occurrence_id"]
        ref = references[link["reference_id"]]
        basename = ref["path"].replace("\\", "/").rsplit("/", 1)[-1]
        require(key not in parts and 0 < key <= 0xffffffff and ref["reference_id"] > 0
                and link["ordinal"] == ref["ordinal"] == i and link["occurrence_key"] == i+1
                and placements[key]["graphics_index"] == first+i
                and ref["occurrence_count"] == 1 and ref["state"] == [0, 0] and ref["flags"] == 1
                and basename.casefold() == link["component_name"].casefold()+".ipt" and not ref["state_groups"]
                and ref["document_id"] == link["prototype_document_id"])
        parts[key] = (display_name(link), ref["reference_id"], matrices[key], rims[key])
    return parts


def occurrences(doc, report):
    """Match the UFRx roster to the AmDc and AmGraphics records."""
    coverage, missing = check_report(doc, report)
    model, native = doc["model"], doc["native"]["inventor"]
    state, = native["ufrx"]
    view, = native["design_view_representations"]
    n = len(native["ufrx_occurrences"])
    transferred = len(model["occurrences"])
    require(1 <= n <= 256 and state["schema"] == 12 and state["occurrence_count"] == n
            and state["model_state_count"] == state["embedded_reference_count"] == 0
            and view["name"] == state["legacy_active_design_view"] == "Default"
            and not any(level["members"] for level in state.get("levels_of_detail", []))
            and not any(native[k] for k in ("assembly_record_issues", "structural_issues",
                                           "design_view_visibility", "embedded_references", "ufrx_model_states"))
            and coverage["ufrx_occurrences"] == coverage["assembly_placements"] == n
            and coverage["assembly_occurrences"] == coverage["assembly_occurrences_transferred"] == transferred
            and len(native["assembly_groundings"]) == n
            and all(x["flags"] in (512, 0x2000200) for x in native["assembly_groundings"]))
    definitions = unique(model["product_definitions"], "id")
    root = definitions.pop("inventor:document:product#root")
    require(root["storage"]["kind"] == "file" and not root["bodies"] and not root["instance_bodies"]
            and root["occurrences"] == [o["id"] for o in model["occurrences"]])
    references = unique(native["external_references"], "reference_id")
    require(len(references) == state["reference_count"] == coverage["external_references"])
    links = unique(native["ufrx_occurrences"], "id")
    placements = unique(native["assembly_placements"], "occurrence_id")
    instances = unique(native["assembly_occurrences"], "occurrence_id")
    require(len(links) == len(placements) == n and len(instances) == transferred)
    counts = Counter(x["reference_id"] for x in links.values())
    require(set(counts) == references.keys())
    if not transferred:
        require(not definitions)
        return insert_parts(native, references, links, placements, missing)
    require(transferred == n and len(references) == len(definitions))
    result = {}
    for item in model["occurrences"]:
        link = links[item["native_ref"]]
        key = link["occurrence_id"]
        ref = references[link["reference_id"]]
        part = definitions[item["prototype"]]
        storage = part["storage"]
        require(0 < key <= 0xffffffff and key not in result and item["id"] == f"inventor:assembly:instance#{key}"
                and not item["overrides"] and "suppressed" not in item and "visible" not in item
                and instances[key]["flags"] == 512 and instances[key]["state"] == [-1, -1]
                and item["prototype"] == f'inventor:assembly:document#{ref["ordinal"]}'
                and storage["kind"] == "external" and storage["path"].lower().endswith(".ipt")
                and not part["occurrences"] and not part["bodies"] and not part["instance_bodies"]
                and storage["document_id"] == ref["document_id"] == link["prototype_document_id"]
                and ref["occurrence_count"] == counts[link["reference_id"]])
        placement = placements[key]
        matrix = checked_matrix(placement)
        require(item["transform"] == [r[:3] + [10*r[3]] for r in placement["transform"][:3]])
        result[key] = (display_name(link), item["prototype"], matrix, ())
    return result


def streams(data, names, limit):
    decoder = bz2.BZ2Decompressor()
    raw = decoder.decompress(data, limit + 1)
    require(decoder.eof and not decoder.unused_data and len(raw) <= limit)
    offset = 0
    values = []
    for name in names:
        encoded = name.encode("utf-16le")
        require(raw.startswith(struct.pack("<I", len(encoded)) + encoded, offset))
        offset += 4 + len(encoded)
        length, = struct.unpack_from("<Q", raw, offset)
        offset += 8
        require(0 < length <= len(raw)-offset)
        values.append(raw[offset:offset+length])
        offset += length
    require(offset == len(raw))
    return values


def metadata(aux, meta, parts):
    count, = struct.unpack_from("<I", meta)
    require(count == len(parts)+1 and aux == bytes(count))
    stride, rem = divmod(len(meta)-4, count)
    require(not rem and stride in (164, 172))
    ids = []
    for i in range(count):
        off = 4 + i*stride
        level, parent, key, *matrix = struct.unpack_from("<3I16d", meta, off)
        require(parent == 0 and level == int(i != 0)
                and meta[off+140:off+stride] == bytes(16) + bytes([level+1]) + bytes(stride-157))
        if not i:
            require(key == 0 and tuple(matrix) == IDENTITY)
        else:
            require(tuple(matrix) == parts[key][2])
            ids.append(key)
    require(set(ids) == parts.keys())
    return ids, stride == 172

def tag(name):
    return struct.pack("<I", len(name)) + name.encode("utf-16le")


SUB = "OGSBridge::SubRenderNode"
EDGES = "InvLODEdgesStart"
END = "InvLODNodeSrlEM"
FORMATS = {
    # position, normal, optional tangent frame, UV. Lines have position only.
    1: ((2, 0, 0),),
    3: ((2, 0, 0), (2, 1, 3), (1, 2, 6)),
    5: ((2, 0, 0), (2, 1, 3), (2, 3, 6), (2, 4, 9), (1, 2, 12)),
}


class Scene:
    def __init__(self, data, buffer, extended):
        self.data = data
        self.buffer = buffer
        self.extended = extended
        self.pos = self.used = self.items = 0
        self.formats = {}
        self.meshes = {}
        self.ids = {}
        self.node("ARenderList")
        self.expect(struct.pack("<II", 5, 1))

    def take(self, n):
        self.pos += n
        require(self.pos <= len(self.data))
        return self.data[self.pos-n:self.pos]

    def read(self, fmt):
        return struct.unpack(fmt, self.take(struct.calcsize(fmt)))

    def expect(self, data):
        require(self.take(len(data)) == data)

    def node(self, name, shared=False):
        self.expect(tag(name) + struct.pack("<I", 16))
        key = bytes(self.take(32))
        require(re.fullmatch(rb"(?:[A-F0-9]\x00){16}", key)
                and (key not in self.ids or (shared and self.ids[key] == name)))
        self.ids[key] = name
        return key

    def transform(self, matrix):
        # Render records store the transpose at binary32 precision.
        expected = struct.pack("<16f", *(matrix[4*j+i] for i in range(4) for j in range(4)))
        require(self.read("<16f") == struct.unpack("<16f", expected))

    def occurrence(self, key):
        self.node("OGSInventorRenderNode")
        self.expect(b"\1")
        self.transform(IDENTITY)
        self.expect(bytes(4) + b"\1")
        wrapper = self.node("SMxCSNBIWrapper")
        bounds = self.read("<6d")
        require(all(abs(x) < 1e6 for x in bounds))
        self.expect(b"\1")
        require(self.node("SMxCSNBIWrapper", True) == wrapper)
        name = str(key)
        self.expect(struct.pack("<II", len(name), len(name)) + name.encode("utf-16le")
                    + struct.pack("<III", 2, 3, 0) + bytes(4 * self.extended))
        self.node("InventorOGSLODNode")
        self.expect(b"\1")
        self.transform(IDENTITY)
        self.expect(bytes(5) + b"\1")
        self.node("SMxCSNBIWrapper")
        require(self.read("<6d") == bounds)
        self.expect(tag("InvLODFacesStart"))
        return bounds

    def geometry(self, lines):
        bounds = self.read("<6f")
        self.expect(b"\1")
        fmt = self.node("VertexFormat", True)
        if fmt not in self.formats:
            count, = self.read("<I")
            for fields in FORMATS[count]:
                self.expect(struct.pack("<6I", *fields, 0, 0, 0))
            self.formats[fmt] = count
        count = self.formats[fmt]
        require(lines == (count == 1))
        self.expect(struct.pack("<IB", 2 if lines else 4, 1))
        self.node("VertexBuffer")
        self.expect(b"\0\1")
        require(self.node("VertexFormat", True) == fmt)
        self.expect(struct.pack("<II", 1, 0))
        start, size = self.read("<II")
        self.expect(struct.pack("<IB", 1, 1))
        self.node("AIndexBuffer")
        self.expect(bytes(5))
        offset, length = self.read("<II")
        self.expect(struct.pack("<IB", 1, 1))
        stride = {1: 12, 3: 32, 5: 56}[count]
        self.used, previous = offset + length, self.used
        require(start == previous and offset == start+size and self.used <= len(self.buffer)
                and 0 < size <= 65536*stride and size % stride == 0
                and length > 0 and length % (4 if lines else 6) == 0)
        vertices = [struct.unpack_from("<3f" if lines else "<6f", self.buffer, i)
                    for i in range(start, offset, stride)]
        indices = struct.unpack_from(f"<{length//2}H", self.buffer, offset)
        # A UV seam can leave a redundant copy of a position/normal unused.
        require(max(indices) < len(vertices) and set(vertices) == {vertices[i] for i in indices})
        for axis in range(3):
            values = [v[axis] for v in vertices]
            require(all(abs(x) < 1e6 for x in values)
                    and (min(values), max(values)) == (bounds[axis], bounds[axis+3]))
        return vertices, indices

    def group(self, matrix, prototype, lines):
        keys = []
        while self.data.startswith(tag(SUB), self.pos):
            self.items += 1
            require(self.items <= 4096)
            self.node(SUB)
            self.expect(b"\1")
            self.transform(matrix)
            self.expect(bytes(5) + b"\1" + tag("RenderItem"))
            self.transform(matrix)
            self.expect(b"\1")
            mesh = self.node("SimpleMesh", True)
            if mesh not in self.meshes:
                self.meshes[mesh] = (prototype, lines, self.geometry(lines))
            else:
                self.expect(b"\1")
            owner, outline, _ = self.meshes[mesh]
            require(owner == prototype and outline == lines)
            keys.append(mesh)
            # Ignore materials (including texture paths); never skip a draw call.
            effect = "InventorAdvancedEffectInstance" if lines else "AdvancedMaterialEffectInstance"
            self.node(effect, True)
            end = min(len(self.data), self.pos+65536)
            stop = min(i for t in (SUB, END if lines else EDGES)
                       if (i := self.data.find(tag(t), self.pos, end)) >= 0)
            tail = self.data[self.pos:stop]
            require(len(tail) >= 64 and tail.endswith(b"\1" + bytes(6 if self.extended else 5)))
            self.pos = stop
        self.expect(tag(END if lines else EDGES))
        return keys

    def finish(self, count):
        self.expect(tag("WorldSerializerEndMark") + b"\1")
        require(self.pos == len(self.data) and self.used == len(self.buffer))
        for name in ("SimpleMesh", SUB, "RenderItem"):
            require(self.data.count(name.encode("utf-16le")) == self.items)
        for name in ("OGSInventorRenderNode", "InventorOGSLODNode", "InvLODFacesStart",
                     EDGES, END, "InvRNSrlEM"):
            require(self.data.count(tag(name)) == count)
        for name in ("VertexBuffer", "AIndexBuffer"):
            require(self.data.count(tag(name)) == len(self.meshes))


def check_rim(edges, centre, radius):
    # Require a full circle of actual mesh edges, not just a matching box.
    points = {}
    for point, _ in edges:
        x, y, z = sub(point, centre)
        if abs(z) < 1e-6 and abs(math.hypot(x, y)-radius) < 1e-6:
            points[point] = math.atan2(y, x)
    ring = sorted(points, key=points.get)
    require(len(ring) >= 12)
    for a, b in zip(ring, ring[1:]+ring[:1]):
        require((a, b) in edges and 0 < (points[b]-points[a]) % math.tau < math.pi/4)


def validate(vertices, indices, rims):
    """Weld only for topology checks; keep shading seams in the output."""
    edges = {}
    volume = 0.
    origin = vertices[0][:3]
    for i in range(0, len(indices), 3):
        triangle = [vertices[j] for j in indices[i:i+3]]
        a, b, c = (v[:3] for v in triangle)
        normal = cross(sub(b, a), sub(c, a))
        for vertex in triangle:
            require(abs(math.hypot(*vertex[3:])-1) < 1e-4 and dot(normal, vertex[3:]) > 0)
        volume += dot(sub(a, origin), normal)
        for edge in ((a, b), (b, c), (c, a)):
            require(edge not in edges)
            edges[edge] = i
    require(volume > 0)
    seen, pending = set(), [0]
    while pending:
        i = pending.pop()
        if i not in seen:
            seen.add(i)
            a, b, c = (vertices[j][:3] for j in indices[i:i+3])
            pending.extend(edges[e] for e in ((b, a), (c, b), (a, c)))
    require(3*len(seen) == len(indices))
    for centre, radius in rims:
        check_rim(edges, centre, radius)


def placed(vertex, matrix):
    p, normal = vertex[:3], vertex[3:]
    rows = (matrix[:4], matrix[4:8], matrix[8:12])
    return tuple(dot(r, p)+r[3] for r in rows) + tuple(dot(r, normal) for r in rows)


def mesh(parts, aux, meta, buffer, world):
    ids, extended = metadata(aux, meta, parts)
    scene = Scene(world, buffer, extended)
    vertices, indices = [], []
    prototypes = {}
    table = ["formatlas-components-v1", "0\t0\tInventor · Saved scene"]
    for key in ids:
        name, prototype, matrix, rims = parts[key]
        bounds = scene.occurrence(key)
        faces = scene.group(matrix, prototype, False)
        lines = scene.group(matrix, prototype, True)
        scene.expect(b"\0" + tag("InvRNSrlEM"))
        require(faces and prototypes.setdefault(prototype, (faces, lines)) == (faces, lines))
        local, cells = [], []
        for face in faces:
            points, order = scene.meshes[face][2]
            require(len(vertices)+len(local)+len(points) <= 300000
                    and len(indices)+len(cells)+len(order) <= 900000)
            cells.extend(len(local)+i for i in order)
            local.extend(points)
        require(all(bounds[i]-1e-5 <= v[i] <= bounds[i+3]+1e-5 for v in local for i in range(3)))
        validate(local, cells, rims)
        indices.extend(len(vertices)+i for i in cells)
        vertices.extend(placed(v, matrix) for v in local)
        table.append(f"1\t{len(cells)//3}\t{name} · {key}")
    scene.finish(len(ids))
    axes = [[v[i] for v in vertices] for i in range(3)]
    center = tuple((min(a)+max(a))/2 for a in axes)
    scale = math.hypot(*(max(a)-min(a) for a in axes))/2
    require(1e-6 < scale < 1e6)
    # OGS stores centimetres. The shared mesh frame uses millimetres.
    output = bytearray(f"formatlas-mesh-v4\n{len(indices)//3} {len(vertices)} detail mm {10*scale}\n".encode())
    packed = []
    for v in vertices:
        record = struct.pack("<6f", *(x/scale for x in sub(v, center)), *v[3:])
        output.extend(record)
        packed.append(struct.unpack("<6f", record))
    # A distant placement can collapse a small feature in display precision.
    for i in range(0, len(indices), 3):
        a, b, c = (packed[j] for j in indices[i:i+3])
        normal = cross(sub(b[:3], a[:3]), sub(c[:3], a[:3]))
        require(all(dot(normal, v[3:]) > 0 for v in (a, b, c)))
    output.extend(struct.pack(f"<{len(indices)}I", *indices))
    output.extend(("\n".join(table)+"\n").encode())
    return output


def preview():
    import olefile
    source = "/input.iam"
    # Private, fixed names inside the isolated helper's tmpfs.
    doc, report = Path("assembly.cadir.json"), Path("report.json")
    subprocess.run(["/cadmpeg", "convert", source, "--no-salvage", "--report", report, "-o", doc],
                   check=True, timeout=45, stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    require(doc.stat().st_size <= 32*MIB and report.stat().st_size <= 4*MIB)
    document = json.loads(doc.read_bytes())
    parts = occurrences(document, json.loads(report.read_bytes()))
    with olefile.OleFileIO(source, raise_defects=olefile.DEFECT_INCORRECT) as storage:
        if not document["model"]["occurrences"]:
            insert_states(storage, document["native"]["inventor"])

        def read(path):
            return storage.openstream("CacheGraphics/"+path+"/streams").read()

        aux, meta = streams(read("Meta"), ("AuxData", "Meta"), MIB)
        buffer, world = streams(read("OGSCache/OGS/DefaultScene"), ("stream_mesh_000", "world"), 24*MIB)
    return mesh(parts, aux, meta, buffer, world)
