"""Synthetic type-32 quintic Hermite trim arrays; no vendor fixtures."""

from math import cos, pi, sin, sqrt, tau
from pathlib import Path
import struct
import sys
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from catia_trim import check_arc, check_trim


ORIGIN = (2.5, -0.75)
RADIUS = 2.0
TOL = 1e-5


def half_circle(n=7, sign=1, *, reverse_tangent=False, time_scale=1.0):
    angles = [pi*(i/(n-1))**1.1 for i in range(n)]
    knots = [angle*RADIUS*sqrt(2)*time_scale for angle in angles]
    y = [-sign*cos(angle) for angle in angles]
    z = [sign*sin(angle) for angle in angles]
    z[0] = z[-1] = 0
    points = ([RADIUS*v-ORIGIN[0] for v in y], [RADIUS*v-ORIGIN[1] for v in z])
    dy, dz = [v/sqrt(2) for v in z], [-v/sqrt(2) for v in y]
    if reverse_tangent:
        i = n//2
        dy[i], dz[i] = -dy[i], -dz[i]
    ddy, ddz = ([-v/(2*RADIUS) for v in axis] for axis in (y, z))

    return pack_trim(knots, *points, dy, dz, ddy, ddz)


def pack_trim(knots, u, v, du, dv, ddu, ddv):
    n = len(knots)

    def array(values):
        return struct.pack(f"<{n}d", *values)

    data = struct.pack("<IIB", 5, n, 4)+array(knots)+struct.pack("<BI", 1, n)
    data += b"".join(map(array, (u, v, du, dv)))+b"\x01\0"+array(ddu)+array(ddv)
    data += struct.pack("<dd", 0, knots[-1])+b"\xfe\xff"
    return data, (knots[-1], knots[-1]-knots[-2], n-1)


def arc(n=4, *, sweep=0.9, start=3.0, end_offset=0.0):
    center = (3.25, -5.75)
    angles = [start+sweep*(i/(n-1))**1.05 for i in range(n)]
    knots = [abs(angle-start)*RADIUS for angle in angles]
    angles[-1] += end_offset
    c, s = [cos(a) for a in angles], [sin(a) for a in angles]
    u = [center[0]+RADIUS*x for x in c]
    v = [center[1]+RADIUS*y for y in s]
    sign = 1 if sweep > 0 else -1
    data, result = pack_trim(knots, u, v, [-sign*y for y in s], [sign*x for x in c],
                             [-x/RADIUS for x in c], [-y/RADIUS for y in s])
    first = (u[0], v[0])
    last = (center[0]+RADIUS*cos(start+sweep), center[1]+RADIUS*sin(start+sweep))
    return data, (center, RADIUS, first, last, sweep, TOL), result


def overwrite(data, offset, fmt, value):
    replacement = struct.pack(fmt, value)
    return data[:offset]+replacement+data[offset+len(replacement):]


class TrimTests(unittest.TestCase):
    def test_both_halves_all_station_counts(self):
        for n in (6, 7, 8):
            for sign in (-1, 1):
                with self.subTest(n=n, sign=sign):
                    data, expected = half_circle(n, sign)
                    self.assertEqual(check_trim(data, ORIGIN, RADIUS, sign, TOL), expected)

    def test_side_and_clockwise_order(self):
        data, _ = half_circle()
        with self.assertRaisesRegex(ValueError, "half-circle"):
            check_trim(data, ORIGIN, RADIUS, -1, TOL)
        # Reversing a single tangent preserves its length and orthogonality.
        data, _ = half_circle(reverse_tangent=True)
        with self.assertRaisesRegex(ValueError, "clockwise"):
            check_trim(data, ORIGIN, RADIUS, 1, TOL)

    def test_radial_deviation_inside_span(self):
        data, _ = half_circle(6)
        # Every station is on the nominal radius, but the interpolant is not.
        with self.assertRaisesRegex(ValueError, "radial tolerance"):
            check_trim(data, ORIGIN, RADIUS, 1, 1e-8)
        data, _ = half_circle(time_scale=1.1)
        with self.assertRaisesRegex(ValueError, "radial tolerance"):
            check_trim(data, ORIGIN, RADIUS, 1, TOL)

    def test_framing_and_knots(self):
        n = 7
        data, _ = half_circle(n)
        for size in range(len(data)):
            with self.subTest(size=size), self.assertRaises(ValueError):
                check_trim(data[:size], ORIGIN, RADIUS, 1, TOL)
        for offset in (0, 8, 9+8*n, 10+8*n, 14+40*n, 15+40*n,
                       len(data)-18, len(data)-10, len(data)-2, len(data)-1):
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                check_trim(overwrite(data, offset, "B", data[offset] ^ 1), ORIGIN, RADIUS, 1, TOL)
        for off, fmt, values in ((4, "<I", (0, 5, 9, 2**32-1)),
                                  (9, "<d", (1, float("nan"))),
                                  (17, "<d", (0, -1, float("inf")))):
            for value in values:
                with self.subTest(offset=off, value=value), self.assertRaises(ValueError):
                    check_trim(overwrite(data, off, fmt, value), ORIGIN, RADIUS, 1, TOL)
        with self.assertRaises(ValueError):
            check_trim(data+b"\0", ORIGIN, RADIUS, 1, TOL)

    def test_invalid_stations(self):
        n = 7
        data, _ = half_circle(n)
        for offset in (14+8*n, 14+16*n, 14+24*n, 14+32*n, 16+40*n, 16+48*n):
            value, = struct.unpack_from("<d", data, offset)
            for replacement in (float("nan"), float("inf"), value+0.01):
                with self.subTest(offset=offset, value=replacement), self.assertRaises(ValueError):
                    check_trim(overwrite(data, offset, "<d", replacement), ORIGIN, RADIUS, 1, TOL)

    def test_invalid_arguments(self):
        data, _ = half_circle()
        args = (data, ORIGIN, RADIUS, 1, TOL)
        for i, bad in ((0, None), (0, bytearray(data)), (1, (0,)), (1, (float("inf"), 0)),
                       (1, (10**1000, 0)), (2, 0), (2, -1), (2, float("inf")),
                       (3, 0), (3, True), (3, "1"),
                       (4, 0), (4, -1), (4, float("nan")), (4, RADIUS)):
            with self.subTest(index=i, value=bad), self.assertRaises(ValueError):
                check_trim(*args[:i], bad, *args[i+1:])


