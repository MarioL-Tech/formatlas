"""Tessellate a checked, off-axis Inventor meridian about the Y axis."""

import math
import struct


_STATIONS = 192
_MAX_SPANS = 700
_UNIT_TOL = 1e-6
_SOFT_SEAM = 1e-8
_MAX_HALF_ANGLE = math.pi / 96
_CIRCLE = tuple((math.cos(math.tau * j / _STATIONS), math.sin(math.tau * j / _STATIONS))
                for j in range(_STATIONS))
_XYZ = struct.Struct('<3f')
_VERTEX = struct.Struct('<6f')
_QUAD = struct.Struct('<6I')


def _checked_rows(segments):
    if not isinstance(segments, (list, tuple)) or not 3 <= len(segments) <= _MAX_SPANS:
        raise ValueError('invalid meridian span count')
    rows = []
    for row in segments:
        try:
            a, b, sag, half = row
            r, y, nr, ny = a
            R, Y, Nr, Ny = b
            values = (r, y, nr, ny, R, Y, Nr, Ny, sag, half)
            if not all(type(v) in (int, float) and math.isfinite(v) for v in values):
                raise ValueError
        except (TypeError, ValueError, OverflowError) as exc:
            raise ValueError('invalid meridian span values') from exc
        if (sag < 0 or not 0 <= half <= _MAX_HALF_ANGLE + 1e-12
                or (sag == 0) != (half == 0) or min(r, R) <= sag):
            raise ValueError('invalid meridian radius or arc allowance')
        if any(abs(math.hypot(*n) - 1) > _UNIT_TOL for n in ((nr, ny), (Nr, Ny))):
            raise ValueError('non-unit meridian normal')
        rows.append(((r, y, nr, ny), (R, Y, Nr, Ny), sag, half))
    if any(a[:2] != rows[i - 1][1][:2] for i, (a, _, _, _) in enumerate(rows)):
        raise ValueError('meridian endpoints must join exactly')
    return rows


def _positions(r, y):
    points = []
    error = 0.0
    for c, s in _CIRCLE:
        target = (r * c, y, r * s)
        point = _XYZ.unpack(_XYZ.pack(*target))
        error = max(error, math.dist(point, target))
        points.append(point)
    # The gauge of the regular angular polygon maps an ideal strip back
    # to its meridian chord; its Lipschitz constant is sec(pi / 192) < 2.
    return points, 2 * error


def _projection(a, b, nx, ny):
    x, y = a[0] * nx + a[1] * ny, b[0] * nx + b[1] * ny
    return (x, y) if x <= y else (y, x)


def _separated(spans, clearance):
    # Test the coordinate axes and both chord normals, inflating the chords
    # by the sag allowances and the worst output rounding for each span.
    for i, (a, b, u, v, pad, turn, box, proj) in enumerate(spans):
        prev = spans[i - 1]
        if math.hypot(u + prev[2], v + prev[3]) / 2 <= max(turn, prev[5]) + 1e-5:
            raise ValueError('meridian doubles back at a join')
        for j in range(i - 1):
            if j == 0 and i == len(spans) - 1:
                continue
            c, d, w, z, other_pad, _, other_box, other_proj = spans[j]
            margin = pad + other_pad + clearance
            x0, x1, y0, y1 = box
            X0, X1, Y0, Y1 = other_box
            if X0 - x1 > margin or x0 - X1 > margin or Y0 - y1 > margin or y0 - Y1 > margin:
                continue
            low, high = _projection(c, d, -v, u)
            if low - proj[1] > margin or proj[0] - high > margin:
                continue
            low, high = _projection(a, b, -z, w)
            if low - other_proj[1] <= margin and other_proj[0] - high <= margin:
                raise ValueError('meridian spans intersect or lack clearance')


def _ring(data, points, normal):
    nr, ny = normal
    length = math.hypot(nr, ny)
    nr, ny = nr / length, ny / length
    result = []
    for (x, y, z), (c, s) in zip(points, _CIRCLE):
        packed = _VERTEX.pack(x, y, z, nr * c, ny, nr * s)
        data.extend(packed)
        result.append(_VERTEX.unpack(packed))
    return result


