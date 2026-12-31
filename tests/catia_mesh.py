"""Original one-body CATPart display fixture. No vendor files or identifiers."""
from itertools import combinations
import math
from pathlib import Path
import runpy
import struct
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "tools"))
import catia_mesh as reader
import catia_cgm as cgm
import catia_linked as linked
import catia_clip as clip

visibility = runpy.run_path(str(ROOT / "tests/catia_visibility.py"))
pack = struct.pack


def package(entries):
    data = bytearray(reader.MAGIC + bytes(8) + b"\xff"*8 + bytes(40))
    directory = bytearray(b"CATIA_V5 CB0001\0")
    for name, stream in entries:
        name = (name + "\0").encode("utf-16le")
        directory.extend(bytes(20) + pack("<H", len(name)) + name + b"\0")
        parts = stream if isinstance(stream, tuple) else (stream,)
        size = sum(map(len, parts))
        directory.extend(pack(">H10xI64xI", 86+20*len(parts), size, len(parts)))
        for part in parts:
            size -= len(part)
            directory.extend(pack(">5I", len(data)+size, len(part), len(part),
                                  sum(map(len, parts))-size-len(part), 0))
        data.extend(b"".join(reversed(parts)))
    directory.extend(pack(">I", len(directory) + 12) + b"CB__END\0")
    struct.pack_into(">II", data, 8, len(data), len(directory))
    return bytes(data + directory)


def declaration(kind, i):
    return (bytes(8) + b"\x01\0\x03\0" + pack("<I", i) + b"\x01\0\x6c\0\x02\0\0\0"
            + bytes(8) + b"\x02\0\x81\x20" + bytes(4) + kind
            + b"\0CATFeatCont\0\x03\0\xf7\0\x03\0\0\0" + pack(">4I", i, 2, 3, 4))


def properties(name):
    fields = bytearray()
    for value in ("\x03CATPropertySets", "\x03CATStorageProperty", name):
        raw = (value + "\0").encode("utf-16be")
        fields.extend(pack(">IIHI", 14 + len(raw), 0, 2, len(raw)) + raw)
    return pack(">III", len(fields) + 12, 0, 3) + fields


def scene(rep):
    def group(identity, children):
        return (reader.FRAME + bytes(21) + pack("<I", identity) + b"\xff\x03\x01\0\0\xff"
                + pack("<I", children))

    root, body, result = visibility["PATH"]
    data = b"\0\0\x05" + group(root, 5)
    for i in range(3):
        data += b"\0\x62\0\0\x04" + group(i+100, 1)
        data += b"\0\x64\xff\x9a\xff\xff\xff\0\0\x04" + reader.FRAME + bytes(21)
        data += pack("<I", i+1) + bytes(61)
    data += b"\0\x62\0\0\x04" + group(body, 1) + b"\0\x62\0\x30\x04" + group(result, 1)
    data += b"\0\x95\xff" + pack("<I", 39 + len(rep))
    data += b"\0\x30\x04" + reader.FRAME + bytes(21) + pack("<I", 4) + rep
    data += (b"\0\x62\0\0\x14\x04\xff\xff\xff\xff\xff" + bytes(26)
             + b"\xff\x03\0\0\0\xff" + bytes(6) + b"\x80\x3f")
    return b"\xa3\xff" + pack("<I", len(data) + 4) + data


def tetrahedron(compact=False, *, planar=False):
    points = [(0., 0., 0.), (1., 0., 0.), (0., 1., 0.), (0., 0., 1.)]
    cells = [(0, 2, 1), (0, 1, 3), (0, 3, 2), (1, 2, 3)]
    rep = b"\xff\xff\x02\0\x01\xff" + pack("<IBI", 4, 255, 4) + bytes(5)
    if compact:
        rep = b"\xff\xff\x02\0\x01\x04" + pack("<I", 4) + bytes(2)
    if planar:
        rep = b"\xff\xff\x02\0\x01\x04" + bytes(6) + b"\x0c"
    else:
        rep += b"\xff" + pack("<I", 12)
    rep += b"".join(pack("<3f", *p) for p in points)
    if compact:
        rep += b"\xff" + pack("<I", 8)
    rep += pack("<f", .2) + b"\0\x03\x02\x0a\x04" if planar else b"\0\x04\x02\x0a\x04"
    surf = b"\xff" + bytes(11) + b"\x53\0"
    for i, ids in enumerate(cells, 1):
        a, b, c = samples = [points[index] for index in ids]
        u = reader.cross_product(reader.subtract(b, a), reader.subtract(c, a))
        normal = tuple(x / math.hypot(*u) for x in u)
        if compact:
            rep += b"\x01\x41\x01\xff" + pack("<I", 3) + bytes(ids)
        else:
            rep += b"\x01\x49\x01\xff" + pack("<I3f", 3, *normal) + pack(">3B" if planar else ">3H", *ids)
        center = [max(col)/2 for col in zip(*samples)]
        centroid = [sum(col)/3 for col in zip(*samples)]
        surf += pack("<I", i) + (bytes(2) if compact else b"\x02\0\x33\x32")
        surf += pack("<10fB", *center, *center, *centroid, 2., 1)
    rep += b"\x30\x04\x04\xff\0\0\0\0"*4
    edges = list(combinations(range(4), 2))
    for k, group in enumerate([edges] if planar else [edges[:3], edges[3:]], 1):
        rep += bytes([1, k, len(group)])
        for a, b in group:
            rep += b"\x02\x02" + pack(">2B" if compact or planar else ">2H", a, b)
            incident = [i for i, row in enumerate(cells) if a in row and b in row]
            surf += pack("<BIH4B", 0x60, 10 + a*4 + b, 2, 0x33, 0x36, *incident)
        rep += reader.DELIMITER
    rep += b"\x01\x06\x04"
    for i, p in enumerate(points):
        rep += b"\x05\x08\x01" + pack("<3f", *p)
        surf += b"\x54" + pack("<I", 50+i) + bytes(2)
    surf = surf[:1] + pack("<I", len(surf)) + surf[5:]
    return rep + reader.DELIMITER + b"\0", surf


def split_scene(rep):
    root, body, result = visibility["PATH"]
    unit = pack("<f", 1.)
    def group(identity, n, sphere=1):
        return (reader.FRAME[:-1] + bytes([sphere]) + bytes(21) + pack("<I", identity)
                + b"\xff\x03\x01\0\0\xff" + pack("<I", n))
    data = b"\0\0\x04" + reader.FRAME + bytes(21) + pack("<I", root)
    data += b"\xff\x03\x01\x01\x01\0\x01" + bytes(69) + unit*3 + (unit + bytes(12))*4
    data += b"\0\0\xff" + pack("<I", 1) + b"\0\x62\0\x30\x04" + group(body, 2)
    data += b"\0\x62\0\0\x04" + group(28, 0, 0)
    data += b"\0\x62\0\x30\x04" + group(result, 1)
    data += b"\0\x95\xff" + pack("<I", 39 + len(rep))
    data += b"\0\x30\x04" + reader.FRAME + bytes(21) + pack("<I", 4) + rep + unit
    return b"\xa3\xff" + pack("<I", len(data) + 4) + data


def planar_scene(rep):
    sphere = reader.FRAME + pack("<x5f", math.hypot(.6, .6, .6), 0., .5, .5, .5)

    def group(ident, children, bounds=sphere):
        return bounds + pack("<I", ident) + b"\xff\x03\x01\0\0\xff" + pack("<I", children)

    data = b"\0\0\x04" + group(2, 2) + b"\0\x62\0\x30\x04" + group(3, 1)
    data += b"\0\x62\0\x30\x04" + group(16, 1)
    data += b"\0\x95\xff" + pack("<I", 39 + len(rep)) + b"\0\x30\x04" + sphere + pack("<I", 4) + rep
    data += b"\0\x62\0\0\x04" + group(15, 0, reader.FRAME[:-1] + pack("<2xf16x", 1.)) + pack("<f", 1.)
    return b"\xa3\xff" + pack("<I", len(data) + 4) + data


