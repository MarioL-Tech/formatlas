"""Synthetic type-32 quintic Hermite trim arrays; no vendor fixtures."""

from math import cos, pi, sin, sqrt
from pathlib import Path
import struct
import sys
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from catia_trim import check_trim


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

    def array(values):
        return struct.pack(f"<{n}d", *values)

    data = struct.pack("<IIB", 5, n, 4)+array(knots)+struct.pack("<BI", 1, n)
    data += b"".join(map(array, (*points, dy, dz)))+b"\x01\0"+array(ddy)+array(ddz)
    data += struct.pack("<dd", 0, knots[-1])+b"\xfe\xff"
    return data, (knots[-1], knots[-1]-knots[-2], n-1)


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


if __name__ == "__main__":
    unittest.main()
