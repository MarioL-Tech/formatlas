"""Synthetic Inventor display streams; no Autodesk documents required."""
import bz2
import hashlib
import io
import math
from pathlib import Path
import struct
import sys
import unittest
from unittest.mock import patch
import uuid
import zlib

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import inventor_assembly as iam
import inventor_flat as flat
import inventor_nested as nested
import inventor_patterns as patterns


def ints(*values):
    return struct.pack(f"<{len(values)}I", *values)


def packet(name, data):
    return ints(2*len(name)) + name.encode("utf-16le") + struct.pack("<Q", len(data)) + data


def node(name, key):
    return iam.tag(name) + ints(16) + f"{key:016X}".encode("utf-16le")


def matrix(values):
    return struct.pack("<16f", *(values[4*j+i] for i in range(4) for j in range(4)))


def scene():
    # A regular tetrahedron and a second rotated and translated placement.
    first = iam.IDENTITY
    second = (0., -1., 0., 4., 1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.)
    parts = {1: ("One", "p", first, ()), 2: ("Two", "p", second, ())}
    buff = bytearray()
    for p in ((1, 1, 1), (-1, -1, 1), (-1, 1, -1), (1, -1, -1)):
        buff += struct.pack("<8f", *p, *(x/3**0.5 for x in p), 0, 0)
    buff += struct.pack("<12H", 0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3)
    meta = bytearray(ints(3))
    world = bytearray(node("ARenderList", 1) + ints(5, 1))
    bounds = (-1, -1, -1, 1, 1, 1)
    for i, transform in enumerate((first, first, second)):
        level = int(i > 0)
        meta += ints(level, 0, i) + struct.pack("<16d", *transform) + ints(0, 0, 0, 0, level+1, 0)
        if not i:
            continue
        key = 100*i
        world += node("OGSInventorRenderNode", key) + b"\1" + matrix(first) + ints(0) + b"\1"
        world += node("SMxCSNBIWrapper", key+1) + struct.pack("<6d", *bounds) + b"\1"
        world += node("SMxCSNBIWrapper", key+1) + ints(1, 1) + str(i).encode("utf-16le") + ints(2, 3, 0)
        world += node("InventorOGSLODNode", key+2) + b"\1" + matrix(first) + bytes(5) + b"\1"
        world += node("SMxCSNBIWrapper", key+3) + struct.pack("<6d", *bounds)
        world += iam.tag("InvLODFacesStart")
        world += node(iam.SUB, key+4) + b"\1" + matrix(transform) + bytes(5) + b"\1"
        world += iam.tag("RenderItem") + matrix(transform) + b"\1" + node("SimpleMesh", 2)
        if i == 1:
            world += struct.pack("<6f", *bounds) + b"\1" + node("VertexFormat", 3) + ints(3)
            for attr in ((2, 0, 0), (2, 1, 3), (1, 2, 6)):
                world += ints(*attr, 0, 0, 0)
            world += ints(4) + b"\1" + node("VertexBuffer", 4) + b"\0\1"
            world += node("VertexFormat", 3) + ints(1, 0, 0, 128, 1) + b"\1"
            world += node("AIndexBuffer", 5) + bytes(5) + ints(128, 24, 1)
        world += b"\1" + node("AdvancedMaterialEffectInstance", 6) + bytes(80) + b"\1" + bytes(5)
        world += iam.tag(iam.EDGES) + iam.tag(iam.END) + b"\0" + iam.tag("InvRNSrlEM")
    world += iam.tag("WorldSerializerEndMark") + b"\1"
    return parts, bytes(3), meta, buff, world