def fixture(compact=False, *, planar=False, bounds=(0., 0., 0., 1., 1., 1.)):
    rep, surf = tetrahedron(compact, planar=planar)
    if planar:
        display, prt = planar_scene(rep), visibility["planar_fixture"]()
    elif compact:
        display, prt = split_scene(rep), visibility["split_fixture"]()
    else:
        display, prt = scene(rep), visibility["fixture"]()
    entries = [("MainDataStream", display), ("SurfacicReps", surf)]
    if bounds is not None:
        entries.insert(0, ("MainDataStream", pack("<BI22x6f12x", 255, 62, *bounds)))
    inner = package(entries)
    seen = pack("<2I16x", 1, 4) if compact or planar else pack("<5I16x", 4, 1, 2, 3, 4)
    return package([
        ("Data", declaration(b"CATPrtCont", 1) + declaration(b"CATSeeBodyCont", 2)),
        ("1_2_00000003_4", properties("Cont_Part")),
        ("2_2_00000003_4", properties("Cont_Visible")),
        ("Cont_Part", prt),
        ("Cont_Visible", seen),
        ("Cont_Graphics", (inner[:57], inner[57:]) if compact else inner),
    ])


class SocketDisplay(unittest.TestCase):
    def test_signed_relative_references_include_forward_zero_and_both_widths(self):
        record = b"\x84\x03\x09\x06\x40\x08\x01\x01tail"
        self.assertEqual(cgm.references(500, record), ([501, 498, 565, 243], b"tail"))
        for bad in (b"\x80", b"\x81\x01", b"\x81\x04\x3f", b"\x81\x08\xff\0",
                    b"\x81\x08\x82", b"\x81\x08\xf4\x01", b"\x81\x0c\1\2\3"):
            with self.assertRaises(ValueError):
                cgm.references(500, bad)

    def test_normal_words_are_reproduced_not_accepted_by_larger_epsilon(self):
        def verify(angle, tag, word, ring):
            x = word/32767
            normal = math.sin(angle), math.cos(angle), 0.
            cgm.check_normal(normal, tag, (x, math.sqrt(1-x*x), 0.), ring=ring)

        for sign in (-1, 1):
            verify(sign*math.pi/4, 2, sign*23167, True)
            verify(sign*math.pi/4, 2, sign*23168, False)
            verify(sign*math.pi/12, 2, sign*8479, True)
        for tag, word in ((0, 23167), (3, 23167), (2, 23168), (2, 23169), (2, 23166)):
            with self.assertRaises(ValueError):
                verify(math.pi/4, tag, word, True)

    def test_regular_half_requires_both_levels_and_every_station(self):
        from types import SimpleNamespace
        wall = SimpleNamespace(origin=(0., 0., 2.), axis=(0., 0., 1.), sign=1, radius=8.)
        points = [struct.unpack("<3f", pack("<3f", 8*math.cos(j*math.pi/12),
                                            8*math.sin(j*math.pi/12), z))
                  for j in range(13) for z in (1, 3)]
        cells = [t for i in range(0, 24, 2) for t in ((i, i+2, i+1), (i+1, i+2, i+3))]
        cgm.check_ring(wall, cells, points, upper=True)
        with self.assertRaises(ValueError):
            cgm.check_ring(wall, cells, points, upper=False)
        with self.assertRaises(ValueError):
            cgm.check_ring(wall, cells[1:], points, upper=True)
        points[6] = points[7]
        with self.assertRaises(ValueError):
            cgm.check_ring(wall, cells, points, upper=True)


class SplitRingTests(unittest.TestCase):
    def test_long_cap_loop_limit_is_local(self):
        long_loop = bytes([128+41]) + bytes([3])*41
        with self.assertRaises(ValueError):
            cgm.references(100, long_loop)
        self.assertEqual(cgm.references(100, long_loop, limit=clip.SplitRing.loop_limit),
                         ([101]*41, b''))
        with self.assertRaises(ValueError):
            cgm.references(100, bytes([128+42])+bytes([3])*42, limit=clip.SplitRing.loop_limit)

    def test_seam_maps_are_independent(self):
        limits = [(0., 1.), (-1., 0.), (3., 4.)]
        data = (pack('<4B7d', 3, 130, 3, 0, 0, 1, 0, -1, 0, -1, 0)
                + pack('<H9d', 3, 0, 1, 0, 3, 4, 1, -3, 0, 1))
        self.assertEqual(clip.seam_ends(data, limits), [(0, 1), (0, -1), (3, 4)])
        for i in (0, 59, 61, 93, 109, 117, 133):
            changed = bytearray(data)
            changed[i] ^= 64
            with self.subTest(i=i), self.assertRaises(ValueError):
                clip.seam_ends(bytes(changed), limits)
        with self.assertRaises(ValueError):
            clip.seam_ends(data, [limits[0], limits[2], limits[1]])

    def test_affine_deviation_checks_the_interior_and_reversed_chart(self):
        ends = [(0., 1.), (1., 0.)]
        lifts = [lambda t: (t, 0.), lambda t: (1-t, t*(1-t)*4e-10)]
        clip.check_deviation(pack('<19xd', 1e-10), ends, lifts)
        with self.assertRaises(ValueError):
            clip.check_deviation(pack('<19xd', 0), ends, lifts)
        with self.assertRaises(ValueError):
            clip.check_deviation(pack('<19xd', 1e-10), ends[:1]*2, lifts)

    def test_split_ring_uses_float32_tie_break_and_both_heights(self):
        ring = object.__new__(clip.SplitRing)
        ring.carriers = {1: 2}
        ring.frames = {2: ((0, 0, 0), 1., (1, 0, 0), (0, -1, 0), 0., math.pi)}
        ring.trimmed = {3: {1: 6}, 4: {1: 7}}
        ring.records = {k: (3, 24, bytes([4*(k-2)+1]) + pack('<H3d', 1, a, 0, 1))
                        for k, a in [(6, 0.), (7, math.pi/2)]}
        wall = object.__new__(reader.Revolution)
        wall.sign = 1
        h = cgm._float(math.sqrt(.5))
        points = [(x, y, z) for x, y in ((1, 0), (h, -h), (0, -1)) for z in (0, 1)]
        cells = [(0, 1, 2), (1, 3, 2), (2, 3, 4), (3, 5, 4)]
        tags = [6, 6, 3, 3, 9, 9]
        normals = [(1, 0, 0)]*2 + [(23168/32767, -h, 0)]*2 + [(0, -1, 0)]*2
        ring.normals(1, wall, cells, points, tags, normals)
        for change in (points[:-1]+[points[-2]], points[:-1]+[(0, -1, .9)]):
            with self.assertRaises(ValueError):
                ring.normals(1, wall, cells, change, tags, normals)
        tags[2] = 0
        with self.assertRaises(ValueError):
            ring.normals(1, wall, cells, points, tags, normals)


