"""Synthetic meridians for the Inventor revolve mesh writer."""

from collections import Counter
import math
from pathlib import Path
import struct
import sys
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from inventor_revolve import mesh


def lines(points):
    rows = []
    for a, b in zip(points, points[1:] + points[:1]):
        dr, dy = b[0] - a[0], b[1] - a[1]
        length = math.hypot(dr, dy)
        n = (dy / length, -dr / length)
        rows.append((a + n, b + n, 0, 0))
    return rows


def rectangle():
    return lines([(2, 0), (5, 0), (5, 4), (2, 4)])


class RevolveMeshTests(unittest.TestCase):
    def decode(self, rows):
        data = mesh(rows)
        self.assertIsInstance(data, bytes)
        magic, header, binary = data.split(b'\n', 2)
        self.assertEqual(magic, b'formatlas-mesh-v4')
        tc, vc, detail, units, scale = header.split()
        tc, vc, scale = int(tc), int(vc), float(scale)
        self.assertEqual((detail, units), (b'detail', b'mm'))
        self.assertEqual(tc, 384 * len(rows))
        self.assertEqual(len(binary), 24 * vc + 12 * tc)
        vertices = list(struct.iter_unpack('<6f', binary[:24 * vc]))
        triangles = list(struct.iter_unpack('<3I', binary[24 * vc:]))
        return scale, vertices, triangles

    def test_hard_seams_are_geometrically_watertight(self):
        scale, vertices, triangles = self.decode(rectangle())
        self.assertEqual(len(vertices), 8 * 192)
        self.assertTrue(all(max(t) < len(vertices) for t in triangles))
        positions = {}
        for x, y, z, nx, ny, nz in vertices:
            key = struct.pack('<3f', x, y, z)
            positions.setdefault(key, set()).add((nx, ny, nz))
            self.assertAlmostEqual(math.hypot(nx, ny, nz), 1, places=6)
            self.assertLess(min(abs(math.hypot(x, z) * scale - r) for r in (2, 5)), 1e-6)
            self.assertAlmostEqual(abs(y) * scale, 2, places=6)
        self.assertEqual(len(positions), 4 * 192)
        self.assertTrue(all(len(normals) == 2 for normals in positions.values()))

        edges, volume = Counter(), 0.0
        for i, j, k in triangles:
            a, b, c = (vertices[v][:3] for v in (i, j, k))
            u = tuple(y - x for x, y in zip(a, b))
            v = tuple(y - x for x, y in zip(a, c))
            cross = tuple(u[d - 2] * v[d - 1] - u[d - 1] * v[d - 2] for d in range(3))
            self.assertGreater(math.hypot(*cross), 0)
            for index in (i, j, k):
                dot = sum(x * y for x, y in zip(cross, vertices[index][3:]))
                self.assertGreater(dot, .99 * math.hypot(*cross))
            edges.update(((a, b), (b, c), (c, a)))
            volume += sum(x * y for x, y in zip(a, cross)) * scale**3 / 6
        self.assertTrue(all(count == 1 and edges[b, a] == 1 for (a, b), count in edges.items()))
        polygon_area_factor = 96 * math.sin(math.tau / 192)
        self.assertAlmostEqual(volume, polygon_area_factor * (5**2 - 2**2) * 4, places=4)

    def test_smooth_arcs_share_indices_even_across_closure(self):
        n = 120
        ends = []
        for i in range(n):
            c, s = math.cos(i * math.tau / n), math.sin(i * math.tau / n)
            ends.append((4 + c, s, c, s))
        half = math.pi / n
        rows = [(a, b, 1 - math.cos(half), half) for a, b in zip(ends, ends[1:] + ends[:1])]
        a, b, sag, half = rows[-1]
        rows[-1] = (a, (*b[:3], 1e-12), sag, half)
        _, vertices, triangles = self.decode(rows)
        self.assertEqual(len(vertices), n * 192)
        edges = Counter((a, b) for i, j, k in triangles for a, b in ((i, j), (j, k), (k, i)))
        self.assertTrue(all(count == 1 and edges[b, a] == 1 for (a, b), count in edges.items()))

    def test_rejects_non_simple_and_reversed_meridians(self):
        for points in (
            [(2, 0), (6, 0), (6, 2), (3, -1), (2, 2)],  # crossing, positive net area
            [(2, 0), (6, 0), (5, 0), (5, 2), (2, 2)],   # adjacent overlap
            [(2, 0), (6, 0), (6, 2), (4, 0), (2, 2)],   # nonadjacent touch
            [(2, 0), (2, 4), (5, 4), (5, 0)],           # negative winding
        ):
            with self.subTest(points=points), self.assertRaises(ValueError):
                mesh(lines(points))

    def test_rejects_overlapping_sag_allowances(self):
        rows = lines([(2, 0), (5, 0), (5, .1), (2, .1)])
        mesh(rows)
        for i in (0, 2):
            a, b, _, _ = rows[i]
            rows[i] = a, b, .06, .02
        with self.assertRaisesRegex(ValueError, 'clearance'):
            mesh(rows)

    def test_rejects_invalid_endpoints_and_bounds(self):
        a, b, _, _ = rectangle()[0]
        invalid = [
            (a, b, 0), (a, b, math.inf, 0), (a, b, -1, .01),
            (a, b, 1, math.pi / 2), (a, b, 0, .01), (a, b, 1, 0), (a, b, 2, .01),
            ((math.nan, *a[1:]), b, 0, 0), ((0, *a[1:]), b, 0, 0),
            ((-1, *a[1:]), b, 0, 0), ((*a[:2], 0, -2), b, 0, 0),
            ((*a[:2], 0, 1), b, 0, 0), ((*a[:2], 1, 0), b, 0, 0),
            ((math.nextafter(a[0], 0), *a[1:]), b, 0, 0),
        ]
        for bad in invalid:
            with self.subTest(span=bad), self.assertRaises(ValueError):
                mesh([bad, *rectangle()[1:]])
        with self.assertRaises(ValueError):
            mesh([])

    def test_span_limit(self):
        rows = lines([(2 + 3 * i / 697, 0) for i in range(698)] + [(5, 4), (2, 4)])
        self.assertEqual(len(rows), 700)
        self.assertTrue(mesh(rows).startswith(b'formatlas-mesh-v4\n268800 '))
        with self.assertRaisesRegex(ValueError, 'span count'):
            mesh(rows + rows[:1])

    def test_rejects_short_and_float32_degenerate_spans(self):
        for height, step in ((4, 1e-7), (1e7, .01)):
            rows = lines([(2, 0), (5, 0), (5, step), (5, height), (2, height)])
            with self.subTest(height=height), self.assertRaisesRegex(ValueError, 'length'):
                mesh(rows)

    def test_large_radius_rejects_excessive_absolute_rounding(self):
        with self.assertRaisesRegex(ValueError, 'position allowance'):
            mesh(lines([(200, 0), (500, 0), (500, 400), (200, 400)]))

    def test_large_axial_offset_is_centered_before_rounding(self):
        rows = lines([(2, 1e12), (5, 1e12), (5, 1e12 + 4), (2, 1e12 + 4)])
        self.assertEqual(mesh(rows), mesh(rectangle()))


if __name__ == '__main__':
    unittest.main()