class ArcTests(unittest.TestCase):
    def test_both_directions_all_station_counts(self):
        for n in range(2, 9):
            for sign in (-1, 1):
                with self.subTest(n=n, sign=sign):
                    # Cross the atan2 branch cut with either sweep direction.
                    data, args, expected = arc(n, sweep=sign*0.25, start=sign*3.0)
                    self.assertEqual(check_arc(data, *args), expected)
        data, args, expected = arc(8, sweep=3.7)
        self.assertEqual(check_arc(data, *args[:-1], 1e-4), expected)

    def test_endpoint_and_sweep(self):
        data, args, expected = arc(end_offset=1e-6)
        self.assertEqual(check_arc(data, *args), expected)
        data, args, _ = arc(end_offset=1e-5)
        with self.assertRaisesRegex(ValueError, "endpoints"):
            check_arc(data, *args)
        data, args, _ = arc()
        with self.assertRaisesRegex(ValueError, "angular span"):
            check_arc(data, *args[:4], args[4]+1e-5, args[5])
        with self.assertRaisesRegex(ValueError, "sweep direction"):
            check_arc(data, *args[:4], -args[4], args[5])

    def test_extra_turn_with_same_endpoints_and_direction(self):
        # Looser radial tolerance admits the fit but not the extra winding.
        data, args, _ = arc(8, sweep=tau+0.2)
        with self.assertRaisesRegex(ValueError, "angular span"):
            check_arc(data, *args[:4], 0.2, 0.01)

    def test_between_station_radial_and_direction(self):
        n = 4
        data, args, _ = arc(n)
        # All stations are on the radius; the quintic fit between them isn't.
        with self.assertRaisesRegex(ValueError, "radial tolerance"):
            check_arc(data, *args[:-1], 1e-9)
        # Reverse an interior tangent without changing any position, speed,
        # endpoint or declared sweep.
        for offset in (22+24*n, 22+32*n):
            value, = struct.unpack_from("<d", data, offset)
            data = overwrite(data, offset, "<d", -value)
        with self.assertRaisesRegex(ValueError, "sweep direction"):
            check_arc(data, *args)

    def test_framing_knots_and_finite_values(self):
        n = 4
        data, args, _ = arc(n)
        for changed in (data[:-1], data+b"\0", overwrite(data, 4, "<I", 9),
                        overwrite(data, 17, "<d", 0), overwrite(data, 9, "<d", 1),
                        overwrite(data, 14+8*n, "<d", float("nan")),
                        overwrite(data, 16+48*n, "<d", float("inf"))):
            with self.subTest(changed=changed[:19]), self.assertRaises(ValueError):
                check_arc(changed, *args)

    def test_invalid_arguments(self):
        data, args, _ = arc()
        args = (data, *args)
        for i, bad in ((0, bytearray(data)), (1, (0,)), (2, float("nan")),
                       (3, [0, 0]), (4, (0, float("inf"))),
                       (5, True), (5, 0), (5, tau), (6, 0), (6, RADIUS)):
            with self.subTest(index=i, value=bad), self.assertRaises(ValueError):
                check_arc(*args[:i], bad, *args[i+1:])


if __name__ == "__main__":
    unittest.main()