class AssemblyTests(unittest.TestCase):
    def test_require_one_to_one_placement_and_reference_joins(self):
        primary = dict(dialect="inventor:cfb3-rse31-meta8", declared={"cfb_major_version": "3"},
                       admission={"kind": "admitted"})
        identity = dict(dialects=dict(primary=primary))
        coverage = dict(assembly_occurrences=1, assembly_occurrences_transferred=1, ufrx_occurrences=1,
                        assembly_placements=1, external_references=1)
        decode = dict(identity=identity, losses=[], coverage=coverage)
        report = dict(status="ok", refusal=None, decode_report=decode, check_report=dict(findings=[]))
        transform = [list(iam.IDENTITY[i:i+4]) for i in range(0, 16, 4)]
        transform[0][3] = 3.
        placement = dict(occurrence_id=7, state=1, graphics_state=7, branch=0, transform=transform)
        ref = dict(reference_id=5, document_id="part", ordinal=0, occurrence_count=1)
        link = dict(id="link", occurrence_id=7, reference_id=5, prototype_document_id="part", title="First")
        state = dict(schema=12, occurrence_count=1, model_state_count=0, embedded_reference_count=0,
                     reference_count=1, legacy_active_design_view="Default")
        native = dict(ufrx=[state], design_view_representations=[dict(name="Default")],
                      structural_issues=[], assembly_record_issues=[], design_view_visibility=[],
                      embedded_references=[], ufrx_model_states=[], assembly_groundings=[dict(flags=512)],
                      external_references=[ref], ufrx_occurrences=[link], assembly_placements=[placement],
                      assembly_occurrences=[dict(occurrence_id=7, flags=512, state=[-1, -1])])
        part = dict(id="inventor:assembly:document#0", occurrences=[], bodies=[], instance_bodies=[],
                    storage=dict(kind="external", path="test.ipt", document_id="part"))
        item = dict(id="inventor:assembly:instance#7", prototype=part["id"], native_ref="link",
                    overrides=[], transform=[[1, 0, 0, 30], *transform[1:3]])
        root = dict(id="inventor:document:product#root", occurrences=[item["id"]], bodies=[],
                    instance_bodies=[], storage=dict(kind="file"))
        doc = dict(ir_version="11", fragment=False, source=dict(identity=identity), units=dict(length="millimeter"),
                   model=dict(occurrences=[item], product_definitions=[part, root]), native=dict(inventor=native))
        self.assertEqual(iam.occurrences(doc, report)[7][2][3], 3.)
        for obj, key, value in [(ref, "occurrence_count", 2), (link, "prototype_document_id", "other"),
                                (native, "design_view_visibility", [1]), (native, "assembly_placements", []),
                                (native, "ufrx_occurrences", [link, link]), (link, "title", "../path"),
                                (part["storage"], "path", "nested.iam"), (item, "transform", transform[:3]),
                                (coverage, "assembly_occurrences_transferred", 0), (state, "model_state_count", 2)]:
            old = obj[key]
            obj[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                iam.occurrences(doc, report)
            obj[key] = old

    def test_missing_instances_need_complete_insert_evidence(self):
        primary = dict(dialect="inventor:cfb3-rse31-meta8", declared={"cfb_major_version": "3"},
                       admission={"kind": "admitted"})
        identity = dict(dialects=dict(primary=primary))
        decode = dict(identity=identity, losses=[], coverage=dict(
            assembly_occurrences=0, assembly_occurrences_transferred=0,
            ufrx_occurrences=2, assembly_placements=2, external_references=2))
        report = dict(status="ok", refusal=None, decode_report=decode, check_report=dict(findings=[]))
        state = dict(schema=12, occurrence_count=2, model_state_count=0, embedded_reference_count=0,
                     reference_count=2, legacy_active_design_view="Default")
        offset = dict(role=3, value=0, nominal=0)
        joint = dict(kind=5, flags=0x1c00200, status=0, bits=0, suppressed=False,
                     segment_token="A", holders=[offset], sides=[])
        native = dict(ufrx=[state], design_view_representations=[dict(name="Default")],
                      structural_issues=[], assembly_record_issues=[], design_view_visibility=[],
                      embedded_references=[], ufrx_model_states=[], assembly_groundings=[],
                      external_references=[], ufrx_occurrences=[], assembly_placements=[],
                      am_dc_constraints=[joint], assembly_occurrences=[])
        for i, key in enumerate((12, 27)):
            msg = (f"record inventor:assembly:instance#{key} given up: an assembly occurrence placement "
                   "is not transferred: AmDc occurrence is missing or ambiguous; dropped=[]")
            code = dict(namespace="decode", code="record.undecoded", kind="decode_diagnostic")
            decode["losses"].append(dict(severity="warning", message=msg, code=dict(value=code)))
            transform = [list(iam.IDENTITY[j:j+4]) for j in range(0, 16, 4)]
            transform[2][3] = i
            native["assembly_placements"].append(dict(occurrence_id=key, state=1, graphics_state=7,
                                                      branch=0, graphics_index=41+i, transform=transform))
            native["assembly_groundings"].append(dict(record_ordinal=i, segment_token="A",
                                                      flags=512 if i else 0x2000200))
            native["external_references"].append(dict(reference_id=key, document_id="shared", ordinal=i,
                database_id=str(i), path=f"plate{i}.ipt", occurrence_count=1, state=[0, 0], flags=1, state_groups=[]))
            native["ufrx_occurrences"].append(dict(id=str(i), occurrence_id=key, reference_id=key,
                prototype_document_id="shared", title=f"Disk{i}.ipt:1", component_name=f"plate{i}",
                occurrence_key=i+1, ordinal=i))
            circle = dict(kind="circle", centre=[0, 0, 1-i], normal=[0, 0, 1-2*i], radius=2)
            joint["sides"].append(dict(path=[key], occurrence_ordinal=i, occurrence_reference=0x80000001+i,
                                       geometry=circle))
        root = dict(id="inventor:document:product#root", occurrences=[], bodies=[],
                    instance_bodies=[], storage=dict(kind="file"))
        doc = dict(ir_version="11", fragment=False, source=dict(identity=identity), units=dict(length="millimeter"),
                   model=dict(occurrences=[], product_definitions=[root]), native=dict(inventor=native))
        parts = iam.occurrences(doc, report)
        self.assertEqual(parts[27], ("Disk1", 27, tuple(sum(transform, [])), [([0, 0, 0], 2)]))
        ref = native["external_references"][1]
        diag = decode["losses"][1]
        for obj, key, value in [(ref, "database_id", "0"), (ref, "state", [8192, 0]), (ref, "path", "plate0.ipt"),
                                (ref, "ordinal", 0), (native["assembly_placements"][1], "graphics_index", 41),
                                (joint, "suppressed", True), (joint, "kind", 2), (offset, "nominal", 1),
                                (joint["sides"][1], "occurrence_reference", 0x80000001),
                                (joint["sides"][1], "path", [12, 27]), (circle, "normal", [0, 0, 1]),
                                (circle, "radius", 1), (circle, "centre", [0, 0, 0.1]),
                                (diag, "message", diag["message"]+" extra"), (diag, "severity", "error"),
                                (diag, "message", decode["losses"][0]["message"])]:
            old = obj[key]
            obj[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                iam.occurrences(doc, report)
            obj[key] = old

    def test_insert_state_must_point_back_to_unsuppressed_identity(self):
        token = "a"*26
        owner = 0x80000001
        identity = (struct.pack("<IHIIIIii", 0, 10, 0, 512, owner, 2, -1, -1)
                    + ints(0x30000002, 0, 9, 0x30000002, 1, 1, 0, owner+1, owner+3)
                    + struct.pack("<HII6sH", 512, 27, 3, "DCx".encode("utf-16le"), 1))
        state = struct.pack("<IH7I", 0, 12, 0, 512, owner, 3, 0xffffffff, 7, owner+2)
        types = ["634d8790d011f8d10008cabc0663dc09", "614d8790d011f8d10008cabc0663dc09",
                 "a9efdc06d2113e2200000f9800000000", "3b2b07cbd3116f656000f888cf29fbb0"]

        def verify(record, other):
            data = b""
            rows = []
            for i, payload in enumerate([b"group", other, record, b"child"]):
                data += ints(i)
                rows.append(dict(token=token, type_id=types[i], ordinal=i, payload_len=len(payload),
                                 payload_offset=len(data), payload_sha256=hashlib.sha256(payload).hexdigest()))
                data += payload
            bulk = dict(token=token, record_state="framed", expanded_len=len(data), record_count=4,
                        expanded_sha256=hashlib.sha256(data).hexdigest())
            native = dict(rse_records=rows, segment_meta=[dict(kind="am_dc", token=token)],
                          segment_bulk=[bulk], assembly_groundings=[dict(record_ordinal=1,
                          segment_token=token, next_reference=0, flags=512)],
                          am_dc_constraints=[dict(sides=[dict(path=[27], occurrence_ordinal=1)])])

            class Storage:
                def openstream(self, path):
                    return io.BytesIO(bytes(16)+b"\x04\x01"+zlib.compress(data))

            iam.insert_states(Storage(), native)

        verify(identity, state)
        for offset in (10, 11, 22, 66, 68, 76):
            bad = bytearray(identity)
            bad[offset] ^= 1
            with self.assertRaises(ValueError):
                verify(bad, state)
        with self.assertRaises(ValueError):
            verify(identity, state[:30]+ints(owner+3))

    def test_insert_needs_complete_mesh_rim(self):
        ring = [(math.cos(i*math.tau/16), math.sin(i*math.tau/16), 0.) for i in range(16)]
        edges = list(zip(ring, ring[1:]+ring[:1]))
        iam.check_rim(edges, [0, 0, 0], 1)
        for bad in (edges[:-1], edges[:-1]+[(ring[-1], ring[1])]):
            with self.assertRaises(ValueError):
                iam.check_rim(bad, [0, 0, 0], 1)
        with self.assertRaises(ValueError):
            iam.check_rim(edges, [0, 0, 0.1], 1)

    def test_radial_member_requires_a_complete_ordered_pattern(self):
        origin, marker = 0x80000001, 0x30000002
        pattern = (bytes(10)+ints(0x08200200, origin)+bytes(20)
                   + ints(marker, 1, 1, 0, origin+7, marker, 2, 4, 0, origin+2, origin+3,
                          2, marker, 0, 1, 0, 0))
        table = (bytes(28)+ints(42)+iam.tag("DCx")+b"\1\0"+bytes(8)+ints(512)+bytes(8)
                 + bytes.fromhex("d0cf11e0a1b11ae1")+bytes(504+24))
        rows = {}

        def row(i, kind, value):
            rows[i] = dict(ordinal=i, type_id=kind, data=value)

        row(0, "634d8790d011f8d10008cabc0663dc09", b"")
        row(1, "bbed39d7d411ca646000afb4129487b0", pattern)
        for i in (1, 2):
            row(i+1, "c1219e88d411ae3b6000ef830e73fcb0",
                bytes(6)+ints(i, 0, marker, 1, 1, 0, origin+6+i, origin+1, marker, 0))
        row(4, "8a1c2d18d411fe456000b0b3aedafbb0", table)
        rows[4]["payload_len"] = len(table)

        def payload(record, size):
            self.assertEqual(len(record["data"]), size)
            return record["data"]

        self.assertEqual(iam.pattern_states(rows, payload, 42, 2), [7, 8])
        for i, offset in [(1, 10), (1, 54), (1, 62), (2, 6), (2, 30), (3, 34), (4, 28), (4, 64)]:
            original = rows[i]["data"]
            rows[i]["data"] = bytearray(original)
            rows[i]["data"][offset] ^= 1
            with self.subTest(i=i, offset=offset), self.assertRaises((ValueError, KeyError)):
                iam.pattern_states(rows, payload, 42, 2)
            rows[i]["data"] = original

    def test_member_link_is_not_an_unread_part(self):
        link = dict(record_len=20, reference_id=3, occurrence_id=4, occurrence_key=1, header_value=1)
        record = ints(0, 3, 4, 1, 1)
        link["record_sha256"] = hashlib.sha256(record).hexdigest()
        prefix = ints(2)+record
        tail = ints(1, 42, 42, 7, 2)+bytes(8)+b"\1\0\0"
        for flag, tags in [(1, (32, 25)), (0, (18, 34, 31, 32, 17, 19, 28, 30, 22, 23, 36, 37, 24, 42, 43))]:
            tail += ints(len(tags), len(tags))
            for tag in tags:
                tail += struct.pack("<BBIB", flag, tag, 1, tag)
                tail += {25: ints(1), 30: iam.tag("inactive")}.get(tag, b"id"*8)+ints(0)
        tail += bytes(15)+iam.tag("Part family")

        def verify(data):
            state = dict(section_versions=[31, 21, 13, 21], original_file_name="Part family.iam",
                         tail_len=len(data), tail_sha256=hashlib.sha256(data).hexdigest())
            return iam.member_record(prefix+data, state, [link], 42)

        self.assertEqual(verify(tail), len(prefix))
        for offset in (0, 4, 8, 24, 39, 40, 46, 89, -2):
            bad = bytearray(tail)
            bad[offset] ^= 1
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                verify(bad)

    def test_factory_bom_needs_two_complete_lists_and_the_placed_base(self):
        rows = {}
        marker, uid, part = 0x30000002, b"ab"*8, iam.tag("Rotor")

        def put(ref, kind, data):
            rows[ref-1] = dict(type_id=kind, payload_len=len(data), data=bytearray(data))

        for mode, capacity, start, kind, refs in (
                (2, 5, 10, "46dbb908f94f1c9fdd5f53af35a056d4", [3, 4, 5, 6]),
                (1, 4, 20, "74428948984a0884c9b51190cb8bdc71", [7, 8])):
            put(mode, "f787474c88448c866f1f888bdd758327",
                bytes(8)+ints(marker, len(refs), capacity, 0, *refs, marker, 0))
            put(refs[0], kind, ints(marker, 4, capacity, 0, *range(start, start+4)))
            for i in range(4):
                put(start+i, "c59d0da2b049ba0c51365b90ff36783f", ints(marker, 1, mode, 0, 100+i, 0))
            for i, label in enumerate(("Small", "Medium", "Large")):
                put(start+4+i, "ca674172ce4c8386999d86af4bd2eaac", ints(marker, 1, mode, 0, 80, 0)+iam.tag(label))
                if mode == 2:
                    put(refs[i+1], kind, ints(marker, 1, 1, 0, start+4+i)+part+bytes(12)+uid
                        + bytes(15)+ints(90)+iam.tag("BOMx")+b"\1\0")
            if mode == 1:
                put(refs[1], kind, ints(marker, 3, 3, 0, 24, 25, 26)+part+bytes(20))

        def verify(title="Large"):
            iam.factory_bom(rows, lambda r, size: r["data"], 90, [80, 100, 101, 102, 103], title, uid, part)

        verify()
        with self.assertRaises(ValueError):
            verify("Unknown")
        for ref, pos in [(2, 28), (3, 16), (4, 16), (4, -18), (5, -49), (6, 24), (8, 28),
                         (12, 16), (14, 16), (16, 28), (23, 16), (25, 8), (26, 28)]:
            data = rows[ref-1]["data"]
            data[pos] ^= 1
            with self.subTest(ref=ref, pos=pos), self.assertRaises((ValueError, KeyError)):
                verify()
            data[pos] ^= 1

    def test_factory_table_requires_reciprocal_links_and_one_active_member(self):
        origin = 0x80000001
        kind = "967e2826d411bd901000e2962dba09b5"
        data = (bytes(14)+ints(origin)+bytes(18)+ints(0x30000002, 512)+bytes(8)
                + bytes.fromhex("d0cf11e0a1b11ae1")+bytes(504+24))
        root = (bytes(22)+ints(origin+4, 0xffffffff)+bytes(16)+iam.tag("Table")+bytes(4)
                + ints(0x30000002, 3, 5, 0, origin+1, origin+2, origin+3)+b"\0")
        rows = {0: dict(type_id=kind, data=bytearray(root))}
        for i in range(1, 4):
            row = (bytes(22)+ints(origin+4, i)+bytes(16)+iam.tag(f"Member = Example {i}")
                   + ints(origin, 0x30000002, 0)+bytes([i == 3]))
            rows[i] = dict(type_id=kind, data=bytearray(row), payload_len=len(row))

        def verify():
            iam.factory_table(rows, lambda r, size: r["data"], dict(ordinal=4), data)

        verify()
        for i, offset in [(0, 22), (0, 80), (1, 26), (1, -1), (2, -13), (3, -1)]:
            rows[i]["data"][offset] ^= 1
            with self.subTest(i=i, offset=offset), self.assertRaises((ValueError, KeyError)):
                verify()
            rows[i]["data"][offset] ^= 1

    def test_saved_radial_frames_and_metadata_are_not_interchangeable(self):
        frames = [(1., 0., 0., 3., 0., -1., 0., 2., 0., 0., -1., 0., 0., 0., 0., 1.),
                  (-1., 0., 0., -1., 0., 1., 0., 2., 0., 0., -1., 0., 0., 0., 0., 1.)]
        iam.check_rotation(frames)
        with self.assertRaises(ValueError):
            iam.check_rotation(frames[:1]*2)
        with self.assertRaises(ValueError):
            iam.check_rotation([frames[0], frames[1][:11]+(1.,)+frames[1][12:]])
        parts = {1: ("Base", 1, iam.IDENTITY, ()), 2: ("Pin", 2, frames[0], ()), 3: ("Pin", 2, frames[1], ())}
        meta = bytearray(ints(4))
        for i in (0, 2, 1, 3):
            meta += ints(int(i != 0), 0, i)+struct.pack("<16d", *(parts[i][2] if i else iam.IDENTITY))
            meta += ints(2, 0, 319, i-1, 0, 0, 6, 0) if i > 1 else ints(0, 0, 0, 0, i+1, 0)
        self.assertEqual(iam.metadata(bytes(4), meta, parts, [2, 3]), ([1, 2, 3], False))
        with self.assertRaises(ValueError):
            iam.metadata(bytes(4), meta, parts, [3, 2])
        meta[-20] = 1
        with self.assertRaises(ValueError):
            iam.metadata(bytes(4), meta, parts, [2, 3])

    def test_exact_stream_ownership(self):
        data = packet("test", b"sample")
        compressed = bz2.compress(data)
        read = lambda b: iam.streams(b, ("test",), len(data))
        self.assertEqual(read(compressed), [b"sample"])
        for bad in (compressed[:-1], compressed*2, bz2.compress(data+b"!"),
                    bz2.compress(data[:-1]), bz2.compress(packet("other", b"x"))):
            with self.assertRaises(ValueError):
                read(bad)

    def test_single_grounding_and_graphics_links_must_agree(self):
        first = 0x80000001
        native = dict(
            assembly_occurrences=[dict(node_index=10, record_ordinal=20, ordinal_key=4,
                                       segment_token="dc", related_references=[first+8])],
            assembly_groundings=[dict(record_ordinal=8, flags=0x2000200, segment_token="dc")],
            assembly_placements=[dict(record_ordinal=11, graphics_index=9, segment_token="gr",
                                      object_reference=first+10, attribute_reference=0, owner_reference=0,
                                      transform_encoding=[0x8421, 0x7bde], transform_prefix=False)])
        state = struct.pack("<IH7I", 0, 34, first+23, 0x2000200, first+2, 11, 0xffffffff, 3, first+20)
        owner = (struct.pack("<IHIIIIii", 0, 32, 0, 512, first+2, 10, -1, -1)
                 + ints(0x30000002, 0, 4, 0x30000002, 1, 1, 0, first+8, first+32)
                 + struct.pack("<HI", 512, 1)+iam.tag("DCx")+b"\1\0")
        limit = sys.float_info.max
        graphic = (struct.pack("<IH", 0, 159)+bytes(8)+b"\1"+struct.pack("<HH", 0x8421, 0x7bde)
                   + b"\0\7"+ints(1)+iam.tag("GRx")+b"\1\0"+ints(9, first+10, 1)
                   + struct.pack("<3d", limit, limit, limit)+struct.pack("<3d", -limit, -limit, -limit))
        rows = {
            "am_dc": {8: dict(type_id="614d8790d011f8d10008cabc0663dc09", data=state),
                      20: dict(type_id="604d8790d011f8d10008cabc0663dc09", data=owner, token="dc")},
            "am_graphics": {11: dict(type_id="a26371cad011b2d30008bfbb21eddc09", data=graphic, token="gr")}}

        def read(row, size):
            self.assertEqual(len(row["data"]), size)
            return row["data"]

        with patch.object(flat, "record_payloads", lambda store, doc, name: (rows[name], read)):
            flat.single_placement(None, native)
            for kind, key, offsets in (("am_dc", 8, (13, 30)), ("am_dc", 20, (58, 68)),
                                       ("am_graphics", 11, (15, 21, 37, 41))):
                row = rows[kind][key]
                data = row["data"] = bytearray(row["data"])
                for pos in offsets:
                    data[pos] ^= 1
                    with self.assertRaises(ValueError):
                        flat.single_placement(None, native)
                    data[pos] ^= 1

    def test_single_cache_requires_named_revision_and_document_count(self):
        data = bytearray(struct.pack("<HHI16xI", 65534, 0, 0x2000a, 2))
        for kind, offset in (("d5cdd502-2e9c-101b-9397-08002b2cf9ae", 68),
                             ("d5cdd505-2e9c-101b-9397-08002b2cf9ae", 108)):
            data += uuid.UUID(kind).bytes_le + ints(offset)
        locale = ints(2, 1200, 19, 1033)
        data += ints(40, 2, 1, 24, 0x80000000, 32) + locale
        data += ints(156, 5, 0, 48, 1, 124, 0x80000000, 132, 2, 140, 3, 148)
        data += ints(2, 2, 11) + "SCHEMA_REV".encode("utf-16le") + bytes(4)
        data += ints(3, 15) + "DOCUMENT_COUNT".encode("utf-16le") + bytes(4)
        data += locale + ints(3, 36, 3, 1)
        flat.single_cache_summary(data)
        for pos in range(len(data)):
            data[pos] ^= 1
            with self.assertRaises(ValueError):
                flat.single_cache_summary(data)
            data[pos] ^= 1
        for bad in (data[:-1], data+b"\0", data[:-12]+ints(35, 3, 1)):
            with self.assertRaises(ValueError):
                flat.single_cache_summary(bad)

    def test_revision36_effect_width_does_not_change_the_placement_layout(self):
        _, _, _, buff, world = scene()
        start = world.index(node(iam.SUB, 104))
        end = world.index(iam.tag(iam.EDGES))
        header = node("ARenderList", 1)+ints(5, 1)
        for revision36 in (False, True):
            for padding in (4, 5, 6, 7):
                data = header+world[start:end-5]+bytes(padding)+iam.tag(iam.EDGES)
                reader = iam.Scene(data, buff, False, revision36=revision36)
                self.assertFalse(reader.extended)
                if padding == (6 if revision36 else 5):
                    self.assertEqual(len(reader.group(iam.IDENTITY, "part", False)), 1)
                    self.assertEqual(reader.pos, len(data))
                else:
                    with self.assertRaises(ValueError):
                        reader.group(iam.IDENTITY, "part", False)

    def test_compact_view_needs_both_default_selectors_and_no_other_members(self):
        token = "v"*26
        kinds = ["eac28f32d144c53ef05abeb87d4aabca", "41a2c29dd211cc99a0002aa976d456c9",
                 "21368208d211c6b7a0003ba976d456c9", "2e1ea3ebd2113ae86000f09af1bc87b0"]
        refs = [0x80000003, 0x80000004]
        view = dict(name="Default", member_references=refs, record_ordinal=1, segment_token=token)
        default = iam.tag("Default")
        records = [bytes(4)+b"\1\0"+ints(0x30000002, 1, 1, 0, 0x80000002)+default,
                   bytes(4)+b"\2\0"+default+ints(0x30000002, 2, 2, 0, *refs)
                   + bytes.fromhex("0035000009040200003000000000"),
                   bytes(4)+b"\3\0"+bytes(112)+b"\1",
                   bytes(4)+b"\4\0"+ints(1, 6)+b"\5\x80"+bytes(10)]

        def verify(values, selected="Default", tail=b"", *, planar=False, winding=False, single=False):
            data, rows = b"", []
            for i, value in enumerate(values):
                data += ints(0x100+i)
                rows.append(dict(token=token, type_id=kinds[i], type_index=i, ordinal=i,
                                 payload_len=len(value), payload_offset=len(data),
                                 payload_sha256=hashlib.sha256(value).hexdigest()))
                data += value+ints(len(value))+b"\0"
            data += bytes.fromhex("ffffffff01000100000000000000")+tail
            bulk = dict(token=token, record_state="framed", expanded_len=len(data), record_count=4,
                        expanded_sha256=hashlib.sha256(data).hexdigest())
            native = dict(rse_records=rows, segment_meta=[dict(kind="design_view", token=token,
                          block_count=4, version=8)], segment_bulk=[bulk], design_view_visibility=[],
                          design_view_representations=[view], ufrx=[dict(legacy_active_design_view=selected)])

            class Storage:
                def openstream(self, path):
                    return io.BytesIO(bytes(16)+b"\x04\x01"+zlib.compress(data))

            iam.compact_view(Storage(), native, planar=planar, winding=winding, single=single)

        verify(records)
        for i, offset in [(0, -2), (1, 44), (2, -1), (3, -1)]:
            bad = records.copy()
            bad[i] = bytearray(bad[i])
            bad[i][offset] ^= 1
            with self.assertRaises(ValueError):
                verify(bad)
        with self.assertRaises(ValueError):
            verify(records, "Master")
        with self.assertRaises(ValueError):
            verify(records, tail=b"\0")

        view.update(suffix_len=14, suffix_sha256=hashlib.sha256(records[1][-14:]).hexdigest())
        settings = bytes(4)+b"\4\0"+ints(1, 8, 0x8004, 0x8003, 0, 0)
        single = records[:3]+[settings]
        verify(single, single=True)
        for bad in (records, records[:3]+[settings[:14]+ints(0x8007, 0, 0, 0)],
                    records[:3]+[settings[:-1]+b"\1"]):
            with self.assertRaises(ValueError):
                verify(bad, single=True)
        with self.assertRaises(ValueError):
            verify(single, "Master", single=True)
        with self.assertRaises(ValueError):
            verify(single)
        handle = records[:3]+[bytes(4)+b"\4\0"+ints(1, 9)+b"\10\x80"+bytes(16)]
        verify(handle, winding=True)
        with self.assertRaises(ValueError):
            verify(handle)
        with self.assertRaises(ValueError):
            verify(records, winding=True)
        with self.assertRaises(ValueError):
            verify(handle[:3]+[handle[3][:-2]+b"\1\0"], winding=True)

        view["name"] = "既定"
        localized = [row.replace(default, iam.tag("既定")) for row in records]
        localized[1] = localized[1][:-14]+bytes.fromhex("0015000011040200003000000000")
        localized[3] = bytes(4)+b"\4\0"+ints(1, 8)+b"\7\x80"+bytes(14)
        verify(localized, "既定", planar=True)
        for bad in [records, localized[:3]+records[3:], records[:1]+localized[1:]]:
            with self.assertRaises(ValueError):
                verify(bad, "既定", planar=True)
        with self.assertRaises(ValueError):
            verify(localized, "既定")

    def test_planar_placements_need_distinct_owned_mates_and_signed_flushes(self):
        x, y, z = [1, 0, 0], [0, 1, 0], [0, 0, 1]

        def side(i, u, v):
            plane = dict(kind="plane", origin=[0, 0, 0], u=u, v=v)
            return dict(path=[i+1], occurrence_ordinal=i, occurrence_reference=0x80000001+i, geometry=plane)

        parts, owners, grounds, joints = {}, [], [], []
        for i in range(4):
            m = list(iam.IDENTITY)
            m[3] = -i
            parts[i+1] = ("Part", min(i, 2), tuple(m), ())
            owners.append(dict(ordinal_key=i, occurrence_id=i+1, segment_token="a",
                               related_references=[0x80000001+i]))
            grounds.append(dict(record_ordinal=i, segment_token="a", flags=512 if i else 0x3000200))
            if i:
                for kind, distance, sides in [(1, 0, [side(0, x, y), side(i, y, x)]),
                                              (2, i, [side(i, y, z), side(0, y, z)])]:
                    joints.append(dict(kind=kind, segment_token="a", suppressed=False, flags=512,
                                       bits=0, status=0, sides=sides,
                                       holders=[dict(role=3, value=distance, nominal=distance)]))
        native = dict(assembly_groundings=grounds, assembly_occurrences=owners, am_dc_constraints=joints)
        iam.planar_placements(native, parts)
        for item, field, bad in [(grounds[0], "flags", 0x2000200), (owners[2], "related_references", []),
                                 (joints[1], "sides", joints[1]["sides"][::-1]),
                                 (joints[2], "sides", joints[0]["sides"]),
                                 (joints[0]["sides"][0]["geometry"], "u", y),
                                 (joints[0], "suppressed", True), (parts, 4, parts[3])]:
            old, item[field] = item[field], bad
            with self.subTest(field=field), self.assertRaises(ValueError):
                iam.planar_placements(native, parts)
            item[field] = old

    def test_compact_inserts_confirm_not_compute_the_placements(self):
        parts = scene()[0]
        # Local Y on the second part points along negative X after rotation.
        sides = []
        for key, centre, normal in [(1, [4, 0, 0], [1, 0, 0]), (2, [0, 0, 0], [0, 1, 0])]:
            circle = dict(kind="circle", centre=centre, normal=normal, radius=key)
            sides.append(dict(path=[key], occurrence_ordinal=10+key,
                              occurrence_reference=0x8000000b+key, geometry=circle))
        joint = dict(kind=5, segment_token="a", suppressed=False, status=0, bits=0,
                     flags=0x1c00200, holders=[dict(role=3, value=0, nominal=0)], sides=sides)
        grounds = [dict(record_ordinal=i, segment_token="a", flags=flags)
                   for i, flags in [(11, 0x2000200), (12, 512)]]
        native = dict(am_dc_constraints=[joint], assembly_groundings=grounds)
        iam.compact_inserts(native, parts)
        for item, field, bad in [(joint, "suppressed", True), (sides[0], "path", [2]),
                                 (sides[1], "occurrence_reference", 0x8000000c),
                                 (sides[1]["geometry"], "normal", [0, -1, 0]),
                                 (sides[0]["geometry"], "centre", [0, 0, 0])]:
            old, item[field] = item[field], bad
            with self.assertRaises(ValueError):
                iam.compact_inserts(native, parts)
            item[field] = old

    def test_winding_inserts_bind_each_grip_to_its_own_spindle(self):
        rotation = (0., 0., 1., 0., 0., 1., 0., 0., -1., 0., 0., 0., 0., 0., 0., 1.)
        parts = {k: ("Part", k, rotation if k in (3, 5) else iam.IDENTITY, ()) for k in iam.WINDING_KEYS}
        grounds = [dict(record_ordinal=k, segment_token="a", flags=0x2000200 if k == 2 else 512)
                   for k in parts]
        instances = [dict(occurrence_id=k, related_references=[0x80000001+k]) for k in parts]

        def side(key, sign):
            normal = [sign, 0, 0] if key in (3, 5) else [0, 0, sign]
            circle = dict(kind="circle", centre=[0, 0, 0], normal=normal, radius=1)
            return dict(path=[key], occurrence_ordinal=key, occurrence_reference=0x80000001+key, geometry=circle)

        joints = [dict(kind=5, segment_token="a", suppressed=False, status=0, bits=0,
                       flags=0x1800200 if b == 2 else 0x1c00200,
                       holders=[dict(role=3, value=0, nominal=0)],
                       sides=[side(a, 1 if b == 2 else -1), side(b, -1)])
                  for a, b in [(3, 2), (5, 2), (8, 5), (7, 3)]]
        native = dict(am_dc_constraints=joints, assembly_groundings=grounds, assembly_occurrences=instances)
        iam.compact_inserts(native, parts, winding=True)
        self.assertEqual([[r[2] for r in part[3]] for part in parts.values()], [[2, 2], [0, 0], [0, 0], [2], [2]])
        with self.assertRaises(ValueError):
            iam.compact_inserts(native, parts)
        for item, field, bad in [(joints[0], "flags", 0x1c00200), (joints[3], "flags", 0x1800200),
                                 (instances[0], "related_references", [0x80000004]),
                                 (joints[2]["sides"][0]["geometry"], "normal", [0, 0, 1]),
                                 (joints[3], "sides", [side(7, -1), side(5, -1)])]:
            old, item[field] = item[field], bad
            with self.assertRaises(ValueError):
                iam.compact_inserts(native, parts, winding=True)
            item[field] = old

    def test_winding_spindle_rim_is_perpendicular_to_local_x(self):
        ring = [(2, math.cos(i*math.tau/16), math.sin(i*math.tau/16)) for i in range(16)]
        edges = set(zip(ring, ring[1:]+ring[:1]))
        iam.check_rim(edges, (2, 0, 0), 1, axis=0)
        with self.assertRaises(ValueError):
            iam.check_rim(edges, (2, 0, 0), 1)
        edges.pop()
        with self.assertRaises(ValueError):
            iam.check_rim(edges, (2, 0, 0), 1, axis=0)

    def test_winding_bounds_round_trip_only_expands_rotated_axes(self):
        box = (-1., -2., 0., 3., 4., 1.)
        raw = bytes(122)+struct.pack("<6d", *box)
        self.assertEqual(flat.winding_bounds(raw, iam.IDENTITY), box)
        c = math.sqrt(0.5)
        pose = (c, -c, 0., 2., c, c, 0., 3., 0., 0., 1., 4., 0., 0., 0., 1.)
        self.assertEqual(flat.winding_bounds(raw, pose), (-4., -4., 0., 6., 6., 1.))

    def test_optional_texture_only_accepts_a_complete_leading_frame(self):
        names = ("stream_mesh_000", "world")
        graphics = packet(names[0], b"M")+packet(names[1], b"W")
        overlay = packet("test_dds", b"DDS |\0\0\0"+bytes(120))

        def read(data):
            return iam.streams(bz2.compress(data), names, 512, optional_texture=True)

        self.assertEqual(read(graphics), [None, b"M", b"W"])
        self.assertEqual(read(overlay+graphics), ["test_dds", b"M", b"W"])
        for bad in [graphics+overlay, overlay*2+graphics, overlay[:-1]+graphics,
                    packet("other", b"x")+graphics, overlay+graphics[:-1]]:
            with self.assertRaises(ValueError):
                read(bad)

    def test_texture_overlay_reuses_one_mesh_without_reading_dds(self):
        key = "stored_dds"
        data = b"DDS |\0\0\0"+bytes(120)
        for name, value in [(key, data), ("../stored_dds", data), (key, b"not DDS")]:
            stream = bz2.compress(packet(name, value)+packet("world", b"!"))
            if name == key and value == data:
                self.assertEqual(iam.streams(stream, (None, "world"), 512), [key, b"!"])
            else:
                with self.assertRaises(ValueError):
                    iam.streams(stream, (None, "world"), 512)
        parts, aux, meta, buff, world = scene()
        meta = meta[:4]+b"".join(meta[i:i+164]+bytes(8) for i in range(4, len(meta), 164))
        world = world.replace(iam.tag("InventorOGSLODNode"), bytes(4)+iam.tag("InventorOGSLODNode"))
        world = world.replace(iam.tag(iam.EDGES), bytes(1)+iam.tag(iam.EDGES))
        start, end = world.index(iam.tag(iam.SUB)), world.index(iam.tag(iam.EDGES))
        draw = node(iam.SUB, 300)+b"\1"+matrix(iam.IDENTITY)+bytes(5)+b"\1"
        draw += iam.tag("RenderItem")+matrix(iam.IDENTITY)+b"\1"+node("SimpleMesh", 2)+b"\1"
        draw += node("AdvancedMaterialEffectInstance", 301)+2*iam.tag("OGS.Devices.ASimpleTexture")
        draw += iam.tag(key)+b"\1\1\2"+bytes(5)+iam.tag(iam.NESTED_END)
        nested = node(iam.NESTED, 302)+b"\1"+matrix(iam.IDENTITY)+bytes(5)
        def display(parent, overlay):
            stream = world[:start]+parent+world[start:end]+overlay+world[end:]
            return iam.mesh(parts, aux, meta, buff, stream, texture=key)

        self.assertEqual(display(nested, draw), iam.mesh(*scene()))
        for parent, overlay in [(nested, draw.replace(iam.tag(key), iam.tag("wrong_dds"))),
                                (nested, draw.replace(node("SimpleMesh", 2), node("SimpleMesh", 9))),
                                (nested.replace(matrix(iam.IDENTITY), matrix(parts[2][2])), draw),
                                (nested, b""), (b"", draw)]:
            with self.assertRaises(ValueError):
                display(parent, overlay)

    def test_paired_patterns_keep_surfaces_after_the_overlay(self):
        _, _, _, buff, world = scene()
        start, end = world.index(iam.tag(iam.SUB)), world.index(iam.tag(iam.EDGES))
        first = world[start:end]+b"\0"
        nested = node(iam.NESTED, 302)+b"\1"+matrix(iam.IDENTITY)+bytes(5)
        overlay = node(iam.SUB, 300)+b"\1"+matrix(iam.IDENTITY)+bytes(5)+b"\1"
        overlay += iam.tag("RenderItem")+matrix(iam.IDENTITY)+b"\1"+node("SimpleMesh", 2)+b"\1"
        overlay += node("AdvancedMaterialEffectInstance", 301)+2*iam.tag("OGS.Devices.ASimpleTexture")
        overlay += iam.tag("key_dds")+b"\1\1\2"+bytes(5)+iam.tag(iam.NESTED_END)
        later = first.replace(node(iam.SUB, 104), node(iam.SUB, 401))
        later = later.replace(node("SimpleMesh", 2), node("SimpleMesh", 402))
        later = later.replace(node("VertexBuffer", 4), node("VertexBuffer", 404))
        later = later.replace(node("AIndexBuffer", 5), node("AIndexBuffer", 405))
        later = later.replace(node("VertexFormat", 3), node("VertexFormat", 403))
        later = later.replace(ints(0, 128, 1), ints(152, 128, 1)).replace(ints(128, 24), ints(280, 24))
        data = node("ARenderList", 1)+ints(5, 1)+nested+first+overlay+later+iam.tag(iam.EDGES)
        reader = iam.Scene(data, buff[:152]*2, True, texture="key_dds", paired=True)
        self.assertEqual(len(reader.group(iam.IDENTITY, "part", False)), 2)
        self.assertEqual(reader.used, 304)
        with self.assertRaises(ValueError):
            iam.Scene(data, buff[:152]*2, True, texture="key_dds").group(iam.IDENTITY, "part", False)

    def test_winding_material_pass_repeats_a_mesh_not_a_new_surface(self):
        def draw(i, mesh, *, repeat=False):
            pose = matrix(iam.IDENTITY)
            data = node(iam.SUB, 100+i)+b"\1"+pose+bytes(5)+b"\1"+iam.tag("RenderItem")+pose
            data += b"\1"+node("SimpleMesh", mesh)+b"\1"+node("AdvancedMaterialEffectInstance", 200+i)
            data += bytes(80)
            if not repeat:
                return data+b"\1"+bytes(6)
            if i == 2:
                data += 2*iam.tag("OGS.Devices.ASimpleTexture")+iam.tag("key_dds")
            return data+b"\1\1\2"+bytes(5)+iam.tag(iam.NESTED_END)

        def nested(i, mesh):
            return (node(iam.NESTED, 300+i)+b"\1"+matrix(iam.IDENTITY)+bytes(5)
                    + draw(i, mesh)+draw(i+1, mesh, repeat=True))

        def read(data, winding=True):
            reader = iam.Scene(node("ARenderList", 1)+ints(5, 1)+data, b"", False,
                               texture="key_dds", winding=winding)
            for key in range(2, 6):
                reader.meshes[f"{key:016X}".encode("utf-16le")] = ("p", False, None)
            return reader.group(iam.IDENTITY, "p", False)

        first, middle, last = nested(1, 2), draw(3, 3), nested(4, 4)
        end = iam.tag(iam.EDGES)
        self.assertEqual(len(read(first+middle+last+end)), 3)
        with self.assertRaises(ValueError):
            read(first+middle+last+end, winding=False)
        for data in [first+last, first+middle+last.replace(draw(5, 4, repeat=True), draw(5, 5, repeat=True)),
                     first+middle+last.replace(iam.tag(iam.NESTED_END), b""),
                     first+middle+last.replace(bytes(80), iam.tag("key_dds")+bytes(80))]:
            with self.assertRaises(ValueError):
                read(data+end)

    def test_indexed_surface_preserves_seams_but_rejects_bad_winding(self):
        _, _, _, buff, _ = scene()
        points = [struct.unpack_from("<6f", buff, 32*i) for i in range(4)]
        ids = list(struct.unpack_from("<12H", buff, 128))
        self.assertEqual(iam.indexed_surface(points, ids), {})
        # Duplicate an index at a seam, not a triangle.
        seamed = [4, *ids[1:]]
        self.assertEqual(iam.indexed_surface(points+[points[0]], seamed), {})
        for vertices, indices in [(points, ids[:-3]), (points, ids+ids[:3]),
                                   (points, ids[:3][::-1]+ids[3:]), (points, ids[::-1]),
                                   (points+points, ids+[i+4 for i in ids]),
                                   (points+[(5., 0., 0., 1., 0., 0.)], ids)]:
            with self.assertRaises((ValueError, KeyError)):
                iam.indexed_surface(vertices, indices)

    def test_direction_pair_needs_both_original_paths_and_aligned_frames(self):
        holder = dict(role=4, nominal=0, value=0)
        joint = dict(kind=3, flags=0x1000200, holders=[holder], segment_token="A",
                     status=0, bits=0, suppressed=False, sides=[])
        native = dict(assembly_groundings=[], ufrx_occurrences=[], am_dc_constraints=[joint])
        for i in range(2):
            native["assembly_groundings"].append(dict(record_ordinal=i+1, segment_token="A",
                                                       flags=512 if i else 0x2000200))
            native["ufrx_occurrences"].append(dict(ordinal=i, occurrence_id=i+10))
            joint["sides"].append(dict(occurrence_ordinal=i+1, occurrence_reference=0x80000002+i,
                path=[i+10], geometry=dict(kind="direction", direction=[1., 0., 0.])))
        matrices = {10: iam.IDENTITY, 11: iam.IDENTITY}
        iam.check_directions(native, matrices)
        side = joint["sides"][1]
        for obj, key, bad in [(holder, "value", 1), (joint, "suppressed", True),
                              (side, "occurrence_reference", 1), (side, "path", [10]),
                              (side["geometry"], "direction", [-1., 0., 0.])]:
            old = obj[key]
            obj[key] = bad
            with self.assertRaises(ValueError):
                iam.check_directions(native, matrices)
            obj[key] = old

    def test_separate_shells_are_counted_and_checked_individually(self):
        _, _, _, data, _ = scene()
        vertices = [struct.unpack_from("<6f", data, i*32) for i in range(4)]
        cells = list(struct.unpack_from("<12H", data, 128))
        def copy(offset):
            return [(v[0]+offset, *v[1:]) for v in vertices]
        both = cells+[i+4 for i in cells]
        iam.validate(vertices+copy(3), both, (), shells=2)
        with self.assertRaises(ValueError):
            iam.validate(vertices+copy(3), both, ())
        with self.assertRaises(ValueError):
            iam.validate(vertices+copy(1), both, (), shells=2)
        with self.assertRaises(ValueError):
            iam.validate(vertices, cells, (), shells=2)
        # A smaller inward shell must fail even with positive total volume.
        inward = [(3+x/2, y/2, z/2, -a, -b, -c) for x, y, z, a, b, c in vertices]
        with self.assertRaises(ValueError):
            iam.validate(vertices+inward, cells+[i+4 for i in reversed(cells)], (), shells=2)

    def test_projected_reference_warning_is_specific_and_not_a_blanket_exemption(self):
        native = dict(am_dc_constraints=[dict(segment_token="segment")])
        first = [f"inventor:assembly:constraint#segment-{k} (kind 11 is a projected reference)"
                 for k in (72, 79, 86)]
        warning = dict(severity="warning", code=dict(kind="namespaced", value=dict(
            namespace="inventor", code="assembly.constraint-projection-native", kind="feature_history_retained")),
            message="7 assembly constraint(s) keep their native records; first: " + "; ".join(first))
        other = dict(severity="error")
        report = dict(decode_report=dict(losses=[warning, other]))
        self.assertEqual(flat.projections(native, report)["decode_report"]["losses"], [other])
        self.assertEqual(len(report["decode_report"]["losses"]), 2)
        for bad in ([], [warning, warning], [dict(warning, severity="error")],
                    [dict(warning, message=warning["message"].replace("segment-72", "other-72"))]):
            with self.assertRaises(ValueError):
                flat.projections(native, dict(decode_report=dict(losses=bad)))

        single = dict(warning, message="1 assembly constraint(s) keep their native records; first: "
                      + first[0].replace("segment-72", "segment-41"))
        projected = dict(decode_report=dict(losses=[single, other]))
        self.assertEqual(flat.projections(native, projected, contact=True)["decode_report"]["losses"], [other])
        with self.assertRaises(ValueError):
            flat.projections(native, report, contact=True)
        with self.assertRaises(ValueError):
            flat.projections(native, projected)

    def test_two_seed_rotation_requires_orientation_and_ground_frame(self):
        base = (1, 0, 0, 2, 0, 0, -1, 3, 0, 1, 0, 4, 0, 0, 0, 1)
        seed = (*base[:3], 5, *base[4:])
        c = math.sqrt(0.5)
        member = (c, -c, 0, 4+c, 0, 0, -1, 3, c, c, 0, 4+c, 0, 0, 0, 1)
        patterns.rotation(base, seed, member, (2, 0), math.pi/4)
        for bad in (iam.IDENTITY, (*seed[:3], 4+c, *seed[4:11], 4+c, *seed[12:])):
            with self.assertRaises(ValueError):
                patterns.rotation(base, seed, bad, (2, 0), math.pi/4)
        with self.assertRaises(ValueError):
            patterns.rotation(iam.IDENTITY, seed, member, (2, 0), math.pi/4)

    def test_contact_render_order_does_not_reorder_the_saved_transforms(self):
        parts = {}
        meta = bytearray(ints(7))
        for key in range(7):
            matrix = list(iam.IDENTITY)
            matrix[7] = key
            if key:
                parts[key] = ("part", "ref", tuple(matrix), ())
            meta.extend(struct.pack("<3I16d16xB23x", int(bool(key)), 0, key, *matrix, 1+bool(key)))
        self.assertEqual(iam.metadata(bytes(7), meta, parts, contact=True), ([1, 4, 5, 2, 6, 3], True))
        with self.assertRaises(ValueError):
            iam.metadata(bytes(7), meta, parts)
        meta[-1] = 1
        with self.assertRaises(ValueError):
            iam.metadata(bytes(7), meta, parts, contact=True)

    def test_contact_short_pose_requires_every_omitted_unit_with_its_sign(self):
        matrix = (0, -1, 0, 3, 1, 0, 0, 4, 0, 0, 1, 5, 0, 0, 0, 1)
        self.assertEqual(flat.contact_pose(4, matrix),
                         struct.pack("<I9d", 0x70028412, 0, 0, 3, 0, 0, 4, 0, 0, 5))
        for i in (1, 4, 10):
            changed = list(matrix)
            changed[i] *= -1
            with self.assertRaises(ValueError):
                flat.contact_pose(4, changed)

    def test_body_roster_preserves_two_boxes_under_one_occurrence(self):
        def body(key, high):
            return (ints(key, 0x30000002, 1, 1, 0x10000000, key, 1)
                    + struct.pack("<6d", -1, -2, -3, high, 2, 3)+ints(0))

        prefix = bytes(78)+ints(0x30000006, 2, 0, 0x30000002)
        first, second = body(2, 1), body(26, 0.1)
        suffix = iam.tag("既定")
        record = prefix+first+second+suffix
        boxes = iam.body_boxes(record)
        self.assertEqual(list(boxes), [2, 26])
        self.assertEqual(boxes[26][3], struct.unpack("<f", struct.pack("<f", 0.1))[0])
        for bad in (prefix+first+suffix, prefix+second+suffix, prefix+first*2+suffix,
                    prefix+first+body(26, -1)+suffix, prefix+first+body(26, math.nan)+suffix,
                    record[:-1], record+b"!"):
            with self.assertRaises(ValueError):
                iam.body_boxes(bad)
        for index in (78, 82, 98, 114, 118, 170, 194, 198, 250):
            bad = bytearray(record)
            bad[index] ^= 1
            with self.assertRaises(ValueError):
                iam.body_boxes(bad)

    def test_render_node_needs_the_expected_body_as_well_as_the_path(self):
        _, _, _, buff, world = scene()
        pos = world.index(node("InventorOGSLODNode", 102))-12
        world[pos:pos+4] = ints(26)
        for key, body in ((1, 2), (2, 26), (1, 17)):
            with self.assertRaises(ValueError):
                iam.Scene(world, buff, False).occurrence(key, body)
        bounds = iam.Scene(world, buff, False).occurrence(1, 26)
        self.assertEqual(bounds, (-1, -1, -1, 1, 1, 1))

    def test_selected_appearances_require_distinct_direct_paths(self):
        rows = {}
        for k in range(1, 14):
            style = bytes(4)+struct.pack("<H", 8+2*k)+ints(0x80000011+k)+iam.tag("滑らか - 黒")+ints(0)
            path = bytes(4)+struct.pack("<H", 9+2*k)+ints(0x30000002, 1, 1, 0, k)
            path += (ints(515) if k == 1 else b"")+ints(0x7bde8421, 0, 0)+ints(k)*8
            rows[3+k] = dict(type_id="2133049bd21187a9a0002ea976d456c9", data=style)
            rows[16+k] = dict(type_id="553a6b21d31123656000f587346bfbb0", data=path)

        def read(row, size):
            self.assertEqual(len(row["data"]), size)
            return bytes(row["data"])

        iam.appearance_paths(rows, read)
        for i, index in ((4, 6), (16, -1), (17, 26), (18, 22), (29, -1)):
            original = rows[i]["data"]
            rows[i]["data"] = bytearray(original)
            rows[i]["data"][index] ^= 1
            with self.assertRaises(ValueError):
                iam.appearance_paths(rows, read)
            rows[i]["data"] = original
        rows[18]["data"] = rows[18]["data"][:-32]+rows[17]["data"][-32:]
        with self.assertRaises(ValueError):
            iam.appearance_paths(rows, read)

    def test_nested_metadata_composes_parent_before_child(self):
        parent = (0., -1., 0., 4., 1., 0., 0., 1., 0., 0., 1., 0., 0., 0., 0., 1.)
        local = list(iam.IDENTITY)
        local[3] = 2.
        parts = {k: ("Part", k, parent if k == 1 else iam.IDENTITY, ()) for k in (1, 2, 3)}

        def record(path, matrix):
            return (ints(len(path), 0, *(path or (0,)))+struct.pack("<16d", *matrix)
                    +ints(0, 0, 0, 0, 2 if path else 1, 0))

        prefix = ints(17)+record((), iam.IDENTITY)+record((1,), parent)
        suffix = b"".join(record((1, k), local) for k in range(2, 14))
        suffix += record((2,), iam.IDENTITY)+record((3,), iam.IDENTITY)
        data = prefix+record((1, 1), local)+suffix
        placed = nested.placements(bytes(17), data, parts)
        self.assertEqual(placed["1:1"][3:12:4], (4., 3., 0.))
        for bad in (data[:-1], data+b"!", prefix+suffix, prefix+record((1, 2), local)+suffix,
                    prefix+record((1, 1), [-1., *local[1:]])+suffix):
            with self.assertRaises(ValueError):
                nested.placements(bytes(17), bad, parts)

    def test_nested_view_binds_each_style_to_a_child_of_the_selected_group(self):
        rows = {}

        def add(i, kind, number, value):
            rows[i] = dict(type_id=kind, data=struct.pack("<IH", 0, number)+value)

        add(4, "f5e1ddd4814ccefc2195bbb6b3e3e2cf", 8, ints(0x80000006)+iam.tag("既定")
            +ints(0x30000002, 13, 13, 0, *range(0x80000007, 0x80000014))+b"\1")
        add(5, nested.PATH, 9, ints(0x30000002, 1, 1, 0, 1, 515, 0x7bde8421, 0, 0)+ints(99)*8)
        for k in range(1, 14):
            add(5+k, "2133049bd21187a9a0002ea976d456c9", 13+k,
                ints(0x80000013+k)+iam.tag("滑らか - 黒")+ints(0))
            add(18+k, nested.PATH, 26+k, ints(0x30000002, 2, 2, 0, 1, k, 0x7bde8421, 0, 0)+ints(k)*8)

        def verify():
            iam.appearance_paths(rows, lambda row, size: row["data"], nested=True)

        verify()
        for i, index in ((4, 6), (4, -1), (5, 22), (6, 6), (19, 22), (20, 26), (31, -1)):
            original = rows[i]["data"]
            bad = bytearray(original)
            bad[index] ^= 1
            rows[i]["data"] = bytes(bad)
            with self.assertRaises(ValueError):
                verify()
            rows[i]["data"] = original

    def test_nested_body_inventory_rejects_lost_solid_even_with_every_path_present(self):
        rows, links, direct = {}, {}, {}
        box = struct.pack("<6d", -1, -2, -3, 1, 2, 3)
        frames = dict.fromkeys(nested.PATHS, iam.IDENTITY)
        ids = [struct.pack("<IHHB7x", j, 0, 0x4000, 0x80) for j in range(4)]

        def add(t, data):
            rows[len(rows)] = dict(type_id=t, data=struct.pack("<IH", 0, 1+len(rows))+data)

        for i, key in enumerate(nested.PATHS, 1):
            path = list(map(int, key.split(":")))
            depth = len(path)
            encoded = bytes(76 if i == 1 else 92)
            name = "" if i == 1 else "滑らか - 濃い海緑"
            if depth == 2:
                encoded = struct.pack("<HH12d", 0x8000, 0x7000, *iam.IDENTITY[:12])
                name = "既定"
            else:
                direct[key] = encoded, box
            prefix = ints(0x30000002, depth, depth, 0, *path)+encoded
            links[key] = bytes([i])*269
            owner = bytes([i])*32
            suffix = owner[:16]+ids[3] if i == 1 else owner
            add(nested.PATH, prefix+ints(0)+iam.tag(name)+suffix)
            if i != 1:
                for body in ((2, 26) if i == 2 else (2,)):
                    add(nested.BODY, prefix+ints(0x2000000, 0)+owner+ints(body, body)+box+owner[:16])

        def parse():
            return nested.bodies(rows, lambda row, size: row["data"], frames, links, direct, ids[:3])

        roster = parse()
        self.assertEqual(len(roster), 15)
        self.assertEqual(list(roster["1:1"]), [2, 26])
        initial = ids[0]
        for bad in (bytes(16), ids[1], ids[3]):
            ids[0] = bad
            with self.assertRaises(ValueError):
                parse()
        ids[0] = initial
        second = rows.pop(3)
        with self.assertRaises(ValueError):
            parse()
        rows[3] = rows[2]
        with self.assertRaises(ValueError):
            parse()
        rows[3] = second
        for offset in (-104, -72, -68, -16):
            raw = bytearray(second["data"])
            raw[offset] ^= 1
            rows[3] = dict(second, data=raw)
            with self.assertRaises(ValueError):
                parse()

    def test_nested_component_group_keeps_separate_placed_ranges(self):
        parts, aux, meta, buff, world = scene()
        old = ints(1, 1)+"1".encode("utf-16le")+ints(2, 3, 0)
        new = ints(3, 3)+"1:1".encode("utf-16le")+ints(2, 3, 0)
        world = world.replace(old, new, 1)
        # Both occurrences reuse the same edge mesh as well as the same faces.
        buff += struct.pack("<6f2H", -1, -1, -1, 1, 1, 1, 0, 1)
        for i in (1, 2):
            transform = matrix(parts[i][2])
            draw = node(iam.SUB, 100*i+5)+b"\1"+transform+bytes(5)+b"\1"
            draw += iam.tag("RenderItem")+transform+b"\1"+node("SimpleMesh", 7)
            if i == 1:
                draw += struct.pack("<6f", -1, -1, -1, 1, 1, 1)+b"\1"+node("VertexFormat", 8)
                draw += ints(1, 2, 0, 0, 0, 0, 0, 2)+b"\1"+node("VertexBuffer", 9)+b"\0\1"
                draw += node("VertexFormat", 8)+ints(1, 0, 152, 24, 1)+b"\1"
                draw += node("AIndexBuffer", 10)+bytes(5)+ints(176, 4, 1)
            draw += b"\1"+node("InventorAdvancedEffectInstance", 11)+bytes(80)+b"\1"+bytes(5)
            both = iam.tag(iam.EDGES)+iam.tag(iam.END)
            world = world.replace(both, iam.tag(iam.EDGES)+draw+iam.tag(iam.END), 1)
        leaves = {"1:1": parts[1], "2": parts[2]}
        roster = {key: {2: (-1, -1, -1, 1, 1, 1)} for key in leaves}
        data = iam.mesh(leaves, aux, meta, buff, world, roster=roster, group="Group")
        self.assertTrue(data.endswith("1\t0\tGroup · 1\n2\t4\tOne · 1:1\n1\t4\tTwo · 2\n".encode()))

    def test_shared_local_mesh_is_placed_twice(self):
        _, header, data = iam.mesh(*scene()).split(b"\n", 2)
        self.assertEqual(header.split()[:4], [b"8", b"8", b"detail", b"mm"])
        scale = float(header.split()[-1])
        self.assertAlmostEqual(scale, 10*11**0.5)
        for i, point in [(0, (-10, 10, 10)), (4, (10, 10, 10))]:
            for x, expected in zip(struct.unpack_from("<3f", data, 24*i), point):
                self.assertAlmostEqual(x*scale, expected, places=5)
        self.assertTrue(data.endswith("1\t4\tOne · 1\n1\t4\tTwo · 2\n".encode()))

    def test_refuse_incomplete_ambiguous_or_moved_instances(self):
        parts, aux, meta, buff, world = scene()
        bad = parts.copy()
        bad[2] = ("Other", "other", parts[2][2], ())
        for args in [(bad, aux, meta, buff, world), (parts, aux, meta, buff+b"!", world),
                     (parts, aux, meta, buff, world[:-1]), (parts, aux, meta, buff,
                      world.replace(iam.tag("RenderItem"), iam.tag("HiddenItem"), 1))]:
            with self.assertRaises(ValueError):
                iam.mesh(*args)
        for data, index in [(meta, 4+2*164+8), (meta, 4+2*164+12+31),
                            (buff, 128), (buff, 15), (world, world.rindex(matrix(parts[2][2]))+51),
                            (world, world.index(node("VertexFormat", 3))+5)]:
            data[index] ^= 0x40
            with self.assertRaises((ValueError, KeyError)):
                iam.mesh(parts, aux, meta, buff, world)
            data[index] ^= 0x40


if __name__ == "__main__":
    unittest.main()
