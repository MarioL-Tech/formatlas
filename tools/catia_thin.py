"""Native CGM witness for the V5R21 thin, centred rectangular Pad."""

from collections import defaultdict
import math
import struct

from catia_cgm import references


def _require(ok):
    if not ok:
        raise ValueError("Inconsistent CATIA thin Pad CGM")


def _near(a, b):
    return math.isfinite(a) and abs(a-b) <= 5*math.ulp(b)


def _roster(surf):
    # Only the topology of SurfacicReps is used here. The display reader
    # separately checks the actual graphics coordinates and frames.
    _require(len(surf) == 496)
    faces = [struct.unpack_from("<I", surf, 14+49*i)[0] for i in range(6)]
    edges = {}
    for i in range(12):
        start = 308+11*i
        edge, = struct.unpack_from("<I", surf, start+1)
        left, right = surf[start+9:start+11]
        _require(surf[start] == 0x60 and surf[start+5:start+9] == b"\x02\0\x33\x36"
                 and edge not in edges and right < left < 6)
        edges[edge] = right, left
    vertices = set()
    for i in range(8):
        marker, vertex, size = struct.unpack_from("<BIH", surf, 440+7*i)
        _require(marker == 0x54 and size == 0 and vertex not in vertices)
        vertices.add(vertex)
    _require(len(set(faces) | edges.keys() | vertices) == 26)
    return faces, edges, vertices


def _joint(packet, limits, other, side, vertical):
    extent = 1e7  # Native untrimmed line range, not a solid dimension.
    if vertical:
        low, high, tol, first, last, copy = struct.unpack("<6d", packet[3:])
        _require(packet[:3] == b"\x0a\x01\0" and limits == other
                 and (low, high) == (-extent, extent) and tol == copy)
    else:
        short = side == 3
        _require(packet[:3] == (b"\x0b\x03\0" if short else b"\x0a\x03\0"))
        low, high, tol, lo2, hi2, scale, bias, first, last, *copy = struct.unpack(
            "<9d" if short else "<10d", packet[3:])
        _require(copy == ([] if short else [tol]) and (low, hi2) == (-extent, extent)
                 and abs(scale-1) < 1e-14 and -extent < lo2 < hi2 and low < high < extent
                 and abs(scale*lo2+bias-low) < 1e-8 and abs(scale*hi2+bias-high) < 1e-8
                 and all(_near(scale*t+bias, u) for t, u in zip(other, limits)))
    _require((first, last) == limits and 0 <= tol < 1e-13)