def _check_triangle(a, b, c):
    ux, uy, uz = b[0] - a[0], b[1] - a[1], b[2] - a[2]
    vx, vy, vz = c[0] - a[0], c[1] - a[1], c[2] - a[2]
    x, y, z = uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx
    size = math.hypot(x, y, z)
    if size <= 1e-7 * max(ux * ux + uy * uy + uz * uz, vx * vx + vy * vy + vz * vz):
        raise ValueError('ill-conditioned float32 meridian triangle')
    for p in (a, b, c):
        if x * p[3] + y * p[4] + z * p[5] <= .99 * size:
            raise ValueError('invalid float32 meridian winding')


def mesh(segments):
    """Return an indexed mesh-v4 preview from (A, B, sag, half_angle) spans.

    Endpoints are (radius, y, outward radial normal, outward Y normal).
    Positions and sagittae are in mm, and half-angles are in radians.
    The closed meridian must run in the positive-volume direction.
    Raise ValueError if the meridian or its float32 mesh is not usable.
    """
    rows = _checked_rows(segments)
    lo = min(a[1] for a, _, _, _ in rows)
    hi = max(a[1] for a, _, _, _ in rows)
    center = lo * .5 + hi * .5
    radius = max(a[0] for a, _, _, _ in rows)
    scale = math.hypot(radius, radius, max(hi - center, center - lo))
    if not math.isfinite(scale) or scale <= 0:
        raise ValueError('invalid meridian scale')
    profile = [(a[0] / scale, (a[1] - center) / scale) for a, _, _, _ in rows]
    rings = [_positions(*p) for p in profile]
    spans = []
    area = []
    r_min = min(p[0] for p in profile)
    for i, (A, B, sag, half) in enumerate(rows):
        j = (i + 1) % len(rows)
        a, b = profile[i], profile[j]
        dr, dy = b[0] - a[0], b[1] - a[1]
        length = math.hypot(dr, dy)
        rounding = max(rings[i][1], rings[j][1])
        if length <= max(1e-6 / scale, 100 * rounding) or min(a[0], b[0]) <= 100 * rounding:
            raise ValueError('invalid or ill-conditioned meridian span length or radius')
        u, v = dr / length, dy / length
        turn = math.sin(half)
        for _, _, nr, ny in (A, B):
            if v * nr - u * ny <= 0 or abs(u * nr + v * ny) > turn + _UNIT_TOL:
                raise ValueError('meridian normal disagrees with span')
        area.append((a[0] - r_min) * b[1] - (b[0] - r_min) * a[1])
        box = (*sorted((a[0], b[0])), *sorted((a[1], b[1])))
        spans.append((a, b, u, v, sag / scale + rounding, turn + 4 * rounding / length,
                      box, _projection(a, b, -v, u)))
    if any(error * scale / 2 > 1e-6 for _, error in rings):
        raise ValueError('meridian vertex exceeds the float32 position allowance')
    if math.fsum(area) <= 0:
        raise ValueError('meridian must have positive winding')
    _separated(spans, max(1e-8 / scale, 8 * math.ulp(1.0)))

    # A geometric seam always uses the same rounded positions, even when
    # its two sides need separate vertices for different shading normals.
    starts, ends, vertices = [], [], bytearray()
    for i, (a, _, _, _) in enumerate(rows):
        points = rings[i][0]
        start = (len(vertices) // _VERTEX.size, _ring(vertices, points, a[2:]))
        previous_normal = rows[i - 1][1][2:]
        end = start
        if math.dist(a[2:], previous_normal) > _SOFT_SEAM:
            end = (len(vertices) // _VERTEX.size, _ring(vertices, points, previous_normal))
        starts.append(start)
        ends.append(end)

    header = (f'formatlas-mesh-v4\n{2 * _STATIONS * len(rows)} '
              f'{len(vertices) // _VERTEX.size} detail mm {scale}\n')
    data = bytearray(header.encode('ascii'))
    data.extend(vertices)
    for i, (base_a, a) in enumerate(starts):
        base_b, b = ends[(i + 1) % len(rows)]
        for j in range(_STATIONS):
            k = (j + 1) % _STATIONS
            _check_triangle(a[j], b[j], b[k])
            _check_triangle(a[j], b[k], a[k])
            data.extend(_QUAD.pack(base_a + j, base_b + j, base_b + k,
                                   base_a + j, base_b + k, base_a + k))
    return bytes(data)
