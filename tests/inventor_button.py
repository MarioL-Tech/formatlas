"""Synthetic saved-button sections (no native sample or GUI needed)."""

import math
from pathlib import Path
import sys
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from inventor_button import check, edge_box


def xyz(p):
    return dict(zip("xyz", p))


def measured(value, unit):
    return dict(status="measured", unit=unit, value=value)


def circle(center, r, a=0, b=math.tau):
    return (dict(kind="circle", center=xyz(center), radius=r, axis=xyz((0, 0, 1)),
                 ref_direction=xyz((1, 0, 0))), [min(a, b), max(a, b)], a < b)


def line(point, z, end_z):
    return (dict(kind="line", origin=xyz((*point, min(z, end_z))), direction=xyz((0, 0, 1))),
            [0, abs(end_z-z)], end_z > z)


def reverse(edge):
    curve, bounds, forward = edge
    return curve, bounds, not forward


def planar_area(loops):
    # Green's theorem on the native arcs, not the circular-segment formula
    # or the section checker. Signs cancel holes and internal notches.
    area = 0
    for loop in loops:
        for c, (a, b), forward in loop:
            x, y = (c["center"][k] for k in "xy")
            r = c["radius"]
            area += (1 if forward else -1)*r*(r*(b-a) + x*(math.sin(b)-math.sin(a))
                                              - y*(math.cos(b)-math.cos(a)))/2
    return abs(area)


def fixture():
    x, y, phase = 2., -4., .3
    center = x, y
    g = {k: [] for k in ("faces", "surfaces", "loops", "coedges", "edges", "curves",
                         "procedural_surfaces", "procedural_curves")}
    entities = {"faces": []}
    body = dict(body="button", visible=True, status="measured", kind="solid", placement={"space": "model"})

    def add(group, **fields):
        key = f"test/{group}/{len(g[group])}"
        g[group].append(dict(id=key, **fields))
        return key

    def face(surface, forward, loops, area=None):
        surface_id = add("surfaces", geometry=dict(kind="solved", value=surface))
        sense = "forward" if forward else "reversed"
        names = []
        face_id = add("faces", surface=surface_id, sense=sense, loops=dict(kind="unspecified", loops=names))
        for loop in loops[::-1]:
            chain = []
            loop_id = add("loops", face=face_id, boundary=dict(kind="ring", coedges=chain))
            names.append(loop_id)
            for curve, bounds, forward in loop[1:] + loop[:1]:
                c = add("curves", geometry=dict(kind="solved", value=curve))
                edge = add("edges", carrier=dict(curve=c, param_range=bounds))
                chain.append(add("coedges", edge=edge, owner_loop=loop_id, pcurves=[],
                                 sense="forward" if forward else "reversed"))
        entities["faces"].append(dict(face=face_id, sense=sense, body="button", status="measured",
                                     placement={"space": "model"},
                                     carrier=dict(kind=surface["kind"], surface=surface_id, analytic=True),
                                     measures=dict(area=measured(planar_area(loops) if area is None else area, "mm2"))))

    def rim(r, z, forward):
        edge = circle((*center, z), r)
        return [edge if forward else reverse(edge)]

    def plane(z, up, *loops):
        # A plane need not be parameterized about the center of the button.
        face(dict(kind="plane", origin=xyz((0, 0, z)), normal=xyz((0, 0, -1)),
                  u_axis=xyz((0, 1, 0))), not up, loops)

    def wall(c, z, r, forward, loops, area, *, slope=0.):
        s = dict(kind="cylinder", origin=xyz((*c, z)), axis=xyz((0, 0, 1)),
                 ref_direction=xyz((1, 0, 0)), radius=r)
        if slope:
            s.update(kind="cone", half_angle=math.atan(slope), ratio=1.)
        face(s, forward, loops, area)

    def band(z0, z1, r0, r1, outside):
        wall(center, z0, r0, outside, [rim(r0, z0, outside), rim(r1, z1, not outside)],
             math.pi*(r0+r1)*math.hypot(z1-z0, r1-r0), slope=(r1-r0)/(z1-z0))

    # Hole centers at distance 12, radius 5, step radius 13: the common
    # chord is a hole diameter, with endpoints +/-5 along the tangent.
    alpha = math.atan2(5, 12)
    lower, upper, top = [], [], []
    for i in range(4):
        a = phase + i*math.pi/2
        u, v = math.cos(a), math.sin(a)
        h = x+12*u, y+12*v
        left, right = (h[0]+5*v, h[1]-5*u), (h[0]-5*v, h[1]+5*u)
        h_lip = circle((*h, -2), 5, a-math.pi/2, a+math.pi/2)
        h_ledge = circle((*h, -1), 5, a+math.pi/2, a+3*math.pi/2)
        h_top = circle((*h, 1), 5)
        lower.append(h_lip)
        upper.append(h_ledge)
        top.append([reverse(h_top)])
        wall(h, 0, 5, False, [[reverse(h_lip), line(left, -2, -1),
                               reverse(h_ledge), line(right, -1, -2)], [h_top]], 25*math.pi)

    lip_path, ledge_path = [], []
    for i in range(4):
        a = phase + i*math.pi/2
        b = a + math.pi/2
        s_lip = circle((*center, -2), 13, a+alpha, b-alpha)
        s_ledge = circle((*center, -1), 13, b-alpha, a+alpha)
        at = lambda t: (x+13*math.cos(t), y+13*math.sin(t))
        wall(center, 0, 13, False, [[reverse(s_lip), line(at(a+alpha), -2, -1),
                                   reverse(s_ledge), line(at(b-alpha), -1, -2)]], 13*(b-a-2*alpha))
        lip_path.extend((lower[i], s_lip))
        ledge_path[0:0] = [s_ledge, upper[i]]

    plane(-3, False, rim(6, -3, False), rim(2, -3, True))
    plane(-2, False, rim(18, -2, False), lip_path)
    plane(-1, False, ledge_path, rim(6, -1, True))
    plane(1, True, rim(20, 1, True), rim(4, 1, False), *top)
    plane(2, True, rim(4, 2, True), rim(2.5, 2, False))
    for args in ((-3, -1, 6, 6, True), (-2, 0, 18, 20, True), (0, 1, 20, 20, True),
                 (1, 2, 4, 4, True), (-3, 1.5, 2, 2, False), (1.5, 2, 2, 2.5, False)):
        band(*args)

    # Integrate cross-sectional areas over each slab (Simpson's rule is
    # exact for these quadratic radii). Bottom flange area comes from Green.
    flange_at_lip = planar_area([rim(18, -2, False), lip_path])
    slab_areas = [(1, 32, 32, 32),
                  (1, 32+flange_at_lip/math.pi, 32+flange_at_lip/math.pi+18.5**2-18**2,
                   32+flange_at_lip/math.pi+19**2-18**2),
                  (1, 19**2-104, 19.5**2-104, 20**2-104),
                  (1, 296, 296, 296), (.5, 12, 12, 12),
                  (.5, 16-2**2, 16-2.25**2, 16-2.5**2)]
    body.update(faces=len(g["faces"]),
                area=measured(math.fsum(r["measures"]["area"]["value"] for r in entities["faces"]), "mm2"),
                volume=measured(math.pi*sum(h*(a+4*m+b)/6 for h, a, m, b in slab_areas), "mm3"))
    return g, body, entities, ((x, y), (x+12*math.cos(phase), y+12*math.sin(phase), 1), 5, 6)