def _solid(records, surf):
    seen = {}

    def raw(address, kind):
        flag, actual, payload = records[address]
        _require(actual == kind and flag == (19 if kind == 91 else 3))
        seen[address] = kind
        return payload

    def ref(address, kind, count=None):
        return references(address, raw(address, kind), count)

    faces, joins, vertices = _roster(surf)
    (region,), bounds = ref(840, 91)
    _require(region == 732 and ref(718, 91) == ([region], b"\1\0\0\0\0\xea\x0f"))
    _require(raw(region, 101) == b"\x81\x03\1\0\0\0\3\0"
             and raw(region+1, 96) == b"\x81\x03"
             and ref(region+2, 97) == (faces, b"\xf1\x01\xff\xff"))

    planes, loops = [], []
    for i, face in enumerate(faces):
        (plane, loop), sense = ref(face, 95)
        _require(sense == (b"\xff\xff" if i < 4 else b"\1\0"))
        planes.append(plane)
        loops.append(loop)
    _require(planes == [771, 772, 773, 774, 166, 775] and len(set(loops)) == 6)
    sides = [struct.unpack("<3dB6d", raw(plane, 39)) for plane in planes[:4]]
    x, y = sides[2][0], sides[3][1]
    height, = struct.unpack_from("<d", raw(planes[5], 39), 16)
    _require(all(0 < d <= 1e6 for d in (x, y, height)))
    _require(bounds == b"\1\0\0\0\1" + struct.pack(
        "<6f", -x-.1, x+.1, -y-.1, y+.1, -.1, height+.1) + b"\xff\xff")
    for p, z in zip(planes[4:], (0., height)):
        _require(raw(p, 39) == struct.pack("<3dB2d", 0., 0., z, 238, 1., 1.))
    corners = ((-x, y), (-x, -y), (x, -y), (x, y))
    widths = []
    for i, (ox, oy, z, code, sign, v, lo, width, bottom, top) in enumerate(sides):
        _require((z, code, sign, v, lo, bottom, top) == (
            0., 94-i%2, 1. if i < 2 else -1., 1., 0., 0., height)
            and all(_near(a, b) for a, b in zip((ox, oy, width), (*corners[i], 2*(y if i%2 else x)))))
        widths.append(width)

    edge_by_faces = {pair: edge for edge, pair in joins.items()}
    _require(len(edge_by_faces) == 12)
    curves, curve_ids = {}, set()
    for i, loop in enumerate(loops):
        keys, tail = ref(loop, 98)
        _require(len(keys) == 9 and keys[-1] == planes[i] and tail == (
            b"\x84\x41\xda\x0d\0\0" if i < 4 else b"\x84\x41\xdb\x06\0\0"))
        neighbors = (5, (i+1)%4, 4, (i-1)%4) if i < 4 else range(4)
        _require(keys[1::2] == [edge_by_faces[tuple(sorted((i, j)))] for j in neighbors])
        for c, j in zip(keys[:-1:2], neighbors):
            (owner,), packet = ref(c, 24, 1)
            _require(owner == planes[i] and c not in curve_ids)
            curve_ids.add(c)
            if i < 4:
                width = widths[i]
                if j >= 4:
                    limits = 0., width
                    uv = [(t, height if j == 5 else 0.) for t in limits]
                    expected = struct.pack("<H3d", 2, uv[0][1], *limits)
                else:
                    limits = 0., height
                    uv = [(0. if j == (i+1)%4 else width, t) for t in limits]
                    expected = struct.pack("<H3d", 1, uv[0][0], *limits)
                _require(packet == expected)
                ox, oy, _, code, sign, *_ = sides[i]
                endpoints = [(ox+sign*u, oy, v) if code == 94 else (ox, oy+sign*u, v) for u, v in uv]
            else:
                # Both caps reuse the same XY chart. The first two curves
                # have implicit positive directions; the other two explicit negatives.
                if i == 4:
                    _require(c == 682-j)
                else:
                    _require(packet == curves[4, j][2])
                if j < 2:
                    tag, offset, first, last = struct.unpack("<H3d", packet)
                    _require(tag == 2-j)
                    u, v = (0., offset) if j == 0 else (offset, 0.)
                else:
                    tag, u, v, du, dv, first, last = struct.unpack("<H6d", packet)
                    _require((tag, du, dv) == ((0, -1., 0.) if j == 2 else (0, 0., -1.)))
                du, dv = ((1., 0.), (0., 1.), (-1., 0.), (0., -1.))[j]
                limits = first, last
                endpoints = [(u+du*t, v+dv*t, height if i == 5 else 0.) for t in limits]
                _require(first < last and all(_near(a, b) and _near(c, d)
                    for (a, c, _), (b, d) in zip(endpoints, (corners[j], corners[(j-1)%4]))))
            curves[i, j] = c, limits, packet, endpoints

    points, params, node_ids, joints = {}, defaultdict(list), set(), set()
    horizontal = {}
    for (left, right), edge in edge_by_faces.items():
        vertical = right < 4
        # Native endpoint order is ascending Z on vertical edges and
        # descending in the cap chart on horizontal edges.
        if vertical:
            side = right if (left, right) == (0, 3) else left
            a, b = left, right
            ends = [(side, 4), (side, 5)]
        else:
            a, b = right, left
            side = left
            ends = [((side-1)%4, right), (side, right)]
        c, limits, _, endpoints = curves[a, b]
        other, limits2, _, endpoints2 = curves[b, a]
        _require(all(abs(p-q) <= 8*math.ulp(d) for first, last in zip(endpoints, endpoints2)
                     for p, q, d in zip(first, last, (x, y, height))))
        (v0, v1, k0, k1), marker = ref(edge, 94, 4)
        _require(marker == (b"!" if vertical else b'"') and v0 != v1 and k0 != k1)
        joint = None
        for v, k, end, t in zip((v0, v1), (k0, k1), ends, limits if vertical else limits[::-1]):
            _require(v in vertices and points.setdefault(v, end) == end)
            (j, owner), packet = ref(k, 6)
            _require(owner == c and packet == struct.pack("<dI", t, 1)*2)
            if joint is None:
                pair, mapping = ref(j, 36)
                _require(j not in joints and pair == [c, other])
                joints.add(j)
                _joint(mapping, limits, limits2, side, vertical)
                if not vertical:
                    _require(horizontal.setdefault(side, mapping) == mapping)
                joint = j
            _require(j == joint)
            params[v].append(k)
    _require([points[v] for v in sorted(vertices)] == [(i, z) for i in (3, 0, 1, 2) for z in (4, 5)])
    for v, vertex_params in params.items():
        (node,), tail = ref(v, 93, 1)
        _require(tail == b"\0" and node not in node_ids)
        node_ids.add(node)
        members, tail = ref(node, 5)
        _require(not tail and len(members) == len(set(vertex_params)) == 3
                 and set(members) == set(vertex_params))
    # Everything in the selected region must be accounted for. The base
    # carrier and its four retained trims predate this region.
    _require({a for a in records if a >= region} == {a for a in seen if a >= region})
    return x, y, height


def check_solid(records, surf):
    """Return binary64 half widths and full height; reject other CGM profiles."""
    try:
        return _solid(records, surf)
    except (IndexError, KeyError, struct.error, OverflowError) as exc:
        raise ValueError("Malformed CATIA thin Pad CGM") from exc
