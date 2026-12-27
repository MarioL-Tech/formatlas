"""Analytic Inventor section controls; no conversion or file access."""

import math
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import inventor_meridian as meridian


class MeridianTests(unittest.TestCase):
    def test_signed_round_uses_opposite_sweeps_and_divergence(self):
        center = dict(x=0, y=2, z=0)
        axis = dict(x=0, y=1, z=0)
        params = dict(center=dict(value=center), axis_direction=dict(value=axis),
                      minor_radius=dict(value=1), major_radius=dict(value=4))
        for sign in (-1, 1):
            s = dict(center=center, axis=axis, ref_direction=dict(x=0, y=0, z=1),
                     major_radius=4, minor_radius=sign)
            a, b = (5, 2), (4, 2+sign)
            area, volume, _, spans = meridian._arc(s, a, b, sign, params)
            self.assertAlmostEqual(area, math.tau*(2*math.pi+1))
            self.assertAlmostEqual(volume, sign*math.pi*(16+2*math.pi+2/3))
            self.assertEqual(len(spans), 24)
            self.assertEqual(spans[0][0][:2], a)
            self.assertEqual(spans[-1][1][:2], b)
            for left, right in zip(spans, spans[1:]):
                self.assertEqual(left[1], right[0])
            for end, sense in ((b, -sign), ((4, 2-sign), sign), ((4.01, 2+sign), sign)):
                with self.assertRaises(ValueError):
                    meridian._arc(s, a, end, sense, params)

    def test_cone_box_excludes_only_the_predicted_off_trim_apex(self):
        s = dict(kind="cone", radius=1, half_angle=math.atan(1000),
                 origin=dict(y=0.001), axis=dict(y=1))
        a, b = (1, 0.001), (2, 0.002)
        box = dict(boundary=dict(min=dict(x=-2, y=a[1], z=-2), max=dict(x=2, y=b[1], z=2)))
        def limits(lower):
            return meridian._limits(s, 0, a, b, [], box, lambda _: [-2, lower, -2, 2, b[1], 2])
        self.assertEqual(limits(0), [-2, a[1], -2, 2, b[1], 2])
        with self.assertRaises(ValueError):
            limits(0.0001)
        box["boundary"]["min"]["y"] = 0
        with self.assertRaises(ValueError):
            limits(0)

    def test_inward_wall_binds_its_traversal_and_both_radii(self):
        axis = dict(x=0, y=-1, z=0)
        origin = dict(x=0, y=0, z=0)
        s = dict(kind="cylinder", origin=origin, axis=axis, radius=2, ref_direction=dict(x=1, y=0, z=0))
        params = dict(axis_point=dict(value=origin), axis_direction=dict(value=axis), radius=dict(value=2))
        a, b = (2, 4), (2, 1)
        area, volume, _, spans = meridian._straight(s, a, b, -1, params)
        self.assertAlmostEqual(area, 12*math.pi)
        self.assertAlmostEqual(volume, -12*math.pi)
        self.assertEqual(spans[0][0][2:], (-1, 0))
        for start, end in ((b, a), ((2.01, 4), (2.01, 1)), (a, a)):
            with self.assertRaises(ValueError):
                meridian._straight(s, start, end, -1, params)


if __name__ == "__main__":
    unittest.main()
