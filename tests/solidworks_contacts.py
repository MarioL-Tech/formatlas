"""Synthetic checks for the imported SOLIDWORKS contact proof."""

import math
from pathlib import Path
import runpy
import struct
from types import SimpleNamespace
import unittest


API = runpy.run_path(str(Path(__file__).resolve().parents[1] / "tools" / "solidworks_contacts.py"))


def xyz(p):
    return dict(zip("xyz", p))


def carrier(name, kind, **kwargs):
    return {"id": name, "geometry": {"kind": "solved", "value": {"kind": kind, **kwargs}}}


def tetrahedron():
    points = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)]
    patches = [(0, 2, 1), (0, 1, 3), (0, 3, 2), (1, 2, 3)]
    normals = [(0, 0, -1), (0, -1, 0), (-1, 0, 0), (1 / math.sqrt(3),) * 3]
    g = {k: [] for k in ("points", "vertices", "faces", "surfaces", "loops", "edges", "coedges", "curves")}
    measured, tess, nodes, triangles = [], [], [], []
    edges, uses = {}, {}
    for i, p in enumerate(points):
        g["points"].append({"id": f"p{i}", "position": xyz(p)})
        g["vertices"].append({"id": f"v{i}", "point": f"p{i}"})
    for i, (patch, n) in enumerate(zip(patches, normals)):
        f, s, l = f"f{i}", f"s{i}", f"l{i}"
        g["faces"].append({"id": f, "surface": s, "sense": "forward", "loops": {"loops": [l]}})
        ps = [points[j] for j in patch]
        g["surfaces"].append(carrier(s, "plane", origin=xyz(ps[0]), normal=xyz(n)))
        box = [fn(p[j] for p in ps) for fn in (min, max) for j in range(3)]
        measured.append({"face": f, "measures": {"bbox": box}})
        ring = []
        for a, b in zip(patch, patch[1:] + patch[:1]):
            lo, hi = sorted((a, b))
            edge = f"e{lo}{hi}"
            if edge not in edges:
                c = f"c{lo}{hi}"
                edges[edge] = {"id": edge, "carrier": {"curve": c},
                               "ends": {"start": f"v{lo}", "end": f"v{hi}"}}
                v = tuple(y - x for x, y in zip(points[lo], points[hi]))
                g["curves"].append(carrier(c, "line", origin=xyz(points[lo]),
                                           direction=xyz(x / math.hypot(*v) for x in v)))
            row = {"id": f"{a}>{b}", "owner_loop": l, "edge": edge,
                   "sense": "forward" if a < b else "reversed", "radial_next": f"{b}>{a}"}
            uses[row["id"]] = row
            ring.append(row["id"])
        g["loops"].append({"id": l, "face": f, "boundary": {"kind": "ring", "coedges": ring}})
        tess.append({"of": {"faces": [f]}, "mesh": {"kind": "shaded_strips", "strips": [
            [{"position": xyz(p), "normal": xyz(n)} for p in ps]
        ]}})
        triangles.append((len(nodes), len(nodes) + 1, len(nodes) + 2))
        nodes.extend(tuple(x - 0.5 for x in p) + n for p in ps)
    g["edges"] = list(edges.values())
    g["coedges"] = list(uses.values())
    return {"geometry": g, "model": {"tessellations": tess}}, measured, pack(nodes, triangles)


def pack(nodes, triangles):
    return (f"formatlas-mesh-v4\n{len(triangles)} {len(nodes)} detail mm 1\n".encode()
            + b"".join(struct.pack("<6f", *row) for row in nodes)
            + b"".join(struct.pack("<3I", *row) for row in triangles))


