"""Synthetic Inventor display streams; no Autodesk documents required."""
import bz2
from pathlib import Path
import struct
import sys
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import inventor_assembly as iam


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
    parts = {1: ("One", "p", first), 2: ("Two", "p", second)}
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

    def test_exact_stream_ownership(self):
        data = packet("test", b"sample")
        compressed = bz2.compress(data)
        read = lambda b: iam.streams(b, ("test",), len(data))
        self.assertEqual(read(compressed), [b"sample"])
        for bad in (compressed[:-1], compressed*2, bz2.compress(data+b"!"),
                    bz2.compress(data[:-1]), bz2.compress(packet("other", b"x"))):
            with self.assertRaises(ValueError):
                read(bad)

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
        bad[2] = ("Other", "other", parts[2][2])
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
