"""Synthetic controls for the clutch shoe's display-only mesh check."""

from collections import defaultdict
from copy import deepcopy
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import inventor_shoe_mesh as mesh


def xyz(p):
    return dict(zip("xyz", p))


def mix(a, b, t):
    return tuple(x+(y-x)*t for x, y in zip(a, b))


def cube():
    """Six tiled walls; four wall joins have deliberately off-support fits."""
    faces, rows, surfaces, vertices, triangles = [], [], [], [], []
    joins = defaultdict(list)
    center = (.25, -.5, .125)  # Not the source bounding-box center.
    offset = 4e-6
    for axis in range(3):
        u, v = (axis+1) % 3, (axis+2) % 3
        for sign in (-1, 1):
            normal = tuple(sign if i == axis else 0 for i in range(3))
            origin = tuple(1.5*x for x in normal)
            for i in range(3):
                for j in range(3):
                    face = len(faces)
                    corners = []
                    for du, dv in ((0, 0), (1, 0), (1, 1), (0, 1)):
                        point = list(origin)
                        point[u], point[v] = i+du-1.5, j+dv-1.5
                        corners.append(tuple(point))
                    if sign < 0:
                        corners.reverse()
                    low, high = (xyz(fn(col)+d for col in zip(*corners))
                                 for fn, d in ((min, -offset*2), (max, offset*2)))
                    surfaces.append(dict(id=face, geometry={"value": dict(
                        kind="plane", origin=xyz(origin), normal=xyz(normal))}))
                    faces.append(dict(id=face, surface=face, sense="forward"))
                    rows.append(dict(face=face, sense="forward", carrier={"surface": face},
                                     measures={"bbox": {"boundary": {"min": low, "max": high}}}))
                    base = len(vertices)
                    for a, b in zip(corners, corners[1:]+corners[:1]):
                        joins[tuple(sorted((a, b)))].append((face, a, b, normal, len(vertices)+1))
                        vertices.extend(((a, normal), (mix(a, b, .5), normal)))
                    vertices.append((mix(corners[0], corners[2], .5), normal))
                    triangles.extend((base+k, base+(k+1)%8, base+8) for k in range(8))
    fits = {}
    for first, second in joins.values():
        f, a, b, n, ia = first
        g, _, _, m, ib = second
        if n == m or a[:2] == b[:2]:
            continue
        delta = tuple(-offset*(x+y) for x, y in zip(n, m))
        middle = tuple(x+y for x, y in zip(mix(a, b, .5), delta))
        vertices[ia], vertices[ib] = (middle, n), (middle, m)
        # The fit has a displaced terminal control; its midpoint reflects
        # that displacement. Only the actual mesh endpoint uses native a.
        span = tuple(tuple(x+k*y for x, y in zip(p, delta))
                     for p, k in zip((a, mix(a, b, 1/3), mix(a, b, 2/3), b), (4, 2/3, 2/3, 0)))
        fits[f, g] = (a, b), [span], 3e-5
        if len(fits) == 4:
            break
    packed = [tuple((x-y)/8 for x, y in zip(p, center))+n for p, n in vertices]
    return packed, triangles, dict(faces=faces, surfaces=surfaces), dict(faces=rows), fits


def encode(vertices, triangles):
    return (mesh.MAGIC+f"{len(triangles)} {len(vertices)} detail mm 8\n".encode()
            +b"".join(struct.pack("<6f", *row) for row in vertices)
            +b"".join(struct.pack("<III", *row) for row in triangles))