class ButtonTests(unittest.TestCase):
    def test_rotated_translated_button(self):
        g, body, entities, pattern = fixture()
        for rows in g.values():
            rows.reverse()
        entities["faces"].reverse()
        check(g, body, entities, pattern)

    def test_rejects_bad_evidence(self):
        def wrong_half(g, body, entities):
            # Keep the correct support, sweep and unordered endpoints,
            # but select the other half of this cylindrical wall.
            edge = next(e["carrier"] for e, c in zip(g["edges"], g["curves"])
                        if c["geometry"]["value"]["kind"] == "circle"
                        and math.isclose(e["carrier"]["param_range"][1]-e["carrier"]["param_range"][0], math.pi))
            edge["param_range"] = [a+math.pi for a in edge["param_range"]]

        mutations = (
            wrong_half,
            lambda g, b, e: g["coedges"][0].update(sense="reversed"),
            lambda g, b, e: g["faces"][0]["loops"]["loops"].pop(),
            lambda g, b, e: next(r["geometry"]["value"] for r in g["curves"]
                                 if r["geometry"]["value"]["kind"] == "line")["direction"].update(x=.1),
            lambda g, b, e: g["surfaces"][0]["geometry"]["value"].update(radius=4.9),
            lambda g, b, e: e["faces"][0]["measures"]["area"].update(value=77),
            lambda g, b, e: b["volume"].update(value=b["volume"]["value"]+.01),
            lambda g, b, e: b.update(visible=False),
        )
        for i, mutate in enumerate(mutations):
            with self.subTest(i=i), self.assertRaises(ValueError):
                g, body, entities, pattern = fixture()
                mutate(g, body, entities)
                check(g, body, entities, pattern)

    def test_rejects_different_pattern(self):
        g, body, entities, (center, seed, radius, depth) = fixture()
        for bad in ((center, (14., -4., 1.), radius, depth),
                    (center, (*seed[:2], 0.), radius, depth),
                    (center, seed, radius, 2.), (center, seed, radius+.1, depth)):
            with self.assertRaises(ValueError):
                check(g, body, entities, bad)

    def test_partial_arc_box_includes_only_visited_extrema(self):
        curve, bounds, _ = circle((3, 5, 7), 2, -math.pi/4, math.pi/4)
        for sign in (-1, 1):
            curve["axis"]["z"] = sign
            expected = (3+math.sqrt(2), 5-math.sqrt(2), 7, 5, 5+math.sqrt(2), 7)
            self.assertLess(math.dist(edge_box(curve, bounds), expected), 1e-12)


if __name__ == "__main__":
    unittest.main()
