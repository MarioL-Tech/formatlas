"""Synthetic clutch bell sections and native records. No CAD files required."""

import math
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from inventor_bell import cone_circle, conic, section
from inventor_bell_history import extrusion
from inventor_button_history import point, ref, refs


class BellTest(unittest.TestCase):
    def test_signed_chamfer_radius(self):
        cone = dict(radius=3, axis=point(0, 0, 1), origin=point(0, 0, 1), half_angle=math.pi/4)
        circle = dict(kind="circle", center=point(0, 0, 2), radius=4)
        cone_circle(cone, circle)
        # Same squared equation and trim circle, wrong side of the apex.
        with self.assertRaises(ValueError):
            cone_circle(dict(cone, axis=point(0, 0, -1), origin=point(0, 0, -5)), circle)

    def test_conic_requires_the_interior_not_just_both_corners(self):
        # (x,y,z) = (2t, 1-t², 2t²)/(1-t²) on y=1 and x²+y²=(1+z)².
        a, b = .25, .5
        poles = []
        for u, v in ((a, a), (a, b), (b, b)):
            w = 1-u*v
            poles.append(dict(weight=w, point=point((u+v)/w, 1, 2*u*v/w)))
        curve = dict(degree=2, periodic=False, knots=[a]*3+[b]*3, poles=dict(kind="rational", points=poles))
        ends = [poles[0]["point"], poles[2]["point"]]
        plane = dict(kind="plane", origin=point(0, 1, 0), normal=point(0, 1, 0))
        cone = dict(kind="cone", origin=point(0, 0, 0), axis=point(0, 0, 1), radius=1)
        args = curve, [a, b], ends, plane, cone
        self.assertEqual(conic(*args), [8/15, 1, 2/15, 4/3, 1, 2/3])
        for target, change in (
            (poles[1], dict(weight=1)), (poles[1]["point"], dict(x=.86)),
            (poles[1]["point"], dict(y=1.01)), (curve, dict(knots=[a]*3+[b+.01]*3)),
            (curve, dict(periodic=True)), (curve, dict(degree=3)),
            (cone, dict(radius=1.01)), (plane, dict(origin=point(0, .99, 0))),
        ):
            with patch.dict(target, change), self.assertRaises(ValueError):
                conic(*args)
        with self.assertRaises(ValueError):
            conic(curve, [a, b], ends[::-1], plane, cone)

    def test_volume_by_slicing_and_reverse_edge_inventory(self):
        dims = {36: 24, 42: 10, 54: 2, 79: 14, 85: 12, 118: 3, 168: 10, 174: 3, 230: 2, 245: .5}
        faces, volume = section((2, -3), dims)
        # Integrate horizontal cross sections independently, splitting
        # at every shoulder and at the ends of the tapers.
        def slice_area(z):
            if z < 0:
                outer = min(7, 18.5+z)
            else:
                outer = min(12, 11.5+z, 21.5-z)
            inner = 3 if -9 < z < -1 else 5+max(0, -11.5-z, z-1.5)
            if z > 2:
                inner = max(10, z+.5)
            area = math.pi*(outer**2-inner**2)
            if 0 < z < 2:
                half = math.sqrt(outer**2-81)
                area -= 3*(outer**2*math.atan2(half, 9)-9*half)
            return area

        levels = [-12, -11.5, -9, -1, 0, .5, 1.5, 2, 9.5, 10]
        summed = math.fsum((b-a)*slice_area(a+(b-a)*(i+.5)/2048)/2048
                           for a, b in zip(levels, levels[1:]) for i in range(2048))
        self.assertAlmostEqual(summed, volume, delta=1e-6)
        self.assertEqual(len(faces), 26)
        self.assertEqual(sum(len(loops) for _, _, _, loops in faces), 43)
        def key(edge):
            return tuple(round(x, 9) for x in edge)
        edges = {key(e) for _, _, _, loops in faces for chain in loops for e in chain}
        self.assertEqual(len(edges), 108)
        for e in edges:
            reverse = (*e[:4], -e[4], *e[5:]) if len(e) in (5, 8) else (*e[3:6], *e[:3], *e[6:])
            self.assertIn(reverse, edges)
        for edit in ({118: 6}, {174: 7}, {245: 1}, {230: 5}):
            with self.assertRaises(ValueError):
                section((0, 0), dims | edit)

    def test_seed_selection_and_extent_must_resolve(self):
        slots = [ref(i) for i in (124, 121, 94, 127, 125, 126, 128, 129, 0, 0, 0, 0, 0, 0, 0, 130)]
        props = {
            120: dict(kind=dict(form="references", family="boundary_patch", items=refs(123))),
            122: dict(header=dict(source_index=129), kind=dict(form="profile_selection", value=0, entity_link=ref(477))),
            123: dict(kind=dict(form="enumeration", family="part_operation", type_value=4, value=2)),
            126: dict(kind=dict(form="boolean", value=True)),
            127: dict(kind=dict(form="enumeration", family="extent", type_value=12, value=1)),
            128: dict(kind=dict(form="boolean", value=False)),
            129: dict(kind=dict(form="references", family="feature_dimensions", items=refs(482, 483))),
        }
        links = {476: dict(body=ref(401), state=4, entity_type=43, entity_id=172, selection_source=129)}
        dimensions = {481: dict(parameter=ref(125)), 482: dict(parameter=ref(126))}
        args = slots, props, links, dimensions, 92, 124, 2, 476, 172
        extrusion(*args)
        for target, change in (
            (slots[1], dict(index=82)), (slots[2], dict(index=59)), (slots[4], dict(qualified=False)),
            (props[120]["kind"], dict(items=refs(84))), (props[122]["kind"], dict(entity_link=ref(455))),
            (props[127]["kind"], dict(value=5)),
            (links[476], dict(entity_id=173)), (links[476], dict(selection_source=83)),
            (dimensions[481], dict(parameter=ref(126))),
        ):
            with patch.dict(target, change), self.assertRaises(ValueError):
                extrusion(*args)


if __name__ == "__main__":
    unittest.main()
