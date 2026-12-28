"""Validate the type-32 quintic plane trim layouts used by PBL parts."""

from math import atan2, comb, dist, hypot, isfinite, remainder, tau, ulp
import struct
from sys import float_info


def _products(n, m):
    # Bernstein coefficients of a product, grouped by the output index.
    return tuple(tuple((i, k-i, comb(n, i)*comb(m, k-i)/comb(n+m, k))
                       for i in range(max(0, k-m), min(n, k)+1))
                 for k in range(n+m+1))


_SQUARE = _products(5, 5)
_WEDGE = _products(5, 4)


def _within(c, limit, depth):
    """Use the convex hull, with at most two midpoint subdivisions."""
    if all(abs(v) < limit for v in c):
        return True
    if not depth or not (abs(c[0]) < limit and abs(c[-1]) < limit):
        return False
    left, right = [c[0]], [c[-1]]
    while len(c) > 1:
        c = [(a+b)*0.5 for a, b in zip(c, c[1:])]
        left.append(c[0])
        right.append(c[-1])
    return _within(left, limit, depth-1) and _within(right[::-1], limit, depth-1)


def _number(value):
    if type(value) not in (int, float):
        raise ValueError("invalid trim scalar")
    try:
        value = float(value)
    except OverflowError as exc:
        raise ValueError("invalid trim scalar") from exc
    if not isfinite(value):
        raise ValueError("invalid trim scalar")
    return value


def _stations(data, minimum):
    if not isinstance(data, bytes):
        raise ValueError("invalid trim arguments")
    if len(data) < 9 or data[:4] != b"\x05\0\0\0" or data[8] != 4:
        raise ValueError("invalid trim header")
    n, = struct.unpack_from("<I", data, 4)
    if not minimum <= n <= 8 or len(data) != 34+56*n:
        raise ValueError("invalid trim array size")
    station, second, tail = 9+8*n, 14+40*n, 16+56*n
    floats = struct.Struct(f"<{n}d")
    knots = floats.unpack_from(data, 9)
    if (not all(map(isfinite, knots)) or knots[0] != 0
            or not all(a < b for a, b in zip(knots, knots[1:]))):
        raise ValueError("invalid trim knots")
    if (data[station:station+5] != struct.pack("<BI", 1, n)
            or data[second:second+2] != b"\x01\0"
            or data[tail:] != struct.pack("<dd", 0, knots[-1])+b"\xfe\xff"):
        raise ValueError("invalid trim array framing")
    p, q, d, e, a, b = (floats.unpack_from(data, offset) for offset in
                         (station+5, station+5+8*n, station+5+16*n,
                          station+5+24*n, second+2, second+2+8*n))
    if not all(isfinite(x) for array in (p, q, d, e, a, b) for x in array):
        raise ValueError("nonfinite trim station")

    return knots, p, q, d, e, a, b


def _radial_limits(radius, tolerance):
    # The inner offset circle is the stricter of the two squared-radius
    # deviations. Staying within this symmetric bound implies |r-R| < tol.
    limit = tolerance*(radius+(radius-tolerance))
    radius2 = radius*radius
    if not isfinite(limit) or not isfinite(radius2):
        raise ValueError("uncertifiable trim radius")
    return radius2, limit


def _point(value):
    if not isinstance(value, tuple) or len(value) != 2:
        raise ValueError("invalid trim arguments")
    return tuple(map(_number, value))


def _radius_tolerance(radius, tolerance):
    radius, tolerance = _number(radius), _number(tolerance)
    if not 0 < tolerance < radius:
        raise ValueError("invalid trim radius or tolerance")
    return radius, tolerance


def check_trim(data, origin, radius, sign, tolerance):
    """Certify radial error and clockwise order of a PBL half-circle trim.

    ``data`` begins after the carrier reference. ``origin`` is the plane's
    (Y, Z) translation. Positive ``sign`` selects the positive-Z half, starting
    from negative Y; negative ``sign`` selects the opposite half. The caller
    checks the carrier, joint, and outer endpoints. Return the final knot, the
    final span length, and the number of spans, or raise ValueError.
    """
    if type(sign) not in (int, float) or sign not in (-1, 1):
        raise ValueError("invalid trim arguments")
    oy, oz = _point(origin)
    radius, tolerance = _radius_tolerance(radius, tolerance)
    stations = _stations(data, 6)
    knots, p, q, d, e, a, b = stations
    center_y = [x+oy for x in p]
    center_z = [z+oz for z in q]
    for i, side in ((0, -sign), (-1, sign)):
        if not (abs(center_y[i]-side*radius) < 1e-9 and abs(center_z[i]) < 1e-12):
            raise ValueError("invalid half-circle endpoints")
    for i, (x, z, dy, dz, ay, az) in enumerate(zip(center_y, center_z, d, e, a, b)):
        speed = dy*dy+dz*dz
        ry, rz = ay*radius, az*radius
        accel = ry*ry+rz*rz
        tangent = x*dy+z*dz
        # Include the untranslated products in the dot-product error budget.
        scale = max(1.0, abs(p[i]*dy), abs(oy*dy), abs(q[i]*dz), abs(oz*dz))
        if not (abs(speed-0.5)+16*ulp(0.5) < 1e-14
                and abs(accel-0.25)+16*ulp(0.25) < 1e-9
                and abs(tangent)+16*ulp(scale) < 1e-9):
            raise ValueError("invalid trim station derivatives")

    radius2, limit = _radial_limits(radius, tolerance)
    base = max(radius, abs(oy), abs(oz), *map(abs, p), *map(abs, q))
    n = len(knots)
    for i, (y, z, scale, sq_slack) in enumerate(_spans(stations, center_y, center_z, base)):
        side_slack = 64*ulp(scale)
        if not all(sign*v > side_slack for v in z[int(i == 0):5 if i+1 == n-1 else 6]):
            raise ValueError("trim leaves its half-circle")
        if not _ordered(y, z, -1, sq_slack):
            raise ValueError("trim is not clockwise")
        _check_radius(y, z, radius2, limit-sq_slack)
    return _result(knots)