class ShoeMeshTests(unittest.TestCase):
    def setUp(self):
        self.vertices, self.triangles, self.geometry, self.entities, self.fits = cube()
        self.data = encode(self.vertices, self.triangles)

    def reject(self, data=None, geometry=None, entities=None, fits=None):
        with self.assertRaises(ValueError):
            mesh.verify(self.data if data is None else data,
                        self.geometry if geometry is None else geometry,
                        self.entities if entities is None else entities,
                        self.fits if fits is None else fits)

    def test_exact_display_with_original_fits(self):
        mesh.verify(self.data, self.geometry, self.entities, self.fits)

    def test_header_counts_normals_and_indices(self):
        for data in (self.data[:-1], self.data+b"\0", self.data.replace(b"detail", b"preview", 1),
                     self.data.replace(b" mm 8\n", b" mm nan\n", 1),
                     self.data.replace(b" mm 8\n", b" mm 8.001\n", 1)):
            self.reject(data)
        for v in ((float("nan"),)+self.vertices[0][1:], self.vertices[0][:3]+(1., 1., 1.)):
            self.reject(encode([v]+self.vertices[1:], self.triangles))
        a, b, c = self.triangles[0]
        for t in ((a, c, b), (a, a, c), (a, b, len(self.vertices)), self.triangles[1]):
            self.reject(encode(self.vertices, [t]+self.triangles[1:]))
        self.reject(encode(self.vertices, self.triangles[1:]))  # Unpaired edges.
        self.reject(encode(self.vertices, self.triangles[8:16]+self.triangles[:8]+self.triangles[16:]))
        v = list(self.vertices)
        # Geometrically identical but uses another patch's node index.
        same = next(i for i, p in enumerate(v[9:], 9) if p == v[a])
        self.reject(encode(v, [(same, b, c)]+self.triangles[1:]))

    def test_face_order_carriers_and_bounds(self):
        rows = self.entities["faces"][:]
        rows[0], rows[1] = rows[1], rows[0]
        self.reject(entities=dict(faces=rows))
        for field in ("sense", "carrier", "bounds"):
            entities = deepcopy(self.entities)
            row = entities["faces"][0]
            if field == "sense":
                row["sense"] = "reversed"
            elif field == "carrier":
                row["carrier"]["surface"] = 1
            else:
                row["measures"]["bbox"]["boundary"]["max"]["x"] -= 1e-4
            self.reject(entities=entities)
        geom = deepcopy(self.geometry)
        # Regular vertices still have a 1 µm bound on seam-adjacent faces.
        face, _ = next(iter(self.fits))
        normal = geom["surfaces"][face]["geometry"]["value"]["normal"]
        axis = next(k for k, v in normal.items() if v)
        geom["surfaces"][face]["geometry"]["value"]["origin"][axis] += 2e-6
        self.reject(geometry=geom)

    def test_fit_requires_directed_native_ends_and_original_interior(self):
        pair, (ends, spans, tolerance) = next(iter(self.fits.items()))
        for fit in ((ends[::-1], spans, tolerance), (ends, spans, 2e-6),
                    (ends, [(ends[0], *spans[0][1:])], tolerance)):
            self.reject(fits=self.fits | {pair: fit})
        fits = self.fits.copy()
        fits[pair[::-1]] = fits.pop(pair)
        self.reject(fits=fits)
        fits.pop(pair[::-1])
        self.reject(fits=fits)

    def test_surface_normals_and_residual(self):
        bbox = {"boundary": {"min": xyz((-4,)*3), "max": xyz((4,)*3)}}
        axis, origin = xyz((0, 0, 1)), xyz((0, 0, 0))
        for kind, attrs, point in (("cylinder", dict(radius=2, origin=origin), (2, 0, 0)),
                                   ("torus", dict(major_radius=2, minor_radius=.5, center=origin), (2.5, 0, 0))):
            surface = dict(kind=kind, axis=axis, **attrs)
            mesh.check_patch(surface, "reversed", bbox, [0], [point], [(-1, 0, 0)], {})
            with self.assertRaises(ValueError):
                mesh.check_patch(surface, "forward", bbox, [0], [point], [(-1, 0, 0)], {})
            bumped = (point[0]+2e-6, *point[1:])
            with self.assertRaises(ValueError):
                mesh.check_patch(surface, "forward", bbox, [0], [bumped], [(1, 0, 0)], {})


if __name__ == "__main__":
    unittest.main()