class SavedDisplay(unittest.TestCase):
    def test_one_sided_pad_has_four_matching_frames_and_an_empty_sketch_group(self):
        x, y, height = 8., 4., .25
        radius = math.hypot(x+.1, y+.1, height/2+.1)
        def frame(key):
            return reader.FRAME + pack("<xf12xfI", radius, height/2, key)

        link = b"\0\x62\0\x30\4"
        blank = b"\xff\3\1\0\0\xff"
        main = (pack("<2sI3B", b"\xa3\xff", 853, 0, 0, 5)
                + frame(2) + blank + pack("<I", 2) + link
                + reader.FRAME[:-1] + pack("<2xf16xI", 12., 3) + blank + bytes(4) + link
                + frame(4) + b"\xff\3\1\1\1\0\1" + pack("<15f", *([.5]*15))
                + b"\0\0\1\1\5\0\1\1\0" + pack("<3f", 1, 1, 1)
                + pack("<f12x", 1)*4 + b"\1\0\xff" + pack("<I", 1) + link
                + frame(44) + blank + pack("<I", 1) + b"\0\x95\xff"
                + pack("<I", 507) + link[-3:] + frame(840) + bytes(468) + pack("<f", 1))
        reader.thin_frames(main, x, y, height)
        with self.assertRaises(ValueError):
            reader.thin_frames(main, x, y, height*2)
        for at in (15, 33, 62, 94, 109, 135, 290, 305, 327, 344, 357, 379):
            with self.subTest(at=at), self.assertRaises(ValueError):
                reader.thin_frames(main[:at] + bytes([main[at] ^ 1]) + main[at+1:], x, y, height)

    def test_compressed_frame_keeps_handedness_and_rejects_skew(self):
        data = pack("<24xB4d", 9, 1, 0, 0, -1)
        self.assertEqual(linked.basis(data), ((0, 1, 0), (0, 0, -1), (-1, 0, 0), 57))
        with self.assertRaises(ValueError):
            linked.basis(pack("<24xB4d", 9, 1, 0, .6, -.8))

    def test_linked_path_requires_both_charts_and_sample_order(self):
        def chart(t):
            return (0., math.cos(t), -math.sin(t))
        def reverse(t):
            return chart(math.pi-t)
        ends = [(0., math.pi), (math.pi, 0.)]
        points = [chart(i*math.pi/6) for i in range(7)]
        circle = (0., 0., 0., 1.)
        linked.check_path(points, [chart, reverse], ends, circle)
        with self.assertRaises(ValueError):
            linked.check_path(points, [chart, chart], ends, circle)
        with self.assertRaises(ValueError):
            linked.check_path(points, [chart, reverse], ends, (0., 0., 0., .999))
        points[2], points[3] = points[3], points[2]
        with self.assertRaises(ValueError):
            linked.check_path(points, [chart, reverse], ends, circle)

    def test_sleeve_normal_uses_the_rounded_reciprocal_on_both_sides(self):
        x = math.cos(1.5*math.pi+.5+math.tau*11/26)
        self.assertAlmostEqual(abs(x)*32767, 546.464, places=2)
        self.assertEqual(cgm.sleeve_word(abs(x)), 543)
        self.assertEqual(cgm.sleeve_word(-abs(x)), -543)
        sleeve = cgm.Sleeve.__new__(cgm.Sleeve)
        sleeve.stations = {(1, 2): (abs(x), math.sqrt(1-x*x))}
        sleeve.normal((1, 2, 0), 2, (543/32767, 1, 0))
        for tag, word in [(2, 545), (3, 543), (2, -543)]:
            with self.assertRaises(ValueError):
                sleeve.normal((1, 2, 0), tag, (word/32767, 1, 0))

    def test_thread_support_uses_the_preceding_half_faces(self):
        layout = object.__new__(cgm.ForwardSleeve)
        layout.records = {}

        def record(key, kind, targets, tail=b''):
            links = bytes(4*(key-t)+1 if t < key else 4*(t-key-1)+3 for t in targets)
            layout.records[key] = (19 if kind == 91 else 3, kind, bytes([128+len(targets)])+links+tail)

        record(40, 91, [35])
        for region, faces in [(15, [1, 2, 3, 4, 5, 6]), (25, [1, 2, 7, 8, 5, 6]), (35, [9, 10, 7, 8, 5, 6])]:
            record(region, 101, [region+1], b'\1\0\0\0\3\0')
            record(region+1, 96, [region+2])
            record(region+2, 97, faces, layout.history_bits)
        for tag in (1, 2, 3, 4, 7, 8, 9, 10):
            record(tag, 95, [11, 12])
        for tag in (18, 28):
            record(tag, 97, [6], b'\3\xff\xff')
        record(19, 97, [4, 3], b'\3\xff\xff')
        record(29, 97, [2, 1], b'3\xff\xff')
        layout.check_history(40)
        for pair in ([1, 2], [4, 3], [10, 9]):
            record(29, 97, pair, b'3\xff\xff')
            with self.assertRaises(ValueError):
                layout.check_history(40)

    def test_forward_sleeve_does_not_try_both_normal_encodings(self):
        x = math.cos(.5*math.pi+.5+math.tau*29/32)
        sleeve = object.__new__(cgm.ForwardSleeve)
        sleeve.stations = {(1, 2): (x, math.sqrt(1-x*x))}
        word = 2913
        self.assertEqual(cgm.sleeve_word(x, 2), word)
        self.assertNotEqual(word, cgm.sleeve_word(x))
        sleeve.normal((1, 2, 0), 2, (word/32767, 1, 0))
        with self.assertRaises(ValueError):
            sleeve.normal((1, 2, 0), 2, (cgm.sleeve_word(x)/32767, 1, 0))

    def test_forward_sleeve_requires_positive_axis_and_exact_half(self):
        sleeve = object.__new__(cgm.ForwardSleeve)
        sleeve.order = [1, 2, 3, 4, 5, 6]
        sleeve.senses = {3: 1, 4: 1}
        sleeve.carriers = {3: 100, 4: 100}
        sleeve.halves = {(i, i): (100, i, 32) for i in range(32)}
        wall = object.__new__(reader.Revolution)
        wall.axis, wall.origin = (0, 0, 1), (0, 0, 3)
        wall.radius = struct.unpack('<f', pack('<f', sleeve.outer))[0]
        points = {(i, i, z) for i in range(17) for z in (0, 6)}
        sleeve.face(3, None, wall, points, 1)
        with self.assertRaises(ValueError):
            sleeve.face(4, None, wall, points, 1)
        wall.axis = (0, 0, -1)
        with self.assertRaises(ValueError):
            sleeve.face(3, None, wall, points, 1)

    def test_ring_directory_partitions_unnamed_bytes_and_checks_both_parent_tables(self):
        data = bytearray(reader.MAGIC + bytes(8) + b"\xff"*8 + bytes(40))
        directory = bytearray(b"CATIA_V5 CB0001\0N\3\xe8\0\x40\0\x0c" + pack(">HH39x", 3, 4))

        def extent(payload):
            size = len(payload)
            directory.extend(pack(">5I", len(data), size, size, 0, 0))
            data.extend(payload)

        def child(owner, index, tag, name):
            text = (name+"\0").encode("utf-16be")
            return pack(">5IHI", 26+len(text), owner, 1, 14+len(text), index, tag, len(text)) + text

        directory.extend(pack(">HI74xI", 106, 1, 1))
        extent(b"unused")
        directory.extend(bytes(8))
        for i, parent, kind, name, payload in [
                (2, 0, 1, "Root", child(2, 3, 1, "CATIA1")),
                (3, 2, 1, "CATIA1", child(3, 4, 2, "Data")),
                (4, 3, 2, "Data", b"active")]:
            label = (name+"\0").encode("utf-16le")
            duplicate = pack(">II64x", kind, len(payload))
            directory.extend(pack(">I", parent) + duplicate + pack("<3xH", len(label)) + label + b"\0")
            directory.extend(pack(">HIH", 106, i, kind) + duplicate + pack(">I", 1))
            extent(payload)
        directory.extend(pack(">I", len(directory)+12) + b"CB__END\0")
        pack_size = len(data)
        struct.pack_into(">I", directory, 31, pack_size+len(directory))
        struct.pack_into(">II", data, 8, pack_size, len(directory))
        data.extend(directory)
        entries = reader.ring_directory(bytes(data))
        self.assertEqual(len(entries), 3)
        self.assertEqual(entries[-1], ("Data", b"active"))
        for at in (pack_size+153, pack_size+157, pack_size+181, pack_size+189,
                   data.index("Data".encode("utf-16be")), data.index("Data".encode("utf-16le"))):
            altered = data.copy()
            altered[at] ^= 1
            with self.subTest(at=at), self.assertRaises(ValueError):
                reader.ring_directory(bytes(altered))

        # Split the six unused bytes into two independent unnamed ranges.
        directory[66:170] = (pack(">HI74xI", 126, 1, 2)
                             + pack(">5I", 64, 2, 2, 0, 0) + pack(">5I", 66, 4, 4, 0, 0))
        struct.pack_into(">I", directory, 31, pack_size+len(directory))
        struct.pack_into(">I", directory, len(directory)-12, len(directory))
        struct.pack_into(">I", data, 12, len(directory))
        data[pack_size:] = directory
        self.assertEqual(reader.ring_directory(bytes(data), thin=True), entries)
        with self.assertRaises(ValueError):
            reader.ring_directory(bytes(data))
        for field in (170, 182):
            altered = data.copy()
            struct.pack_into(">I", altered, pack_size+field, 65 if field == 170 else 2)
            with self.subTest(field=field), self.assertRaises(ValueError):
                reader.ring_directory(bytes(altered), thin=True)

    def test_ring_cone_orientation_requires_native_basis_and_full_half_turn(self):
        ring = object.__new__(cgm.ChamferRing)
        apex = .5 + 3.3125*math.tan(ring.angle)
        lo, hi = (r/math.cos(ring.angle) for r in (3.3125, 3.5))
        values = [apex, 0, 0, 0, 1, 0, 0, 0, 1, -1, 0, 0, ring.angle, 0, 0, 0, lo, hi, 100, 1, 0, 0, 0]
        trim = pack("<4d4IB6f", 0, lo, math.pi*100, hi, 1, 1, 1, 1, 1,
                    ring.shoulder-.1, .6, -3.6, 3.6, -.1, 3.6)
        wall = reader.Revolution(pack(">7xB6f40xB", 0x34, apex, 0, 0, -1, 0, math.pi/2-ring.angle, 255), 0)
        for i in (0, 4, 8, 9, 12, 16, 17, 18):
            altered = values.copy()
            altered[i] += .1
            with self.subTest(i=i), self.assertRaises(ValueError):
                ring.cone(tuple(altered), wall, trim, [(0, 0, 1)])
            self.assertEqual(wall.sign, -1)
        with self.assertRaises(ValueError):
            ring.cone(tuple(values), wall, trim, [(0, 0, -1)])
        ring.cone(tuple(values), wall, trim, [(0, 0, 1)])
        self.assertEqual(wall.sign, 1)

    def test_compact_ring_checks_the_stored_binary32_apex(self):
        ring = object.__new__(cgm.CompactRing)
        apex = .3 + 2.3875*math.tan(ring.angle)
        lo, hi = (r/math.cos(ring.angle) for r in (2.3875, 2.5))
        values = (apex, 0, 0, 0, 1, 0, 0, 0, 1, -1, 0, 0, ring.angle, 0, 0, 0, lo, hi, 100, 1, 0, 0, 0)
        trim = pack("<4d4IB6f", 0, lo, math.pi*100, hi, 1, 1, 1, 1, 1,
                    ring.shoulder-.1, .4, -2.6, 2.6, -.1, 2.6)
        for offset in (-2**-22, 2**-22, 0):
            wall = reader.Revolution(pack(">7xB6f40xB", 52, apex+offset, 0, 0, -1, 0,
                                          math.pi/2-ring.angle, 255), 0)
            if offset:
                with self.assertRaises(ValueError):
                    ring.cone(values, wall, trim, [(0, 0, 1)])
            else:
                ring.cone(values, wall, trim, [(0, 0, 1)])
                self.assertEqual(wall.sign, 1)

    def test_root_ring_only_splits_identical_handles_between_matching_halves(self):
        points = []
        patches = [[] for _ in range(7)]
        for a, b, splits in ((0, 1, 2), (3, 4, 4), (5, 6, 2)):
            for i in range(4):
                p = (a, i, 0)
                patches[a].append(len(points))
                points.append(p)
                if i < splits:
                    points.append(p)
                patches[b].append(len(points)-1)
        normals = [(0, 1, 0)] * len(points)
        faces = []
        for ids in patches:
            if ids:
                a, b, c, d = ids
                faces.append(([(a, b, c), (c, b, d)], None))
            else:
                faces.append(([], (1, 0, 0)))
        check = cgm.RootRing.check_seams
        check(faces, points, normals)
        with self.assertRaises(ValueError):
            check(faces, points, [(0, -1, 0), *normals[1:]])
        with self.assertRaises(ValueError):
            check(faces, [points[2], *points[1:]], normals)
        faces[1], faces[4] = faces[4], faces[1]
        with self.assertRaises(ValueError):
            check(faces, points, normals)

    def test_small_root_marks_only_the_shifted_base(self):
        ring = object.__new__(cgm.SmallRootRing)
        ring.shifted = True
        for x, r, marker in ((0., 2.5, 33), (0., 1.1, 1), (.1875, 2.5, 1), (.3, 2.3875, 1)):
            self.assertEqual(ring.edge_tail((x, r, 0.), (x, -r, 0.), 1, 18), bytes([marker]))
        ring.shifted = False
        with self.assertRaises(ValueError):
            ring.edge_tail((0., 2.5, 0.), (0., -2.5, 0.), 1, 18)

    def test_compact_ring_phase_marks_outer_arcs_only(self):
        ring = object.__new__(cgm.CompactRing)
        for ring.shifted in (False, True):
            for r in (1.1, 2.5, 2.3875):
                a, b = (0., r, 0.), (0., -r, 0.)
                self.assertEqual(ring.edge_tail(a, b, 1, 18), b"\x21" if ring.shifted and r != 1.1 else b"\1")
                self.assertEqual(ring.edge_tail(a, b, 2, 2), b"\1")
                with self.assertRaises(ValueError):
                    ring.edge_tail(a, (0., -2., 0.), 1, 18)

    def test_support_short_handles_with_long_word_tables_and_a_planar_suffix(self):
        coords = (b"\xff\xff\2\0\1" + pack("<BIx", 184, 176) + bytes(46)
                  + b"\xff" + pack("<I", 552) + pack("<3f", 1., 2., 3.)*184)
        normals = b"\xff" + pack("<I", 352) + bytes(704+88)
        data = coords + normals + pack("<f", .1) + b"\0\4\2\x0a"
        points, pos = reader.positions(data, support=True)
        self.assertEqual(points, [(1., 2., 3.)]*184)
        self.assertEqual(pos, len(coords))
        self.assertEqual(reader.packed_normals(data, pos, support=True), [(1., 0., 0.)]*176)
        for options in ({}, dict(planar=True), dict(pad=True)):
            with self.assertRaises(ValueError):
                reader.positions(data, **options)
        for index in (5, 6, 10, 57, 58, pos, pos+1):
            bad = bytearray(data)
            bad[index] ^= 1
            with self.assertRaises(ValueError):
                _, offset = reader.positions(bad, support=True)
                reader.packed_normals(bad, offset, support=True)

    def test_support_cylinder_preserves_both_levels_and_signed_normal_words(self):
        from types import SimpleNamespace
        wall = SimpleNamespace(origin=(0., 0., 0.), radius=2.)
        points, normals, tags, cells = [], [], [], []
        for i in range(10):
            angle = i*math.pi/9
            n = (0., math.cos(angle), math.sin(angle))
            axis = max(range(3), key=lambda k: abs(n[k]))
            for x in (1., 3.):
                points.append(struct.unpack("<3f", pack("<3f", x, 2*n[1], 2*n[2])))
                tags.append(2*axis + (n[axis] < 0))
                normals.append(tuple(math.trunc(v*32767)/32767 for v in n))
            if i:
                a = 2*i
                cells.extend([(a-2, a-1, a), (a, a-1, a+1)])
        def verify():
            cgm.Support.stations(wall, cells, points, tags, normals)
        verify()
        for items, bad in ((points, (1., 2., 0.1)), (points, points[1]),
                           (normals, (0., 1., 1/32767)), (cells, (0, 1, 4))):
            old, items[0] = items[0], bad
            with self.assertRaises(ValueError):
                verify()
            items[0] = old

    def test_planar_short_coordinates_without_curved_handles(self):
        good = fixture(planar=True)
        rep, surf, layout, mixed, _ = reader.representation(good)
        self.assertEqual((layout, mixed), (reader.PLANAR, False))
        self.assertTrue(reader.preview(good).startswith(b"formatlas-mesh-v4\n4 12 detail mm "))
        for offset in (6, 12, 66, rep.index(b"\1\1\x06\2\2")+2):
            bad = bytearray(rep)
            bad[offset] ^= 1
            with self.assertRaises((ValueError, KeyError, IndexError, struct.error)):
                reader.mesh(bytes(bad), surf, layout)
        display = planar_scene(rep)
        for offset in (17, 64, 111, 163, len(display)-8):
            bad = bytearray(good)
            bad[good.index(display) + offset] ^= 1
            with self.assertRaises(ValueError):
                reader.preview(bytes(bad))

    def test_pad_short_positions_and_normals_are_not_split_or_planar(self):
        rep, _ = tetrahedron(planar=True)
        coords = rep[:6] + pack("<I", 4) + rep[10:61]
        normals = bytes([4]) + pack("<4h", 8192, -4096, 0, 0) + b"\x81\x4b"
        data = coords + normals + pack("<f", .1) + b"\0\x04\x02\x0a"
        points, pos = reader.positions(data, pad=True)
        self.assertEqual(points, reader.positions(rep, planar=True)[0])
        self.assertEqual(reader.packed_normals(data, pos, short=True)[-1], (0., 0., 1.))
        for options in ({}, dict(planar=True)):
            with self.assertRaises(ValueError):
                reader.positions(data, **options)
        for words in (0, 3, 6, 255):
            with self.assertRaises(ValueError):
                reader.packed_normals(coords + bytes([words]) + data[pos+1:], pos, short=True)

    def test_allocation_record_addresses_include_variable_width_steps(self):
        records = b"\xb2\x03\x27\x01\x05x\xb3\x13\x5b\x02\x04\xfeab"
        data = pack("<I", len(records)) + records
        self.assertEqual(list(reader.allocation_records(data, 4)),
                         [(1, 3, 0x27, 9, 1), (255, 0x13, 0x5b, 16, 2)])
        for offset in (0, 4, 5, 7, 8, 14):
            altered = bytearray(data)
            altered[offset] ^= 1
            with self.assertRaises(ValueError):
                list(reader.allocation_records(altered, 4))

    def test_r21_counts_records_not_address_steps(self):
        records = b"\xb2\x03\x27\x01\x05x\xb3\x13\x5b\x02\x04\xfeab"

        def geometry(count):
            return bytes(49) + b"\xb5\x77\x18" + pack("<H13xI", count, len(records)) + records

        self.assertEqual([a for a, *_ in reader.allocation_records(geometry(2), 71)], [1, 255])
        for count in (0, 1, 3, 255, 258):
            with self.subTest(count=count), self.assertRaises(ValueError):
                list(reader.allocation_records(geometry(count), 71))

    def test_pad_roster_matches_all_identifiers_not_just_box_and_count(self):
        bounds = pack("<6f", -1, 1, -3, 3, 0, 1)
        records = bytearray()

        def append(kind, data=b"x", flags=3):
            records.extend(bytes([0xb2, flags, kind, len(data), 5]) + data)

        append(0x5b, b"\x81\x37\x01\0\0\0\x01" + bounds + b"\xea\x0f", 0x13)
        for kind in (0x65, 0x60, 0x61):
            append(kind)
        surf = bytearray(14)
        for i in range(5, 31):
            if i < 11:
                append(0x5f)
                surf.extend(pack("<I43x", i))
            elif i < 23:
                append(0x5e)
                surf.extend(pack("<BI4x", 0x60, i))
            else:
                append(0x5d)
                surf.extend(pack("<BI2x", 0x54, i))
        append(0x5b, b"\x81\x04\x6c\1\0\0\0\1" + bounds + b"\xff\xff", 0x13)
        data = bytes(49) + b"\xb5\x77\x18" + pack("<H13xI", 31, len(records)) + records + bytes(91)
        reader.pad_roster(data, 31, surf, bounds)
        with self.assertRaises(ValueError):
            reader.pad_roster(data[:52] + pack("<H", 32) + data[54:], 31, surf, bounds)
        for offset in (14, 14+6*47+1, 14+6*47+12*9+1):
            bad = surf.copy()
            bad[offset] += 32
            with self.assertRaises(ValueError):
                reader.pad_roster(data, 31, bad, bounds)
        with self.assertRaises(ValueError):
            reader.pad_roster(data, 30, surf, bounds)

    def test_box_plane_checks_orientation_width_and_end_limits(self):
        axes = [(-3., 3.), (-2., 2.), (-4., 4.)]
        planes = list(reader.box_planes(axes))
        self.assertEqual(len(planes), 6)
        values = [-3., 2., 0., 0x5e, 1., 1., 0., 6., -4., 4.]
        for _ in range(2):
            values[0] = math.nextafter(values[0], -math.inf)
        reader.check_box_plane(pack("<3dB6d", *values), *planes[0])
        for i in range(len(values)):
            bad = values.copy()
            bad[i] = bad[i]-1 if i == 3 else math.nextafter(bad[i], -math.inf) if i == 0 else bad[i]+.001
            with self.subTest(field=i), self.assertRaises(ValueError):
                reader.check_box_plane(pack("<3dB6d", *bad), *planes[0])
        with self.assertRaises(ValueError):
            reader.check_box_plane(pack("<3dB2d", 0., 0., -4., 0xee, 1., 1.), *planes[-1])

    def test_packed_normal_axes_and_signed_components(self):
        # -X with two components, exact +Y and -Z, then +Z with two.
        def table(tags=b"\x81\x4b", words=4, a=8192, detail=.2):
            return (bytes(11) + pack("<I", 4) + b"\xff" + pack("<I4h", words, a, -4096, 0, 0)
                    + tags + pack("<f", detail) + b"\0\x04\x02\x0a")

        first, *rest = reader.packed_normals(table(), 15)
        self.assertAlmostEqual(math.hypot(*first), 1)
        self.assertLess(first[0], 0)
        self.assertEqual(first[1:], (8192/32767, -4096/32767))
        self.assertEqual(rest, [(0., 1., 0.), (0., 0., -1.), (0., 0., 1.)])
        for bad in (table(words=3), table(words=6), table(tags=b"\x81\xcb"),
                    table(tags=b"\x81\xbb"), table(tags=b"\x01\x4b"),
                    table(a=30000), table(detail=math.nan), table()[:-1]):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                reader.packed_normals(bad, 15)

    def test_mixed_normals_only_on_verified_datum_layout(self):
        rep, surf = tetrahedron()
        shorter = rep[:11] + pack("<I", 3) + rep[15:]
        self.assertEqual(reader.positions(shorter, True), reader.positions(rep))
        with self.assertRaises(ValueError):
            reader.positions(shorter)
        with self.assertRaises(ValueError):
            reader.positions(rep, True)
        with self.assertRaises(ValueError):
            reader.mesh(shorter, surf, mixed=True)

    def test_center_roundoff_is_bounded(self):
        self.assertEqual(reader.coordinate_roundoff((0., -22., 3.)), 2**-19)
        self.assertEqual(reader.coordinate_roundoff((1.e6, 0., 0.)), 2e-6)
        self.assertEqual(reader.coordinate_roundoff((400., 0., 0.), 3), 2**-15)
        self.assertEqual(reader.coordinate_roundoff((1.e6, 0., 0.), 3), 2**-15)

    def test_drilled_axis_roundoff_is_not_a_real_tilt(self):
        x, = struct.unpack("<f", pack("<f", math.sqrt(.75)))
        self.assertGreater(reader.carrier_axis(x, -.5, 5, reader.RING)[2], .0001)
        axis = reader.carrier_axis(x, -.5, 5, reader.DRILLED)
        self.assertEqual(axis[2], 0.)
        self.assertAlmostEqual(math.hypot(*axis), 1.)
        tilted = reader.carrier_axis(.999, 0., -5., reader.DRILLED)
        self.assertAlmostEqual(tilted[2], -math.sqrt(1-.999**2))
        with self.assertRaises(ValueError):
            reader.carrier_axis(1., .01, 1., reader.DRILLED)

    def test_visible_allocations_are_addresses_not_byte_offsets(self):
        header = bytearray(109)
        header[0] = 1
        header[5:55] = (pack("<I", 21) + b"2018Fall@3DExperience")*2
        header[78:82] = pack("<I", 4)
        header[86:98] = b"\x82\x38\x01\0\0\x38\x04\x01\0\0\x17\x01"
        box = pack("<6f", -1, 1, -2, 2, -3, 3) + b"\xf4\xea"
        solid = b"\xb2\x13\x5b\x1e\x05\x81\x03\x05\x01" + box
        datum = b"\xb4\x13\x5b\x1f\x08\0\x01\x81\x06\x44\x05\x01" + box

        def child(kind):
            return bytes((0xb2, 3, kind, 1, 5, 1))

        records = solid + child(0x65) + child(0x60) + child(0x61) + datum + child(0x5d)*3
        header[105:] = pack("<I", len(records))
        header[1:5] = pack("<I", len(header)+len(records)-5)
        data = header + records
        self.assertEqual(reader.allocation_boxes(data, (1, 260)), [((-1, 1), (-2, 2), (-3, 3))]*2)
        for at in (87, 92, 105, 110, 111, 113, 109+len(solid)+2, len(data)-16):
            broken = data.copy()
            broken[at] ^= 1
            with self.subTest(at=at), self.assertRaises(ValueError):
                reader.allocation_boxes(broken, (1, 260))

    def test_drill_tip_requires_both_fans_and_matching_wall(self):
        def support(cone):
            data = bytes(7) + bytes([0x34 if cone else 0x33])
            value = math.pi/4 if cone else -1.
            return reader.Revolution(data + pack(">6f", 0, 0, 0, 0, 0, value) + bytes(40) + b"\xff", 0)

        cone, wall = support(True), support(False)
        points = [(0., 0., 0.)]*2 + [(1., 0., 1.), (0., -1., 1.), (-1., 0., 1.), (0., 1., 1.)]
        normals = [cone.normal(p) for p in points]
        normals[:2] = [normals[4], normals[2]]
        fans = [[(0, 2, 3), (0, 3, 4)], [(1, 4, 5), (1, 5, 2)]]
        edges, circles = {}, {}
        for fan in fans:
            for _, a, b in fan:
                edges[points[b], points[a]] = 0
                circles[tuple(sorted((points[a], points[b])))] = ((0., 0., 1.), 1.)

        def verify(parts, stored=normals, rims=circles):
            reader.check_drills(parts, [(fan, None) for fan in fans], points, stored,
                                edges, [(None, None, None, 2)], rims)

        verify([cone, cone, wall])
        with self.assertRaises(ValueError):
            verify([cone, None, wall])
        with self.assertRaises(ValueError):
            verify([cone, cone, wall], [normals[1]]+normals[1:])
        with self.assertRaises(ValueError):
            verify([cone, cone, wall], rims={key: (center, 2.) for key, (center, _) in circles.items()})

    def test_offset_circle_needs_placed_datum_layout(self):
        # A radius of 1.1 at x=400 rounds the rim by about 0.000006 mm.
        x, = struct.unpack("<f", pack("<f", 401.1))
        line = [(x, 0., 0.), (400., 1.1, 0.), (400., 0., 1.1)]
        edges = {(a, b): i for i, points in enumerate((line, line[::-1]))
                 for a, b in zip(points, points[1:])}
        data = pack("<BIH", 0x60, 12, 18) + b"\x33\x37" + pack(">4f", 400, 0, 0, 1.1) + b"\0\1"
        self.assertEqual(reader.edge_support(data, 0, line, edges.copy(), {}, 3), len(data))
        with self.assertRaises(ValueError):
            reader.edge_support(data, 0, line, edges.copy(), {}, 1)
        line[0] = (401.1001, 0., 0.)
        with self.assertRaises(ValueError):
            reader.edge_support(data, 0, line, edges.copy(), {}, 3)

    def test_extended_trim_count_must_close_both_edge_tables(self):
        points = [(float(i), float(i*i), 0.) for i in range(24)]
        rows = list(combinations(range(24), 2))
        incidence = {(a, b): 0 for a, b in combinations(points, 2)}
        incidence.update({(b, a): 1 for a, b in list(incidence)})
        rep = b"\1\1\xff" + pack("<I", 255)
        surf = b""
        for i, (a, b) in enumerate(rows):
            if i == 255:
                rep += reader.DELIMITER + bytes((1, 2, len(rows)-i))
            rep += b"\2\2" + pack(">2H", a, b)
            surf += pack("<BIH", 0x60, i+1, 2) + b"\x33\x36\0\1"
        rep += reader.DELIMITER + bytes((1, 6, len(points)))
        for i, p in enumerate(points):
            rep += b"\5\x08\1" + pack("<3f", *p)
            surf += pack("<BIH", 0x54, i+1, 0)
        rep += reader.DELIMITER + b"\0"

        def verify(data, axes):
            return reader.check_edges(data, 0, points, incidence.copy(), surf, 0, 2, axes)

        self.assertEqual(verify(rep, 3), {})
        with self.assertRaises(ValueError):
            verify(rep, 1)
        for count in (0, 254, 256, 1025):
            with self.assertRaises(ValueError):
                verify(rep[:3] + pack("<I", count) + rep[7:], 3)

    def test_torus_halves_share_refined_trims_and_keep_source_points(self):
        data = bytes(7) + b"\x38" + pack(">7f", 0, 0, 0, 0, 0, 4, 1) + bytes(40) + b"\1"
        surface = reader.Revolution(data, 0)
        grid = {}
        for i in range(8):
            u = i * math.pi/4
            for j in range(8):
                v = j * math.pi/4
                radius = 4 + math.cos(v)
                grid[i, j] = radius*math.cos(u), radius*math.sin(u), math.sin(v)
        triangles = []
        circles = {}
        for (i, j), a in grid.items():
            b, c = grid[(i+1)%8, j], grid[(i+1)%8, (j+1)%8]
            d = grid[i, (j+1)%8]
            face = j//4
            triangles.extend([(a, b, c, face), (a, c, d, face)])
            if j in (0, 4):
                circles[tuple(sorted((a, b)))] = (0., 0., 0.), 5. if j == 0 else 3.
        refined = reader.ring_display(triangles, [surface]*2, circles)
        reader.check_packing(refined, (0., 0., 0.), 5.)
        self.assertEqual(len(refined), len(triangles)*64)
        points = {p for a, b, c, _ in refined for p in (a, b, c)}
        self.assertTrue(set(grid.values()) <= points)
        for x, y, z in points:
            self.assertAlmostEqual(math.hypot(math.hypot(x, y)-4, z), 1)
        with self.assertRaises(ValueError):
            reader.ring_display(triangles, [surface]*2,
                                dict.fromkeys(circles, ((0., 0., 0.), 4.)))
        with self.assertRaises(ValueError):
            reader.check_packing(refined[:-1], (0., 0., 0.), 5.)
        oversized = triangles * 13
        self.assertIs(reader.ring_display(oversized, [surface]*2, circles), oversized)

    def test_partial_splits_preserve_winding_and_area(self):
        a, b, c = (0., 0., 0.), (2., 0., 0.), (0., 2., 0.)
        for mask in range(8):
            mids = {edge: tuple((x+y)/2 for x, y in zip(*edge))
                    for j, edge in enumerate(((a, b), (b, c), (c, a))) if mask & (1 << j)}
            cells = reader.split_cell(a, b, c, mids)
            self.assertEqual(len(cells), 1 + len(mids))
            areas = [reader.area_vector(*t)[2] for t in cells]
            self.assertGreater(min(areas), 0)
            self.assertEqual(sum(areas), 4.)

    def test_ring_torus_checks_minor_radius_axis_sense_and_samples(self):
        points = [(5., 0., 0.), (4., 0., 1.), (0., 3., 0.)]

        def torus(major=4, minor=1, sense=1, x=0):
            return (pack("<I", 7) + b"\x1e\0\x33\x38" + pack(">7f", 0, 0, 0, x, 0, major, minor)
                    + pack("<10fB", 2.5, 1.5, .5, 2.5, 1.5, .5, 0, 0, 0, 5, sense))

        def check(data, axes=True):
            return reader.check_face(data, 0, [(0, 1, 2)], None, points, False, axes)

        self.assertEqual(check(torus()), 77)
        for sense, sign in ((1, 1), (255, -1)):
            surface = reader.Revolution(torus(sense=sense), 0)
            self.assertEqual(surface.normal(points[0]), (sign, 0, 0))
            self.assertEqual(surface.normal(points[1]), (0, 0, sign))
            self.assertEqual(surface.normal(points[2]), (0, -sign, 0))
            self.assertIsNone(surface.midpoint(*points[:2]))
        for bad in (torus(major=1), torus(minor=0), torus(minor=1.1), torus(sense=2),
                    torus(x=.5), torus(minor=float("nan"))):
            with self.assertRaises(ValueError):
                check(bad)
        with self.assertRaises(ValueError):
            check(torus(), False)

    def test_only_tool_display_checks_sphere_radius_orientation_and_samples(self):
        points = [(1., 0., 0.), (0., 1., 0.), (0., 0., 1.)]

        def sphere(radius=1, sense=1):
            return (pack("<I", 7) + b"\x12\0\x33\x35" + pack(">4f", 0, 0, 0, radius)
                    + pack("<10fB", .5, .5, .5, .5, .5, .5, 0, 0, 0, 1, sense))

        def check(data, layout=reader.TOOL):
            return reader.check_face(data, 0, [(0, 1, 2)], None, points, False, layout)

        for sense, sign in ((1, 1), (255, -1)):
            data = sphere(sense=sense)
            self.assertEqual(check(data), 65)
            self.assertEqual(reader.Sphere(data, 0).normal(points[2]), (0, 0, sign))
        for bad in (sphere(.99), sphere(0), sphere(-1), sphere(math.inf), sphere(sense=0)):
            with self.assertRaises(ValueError):
                check(bad)
        with self.assertRaises(ValueError):
            check(sphere(), reader.DRILLED)

    def test_independent_rounding_is_bounded_along_the_actual_radius(self):
        # Rounding on two axes can exceed a single coordinate spacing;
        # a large unrelated coordinate cannot excuse a radial mismatch.
        center = (133.35000610351562, 19.049999237060547, -184.14999389648438)
        point = (138.32928466796875, center[1], -177.96853637695312)
        self.assertTrue(reader.rounded_distance(point, center, 7.9375))
        self.assertFalse(reader.rounded_distance(point, center, 7.93751))
        self.assertFalse(reader.rounded_distance((1.00001, 200., 0.), (0., 200., 0.), 1.))
        self.assertFalse(reader.rounded_distance((500.99994, 0., 0.), (500., 0., 0.), 1.))

    def test_tool_requires_extended_vertex_count_and_all_native_endpoints(self):
        points = [(float(i), 0., 0.) for i in range(256)]
        edges = list(zip(range(256), [*range(1, 256), 0]))
        incidence = {(points[a], points[b]): 0 for a, b in edges}
        incidence.update({(b, a): 1 for a, b in list(incidence)})
        rep = b"\1\1\xff" + pack("<I", 255)
        surf = b""
        for i, (a, b) in enumerate(edges):
            if i == 255:
                rep += reader.DELIMITER + b"\1\2\1"
            rep += b"\2\2" + pack(">2H", a, b)
            surf += pack("<BIH", 0x60, i+1, 2) + b"\x33\x36\0\1"
        rep += reader.DELIMITER + b"\1\6"
        tail = b"".join(b"\5\x08\1" + pack("<3f", *p) for p in points) + reader.DELIMITER + b"\0"
        surf += b"".join(pack("<BIH", 0x54, i+1, 0) for i in range(256))

        def verify(n, layout=reader.TOOL):
            data = rep + b"\xff" + pack("<I", n) + tail
            return reader.check_edges(data, 0, points, incidence.copy(), surf, 0, 2, layout)

        self.assertEqual(verify(256), {})
        for n in (0, 254, 255, 257, 1025):
            with self.assertRaises(ValueError):
                verify(n)
        with self.assertRaises(ValueError):
            verify(256, reader.PLACED)

    def test_second_allocation_is_a_complete_axis_system(self):
        def record(kind, tag, body):
            return pack("<BIH", kind, tag, 0) + body + b"\0\x14\x04" + b"\xff"*5

        triad = (b"\0\x64\xff\x89\xfe\xff\xff\0\0\x04" + reader.FRAME + bytes(21)
                 + pack("<I", 20) + b"\xff\xff\x02\0\x07")
        origin = pack("<3f", 0, 0, 5)
        triad += record(0x54, 21, b"\x05\x01" + origin)
        xyz = [(1., 0., 0.), (0., 1., 0.), (0., 0., 1.)]
        for i, vector in enumerate(xyz):
            triad += record(0x55, 22+i, origin + pack("<3fHBBB", *vector, 10, 1, 1, b"xyz"[i]))
        d = math.sqrt(.5)
        for i, axes in enumerate(((d, d, 0, d, -d, 0),
                                  (0, d, d, 0, d, -d),
                                  (d, 0, d, -d, 0, d))):
            triad += record(0x56, 25+i, origin + pack("<7fB", *axes, 10., 1))
        reader.axis_system(triad, 20)
        # All are unit, orthogonal and perpendicular to Z. Only the
        # original ordered diagonals recover positive X then positive Y.
        for axes in ((d, -d, 0, d, d, 0), (-d, -d, 0, -d, d, 0),
                     (1, 0, 0, 0, -1, 0), (.6, .8, 0, .8, -.6, 0)):
            altered = bytearray(triad)
            struct.pack_into("<6f", altered, 208+19, *axes)
            with self.subTest(axes=axes), self.assertRaises(ValueError):
                reader.axis_system(altered, 20)
        for at in (1, 3, 38, 46, 47, 120+1, 76+7, 76+35, 208+27, 375):
            altered = bytearray(triad)
            altered[at] ^= 1
            with self.subTest(at=at), self.assertRaises(ValueError):
                reader.axis_system(altered, 20)

        # Rotate the labelled directions 90 degrees about Z and move the
        # planes with them. A placed reference must not transform the solid.
        rotated = bytearray(triad.replace(b"\0\x14\x04" + b"\xff"*5, b"\0\x14\x0c" + b"\xff"*5))
        rotated[26:38] = origin
        basis = [xyz[1], (-1., 0., 0.), xyz[2]]
        for i, vector in enumerate(basis):
            struct.pack_into("<3f", rotated, 76+44*i+19, *vector)
            at = 208+56*i+19
            for offset in (at, at+12):
                x, y, z = struct.unpack_from("<3f", triad, offset)
                struct.pack_into("<3f", rotated, offset, -y, x, z)
        reader.axis_system(rotated, 20, placed=True)
        with self.assertRaises(ValueError):
            reader.axis_system(rotated, 20)
        for at in (26, 70, 120+19+3, 208+19+6):
            altered = rotated.copy()
            altered[at] ^= 128
            with self.subTest(at=at), self.assertRaises(ValueError):
                reader.axis_system(altered, 20, placed=True)

        # Tilt Y and Z by 45 degrees. The stored diagonals need not
        # have exactly the same length as the labelled directions.
        for i, vector in enumerate(((0, 1, 0), (-d, 0, -d), (-d, 0, d))):
            struct.pack_into("<3f", rotated, 76+44*i+19, *vector)
        for i, axes in enumerate(((-.5, d, -.5, .5, d, .5),
                                  (-1, 0, 0, 0, 0, -1),
                                  (-.5, d, .5, -.5, -d, .5))):
            struct.pack_into("<6f", rotated, 208+56*i+19, *axes)
        reader.axis_system(rotated, 20, placed=True)
        # The smallest binary32 step disappears when added to ±1 in
        # floating point, but it changes the direction of both diagonals.
        rotated[208+56+19+8] = 1
        with self.assertRaises(ValueError):
            reader.axis_system(rotated, 20, placed=True)

    def test_fragmented_stream_and_internal_length_lookalike(self):
        name = "abc8" + "x"*27
        data = package([(name, (b"abc", b"d", b"ef"))])
        self.assertEqual(reader.streams(data), [(name, b"abcdef")])
        at = data.index(pack(">H", 146))
        for offset in (12, 83, 87, 91, 95, 99, 103, 119):
            damaged = bytearray(data)
            damaged[at+offset] ^= 1
            with self.assertRaises(ValueError):
                reader.streams(damaged)

    def test_compact_split_display(self):
        data = fixture(True)
        self.assertEqual(reader.preview(data), reader.preview(fixture()))
        rep, _ = tetrahedron(True)
        scene_start = data.index(split_scene(rep))
        for i in (43, 117, 196, 205+34, 252+38, 299+34, 351+28, 383+5, 383+10,
                  383+rep.index(b"\x01\x41\x01\xff")+8):
            damaged = bytearray(data)
            damaged[scene_start+i] ^= 1
            with self.subTest(i=i), self.assertRaises((ValueError, KeyError, IndexError)):
                reader.preview(damaged)

    def test_display_box_matches_unscaled_saved_vertices(self):
        with self.assertRaises(ValueError):
            reader.preview(fixture(bounds=None))
        for i in range(6):
            for value in (-1., .5, 2., math.nan, math.inf):
                bounds = [0., 0., 0., 1., 1., 1.]
                bounds[i] = value
                with self.subTest(i=i, value=value), self.assertRaises(ValueError):
                    reader.preview(fixture(bounds=bounds))

    def test_tool_box_allows_only_one_outward_float_step(self):
        axes = [(-1., 1.)] * 3
        for i in range(6):
            for step in (-1, 1, 2):
                box = [-1.] * 3 + [1.] * 3
                bits, = struct.unpack("<I", pack("<f", box[i]))
                box[i], = struct.unpack("<f", pack("<I", bits+step))
                if step == 1:
                    reader.check_display_box(box, axes, reader.TOOL)
                else:
                    with self.assertRaises(ValueError):
                        reader.check_display_box(box, axes, reader.TOOL)
                with self.assertRaises(ValueError):
                    reader.check_display_box(box, axes, reader.PLANAR)

    def test_decodes_all_faces_in_stored_units(self):
        magic, header, payload = reader.preview(fixture()).split(b"\n", 2)
        self.assertEqual(magic, b"formatlas-mesh-v4")
        self.assertEqual(header.split()[:4], [b"4", b"12", b"detail", b"mm"])
        self.assertAlmostEqual(float(header.split()[4]), math.sqrt(3)/2)
        self.assertEqual(len(payload), 12 * 28)
        self.assertEqual(struct.unpack_from("<12I", payload, 12 * 24), tuple(range(12)))

    def test_refuses_bad_frames_visibility_and_ownership(self):
        data = fixture()
        group = b"\xff\x03\x01\0\0\xff"
        for p in [0, 8, 12, data.index(b"CB__END"), data.index("Cont_Visible".encode("utf-16be")),
                  data.index(pack("<5I16x", 4, 1, 2, 3, 4)) + 16,
                  data.index(group) + 2, data.index(b"\0\x95\xff") + 3,
                  data.rindex(b"\x00\x6a\x00\x00") + 87]:
            damaged = bytearray(data)
            damaged[p] ^= 1
            with self.subTest(p=p), self.assertRaises((ValueError, IndexError, struct.error)):
                reader.preview(bytes(damaged))
        with self.assertRaises(ValueError):
            reader.preview(data[:-1])

    def test_native_mismatches_and_partial_meshes(self):
        rep, surf = tetrahedron()
        for array, offsets in [
            (rep, [11, 24, 28, rep.index(b"\x01\x49")+19, rep.index(b"\x30\x04\x04\xff"),
                   rep.index(reader.DELIMITER)-1, len(rep)-10]),
            (surf, [14 + 8 + 3, 14 + 4*49 + 9, len(surf)-7]),
        ]:
            for p in offsets:
                broken = bytearray(array)
                broken[p] ^= 1
                with self.subTest(p=p), self.assertRaises((ValueError, IndexError, KeyError, struct.error)):
                    reader.mesh(broken if array is rep else rep, broken if array is surf else surf)

    @staticmethod
    def cylinder(count, layout):
        core = bytes(7) + b"\x33" + pack(">6f", 0, 0, 0, 0, 0, 1) + bytes(40) + b"\1"
        surface = reader.Revolution(core, 0, layout)
        low, high = (0, 0, 0), (0, 0, 2)
        ring = [(math.cos(i*math.tau/count), math.sin(i*math.tau/count)) for i in range(count)]
        triangles = []
        circles = {}
        for u, v in zip(ring, ring[1:] + ring[:1]):
            a, b = (*u, 0), (*v, 0)
            c, d = (*u, 2), (*v, 2)
            triangles.extend([(a, b, d, 0), (a, d, c, 0), (b, a, low, 1), (c, d, high, 2)])
            circles[tuple(sorted((a, b)))] = low, 1
            circles[tuple(sorted((c, d)))] = high, 1
        return surface, triangles, circles

    def test_round_rims_share_positions_but_not_cap_normals(self):
        surface, triangles, circles = self.cylinder(12, reader.NO_DATUM)
        refined = reader.refine(triangles, [surface, None, None], circles)
        edges = {}
        for a, b, c, face in refined:
            normal = reader.unit(reader.area_vector(a, b, c))
            for x, y in ((a, b), (b, c), (c, a)):
                self.assertNotIn((x, y), edges)
                edges[x, y] = face
                if face:
                    self.assertEqual(normal[2], -1 if face == 1 else 1)
                else:
                    self.assertAlmostEqual(math.hypot(*x[:2]), 1)
                    self.assertGreater(reader.dot(surface.normal(x), normal), 0.999)
        rims = [math.dist(x, y) for (x, y), f in edges.items() if not f and edges[y, x]]
        self.assertEqual(len(edges), 3 * len(refined))
        self.assertTrue(all((y, x) in edges for x, y in edges))
        self.assertEqual(len(rims), 2 * 192)
        self.assertLess(max(rims), math.radians(2))

    def test_bore_display_preserves_points_and_falls_back_on_uncertain_trims(self):
        planes = [None, (0, 0, -1), (0, 0, 1)]
        for layout in (reader.PLACED, reader.DRILLED):
            surface, cells, circles = self.cylinder(36, layout)

            def display(source, trims):
                return reader.bore_display(source, [surface, None, None], planes, trims, (0, 0, 1), 2)

            result = display(cells, circles)
            self.assertGreater(len(result), len(cells))
            self.assertEqual(len(circles), 72)
            self.assertLess({p for t in cells for p in t[:3]}, {p for t in result for p in t[:3]})
            edges = {(x, y): f for a, b, c, f in result for x, y in ((a, b), (b, c), (c, a))}
            self.assertEqual(sum(not f and bool(edges[y, x]) for (x, y), f in edges.items()), 2*36*8)
            bad = circles.copy()
            bad[next(iter(bad))] = (0.01, 0, 0), 1
            self.assertIs(display(cells, bad), cells)
            with self.assertRaises(ValueError):
                display(cells[:-1], bad)  # An invalid original is never a fallback.

    def test_bore_display_keeps_cone_apex_and_shared_rim(self):
        wall, cells, circles = self.cylinder(36, reader.DRILLED)
        apex = (0, 0, 3)
        core = bytes(7) + b"\x34" + pack(">6f", *apex, 0, 0, -math.pi/4) + bytes(40) + b"\1"
        tip = reader.Revolution(core, 0, reader.DRILLED)
        cells = [(a, b, apex if f == 2 else c, f) for a, b, c, f in cells]
        result = reader.bore_display(cells, [wall, None, tip], [None, (0, 0, -1), None],
                                     circles, (0, 0, 1), 2)
        wall_edges = {(x, y) for a, b, c, f in result if f == 0 for x, y in ((a, b), (b, c), (c, a))}
        fans = [(a, b, c) for a, b, c, f in result if f == 2]
        self.assertEqual(len(fans), 36*8)
        for fan in fans:
            self.assertIn(apex, fan)
            i = fan.index(apex)
            self.assertIn((fan[i-1], fan[i-2]), wall_edges)

    def test_cap_swap_only_within_one_convex_planar_region(self):
        a, b, c = (0, 0, 0), (1, 0, 0), (3, .3, 0)
        p, d = (.5, .1, 0), (.5, 1, 0)
        self.assertFalse(reader.safe_split(a, b, c, p, None))
        pairs = {(c, b): (d, 2), (a, c): (d, 1)}
        self.assertEqual(reader.cap_diagonal(pairs, a, b, c, p, 1), (c, a, b, d))
        for neighbor, face in ((d, 2), ((.5, 1, .1), 1), ((-1, -.01, 0), 1)):
            pairs[a, c] = neighbor, face
            self.assertIsNone(reader.cap_diagonal(pairs, a, b, c, p, 1))

    def test_cone_apex_and_unsafe_splits(self):
        core = bytes(7) + b"\x34" + pack(">6f", 0, 0, 0, 0, 0, math.pi/4) + bytes(40) + b"\xff"
        cone = reader.Revolution(core, 0)
        origin, p, q = (0, 0, 0), (1, 0, 1), (0.8, 0.6, 1)
        self.assertIsNone(cone.normal(origin))
        self.assertIsNone(cone.midpoint(origin, p))
        self.assertAlmostEqual(math.hypot(*cone.midpoint(p, q)[:2]), 1, places=6)
        self.assertLess(cone.normal(p)[0], 0)
        self.assertFalse(reader.safe_split(origin, (2, 0, 0), (1, 1, 0), (1, 2, 0), None))

    def test_strips_and_fans(self):
        packet = b"\x01\x46\x01\x01\xff" + pack("<I", 8) + bytes([4, 4]) + pack(">8H", *range(8))
        end, triangles, _ = reader.packet(packet, 0, False)
        self.assertEqual(end, len(packet))
        self.assertEqual(triangles, [(0, 1, 2), (2, 1, 3), (4, 5, 6), (4, 6, 7)])


if __name__ == "__main__":
    unittest.main()
