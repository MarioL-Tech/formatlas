"""Synthetic SPLMSSTR framing, scene and seam tests. No vendor samples."""

import math
from pathlib import Path
from struct import pack
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import nx_display as nx


def container(names):
    prefix = b"SPLMSSTR\x06"+bytes(8)
    header = b"HEADER"+pack("<I", 1)+pack("<I", 6)+b"/Root/"+bytes(16)
    offset = 25+len(header)
    stream = pack("<7I", 9, 1, 0, 123, 0, 28, 0)+bytes(240)
    entries = [pack("<I", len(name))+name+pack("<QQ", offset, len(stream)) for name in names]
    return (prefix+pack("<Q", offset+len(stream))+header+stream
            + b"FOOTER"+pack("<I", len(entries))+b"".join(entries)+bytes(4))


def tetrahedron(split=False, second=None):
    a, b, c, d = (0, 0, 0), (10, 0, 0), (0, 10, 0), (0, 0, 10)
    ab = (5, 0, 0)
    faces = [(a, c, b), (a, b, d), (a, d, c), (b, c, d)]
    if split:
        faces[1:2] = [(a, ab, d), (ab, b, d)]
    if second is not None:
        faces[0:1] = [(a, c, second), (second, c, b)]
    corners = []
    for p, q, r in faces:
        n = nx.cross(nx.sub(q, p), nx.sub(r, p))
        corners.extend((v, tuple(x/math.hypot(*n) for x in n)) for v in (p, q, r))
    shape = dict(polygon_count_range=[len(faces)]*2, vertex_count_range=[12]*2,
                 untransformed_bounds=[[0.0]*3, [0.01]*3], memory_byte_len=4096,
                 area=(150+50*math.sqrt(3))/1e6)
    return shape, corners


class NxDisplay(unittest.TestCase):
    def test_only_one_complete_index(self):
        key = b"/Root/UG_PART/DisplayJT"
        sample = container([key])
        offset, jt = nx.display(sample)
        self.assertEqual(sample[offset:offset+240], jt)
        for data in (sample[:-1], sample+b"\0", container([key, key]),
                     container([key, key.lower()]), container([key, b"/Root/alias"]),
                     sample.replace(pack("<II", 9, 1), pack("<II", 9, 2))):
            with self.assertRaises(ValueError):
                nx.display(data)

    def test_scene_has_one_explicit_local_shape(self):
        shape, _ = tetrahedron()
        guid = bytes(range(16))
        scene = nx.scene(shape, guid, [250.0])
        self.assertEqual(len(scene), 563)
        self.assertEqual(scene[25:35], pack("<HII", 1, 0, 0))
        self.assertEqual(scene[418:434], guid)
        self.assertTrue(scene.endswith(pack("<H5I", 1, 1, 2, 4, 3, 0)))
        self.assertEqual(len(nx.scene(shape, guid, [])), 559)
        for limits in ([250.0, 500.0], [1.0]):
            with self.assertRaises(ValueError):
                nx.scene(shape, guid, limits)

    def test_seam_subdivision_is_only_for_validation(self):
        for split, count in ((False, 4), (True, 5)):
            shape, corners = tetrahedron(split)
            result = nx.mesh(shape, corners, range(count), 2)
            _, header, data = result.split(b"\n", 2)
            self.assertTrue(header.startswith(f"{count} {3*count} detail mm ".encode()))
            self.assertEqual(len(data), count*3*28)
            self.assertEqual(data[count*3*24:], pack(f"<{3*count}I", *range(3*count)))

    def test_staggered_splits_keep_distinct_points_and_all_triangles(self):
        groups = [0, 0, 1, 1, 2, 3]
        for offset in (-0.00006, 0.00006):
            shape, corners = tetrahedron(True, (5+offset, 0, 0))
            result = nx.mesh(shape, corners, groups, 2)
            _, header, data = result.split(b"\n", 2)
            self.assertTrue(header.startswith(b"6 18 detail mm "))
            self.assertNotEqual(data[2*24:2*24+12], data[7*24:7*24+12])
            self.assertEqual(data[18*24:], pack("<18I", *range(18)))
            for wrong in ([0]*6, [0, 0, 1, 2, 2, 3], [0, 2, 1, 1, 2, 3]):
                with self.assertRaises(ValueError):
                    nx.mesh(shape, corners, wrong, 2)

    def test_subdivision_must_resolve_both_sides(self):
        for point in ((5.00001, 0, 0), (5.00006, 0.00003, 0)):
            shape, corners = tetrahedron(True, point)
            with self.assertRaises(ValueError):
                nx.mesh(shape, corners, [0, 0, 1, 1, 2, 3], 2)

    def test_cracks_normals_and_winding(self):
        shape, corners = tetrahedron(True)
        for point in ((5, 0, 0.001), (1e-6, 0, 0)):
            broken = corners.copy()
            broken[4] = broken[6] = (point, corners[4][1])
            with self.assertRaises(ValueError):
                nx.mesh(shape, broken, range(5), 2)
        broken = corners.copy()
        broken[0] = broken[0][0], (0, 0, 1)
        with self.assertRaises(ValueError):
            nx.mesh(shape, broken, range(5), 2)
        inside_out = [(p, tuple(-x for x in n)) for p, n in reversed(corners)]
        with self.assertRaises(ValueError):
            nx.mesh(shape, inside_out, range(5), 2)

    def test_closed_mesh_must_match_partition_topology(self):
        shape, corners = tetrahedron(True)
        with self.assertRaises(ValueError):
            nx.mesh(shape, corners, range(5), 0)

    def test_declared_display_properties_are_binding(self):
        shape, corners = tetrahedron()
        for change in (dict(area=shape["area"]*1.001), dict(polygon_count_range=[3, 4]),
                       dict(untransformed_bounds=[[0]*3, [0.011]*3])):
            with self.assertRaises(ValueError):
                nx.mesh(shape | change, corners, range(4), 2)


if __name__ == "__main__":
    unittest.main()
