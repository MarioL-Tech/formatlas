"""Synthetic fitted-trim checks; no samples or CAD tooling required."""

from copy import deepcopy
import math
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from inventor_shoe_fit import _branch, _certify, verify


def xyz(p):
    return dict(zip("xyz", p))


def at(span, t):
    weights = [math.comb(3, j)*t**j*(1-t)**(3-j) for j in range(4)]
    return tuple(sum(w*x for w, x in zip(weights, column)) for column in zip(*span))


def cubic(function, lo, hi):
    # Interpolate four equally spaced values of a cubic.
    a, b, c, d = (function(lo+(hi-lo)*j/3) for j in range(4))
    return (a, tuple((-5*w+18*x-9*y+2*z)/6 for w, x, y, z in zip(a, b, c, d)),
            tuple((2*w-9*x+18*y-5*z)/6 for w, x, y, z in zip(a, b, c, d)), d)


def example(side=1, reverse=False, offsets=(2e-6, 0)):
    d, r, h = 1.6, .381, .127
    major = d+side*(r-h)
    axis = xyz((0, 0, 1))
    ref = xyz((1, 0, 0))
    torus = dict(kind="torus", axis=axis, ref_direction=ref, center=xyz((0, 0, 0)),
                 major_radius=major, minor_radius=h)
    cylinder = dict(kind="cylinder", axis=xyz((0, 0, -1)), ref_direction=ref,
                    origin=xyz((d, 0, 2)), radius=r)

    def solution(t):
        angle = 2*math.asin(t*math.sqrt(.5))
        radial = major+side*h*math.cos(angle)
        x = (radial**2+d**2-r**2)/(2*d)
        y = math.sqrt(max(0, r*r-(x-d)**2)) if t else 0
        return x, side*y, side*h*math.sin(angle)

    count = 12
    spans = [cubic(solution, j/count, (j+1)/count) for j in range(count)]
    ends = [solution(0), solution(1)]
    spans[0] = (*((p[0]+side*off, *p[1:]) for p, off in zip(spans[0], offsets)), *spans[0][2:])
    if reverse:
        spans = [tuple(s[::-1]) for s in spans[::-1]]
        ends.reverse()
    # Extend the carrier on both ends so neither native trim endpoint is a knot.
    first, last = spans[0], spans[-1]
    extended = [cubic(lambda t: at(first, t), -1, 1), *spans[1:-1],
                cubic(lambda t: at(last, t), 0, 2)]
    points = [xyz(extended[0][0])] + [xyz(p) for s in extended for p in s[1:]]
    knots = [-1]*4+[i for i in range(1, count) for _ in range(3)]+[count+1]*4
    curve = dict(kind="nurbs", degree=3, periodic=False, knots=knots,
                 poles=dict(kind="polynomial", points=points))
    return (curve, (0, count), ends, torus, cylinder, 1.3e-5), spans


class FitTests(unittest.TestCase):
    def test_trimmed_hull_and_unchanged_spans_in_both_directions(self):
        for side in (-1, 1):
            for reverse in (False, True):
                with self.subTest(side=side, reverse=reverse):
                    args, expected = example(side, reverse)
                    box, spans = verify(*args)
                    self.assertEqual(len(spans), len(expected))
                    for actual, want in zip(spans, expected):
                        for a, b in zip(actual, want):
                            self.assertLess(math.dist(a, b), 1e-12)
                    _, _, ends, _, _, tolerance = args
                    terminal = spans[-1][-1] if reverse else spans[0][0]
                    self.assertAlmostEqual(math.dist(ends[reverse], terminal), 2e-6, places=12)
                    points = [ends[0], *[p for s in expected for p in s[1:]][:-1], ends[1]]
                    want = [op(col)+pad for op, pad in ((min, -tolerance), (max, tolerance))
                            for col in zip(*points)]
                    for a, b in zip(box, want):
                        self.assertAlmostEqual(a, b, places=12)

    def test_native_terminal_replacement_needs_its_own_certificate(self):
        args, spans = example(offsets=(-10e-6, 30e-6))
        _, _, ends, torus, cylinder, tolerance = args
        local, path, _ = _branch(torus, cylinder, ends)
        fitted = [spans[0][0], *[p for s in spans for p in s[1:]]]
        _certify(list(map(local, fitted)), path, tolerance)
        with self.assertRaises(ValueError):
            verify(*args)

    def test_controls_cannot_be_vouched_for_by_vertices_alone(self):
        args, _ = example()
        for axis in "xyz":
            bad = deepcopy(args)
            bad[0]["poles"]["points"][7][axis] += .001
            with self.assertRaises(ValueError):
                verify(*bad)

    def test_unverified_inputs_fail_closed(self):
        args, _ = example()
        for index, key, value in ((0, "periodic", True), (0, "degree", 2),
                                  (0, "knots", [math.inf]*41),
                                  (3, "major_radius", 1.5), (3, "minor_radius", -.127),
                                  (4, "axis", xyz((1e-6, 0, 1))),
                                  (4, "radius", math.nan)):
            with self.subTest(index=index, key=key, value=value):
                bad = deepcopy(args)
                bad[index][key] = value
                with self.assertRaises(ValueError):
                    verify(*bad)
        for index, value in ((1, (0, 14)), (1, (5, 5)), (2, args[2][::-1]),
                             (2, [(math.nan, 0, 0), args[2][1]]), (5, math.inf), (5, 1e-3)):
            with self.subTest(index=index, value=value):
                bad = list(args)
                bad[index] = value
                with self.assertRaises(ValueError):
                    verify(*bad)


if __name__ == "__main__":
    unittest.main()