class Contacts(unittest.TestCase):
    def verify(self, doc, faces, mesh):
        API["verify"](doc, faces, tuple, mesh)

    def test_synthetic_solid(self):
        self.verify(*tetrahedron())

    def test_saved_strip_carrier_assignment_and_winding(self):
        for change in ("position", "normal", "face", "winding"):
            with self.subTest(change=change):
                doc, faces, mesh = tetrahedron()
                first = doc["model"]["tessellations"][0]
                strip = first["mesh"]["strips"][0]
                if change == "face":
                    first["of"]["faces"][0] = "f1"
                elif change == "winding":
                    strip[0], strip[1] = strip[1], strip[0]
                else:
                    strip[0][change]["z"] = 0.2
                with self.assertRaises(ValueError):
                    self.verify(doc, faces, mesh)

    def test_converted_framing_station_and_indices(self):
        doc, faces, mesh = tetrahedron()
        base = mesh.index(b"\n", 18) + 1
        for offset, fmt, value in ((base, "<f", math.nan), (base + 8, "<f", -0.49),
                                   (base + 20, "<f", 1), (len(mesh) - 4, "<I", 12),
                                   (len(mesh) - 4, "<I", 9), (len(mesh) - 4, "<I", 2)):
            with self.subTest(offset=offset, value=value):
                bad = bytearray(mesh)
                struct.pack_into(fmt, bad, offset, value)
                with self.assertRaises(ValueError):
                    self.verify(doc, faces, bytes(bad))
        for bad in (mesh[:-1], mesh + b"\0", mesh.replace(b"detail", b"preview", 1)):
            with self.assertRaises(ValueError):
                self.verify(doc, faces, bad)

    def test_native_incomplete_radial_and_bounds(self):
        doc, faces, mesh = tetrahedron()
        doc["geometry"]["coedges"][0]["radial_next"] = doc["geometry"]["coedges"][0]["id"]
        with self.assertRaisesRegex(ValueError, "radial pair"):
            self.verify(doc, faces, mesh)
        doc, faces, mesh = tetrahedron()
        faces.pop()
        with self.assertRaisesRegex(ValueError, "native face bounds"):
            self.verify(doc, faces, mesh)

    def test_directed_contact_pairing_checks_both_ends(self):
        p, n = (0, 1, 0), (0, -1, 0)
        normals = [p, p, p, n, n, n, n, n, n, p, p, p]
        self.assertEqual(API["pair_uses"](([0, 3], [6, 9]), normals), [(0, 9), (3, 6)])
        normals[10] = n
        with self.assertRaisesRegex(ValueError, "contact pairing"):
            API["pair_uses"](([0, 3], [6, 9]), normals)
        with self.assertRaisesRegex(ValueError, "edge incidence"):
            API["pair_uses"](([0, 3], [6]), normals)

    def test_contact_needs_native_tangency(self):
        a, b, d = (0, 0, 0), (1, 0, 0), (1, 0, 0)
        one = SimpleNamespace(name="e1", a=a, b=b, kind="line", generated=False, pair=("a", "a"), axis=d)
        two = SimpleNamespace(name="e2", a=b, b=a, kind="line", generated=False, pair=("b", "c"), axis=d)
        surfaces = {"a": ("cylinder", (0, -1, 0), d, 1, 1),
                    "b": ("cylinder", (0, 2, 0), d, 2, 1),
                    "c": ("cylinder", (0, 2, 0), d, 2, 1)}
        self.assertEqual(API["native_contacts"]({"e1": one, "e2": two}, surfaces), {frozenset(("e1", "e2"))})
        surfaces["a"] = ("cylinder", (0, -1, 0), d, 1.01, 1)
        with self.assertRaisesRegex(ValueError, "externally tangent"):
            API["native_contacts"]({"e1": one, "e2": two}, surfaces)

    def test_native_edge_requires_trim_and_connected_nonbranching_path(self):
        a, b, c, r = (1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0)
        curve = carrier("c", "circle", center=xyz((0, 0, 0)), axis=xyz((0, 0, 1)),
                        ref_direction=xyz(a), radius=1)
        edge = API["Edge"]({"id": "e", "carrier": {"curve": "c", "param_range": [0, math.pi]},
                            "ends": {"start": "a", "end": "c"}}, {"c": curve}, {"a": a, "c": c})
        self.assertFalse(edge.on(r))
        pieces = [(a, b, 0, 1), (b, c, 1, 2)]
        API["check_path"](edge, pieces, [0, 1, 2], {})
        for bad in (pieces + [pieces[0]], pieces + [(b, r, 1, 3)], [(a, c, 0, 2)]):
            with self.assertRaises(ValueError):
                API["check_path"](edge, bad, [0, 1, 2, 3], {})
        with self.assertRaisesRegex(ValueError, "inconsistent native endpoint fan"):
            API["check_path"](edge, pieces, [0, 1, 2], {"a": 3})


if __name__ == "__main__":
    unittest.main()
