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


def partition():
    _, corners = tetrahedron()
    xyz = sorted({p for p, _ in corners})
    geometry = dict(bodies=[dict(id=1, kind="solid")], regions=[dict(id=2, body=1, shells=[3])],
                    shells=[dict(id=3, region=2)], faces=[], loops=[], edges=[], coedges=[],
                    curves=[], procedural_curves=[],
                    vertices=[dict(id=i, point=i) for i in range(4)],
                    points=[dict(id=i, position=dict(zip("xyz", p))) for i, p in enumerate(xyz)])
    for i in range(4):
        geometry["faces"].append(dict(id=i, shell=3, loops=dict(loops=[i])))
        ids = []
        tri = [xyz.index(p) for p, _ in corners[3*i:3*i+3]]
        for a, b in zip(tri, tri[1:]+tri[:1]):
            key = min(a, b)*4+max(a, b)
            if a < b:
                delta = nx.sub(xyz[b], xyz[a])
                direction = [x/math.hypot(*delta) for x in delta]
                line = dict(kind="line", origin=dict(zip("xyz", xyz[a])), direction=dict(zip("xyz", direction)))
                geometry["curves"].append(dict(id=key, geometry=dict(kind="solved", value=line)))
                geometry["edges"].append(dict(id=key, ends=dict(start=a, end=b), carrier=dict(curve=key)))
            ids.append(len(geometry["coedges"]))
            geometry["coedges"].append(dict(id=ids[-1], owner_loop=i, edge=key,
                                            sense="forward" if a < b else "reversed"))
        geometry["loops"].append(dict(id=i, face=i, boundary=dict(kind="ring", coedges=ids)))
    for use in geometry["coedges"]:
        mate, = (u for u in geometry["coedges"] if u["edge"] == use["edge"] and u != use)
        use["radial_next"] = mate["id"]
    return geometry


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

    def test_leading_caches_must_be_withheld_and_partition_owned(self):
        identity = dict(dialects=dict(primary=dict(dialect="nx:splmsstr",
                        declared=dict(splmsstr_version="6"), admission=dict(kind="admitted"))))
        def loss(code, severity, message):
            return dict(code=dict(value=dict(namespace="nx", code=code)), severity=severity, message=message)

        withheld = loss("history.plain-images-withheld", "warning",
                        "Withheld 2 body image(s) of plain cached-body streams because the part also has "
                        "partition-stream bodies and RMFastLoad membership selects no body. "
                        "The plain streams remain retained source records.")
        census = loss("carrier.tessellation-census", "info", "Decoded 1 embedded JT display tessellation(s) ")
        report = dict(generator="cadmpeg 0.7.11", ir_version="11", command="convert", status="ok",
                      export=dict(losses=[]), check_report=dict(findings=[]),
                      decode_report=dict(identity=identity, losses=[withheld, census]))
        geometry = {k: [] for k in ("bodies", "regions", "shells", "loops", "coedges", "edges",
                                    "vertices", "points")}
        geometry.update(faces=[dict(id="nx:s2:f", surface="nx:s2:s")], surfaces=[dict(id="nx:s2:s")])
        carrier = dict(curve="nx:s2:c")
        geometry["edges"].append(dict(id="nx:s2:e", carrier=carrier))
        doc = dict(ir_version="11", fragment=False, units=dict(length="millimeter"),
                   source=dict(identity=identity), geometry=geometry)
        links = [dict(id=i, stream_ordinal=i, stream_kind=k)
                 for i, k in enumerate(("plain", "plain", "partition", "deltas"))]
        bindings = [dict(links[i], stream_link=i, stream_role=r) for i, r in enumerate((14, 16, 19))]
        native = dict(segment_stream_links=links, segment_body_bindings=bindings)
        self.assertTrue(nx.check_report(report, doc, native))
        for obj, key, wrong in ((links[0], "stream_kind", "partition"), (bindings[1], "stream_role", 14),
                                (bindings[2], "stream_link", 1), (geometry["faces"][0], "surface", "nx:s0:s"),
                                (carrier, "curve", "nx:s0:c"),
                                (report["decode_report"], "losses", [census]), (withheld, "message", "Withheld 1")):
            original, obj[key] = obj[key], wrong
            with self.assertRaises(ValueError):
                nx.check_report(report, doc, native)
            obj[key] = original

    def test_candidates_use_sparse_axis_and_limit_total_comparisons(self):
        points = {(1, i, 1) for i in range(1000)}
        index = nx.Candidates(points)
        index.remaining = 3
        a, b = (1, 21, 1), (1, 19, 1)
        self.assertEqual(list(index.near(a, b, 0.00005)), [(1, i, 1) for i in range(19, 22)])
        with self.assertRaises(ValueError):
            index.near(a, a, 0.001)

    def test_grouped_area_rounds_each_addition_in_face_order(self):
        # Half an ULP added twice to 1 rounds away; summed first it survives.
        half = 1e6*2**-24
        self.assertEqual(nx.grouped_area([0, 0, 1], [1e6, half, half]), 1.0)
        self.assertEqual(nx.grouped_area([1, 0, 0], [1e6, half, half]), 1.0+2**-23)
        shape, corners = tetrahedron()
        # The leading-cache check also binds the ordinary wide-area sum.
        nx.mesh(shape, corners, range(4), 2, {})
        with self.assertRaises(ValueError):
            nx.mesh(shape | {"area": shape["area"]*1.000005}, corners, range(4), 2, {})

    def test_cylinder_tips_need_one_inward_carrier_and_all_trim_corners(self):
        def xyz(p):
            return dict(zip("xyz", p))

        cylinder = dict(kind="cylinder", origin=xyz((0, 0, 0)), axis=xyz((0, 0, 1)), radius=5)
        face = dict(id=1, surface=1, sense="reversed", loops=dict(loops=[1]))
        rim = [(5, 0, 0), (0, 5, 0), (0, 5, 1), (5, 0, 1)]
        geometry = dict(
            surfaces=[dict(id=1, geometry=dict(kind="solved", value=cylinder))],
            faces=[face], loops=[dict(id=1, face=1, boundary=dict(kind="ring", coedges=list(range(4))))],
            coedges=[dict(id=i, owner_loop=1, edge=i, sense="forward") for i in range(4)],
            edges=[dict(id=i, ends=dict(start=i, end=(i+1) % 4)) for i in range(4)],
            vertices=[dict(id=i, point=i) for i in range(4)],
            points=[dict(id=i, position=xyz(p)) for i, p in enumerate(rim)])
        positions = rim + [(3, 4, 0), (3, 4, 1)]
        patch = [(positions[i], tuple(-x/5 for x in positions[i][:2])+(0,))
                 for i in (0, 3, 4, 3, 5, 4, 4, 5, 1, 1, 5, 2)]
        nx.check_cylinders(geometry, [0]*4, patch, {0, 3})
        for obj, key, wrong in ((cylinder, "radius", 5.01), (face, "sense", "forward"),
                                (geometry["coedges"][0], "sense", "reversed"),
                                (geometry["points"][0], "position", xyz((5, 0, 0.5))),
                                (patch, 4, (patch[4][0], (0, 0, 1)))):
            original, obj[key] = obj[key], wrong
            with self.assertRaises(ValueError):
                nx.check_cylinders(geometry, [0]*4, patch, {0, 3})
            obj[key] = original
        for tips in ({0}, {0, 1}, {0, 2, 3}):
            with self.assertRaises(ValueError):
                nx.check_cylinders(geometry, [0]*4, patch, tips)

    def test_seam_subdivision_is_only_for_validation(self):
        for split, count in ((False, 4), (True, 5)):
            shape, corners = tetrahedron(split)
            result = nx.mesh(shape, corners, range(count), 2)
            _, header, data = result.split(b"\n", 2)
            self.assertTrue(header.startswith(f"{count} {3*count} detail mm ".encode()))
            self.assertEqual(len(data), count*3*28)
            self.assertEqual(data[count*3*24:], pack(f"<{3*count}I", *range(3*count)))

    def test_face_group_must_be_connected_through_its_own_edges(self):
        shape, corners = tetrahedron(split=True)
        # The split face is connected even if its triangles are not consecutive.
        shuffled = corners[3:6] + corners[:3] + corners[6:]
        nx.mesh(shape, shuffled, [0, 1, 0, 2, 3], 2)
        # Keep the same counts, winding and shell. Triangles 0 and 4
        # share a vertex but reaching one from the other leaves group 0.
        with self.assertRaises(ValueError):
            nx.mesh(shape, shuffled, [0, 1, 3, 2, 0], 2)

    def test_connected_groups_must_still_match_partition_corners(self):
        shape, corners = tetrahedron(split=True)
        geometry = partition()
        # Give one half of the split face to its neighbor. Both patches
        # are still connected and the closed mesh itself hasn't changed.
        groups = [0, 0, 1, 2, 3]
        nx.mesh(shape, corners, groups, 2)
        with self.assertRaises(ValueError):
            nx.verify_body(geometry, dict(bodies=[1]), corners, groups)

    def test_partition_match_ignores_order_but_requires_unique_corners_and_neighbors(self):
        shape, corners = tetrahedron(split=True)
        geometry = partition()
        groups = [3, 0, 0, 2, 1]
        euler, boundary = nx.verify_body(geometry, dict(bodies=[1]), corners, groups)
        matched, paths = boundary
        self.assertEqual({(i, j) for i, _, j, _, _, _ in paths},
                         {(i, j) for i in range(4) for j in range(4) if i != j})
        nx.mesh(shape, corners, groups, euler, boundary=boundary)
        with self.assertRaises(ValueError):
            nx.mesh(shape, corners, groups, euler, boundary=(matched, paths[:-1]))
        # A second station within tolerance makes the native corner ambiguous.
        _, close = tetrahedron(True, (0.0005, 0, 0))
        with self.assertRaises(ValueError):
            nx.verify_body(geometry, dict(bodies=[1]), close, [3, 3, 0, 0, 2, 1])

    def test_directed_partition_rings_must_follow_the_display(self):
        shape, corners = tetrahedron(split=True)
        groups = [0, 1, 1, 2, 3]

        def verify(geometry):
            euler, boundary = nx.verify_body(geometry, dict(bodies=[1]), corners, groups)
            return nx.mesh(shape, corners, groups, euler, boundary=boundary)

        geometry = partition()
        original = verify(geometry)
        ring = geometry["loops"][0]["boundary"]["coedges"]
        ring.append(ring.pop(0))
        self.assertEqual(verify(geometry), original)
        # Same corners, neighbors and Euler characteristic, but disconnected uses.
        ring.reverse()
        with self.assertRaises(ValueError):
            verify(geometry)
        geometry = partition()
        geometry["faces"][0]["loops"]["loops"].append(0)
        with self.assertRaises(ValueError):
            verify(geometry)
        geometry = partition()
        geometry["coedges"][0]["radial_next"] = 0
        with self.assertRaises(ValueError):
            verify(geometry)
        # Reverse every ring consistently. The partition still closes,
        # but every directed boundary now disagrees with the display.
        geometry = partition()
        for loop in geometry["loops"]:
            loop["boundary"]["coedges"].reverse()
        for use in geometry["coedges"]:
            use["sense"] = "forward" if use["sense"] == "reversed" else "reversed"
        with self.assertRaises(ValueError):
            verify(geometry)

    def test_closed_intersection_must_turn_once_in_the_guide_direction(self):
        a, b, c, d = (2, 0, 1), (0, 1, 0), (-2, 0, 1), (0, -1, 0)
        sides = [(a, b), (b, c), (c, d), (d, a)]
        edges = {pair: 0 for pair in sides} | {(q, p): 1 for p, q in sides}

        def verify(points, shift=(0, 0, 0), direction=1):
            poles = [tuple(x+y for x, y in zip(p, shift)) for p in points]
            knots = [0, *range(len(points)), len(points)-1]

            def curve(coords):
                return dict(kind="nurbs", degree=1, periodic=False, knots=knots,
                            poles=dict(kind="polynomial", points=coords))

            space = curve([dict(zip("xyz", p)) for p in poles])
            refs = {i: curve([dict(u=p[0], v=p[1]+i) for p in poles]) for i in (0, 1)}
            owners = {i: (dict(kind="procedural"), [dict(pcurve=i)]) for i in refs}
            limits = [0, knots[-1]]
            context = dict(parameter_range=limits, sides=[
                dict(surface=i, pcurve=dict(geometry=uv)) for i, uv in refs.items()])
            project = nx.intersection_projection(space, dict(param_range=limits),
                                                 dict(kind="intersection", context=context),
                                                 poles[0], poles[0], owners, refs)
            paths = [(0, "rim", 1, "rim", project, direction),
                     (1, "rim", 0, "rim", project, -direction)]
            nx.check_boundary_paths(edges, [0, 1], {"rim": a}, paths, shift)

        verify([a, b, c, d, a])
        verify([a, b, c, d, a], (3, 5, -4))
        # Reversing the guide and both uses leaves the same display.
        verify([a, d, c, b, a], direction=-1)
        for bad in ([a, d, c, b, a], [a, b, c, d, a, b, c, d, a], [a, b, d, c, a]):
            with self.assertRaises(ValueError):
                verify(bad)

    def test_one_corner_ring_consumes_a_complete_boundary_in_both_directions(self):
        a, b, c = (1, 0, 0), (0, 1, 0), (0, 0, 0)
        sides = [(a, b), (b, c), (c, a)]
        edges = {pair: 0 for pair in sides} | {(q, p): 1 for p, q in sides}
        project = nx.closed_projection([a, b, c, a], a, 5e-5)
        paths = [(0, "rim", 1, "rim", project, 1), (1, "rim", 0, "rim", project, -1)]
        nx.check_boundary_paths(edges, [0, 1], {"rim": a}, paths)
        with self.assertRaises(ValueError):
            nx.check_boundary_paths(edges, [0, 1], {"rim": a, "another": c}, paths)
        # A neighbor change between corners cannot be hidden in a long path.
        with self.assertRaises(ValueError):
            nx.check_boundary_paths(edges | {(c, b): 2}, [0, 1, 2], {"rim": a}, paths)

    def test_boundary_must_stay_inside_the_analytic_edge_envelope(self):
        shape, corners = tetrahedron(split=True)
        groups = [0, 1, 1, 2, 3]
        geometry = partition()
        edge = next(e for e in geometry["edges"] if e["id"] == 3)
        curve = next(c["geometry"] for c in geometry["curves"] if c["id"] == 3)

        def verify():
            euler, boundary = nx.verify_body(geometry, dict(bodies=[1]), corners, groups)
            return nx.mesh(shape, corners, groups, euler, boundary=boundary)

        original = verify()
        # A half-circle may be displayed as a chord, including a split
        # station at its center. The arc must still start and end on the rim.
        circle = dict(kind="circle", center=dict(x=5, y=0, z=0), axis=dict(x=0, y=0, z=1),
                      ref_direction=dict(x=-1, y=0, z=0), radius=5)
        edge["carrier"]["param_range"] = [0, math.pi]
        curve["value"] = circle
        self.assertEqual(verify(), original)
        for change in (dict(radius=6), dict(axis=dict(x=1, y=0, z=0))):
            curve["value"] = circle | change
            with self.assertRaises(ValueError):
                verify()

    def test_intersection_guide_must_belong_to_both_faces_and_both_corners(self):
        shape, corners = tetrahedron(split=True)
        geometry = partition()
        groups = [0, 1, 1, 2, 3]

        def verify():
            euler, boundary = nx.verify_body(geometry, dict(bodies=[1]), corners, groups)
            return nx.mesh(shape, corners, groups, euler, boundary=boundary)

        original = verify()
        edge = next(e for e in geometry["edges"] if e["id"] == 3)
        edge["carrier"]["param_range"] = [0, .01]
        ends = [geometry["points"][k]["position"].copy() for k in (0, 3)]

        def guide(points):
            return dict(kind="nurbs", degree=1, periodic=False, knots=[0, 0, .01, .01],
                        poles=dict(kind="polynomial", points=points))

        curve = next(c["geometry"] for c in geometry["curves"] if c["id"] == 3)
        curve["value"] = guide(ends)
        sides = []
        geometry["pcurves"] = []
        geometry["surfaces"] = []
        for face in geometry["faces"]:
            face["surface"] = face["id"]
            plane = dict(kind="solved", value=dict(kind="plane"))
            geometry["surfaces"].append(dict(id=face["id"], geometry=plane))
        for use in geometry["coedges"]:
            if use["edge"] == 3:
                i = use["owner_loop"]
                uv = [dict(u=x, v=i) for x in (0, 10)]
                use["pcurves"] = [dict(pcurve=i)]
                geometry["pcurves"].append(dict(id=i, geometry=guide(uv)))
                sides.append(dict(surface=i, pcurve=dict(geometry=guide(uv))))
        context = dict(sides=sides, parameter_range=[0, .01])
        definition = dict(kind="intersection", context=context)
        geometry["procedural_curves"].append(dict(curve=3, definition=definition))
        sides.reverse()
        self.assertEqual(verify(), original)
        for row, key, wrong in ((sides[0], "surface", 2), (ends[1], "x", 12),
                                (geometry["pcurves"][0], "id", 1),
                                (edge["carrier"], "param_range", [0, .009])):
            before = row[key]
            row[key] = wrong
            with self.assertRaises(ValueError):
                verify()
            row[key] = before
        geometry["pcurves"].reverse()
        self.assertEqual(verify(), original)
        geometry["pcurves"][0]["geometry"] = geometry["pcurves"][1]["geometry"]
        with self.assertRaises(ValueError):
            verify()

    def test_clipped_intersection_uses_projected_limits_not_distance_along_the_trim(self):
        # Two perpendicular cylinders through the guide ends. A third
        # common point projects halfway along the chord but is not on it.
        a, b, mid = (0, 0, 0), (6, 0, 0), (3, 3, 3)
        knots = [0, 0, .006, .006]
        curve = dict(kind="nurbs", degree=1, periodic=False, knots=knots,
                     poles=dict(kind="polynomial", points=[dict(zip("xyz", p)) for p in (a, b)]))
        sides, owners = [], {}
        for i, axis in enumerate(((0, 1, 0), (0, 0, 1))):
            cylinder = dict(kind="cylinder", origin=dict(x=3, y=0, z=0), radius=3,
                            axis=dict(zip("xyz", axis)), ref_direction=dict(x=-1, y=0, z=0))
            owners[i] = dict(kind="solved", value=cylinder), []
            uv = curve | dict(poles=dict(kind="polynomial", points=[dict(u=u, v=0) for u in (0, math.pi)]))
            sides.append(dict(surface=i, pcurve=dict(geometry=uv)))
        definition = dict(kind="intersection", context=dict(sides=sides, parameter_range=[0, .006]))

        def verify(start=a, end=mid, limits=(0, .003)):
            return nx.intersection_projection(curve, dict(param_range=limits), definition,
                                              start, end, owners, {})

        self.assertEqual(verify(mid, b, (.003, .006))((4.5, 1.5, 1.5), 0), .5)
        project = verify()
        self.assertEqual(project((1.5, 1.5, 1.5), 0), .5)
        with self.assertRaises(ValueError):
            project((3, 3, 3.0001), 1)
        # A path with the right endpoints can still double back.
        path = [(0, "a", 1, "b", project, 1)]
        for x, y in ((1, 2), (2, 1)):
            points = [a, (x, x, x), (y, y, y), mid]
            edges = dict.fromkeys(zip(points, points[1:]), 0)
            edges.update(dict.fromkeys(zip(points[1:], points), 1))
            both = path + [(1, "b", 0, "a", project, -1)]
            if x < y:
                nx.check_boundary_paths(edges, [0, 1], {"a": a, "b": mid}, both)
            else:
                with self.assertRaises(ValueError):
                    nx.check_boundary_paths(edges, [0, 1], {"a": a, "b": mid}, both)
        for bad in ((0, .002), (.003, .006), (0, .006), (-.001, .003)):
            with self.assertRaises(ValueError):
                verify(limits=bad)
        for point in ((3, 0, 0), (3, 3, 2), (3, 2, 3)):
            with self.assertRaises(ValueError):
                verify(end=point)
        # The cylinders both pass through all the same points. A repeated
        # support or a different parameter origin must not pass on that basis.
        original = owners[1]
        owners[1] = owners[0]
        with self.assertRaises(ValueError):
            verify()
        owners[1] = original
        owners[1][0]["value"]["ref_direction"]["x"] = 1
        with self.assertRaises(ValueError):
            verify()

    def test_single_chord_cannot_confirm_the_complementary_long_arc(self):
        shape, corners = tetrahedron()
        groups = list(range(4))
        geometry = partition()
        edge = next(e for e in geometry["edges"] if e["id"] == 3)
        curve = next(c["geometry"] for c in geometry["curves"] if c["id"] == 3)

        def verify(sign, sweep):
            curve["value"] = dict(kind="circle", center=dict(x=5, y=-5, z=0),
                                  axis=dict(x=0, y=0, z=sign), radius=math.sqrt(50),
                                  ref_direction=dict(x=-math.sqrt(.5), y=math.sqrt(.5), z=0))
            edge["carrier"]["param_range"] = [0, sweep]
            euler, boundary = nx.verify_body(geometry, dict(bodies=[1]), corners, groups)
            return nx.mesh(shape, corners, groups, euler, boundary=boundary)

        verify(-1, math.pi/2)
        with self.assertRaises(ValueError):
            verify(1, 3*math.pi/2)

    def test_arc_limits_exclude_detours_but_not_interior_chords(self):
        x, z = dict(x=1, y=0, z=0), dict(x=0, y=0, z=1)
        arc = dict(kind="ellipse", center=dict(x=0, y=0, z=2), axis=z, major_direction=x,
                   major_radius=8, minor_radius=2)
        limits = dict(param_range=[0, math.pi/2])
        check = nx.edge_envelope(arc, limits, (8, 0, 2), (0, 2, 2))
        self.assertAlmostEqual(check((4, 1, 2), 0), 0)
        self.assertGreater(check((4, 1.5, 2), 0), 0)
        # Wrong side of chord, outside ellipse or wrong plane.
        for point in ((4, .9, 2), (4, 1.8, 2), (4, 1.5, 2.001)):
            with self.assertRaises(ValueError):
                check(point, 0)
        with self.assertRaises(ValueError):
            nx.edge_envelope(arc, dict(param_range=[0, 2.5*math.pi]), (8, 0, 2), (0, 2, 2))
        # A detour can preserve both endpoints, the face pair and the ring.
        a, b = (8, 0, 2), (0, 2, 2)
        paths = [(0, "a", 1, "b", check, 1), (1, "b", 0, "a", check, -1)]
        for mid in ((4, 1, 2), (4, 1, 3), (4, 2, 2), (0, 0, 2)):
            edges = {(a, mid): 0, (mid, b): 0, (b, mid): 1, (mid, a): 1}
            args = edges, [0, 1], {"a": a, "b": b}, paths
            if mid == (4, 1, 2):
                nx.check_boundary_paths(*args)
            else:
                with self.assertRaises(ValueError):
                    nx.check_boundary_paths(*args)

    def test_line_segment_includes_packed_center_offset_but_not_extensions(self):
        line = dict(kind="line", origin=dict(x=0, y=2, z=3), direction=dict(x=1, y=0, z=0))
        check = nx.edge_envelope(line, dict(param_range=[4, 6]), (4, 2, 3), (6, 2, 3))
        for point in ((6.01, 2, 3), (5, 2.01, 3)):
            with self.assertRaises(ValueError):
                check(point, 0)
        a, b = (-1, 0, 0), (1, 0, 0)
        edges = {(a, b): 0, (b, a): 1}
        paths = [(0, "a", 1, "b", check, 1), (1, "b", 0, "a", check, -1)]
        args = edges, [0, 1], {"a": a, "b": b}, paths
        nx.check_boundary_paths(*args, offset=(5, 2, 3))
        with self.assertRaises(ValueError):
            nx.check_boundary_paths(*args, offset=(5.01, 2, 3))

    def test_boundary_order_includes_both_directions_and_the_last_step(self):
        x, z = dict(x=1, y=0, z=0), dict(x=0, y=0, z=1)
        origin = dict(x=0, y=0, z=0)

        def verify(project, points):
            sides = list(zip(points, points[1:]))
            edges = {pair: 0 for pair in sides} | {(b, a): 1 for a, b in sides}
            a, b = points[0], points[-1]
            paths = [(0, a, 1, b, project, 1), (1, b, 0, a, project, -1)]
            nx.check_boundary_paths(edges, [0, 1], {a: a, b: b}, paths)

        a, b = (1, 0, 0), (4, 0, 0)
        line = nx.edge_envelope(dict(kind="line", origin=origin, direction=x), {}, a, b)
        verify(line, [a, (2, 0, 0), (3, 0, 0), b])
        with self.assertRaises(ValueError):
            verify(line, [a, (3, 0, 0), (2, 0, 0), b])

        circle = dict(kind="circle", center=origin, axis=z, ref_direction=x, radius=1)
        turn = nx.edge_envelope(circle, dict(param_range=[-math.pi, math.pi]), (-1, 0, 0), (-1, 0, 0))
        w, s, e, n = (-1, 0, 0), (0, -1, 0), (1, 0, 0), (0, 1, 0)
        verify(turn, [w, s, e, n, w])
        for path in ([w, s, n, e, w], [w, s, (.5, -.5, 0), w], [w, s, (0, 0, 0), n, w]):
            with self.assertRaises(ValueError):
                verify(turn, path)

        arc = nx.edge_envelope(circle, dict(param_range=[math.pi, 5*math.pi/2]), w, n)
        verify(arc, [w, s, e, n])
        with self.assertRaises(ValueError):
            verify(arc, [w, (-.5, -.5, 0), n])

        ellipse = dict(kind="ellipse", center=origin, axis=z, major_direction=x,
                       major_radius=4, minor_radius=1)
        arc = nx.edge_envelope(ellipse, dict(param_range=[0, math.pi/2]), b, n)
        verify(arc, [b, (3, .25, 0), (1, .75, 0), n])
        with self.assertRaises(ValueError):
            verify(arc, [b, (1, .75, 0), (3, .25, 0), n])

    def test_roundoff_copies_count_on_each_face_and_ring_uses_are_unique(self):
        _, corners = tetrahedron()
        geometry = partition()
        corners[0] = ((0, 0, 1e-13), corners[0][1])
        self.assertEqual(nx.verify_body(geometry, dict(bodies=[1]), corners, range(4))[0], 2)
        ring = geometry["loops"][0]["boundary"]["coedges"]
        ring.append(ring[0])
        with self.assertRaises(ValueError):
            nx.verify_body(geometry, dict(bodies=[1]), corners, range(4))

    def test_isolated_loop_vertex_belongs_to_its_own_face(self):
        _, corners = tetrahedron()
        a, b, c = corners[:3]
        center = ((3, 3, 0), a[1])
        corners[:3] = [a, b, center, b, c, center, c, a, center]
        geometry = partition()
        geometry["points"].append(dict(id=4, position=dict(x=3, y=3, z=0)))
        geometry["vertices"].append(dict(id=4, point=4))
        loop = dict(id=4, face=0, boundary=dict(kind="vertex", vertex=4))
        geometry["loops"].append(loop)
        geometry["faces"][0]["loops"]["loops"].append(4)
        groups = [0, 0, 0, 1, 2, 3]
        self.assertEqual(nx.verify_body(geometry, dict(bodies=[1]), corners, groups)[0], 2)
        loop["face"] = 1
        geometry["faces"][0]["loops"]["loops"].remove(4)
        geometry["faces"][1]["loops"]["loops"].append(4)
        with self.assertRaises(ValueError):
            nx.verify_body(geometry, dict(bodies=[1]), corners, groups)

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