def _spans(stations, centered_x, centered_y, base):
    knots, _, _, d, e, a, b = stations

    def controls(p0, p1, d0, d1, a0, a1):
        s, t = d0/5, d1/5
        return (p0, p0+s, p0+2*s+a0/20, p1-2*t+a1/20, p1-t, p1)

    for i, (k, next_k) in enumerate(zip(knots, knots[1:])):
        h = next_k-k
        h2 = h*h
        if not float_info.min <= h2 < float("inf"):
            raise ValueError("uncertifiable trim span length")
        j = i+1
        y_jet = d[i]*h, d[j]*h, a[i]*h2, a[j]*h2
        z_jet = e[i]*h, e[j]*h, b[i]*h2, b[j]*h2
        scale = max(base, *map(abs, y_jet), *map(abs, z_jet))
        scale2 = scale*scale
        if not float_info.min <= scale2 < float("inf"):
            raise ValueError("uncertifiable trim span scale")
        # Controls are less than 3*scale; differences less than 6*scale.
        # Reserve roundoff for translation, h and h², controls, products,
        # their short sums, the radial threshold, and midpoint subdivision.
        x = controls(centered_x[i], centered_x[j], *y_jet)
        y = controls(centered_y[i], centered_y[j], *z_jet)
        yield x, y, scale, 2048*ulp(scale2)


def _ordered(x, y, sign, slack):
    dx = [v-u for u, v in zip(x, x[1:])]
    dy = [v-u for u, v in zip(y, y[1:])]
    # Omit the positive derivative factor five.
    return all(sign*sum((x[u]*dy[v]-y[u]*dx[v])*w for u, v, w in terms) > slack
               for terms in _WEDGE)


def _check_radius(x, y, radius2, limit):
    radial = [sum((x[u]*x[v]+y[u]*y[v])*w for u, v, w in terms)-radius2
              for terms in _SQUARE]
    if not _within(radial, limit, 2):
        raise ValueError("trim exceeds radial tolerance")


def _result(knots):
    return knots[-1], knots[-1]-knots[-2], len(knots)-1


def check_arc(data, center, radius, first, last, sweep, tolerance):
    """Certify a PBL circular arc in plane-local UV (positive sweep is CCW).

    ``data`` begins after the carrier reference. ``first`` and ``last`` are
    the nominal circle endpoints in increasing knot order. ``sweep`` is the
    signed unwrapped angle in radians, strictly less than a full turn in
    magnitude. The caller checks the carrier and joint and supplies its native
    tolerance. Return (final knot, final span length, span count), or raise
    ValueError if any check cannot be certified.
    """
    cx, cy = _point(center)
    first, last = _point(first), _point(last)
    radius, tolerance = _radius_tolerance(radius, tolerance)
    sweep = _number(sweep)
    if not 0 < abs(sweep) < tau:
        raise ValueError("invalid trim sweep")
    sign = 1 if sweep > 0 else -1
    stations = _stations(data, 2)
    knots, p, q, *_ = stations
    radius2, limit = _radial_limits(radius, tolerance)
    base = max(radius, abs(cx), abs(cy), *map(abs, p), *map(abs, q),
               *map(abs, first), *map(abs, last))
    endpoint_slack = 64*ulp(base)
    x, y = [u-cx for u in p], [v-cy for v in q]
    offsets = []
    for i, point in ((0, first), (-1, last)):
        u, v = point[0]-cx, point[1]-cy
        if not (abs(hypot(u, v)-radius) < endpoint_slack
                and dist(point, (p[i], q[i]))+endpoint_slack < tolerance):
            raise ValueError("invalid circular trim endpoints")
        offsets.append(remainder(atan2(y[i], x[i])-atan2(v, u), tau))

    turn = 0.0
    for u, v, _, sq_slack in _spans(stations, x, y, base):
        if not _ordered(u, v, sign, sq_slack):
            raise ValueError("trim is not monotonic in its sweep direction")
        # An open half-plane containing every control excludes winding in a
        # span, so its principal endpoint angle difference is the true lift.
        if not all(u[0]*a+v[0]*b > sq_slack for a, b in zip(u, v)):
            raise ValueError("uncertifiable trim angular span")
        turn += remainder(atan2(v[-1], u[-1])-atan2(v[0], u[0]), tau)
        _check_radius(u, v, radius2, limit-sq_slack)

    # Remove the angular offsets allowed by the endpoint distance checks.
    # Compare without reducing modulo tau, which would mask extra turns.
    if not abs((turn+offsets[0]-offsets[1])-sweep) < 128*ulp(tau):
        raise ValueError("trim angular span does not match sweep")
    return _result(knots)
