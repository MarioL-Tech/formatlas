"""Read the embedded NX DisplayJT scene, not the FastLoad proxy or a Parasolid solid."""

from bisect import bisect_left, bisect_right
import hashlib
import json
import math
from pathlib import Path
from struct import pack, unpack, unpack_from
import subprocess
import zlib


ERROR = "Could not verify an NX part display. For Creo or other parts, export STEP instead."
MIB = 1024 * 1024
END = pack("<I", 16) + b"\xff"*16


def require(ok):
    if not ok:
        raise ValueError(ERROR)


def display(data):
    """Frame both SPLMSSTR directories before selecting a single bounded stream."""
    require(data[:9] == b"SPLMSSTR\x06" and data[12:17] == bytes(5))
    footer, = unpack_from("<Q", data, 17)
    paths = {}
    ranges = []
    for start, tag in ((25, b"HEADER"), (footer, b"FOOTER")):
        require(data[start:start+6] == tag)
        count, = unpack_from("<I", data, start+6)
        require(0 < count <= 1024)
        at = start+10
        for _ in range(count):
            size, = unpack_from("<I", data, at)
            require(6 <= size <= 128)
            name = data[at+4:at+4+size]
            require(name.isascii() and name.startswith(b"/Root/") and b"\0" not in name
                    and name.lower() not in paths and not name.lower().endswith(b"lastsavedtoggleinfostream"))
            offset, length = unpack_from("<QQ", data, at+4+size)
            at += 20+size
            paths[name.lower()] = (offset, length)
            if not name.endswith(b"/"):
                require(length and offset+length <= footer)
                ranges.append((offset, offset+length))
        if start == 25:
            end = at
        else:
            require(at+4 == len(data))
    for a, b in sorted(ranges):
        require(end <= a)
        end = b
    offset, length = paths[b"/root/ug_part/displayjt"]
    require(221 <= length <= 2*MIB)
    stream = data[offset:offset+length]
    version, count, high, value, upper, header, reserved = unpack_from("<7I", stream)
    require((version, count, high, upper, header, reserved) == (9, 1, 0, 0, 28, 0) and value)
    return offset+header, stream[header:]


def segments(offset, jt, native):
    document, = native["display_jt_documents"]
    require(jt[:80] == b"Version 9.4 JT  DM 10.0.0.0".ljust(76)+b"\n\r\n "
            and jt[80:89] == pack("<BII", 0, 0, 105) and jt[105:109] == pack("<I", 3)
            and document["source_offset"] == offset and document["physical_byte_len"] == len(jt))
    records = native["display_jt_segments"]
    require(len(records) == 3)
    spans, found, ids = [], {}, set()
    for i, record in enumerate(records):
        key, start, size, attr = unpack_from("<16sII4s", jt, 109+28*i)
        kind = int.from_bytes(attr, "big")
        require(kind in (1, 7, 31) and kind not in found and key not in ids and key != bytes(16)
                and size > 24 and start+size <= len(jt)
                and jt[start:start+24] == pack("<16sII", key, kind, size)
                and record["document"] == document["id"] and record["segment_type"] == kind
                and record["segment_id"] == key.hex() and record["source_offset"] == offset+start
                and record["segment_byte_len"] == size)
        spans.append((start, start+size))
        ids.add(key)
        payload = jt[start+24:start+size]
        require(hashlib.sha256(payload).hexdigest() == record["payload_sha256"])
        if kind != 7:
            require(payload[:9] == pack("<IIB", 2, len(payload)-8, 2))
            decoder = zlib.decompressobj()
            payload = decoder.decompress(payload[9:], 1024)
            require(decoder.eof and not decoder.unused_data)
        found[kind] = record, payload
    cursor = 193
    for start, cursor_end in sorted(spans):
        require(start == cursor)
        cursor = cursor_end
    require(cursor == len(jt) and found[1][0]["segment_id"] == jt[89:105].hex())
    return found


def element(kind, base, number, body):
    guid = bytes.fromhex("e55bb0e0bdfbd111a3a700aa00d10954" if kind == "late"
                         else kind+"10dd10c82ad1119b6b0080c7bb5997")
    return pack("<I16sBI", 21+len(body), guid, base, number)+body


def string(number, value):
    return element("6e", 5, number, pack("<HIHI", 1, 0x40000000, 1, len(value))
                   + value.encode("utf-16le"))


def scene(shape, key, limits):
    """Exact JT 9.4 partition → range LOD → shape, including the property table.

    The single Proxy.jt partition has an in-stream child, not a path to open.
    No unvisited elements, transforms, visibility flags or extra bindings.
    """
    base = pack("<HII", 1, 0, 0)
    bounds = pack("<6f", *(x for row in shape["untransformed_bounds"] for x in row))
    vertices, n = shape["vertex_count_range"], shape["polygon_count_range"]
    require(0 < vertices[0] == vertices[1] <= 100000 and 4 <= n[0] == n[1] <= 30000
            and 0 < shape["memory_byte_len"] <= 16*MIB and shape["memory_byte_len"] % 4 == 0
            and limits in ([], [250.0]))
    counts = pack("<f2I", shape["area"], *vertices)
    root = element("3e", 1, 0, base + pack("<HIIII", 1, 1, 1, 1, 8)
                   + "Proxy.jt".encode("utf-16le") + bounds + counts + pack("<4I", 3, 3, *n) + bounds)
    lod = element("4c", 1, 1, base + pack("<HIIHIIHI", 1, 1, 2, 1, 0, 0, 1, len(limits))
                  + (pack("<f", 250) if limits else b"") + bytes(12))
    node = element("77", 2, 2, base + pack("<H", 1) + bounds*2 + counts
                   + pack("<5IfHQIQ", 1, 1, *n, shape["memory_byte_len"], 0, 2, 10, 0, 10))
    ref = element("late", 8, 3, pack("<HIH16sIII", 1, 0, 1, key, 7, 0, 1))
    return (root + lod + node + END + ref + string(4, "JT_LLPROP_SHAPEIMPL")
            + END + pack("<H5I", 1, 1, 2, 4, 3, 0))


def shape_node(data, native):
    streams = segments(*display(data), native)
    graph, lsg = streams[1]
    segment, payload = streams[7]
    shape, = native["display_jt_tri_strip_shape_nodes"]
    lod, = native["display_jt_range_lod_nodes"]
    link, = native["display_jt_shape_lod_bindings"]
    source, = native["display_jt_shape_lod_elements"]
    require(shape["object_id"] == link["shape_node_object_id"] == 2
            and link["scene_segment"] == graph["id"] and link["state_flags"] == 0
            and link["shape_segment"] == segment["id"] == source["segment"]
            and link["payload_object_id"] == source["object_id"] == 0
            and lsg == scene(shape, bytes.fromhex(segment["segment_id"]), lod["range_limits"])
            and streams[31][1] == (string(0, "JT_PROP_DIRECTMODEL_VERSION")
                                   + string(1, "10.0.0.0") + END + pack("<HI", 1, 0)))
    body = payload[25:-26]
    require(payload == element("ab", 4, 0, body) + END + pack("<HI", 1, 0)
            and source["body_sha256"] == hashlib.sha256(body).hexdigest())
    return shape, source["id"]


def sub(a, b):
    return tuple(x-y for x, y in zip(a, b))


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    return (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])


def staggered(short, edges, groups):
    """Two long edges can overlap by a tiny interval between staggered splits.

    Both faces must independently split the other edge, with the same two
    face groups continuing on either side. Keep the four original triangles.
    """
    pairs = []
    for (u, v), (first, direction, flank) in short.items():
        require((v, u) in short)
        reverse, back, opposite = short[v, u]
        require(first == reverse and dot(direction, back)
                < -0.9999999*math.hypot(*direction)*math.hypot(*back))
        i, j = edges[u, v], edges[v, u]
        left, right = edges[flank], edges[opposite]
        require(len({i, j, left, right}) == 4 and groups[i] != groups[j]
                and groups[left] == groups[j] and groups[right] == groups[i])
        pairs.append((i, j, left, right, first))
    return sorted(pairs)


class Candidates:
    """Search the sparsest coordinate interval with a hard total work limit."""

    def __init__(self, points):
        self.axes = [sorted((p[i], p) for p in points) for i in range(3)]
        self.remaining = 4_000_000

    def near(self, a, b, margin):
        spans = []
        for i, axis in enumerate(self.axes):
            low, high = sorted((a[i], b[i]))
            start = bisect_left(axis, (low-margin,))
            end = bisect_right(axis, (high+margin, (math.inf,)))
            spans.append((end-start, i, start, end))
        count, i, start, end = min(spans)
        self.remaining -= count
        require(self.remaining >= 0)
        return (p for _, p in self.axes[i][start:end])


def check_face_groups(neighbors, groups):
    """Each display group must be one edge-connected patch of the shell."""
    visited = bytearray(len(groups))
    patches = set()
    for start, group in enumerate(groups):
        if visited[start]:
            continue
        require(group not in patches)
        patches.add(group)
        pending = [start]
        visited[start] = 1
        while pending:
            for other in neighbors[pending.pop()]:
                if not visited[other] and groups[other] == group:
                    visited[other] = 1
                    pending.append(other)


def edge_envelope(curve, carrier, start, end):
    """Check each station and return its segment fraction or angle in half turns."""
    tol = 5e-5  # mm, as for seam comparisons
    if curve["kind"] == "line":
        origin, axis = vector(curve["origin"]), vector(curve["direction"])
        require(abs(math.hypot(*axis)-1) < 1e-12)
        lo, hi = (dot(sub(p, origin), axis) for p in (start, end))
        require(lo < hi and all(math.hypot(*cross(sub(p, origin), axis)) <= tol
                                for p in (start, end)))
        if "param_range" in carrier:
            require(all(abs(a-b) <= tol for a, b in zip(carrier["param_range"], (lo, hi), strict=True)))
        span = sub(end, start)
        length = dot(span, span)

        def segment(point, corner):
            t = min(1., max(0., dot(sub(point, start), span)/length))
            require(math.dist(point, [x+t*d for x, d in zip(start, span)]) <= tol)
            return t

        return segment

    require(curve["kind"] in ("circle", "ellipse"))
    circle = curve["kind"] == "circle"
    a = curve["radius" if circle else "major_radius"]
    b = a if circle else curve["minor_radius"]
    center, axis = vector(curve["center"]), vector(curve["axis"])
    x = vector(curve["ref_direction" if circle else "major_direction"])
    y = cross(axis, x)
    lo, hi = carrier["param_range"]
    require(0 < b <= a and math.isfinite(a) and abs(dot(axis, x)) < 1e-12
            and all(abs(math.hypot(*v)-1) < 1e-12 for v in (axis, x))
            and 0 < hi-lo <= math.tau and max(abs(lo), abs(hi)) <= 2*math.tau)
    for t, corner in ((lo, start), (hi, end)):
        predicted = [c+a*math.cos(t)*u+b*math.sin(t)*v for c, u, v in zip(center, x, y)]
        require(math.dist(predicted, corner) <= tol)

    # Stretch the minor axis to a circle. The convex hull of the arc
    # is the disk cut by the chord, on the side containing the midpoint.
    mid = (lo+hi)/2
    cosine, sine = math.cos(mid), math.sin(mid)
    half = (hi-lo)/2
    limit = a*math.cos(half)

    def arc(point, corner):
        delta = sub(point, center)
        u, v = dot(delta, x), dot(delta, y)*(a/b)
        along = u*cosine+v*sine
        radius = math.hypot(u, v)
        require(abs(dot(delta, axis)) <= tol and radius <= a+tol
                and along >= limit-tol)
        # Center the angular cut opposite the arc midpoint. Use the
        # matched limits at corners: a full turn has just one corner.
        if corner:
            return corner*half/math.pi
        if radius <= tol:
            # A diameter chord may split at the center, where packing
            # roundoff can give an arbitrary angle. Count that split once.
            require(hi-lo == math.pi)
            return 0.
        return math.atan2(v*cosine-u*sine, along)/math.pi

    return arc


def check_boundary_paths(edges, groups, stations, paths, offset=(0, 0, 0)):
    """Consume each directed inter-group segment once, including virtual splits."""
    corners = set(stations.values())
    require(len(corners) == len(stations))
    outgoing = {}
    for (a, b), index in edges.items():
        group, other = groups[index], groups[edges[b, a]]
        if group != other:
            require((group, a) not in outgoing)
            outgoing[group, a] = other, b
    for group, start, neighbor, end, project, direction in paths:
        # A circular edge can end at its own start. Always take a step.
        point = stations[start]
        previous = project(tuple(x+c for x, c in zip(point, offset)), -direction)
        while True:
            step = outgoing.pop((group, point), None)
            require(step is not None and step[0] == neighbor)
            point = step[1]
            corner = point in corners
            current = project(tuple(x+c for x, c in zip(point, offset)), direction if corner else 0)
            # Each chord must advance, and cannot witness more than half a turn.
            require(0 < direction*(current-previous) <= 1)
            previous = current
            if corner:
                require(point == stations[end])
                break
    require(not outgoing)


def closed(edges, groups, euler, stations=None, paths=None, offset=(0, 0, 0)):
    """Match T-junctions for the topology check only. Never edit the display."""
    open_edges = [(a, b) for a, b in edges if (b, a) not in edges]
    require(len(open_edges) <= 8192)
    ends = Candidates({p for pair in open_edges for p in pair})
    short = {}
    for a, b in open_edges:
        direction = sub(b, a)
        axis = max(range(3), key=lambda i: abs(direction[i]))
        lo, hi = sorted((a[axis], b[axis]))
        length = math.hypot(*direction)
        # Each candidate must lie strictly inside the segment and within
        # 0.00005 mm of its line at the saved single-precision scale.
        chain = [(0, a), (length, b)]
        for p in ends.near(a, b, 5e-5):
            if lo < p[axis] < hi:
                delta = sub(p, a)
                if math.hypot(*cross(direction, delta)) <= 5e-5*length:
                    distance = dot(direction, delta)/length
                    require(0 < distance < length)
                    chain.append((distance, p))
        if len(chain) > 2:
            index = edges.pop((a, b))
            chain.sort()
            for (s, u), (t, v) in zip(chain, chain[1:]):
                require((u, v) not in edges)
                if t-s <= 1e-4:
                    # This is a virtual interval, never a stored triangle edge.
                    require(len(chain) == 3 and 4e-5 < t-s and length > 500*(t-s)
                            and math.hypot(*cross(direction, sub(v, u))) <= 1e-5*length)
                    short[u, v] = (u == a, direction, (b, v) if u == a else (u, a))
                edges[u, v] = index
    count = len(groups)
    neighbors = [set() for _ in range(count)]
    fans = {}
    for (a, b), index in edges.items():
        other = edges.get((b, a))
        require(other is not None and index != other)
        neighbors[index].add(other)
        fan = fans.setdefault(a, {})
        require(index not in fan)
        fan[index] = other
    # Two shells touching only at a vertex must not count as one fan.
    for fan in fans.values():
        start = next(iter(fan))
        current = fan.pop(start)
        while current != start:
            current = fan.pop(current)
        require(not fan)
    pending = {0}
    seen = set()
    while pending:
        index = pending.pop()
        seen.add(index)
        pending.update(neighbors[index]-seen)
    require(len(seen) == count and len(fans)-len(edges)//2+count == euler)
    check_face_groups(neighbors, groups)
    if paths is not None:
        check_boundary_paths(edges, groups, stations, paths, offset)
    return staggered(short, edges, groups)


def vector(point):
    return point["x"], point["y"], point["z"]


def seam_key(point):
    return tuple(round(x, 9) for x in point)


def intersection_cylinder(cylinder, uv, poles, start, end, tol):
    """Lift parameter-space guide points, not straight segments between them."""
    origin = vector(cylinder["origin"])
    axis, x = vector(cylinder["axis"]), vector(cylinder["ref_direction"])
    radius = cylinder["radius"]
    require(radius > 0 and abs(dot(axis, x)) < 1e-12
            and all(abs(math.hypot(*v)-1) < 1e-12 for v in (axis, x)))
    y = cross(axis, x)
    for pair, pole in zip(uv["poles"]["points"], poles, strict=True):
        u, v = pair["u"], pair["v"]
        a, b = radius*math.cos(u), radius*math.sin(u)
        lifted = [o+a*i+b*j+v*k for o, i, j, k in zip(origin, x, y, axis)]
        require(math.dist(lifted, pole) <= tol)
    for point in (start, end):
        require(abs(math.hypot(*cross(sub(point, origin), axis))-radius) <= tol)
    return axis


def closed_projection(poles, start, tol):
    """Compare winding in the guide's largest coordinate-plane projection."""
    ring = poles[:-1]  # The last pole repeats the anchored first corner.
    require(len(ring) >= 3)
    center = tuple(math.fsum(p[i] for p in ring)/len(ring) for i in range(3))
    area = [0., 0., 0.]
    last = sub(ring[-1], center)
    for point in ring:
        radial = sub(point, center)
        area = [x+y for x, y in zip(area, cross(last, radial))]
        last = radial
    axis = max(range(3), key=lambda k: abs(area[k]))
    require(area[axis] != 0)
    sign = 1 if area[axis] > 0 else -1
    i, j = (axis+1) % 3, (axis+2) % 3
    u, v = start[i]-center[i], start[j]-center[j]
    require(math.hypot(u, v) > tol)

    def project(point, corner):
        if corner:
            require(math.dist(point, start) <= tol)
            return 0. if corner < 0 else 2.
        x, y = point[i]-center[i], point[j]-center[j]
        require(math.hypot(x, y) > tol)
        return (math.atan2(sign*(u*y-v*x), u*x+v*y)/math.pi) % 2

    # A signed area alone cannot rule out local reversals or extra turns.
    previous = 0.
    for point in ring[1:]:
        current = project(point, 0)
        require(0 < current-previous < 1)
        previous = current
    require(1 < previous < 2)
    return project


def intersection_projection(curve, carrier, definition, start, end, owners, pcurves):
    """Corroborate an intersection guide, not a reconstruction of its trim."""
    tol = 5e-5
    require(curve["kind"] == "nurbs" and curve["degree"] == 1
            and curve["poles"]["kind"] == "polynomial" and not curve["periodic"]
            and definition["kind"] == "intersection")
    context = definition["context"]
    sides = context["sides"]
    require(len(sides) == len(owners) == 2 and {s["surface"] for s in sides} == owners.keys())
    knots = curve["knots"]
    poles = list(map(vector, curve["poles"]["points"]))
    lo, hi = context["parameter_range"]
    a, b = carrier["param_range"]
    require(len(knots) == len(poles)+2 and len(poles) >= 2
            and all(abs(x) < 1e6 for p in poles for x in p)
            and all(p != q for p, q in zip(poles, poles[1:]))
            and math.isfinite(hi-lo)
            and knots[0] == knots[1] == lo <= a < b <= hi == knots[-1] == knots[-2]
            and all(x < y for x, y in zip(knots[1:-2], knots[2:-1])))
    full = (a, b) == (lo, hi)
    axes = []
    for side in sides:
        surface, refs = owners[side["surface"]]
        uv = side["pcurve"]["geometry"]
        require(uv["kind"] == "nurbs" and uv["degree"] == 1 and not uv["periodic"]
                and uv["knots"] == knots and uv["poles"]["kind"] == "polynomial"
                and len(uv["poles"]["points"]) == len(poles)
                and all(math.isfinite(p[k]) for p in uv["poles"]["points"] for k in ("u", "v")))
        if full:
            require(len(refs) == 1 and pcurves.pop(refs[0]["pcurve"], None) == uv)
        else:
            # A clipped two-point guide has no attached face curves. Its
            # corners lie on both cylinders, not necessarily on the chord.
            require(refs == [] and len(poles) == 2)
        if surface["kind"] == "solved" and surface["value"]["kind"] == "cylinder":
            axes.append(intersection_cylinder(surface["value"], uv, poles, start, end, tol))

    anchored = (math.dist(start, poles[0]) <= tol, math.dist(end, poles[-1]) <= tol)
    if full:
        require(all(anchored))
    else:
        require(sum(anchored) == 1 and len(axes) == 2 and abs(dot(*axes)) < 1e-12)
        chord = sub(poles[-1], poles[0])
        length = math.hypot(*chord)
        require(length > tol)
        for point, limit in ((start, a), (end, b)):
            fraction = dot(sub(point, poles[0]), chord)/(length*length)
            require(abs(fraction-(limit-lo)/(hi-lo))*length <= tol)

    if start == end:
        return closed_projection(poles, start, tol)
    span = sub(end, start)
    length2 = dot(span, span)
    require(length2 > 0 and all(dot(sub(q, p), span) > 0 for p, q in zip(poles, poles[1:])))

    def project(point, corner):
        fraction = dot(sub(point, start), span)/length2
        if corner:
            require(math.dist(point, start if corner < 0 else end) <= tol)
            return min(1., max(0., fraction))
        require(0 < fraction < 1)
        return fraction

    return project


def face_boundaries(geometry, vertices, groups):
    """Match faces by their sets of partition vertices, not by record order."""
    points = {p["id"]: vector(p["position"]) for p in geometry["points"]}
    nodes = {v["id"]: points[v["point"]] for v in geometry["vertices"]}
    loops = {loop["id"]: loop["face"] for loop in geometry["loops"]}
    ends = {e["id"]: (e["ends"]["start"], e["ends"]["end"]) for e in geometry["edges"]}
    native = {f["id"]: set() for f in geometry["faces"]}
    for data, key in ((points, "points"), (nodes, "vertices"), (loops, "loops"),
                      (ends, "edges"), (native, "faces")):
        require(len(data) == len(geometry[key]))
    uses = {u["id"]: u for u in geometry["coedges"]}
    require(len(uses) == len(geometry["coedges"]))
    curves = {c["id"]: c["geometry"] for c in geometry["curves"]}
    require(len(curves) == len(geometry["curves"]))
    procedures = {p["curve"]: p for p in geometry["procedural_curves"]}
    require(len(procedures) == len(geometry["procedural_curves"]))
    owners = {e["id"]: {} for e in geometry["edges"] if e["carrier"]["curve"] in procedures}
    if owners:
        surfaces = {s["id"]: s["geometry"] for s in geometry["surfaces"]}
        pcurves = {p["id"]: p["geometry"] for p in geometry["pcurves"]}
        require(len(surfaces) == len(geometry["surfaces"])
                and len(pcurves) == len(geometry["pcurves"]))
        supports = {f["id"]: f["surface"] for f in geometry["faces"]}
        for use in uses.values():
            if use["edge"] in owners:
                surface = supports[loops[use["owner_loop"]]]
                owners[use["edge"]][surface] = surfaces[surface], use["pcurves"]
    checks = {}
    for edge in geometry["edges"]:
        carrier = edge["carrier"]
        key = carrier["curve"]
        require(curves[key]["kind"] == "solved")
        curve = curves[key]["value"]
        a, b = ends[edge["id"]]
        if edge["id"] in owners:
            require(curve["kind"] == "nurbs" and key in procedures)
            checks[edge["id"]] = intersection_projection(
                curve, carrier, procedures.pop(key)["definition"], nodes[a], nodes[b],
                owners[edge["id"]], pcurves)
        else:
            checks[edge["id"]] = edge_envelope(curve, carrier, nodes[a], nodes[b])
    remaining = set(uses)
    paths = []
    for loop in geometry["loops"]:
        face = loop["face"]
        boundary = loop["boundary"]
        if boundary["kind"] == "vertex":
            # A cone tip may be a loop with one vertex and no coedges.
            require(boundary["vertex"] not in native[face])
            native[face].add(boundary["vertex"])
        else:
            require(boundary["kind"] == "ring" and boundary["coedges"])
            ring = []
            for key in boundary["coedges"]:
                require(key in remaining)
                remaining.remove(key)
                use = uses[key]
                mate = uses.get(use["radial_next"])
                require(use["owner_loop"] == loop["id"] and mate is not None
                        and mate["radial_next"] == key and mate["edge"] == use["edge"]
                        and mate["sense"] != use["sense"])
                a, b = ends[use["edge"]]
                direction = -1 if use["sense"] == "reversed" else 1
                if direction < 0:
                    a, b = b, a
                require(a not in native[face])
                native[face].add(a)
                ring.append((a, b))
                paths.append((face, a, loops[mate["owner_loop"]], b, checks[use["edge"]], direction))
            require(all(x[1] == y[0] for x, y in zip(ring, ring[1:]+ring[:1])))
    require(not remaining and set().union(*native.values()) == nodes.keys())

    candidates = Candidates({p for p, _ in vertices})
    matched = {}
    stations = set()
    for node, v in nodes.items():
        # A corner can have roundoff-level copies on incident faces.
        hits = [q for q in candidates.near(v, v, 0.001) if math.dist(v, q) < 0.001]
        station, = {seam_key(p) for p in hits}
        require(station not in stations)
        stations.add(station)
        for p in hits:
            matched[p] = node
    display = {g: set() for g in set(groups)}
    for i, (p, _) in enumerate(vertices):
        if p in matched:
            display[groups[i//3]].add(matched[p])
    by_corners = {frozenset(v): g for g, v in display.items() if v}
    require(len(by_corners) == len(native)
            and {frozenset(v) for v in native.values()} == by_corners.keys())
    mapped = {f: by_corners[frozenset(v)] for f, v in native.items()}
    return matched, [(mapped[f], a, mapped[g], b, check, d) for f, a, g, b, check, d in paths]


def verify_body(geometry, product, vertices, groups):
    """Corroboration only: a delta-ambiguous BREP cannot select the display."""
    body, = geometry["bodies"]
    region, = geometry["regions"]
    shell, = geometry["shells"]
    faces = geometry["faces"]
    require(body["kind"] == "solid" and product["bodies"] == [body["id"]]
            and region["body"] == body["id"] and region["shells"] == [shell["id"]]
            and shell["region"] == region["id"] and all(f["shell"] == shell["id"] for f in faces)
            and 1 <= len(faces) <= 512 and set(groups) == set(range(len(faces))))
    records = geometry["points"]
    require(4 <= len(records) == len(geometry["vertices"]) <= 2048
            and {v["point"] for v in geometry["vertices"]} == {p["id"] for p in records})
    edges = geometry["edges"]
    loops = geometry["loops"]
    uses = geometry["coedges"]
    require(len(uses) == 2*len(edges)
            and sum(len(f["loops"]["loops"]) for f in faces) == len(loops)
            and {(u["edge"], u["sense"]) for u in uses}
            == {(e["id"], sense) for e in edges for sense in ("forward", "reversed")}
            and {(f["id"], key) for f in faces for key in f["loops"]["loops"]}
            == {(loop["face"], loop["id"]) for loop in loops})
    # A trimmed face contributes 2 minus its loop count, including pole loops.
    euler = len(records)-len(edges)+2*len(faces)-len(loops)
    return euler, face_boundaries(geometry, vertices, groups)


def corners(native, source, tessellation):
    """Account for every rendered polygon and its distinct normal indices."""
    topology, = native["display_jt_topology_packet_sequences"]
    header, = native["display_jt_coordinate_array_headers"]
    coordinates, = native["display_jt_vertex_coordinates"]
    records, = native["display_jt_vertex_records_headers"]
    normals, = native["display_jt_vertex_normals"]
    polygons, = native["display_jt_polygon_meshes"]
    points, axes = coordinates["points_m"], normals["normals"]
    require(header["element"] == topology["element"] == records["element"] == source
            and polygons["topology"] == topology["id"] and records["vertex_bindings"] == 10
            and coordinates["header"] == header["id"] == polygons["coordinate_header"]
            and normals["vertex_records_header"] == records["id"]
            and 4 <= len(points) == header["unique_vertex_count"] == records["topological_vertex_count"] <= 30000
            and 1 <= len(axes) == records["vertex_attribute_count"] <= 90000)
    require(all(len(p) == 3 and all(abs(x) < 1000 for x in p) for p in points)
            and all(len(n) == 3 and abs(math.hypot(*n)-1) < 1e-6 for n in axes))
    mesh = tessellation["mesh"]
    vertices = mesh["vertices"]
    require(mesh["kind"] == "shaded_list" and len(vertices) == 3*len(mesh["triangles"]) <= 90000)
    groups, used, shaded = [], set(), set()
    output = []
    for group, poly, attrs in zip(polygons["polygon_groups"], polygons["polygons"],
                                  polygons["vertex_attribute_indices"], strict=True):
        if group == -1:  # structural records of the JT dual mesh
            continue
        i = len(output)
        require(group >= 0 and len(poly) == len(attrs) == 3
                and mesh["triangles"][i//3] == [i, i+1, i+2])
        groups.append(group)
        for index, attribute in zip(poly, attrs):
            require(0 <= index < len(points) and 0 <= attribute < len(axes))
            used.add(index)
            shaded.add(attribute)
            p = tuple(x*1000 for x in points[index])
            v = vertices[len(output)]
            normal = vector(v["normal"])
            require(p == vector(v["position"]) and math.dist(axes[attribute], normal) < 1e-6)
            output.append((p, normal))
    require(len(output) == len(vertices) and len(used) == len(points) and len(shaded) == len(axes))
    return groups, output


def radial_patch(cylinder, samples):
    x, y, _ = vector(cylinder["origin"])
    radius = cylinder["radius"]
    return (0 < radius < 1e6 and all(
        abs(math.hypot(x-p[0], y-p[1])-radius) < 5e-5
        and math.dist(n, ((x-p[0])/radius, (y-p[1])/radius, 0)) < 2e-6
        for p, n in samples))


def check_cylinders(geometry, groups, vertices, slivers):
    """Verify whole inward cylinder patches, not just the narrow end facets."""
    def index(key):
        table = {r["id"]: r for r in geometry[key]}
        require(len(table) == len(geometry[key]))
        return table

    surfaces, loops, uses, edges, nodes, points = map(
        index, ("surfaces", "loops", "coedges", "edges", "vertices", "points"))
    candidates = []
    for face in geometry["faces"]:
        carrier = surfaces[face["surface"]]["geometry"]
        if (face["sense"] == "reversed" and carrier["kind"] == "solved"
                and carrier["value"]["kind"] == "cylinder"):
            cylinder = carrier["value"]
            if vector(cylinder["axis"]) == (0, 0, 1) and len(face["loops"]["loops"]) == 1:
                candidates.append((face, cylinder))
    used = set()
    for group in {groups[i] for i in slivers}:
        rows = [i for i, g in enumerate(groups) if g == group]
        tips = [{p for p, _ in vertices[3*i:3*i+3]} for i in rows if i in slivers]
        require(len(tips) == 2 and 4 <= len(rows) <= 512)
        patch = [v for i in rows for v in vertices[3*i:3*i+3]]
        # A thin chord across a cylindrical trim can have a poor facet
        # normal even when the saved corner normals are exactly radial.
        face, = (f for f, c in candidates if radial_patch(c, patch))
        require(face["id"] not in used)
        used.add(face["id"])
        loop = loops[face["loops"]["loops"][0]]
        refs = loop["boundary"]["coedges"]
        require(loop["face"] == face["id"] and loop["boundary"]["kind"] == "ring"
                and len(set(refs)) == len(refs) == 4
                and all(uses[r]["owner_loop"] == loop["id"] for r in refs))
        boundary = []
        for ref in refs:
            use = uses[ref]
            ends = edges[use["edge"]]["ends"]
            pair = ends["start"], ends["end"]
            boundary.append(pair if use["sense"] == "forward" else pair[::-1])
        corners = [start for start, _ in boundary]
        require(len(set(corners)) == 4 and [end for _, end in boundary] == corners[1:]+corners[:1])
        witnesses = set()
        for node in corners:
            p = vector(points[nodes[node]["point"]]["position"])
            q, = {q for q, _ in patch if math.dist(p, q) < 5e-5}
            witnesses.add(q)
        # The two exceptional tips must be disjoint, each containing
        # a different original trim vertex.
        require(len(witnesses) == 4 and tips[0].isdisjoint(tips[1])
                and all(tip & witnesses for tip in tips))


def grouped_area(groups, areas):
    """Corroborate the binary32 scene field in m², preserving order within each face."""
    def single(x):
        return unpack("<f", pack("<f", x))[0]

    total = 0.0
    for i in sorted(range(len(groups)), key=groups.__getitem__):
        total = single(total + single(areas[i]*1e-6))
    return total


def mesh(shape, vertices, groups, euler, geometry=None, boundary=None):
    count = len(vertices)//3
    require(4 <= count == len(groups) <= 30000 and shape["polygon_count_range"] == [count, count])
    cols = list(zip(*(p for p, _ in vertices)))
    bounds = [[op(c) for c in cols] for op in (min, max)]
    require(bounds == [[x*1000 for x in row] for row in shape["untransformed_bounds"]])
    lo, hi = bounds
    center = tuple((x+y)/2 for x, y in zip(lo, hi))
    scale = math.dist(lo, hi)/2
    require(1e-3 < scale < 1e6)
    if geometry is not None:
        # These larger scenes store binary32 metres. Scale in powers of
        # two from that unit, avoiding another arbitrary significand change.
        scale = 1000 * 2.0**round(math.log2(scale/1000))
    result = bytearray(f"formatlas-mesh-v4\n{count} {len(vertices)} detail mm {scale}\n".encode())
    edges, packed_edges = {}, {}
    matched, paths = boundary if boundary is not None else ({}, None)
    stations, packed_stations = {}, {}
    areas = []
    volume = 0.0
    slivers = {}
    for i in range(count):
        tri = vertices[3*i:3*i+3]
        a, b, c = (p for p, _ in tri)
        face = cross(sub(b, a), sub(c, a))
        size = math.hypot(*face)
        require(size > 0)
        alignment = min(dot(face, n) for _, n in tri)/size
        if alignment <= 0.9:
            require(geometry is not None and alignment > 0.65 and len(slivers) < 16
                    and size < 0.03*max(math.dist(a, b), math.dist(b, c), math.dist(c, a))**2
                    and all(dot(n, m) > 0.97 for _, n in tri for _, m in tri))
            slivers[i] = size/2
        areas.append(size/2)
        volume += dot(sub(a, center), face)/6
        packed = []
        for p, n in tri:
            record = pack("<6f", *(x/scale for x in sub(p, center)), *n)
            result.extend(record)
            packed.append(unpack("<6f", record))
            if p in matched:
                node = matched[p]
                stations[node] = seam_key(p)
                key = seam_key(tuple(x*scale for x in packed[-1][:3]))
                require(packed_stations.setdefault(node, key) == key)
        a, b, c = packed
        packed_face = cross(sub(b[:3], a[:3]), sub(c[:3], a[:3]))
        length = math.hypot(*packed_face)
        threshold = 0.65 if i in slivers else 0.9
        require(all(dot(packed_face, v[3:]) > threshold*length for v in packed))
        if i in slivers:
            require(dot(face, packed_face) > 0.999999*size*length)
        # Compare roundoff-level duplicates without editing either mesh.
        for table, points in ((edges, [p for p, _ in tri]),
                              (packed_edges, [tuple(x*scale for x in v[:3]) for v in packed])):
            keys = [seam_key(p) for p in points]
            for u, v in zip(keys, keys[1:]+keys[:1]):
                require(math.dist(u, v) > 1e-4 and (u, v) not in table)
                table[u, v] = i
    area = math.fsum(areas)
    if slivers:
        require(sum(slivers.values()) < 1e-5*area)
        check_cylinders(geometry, groups, vertices, slivers)
    declared = shape["area"]
    require(volume > 0 and declared > 0)
    if geometry is not None:
        # On large leading-cache scenes require both the wide area and
        # the face-ordered float sum. The latter must agree within two ULPs.
        ulp = 2.0**(math.frexp(declared)[1]-24)
        require(math.isclose(area, declared*1e6, rel_tol=2e-5)
                and abs(grouped_area(groups, areas)-declared) <= 2*ulp)
    else:
        require(math.isclose(area, declared*1e6, rel_tol=1e-5))
    require(closed(edges, groups, euler, stations, paths)
            == closed(packed_edges, groups, euler, packed_stations, paths, center))
    result.extend(pack(f"<{len(vertices)}I", *range(len(vertices))))
    return result


def check_report(report, document, native):
    decode = report["decode_report"]
    require(report["generator"].split("+")[0] == "cadmpeg 0.7.11"
            and report["ir_version"] == document["ir_version"] == "11"
            and report["command"] == "convert" and report["status"] == "ok"
            and not report["export"]["losses"] and not report["check_report"]["findings"]
            and not document["fragment"] and document["units"]["length"] == "millimeter"
            and decode["identity"] == document["source"]["identity"]
            and decode["identity"]["dialects"]["primary"] == {
                "dialect": "nx:splmsstr", "declared": {"splmsstr_version": "6"},
                "admission": {"kind": "admitted"}})
    links = sorted(native["segment_stream_links"], key=lambda x: x["stream_ordinal"])
    require(2 <= len(links) <= 64
            and [r["stream_ordinal"] for r in links] == list(range(len(links))))
    kinds = [r["stream_kind"] for r in links]
    cached = len(links)-2
    bindings = sorted(native["segment_body_bindings"], key=lambda x: x["stream_ordinal"])
    leading = kinds[0] == "plain"
    prefix = f"nx:s{cached if leading else 0}:"
    geometry = document["geometry"]
    require(all(e["carrier"]["curve"].startswith(prefix) for e in geometry["edges"]))
    if leading:
        require(cached >= 2 and kinds == ["plain"]*cached + ["partition", "deltas"]
                and [b["stream_role"] for b in bindings] == [14]*(cached-1) + [16, 19])
        # Unselected images can leave unused carriers, but not topology
        # or face supports from a different stream in the selected body.
        supports = {s["id"] for s in geometry["surfaces"] if s["id"].startswith(prefix)}
        require(all(row["id"].startswith(prefix)
                    for key in ("bodies", "regions", "shells", "faces", "loops", "coedges",
                                "edges", "vertices", "points") for row in geometry[key])
                and all(f["surface"] in supports for f in geometry["faces"]))
    else:
        require(kinds == ["partition", "deltas"] + ["plain"]*cached
                and all(b["stream_role"] in (5, 13) for b in bindings[1:]))
    bodies = [link for link in links if link["stream_kind"] != "deltas"]
    for row, link in zip(bindings, bodies, strict=True):
        require(row["stream_link"] == link["id"] and row["stream_kind"] == link["stream_kind"]
                and row["stream_ordinal"] == link["stream_ordinal"]
                and (row["stream_role"] == 19) == (link["stream_kind"] == "partition"))
    # Only the DisplayJT stream is selected. Never apply the unresolved
    # Parasolid deltas, feature history or plain cached-body images.
    census = withheld = 0
    for loss in decode["losses"]:
        tag = loss["code"]["value"]
        require(tag["namespace"] == "nx")
        code = tag["code"]
        if loss["severity"] == "info":
            require(code in ("carrier.analytic-census", "carrier.tessellation-census", "container.stream-opaque"))
            if code == "carrier.tessellation-census":
                require(loss["message"].startswith("Decoded 1 embedded JT display tessellation(s) "))
                census += 1
            continue
        require(loss["severity"] == "warning")
        if code == "history.plain-images-withheld":
            require(loss["message"] == f"Withheld {len(links)-2} body image(s) of plain cached-body streams "
                    "because the part also has partition-stream bodies and RMFastLoad membership selects no body. "
                    "The plain streams remain retained source records.")
            withheld += 1
        elif code == "topology.body-child-parts-assumed":
            # Never excuse this diagnostic on the corroborating partition.
            require(not leading and len(links) > 2 and tag["kind"] == "topology_not_transferred"
                    and loss["message"].startswith("parasolid#2 BODY "))
        else:
            require(code in ("deltas.selection-unresolved", "source.kernel-dialect-unverified",
                             "sketch.design-unprojected", "feature.suppression-unresolved",
                             "feature.native-kind-retained", "feature.construction-incomplete",
                             "feature.family-construction-unresolved", "history.name-merged-from-groups",
                             "history.stored-state-unread"))
    require(census == 1 and withheld == int(len(links) > 2))
    return leading


def decode(data, document, report):
    native = document["native"]["nx"]
    leading = check_report(report, document, native)
    model = document["model"]
    product, = model["product_definitions"]
    tess, = model["tessellations"]
    shape, source = shape_node(data, native)
    require(product["kind"] == "part" and not model["occurrences"] and not product["occurrences"]
            and not product["instance_bodies"] and not model["drawings"] and not model["presentation_layers"]
            and tess["of"] == {"kind": "display", "definition": product["id"]}
            and tess["source_object"] == {"format": "nx", "object_id": shape["id"], "instance_path": []})
    groups, vertices = corners(native, source, tess)
    euler, boundary = verify_body(document["geometry"], product, vertices, groups)
    return mesh(shape, vertices, groups, euler, document["geometry"] if leading else None, boundary)


def preview():
    with open("/input.prt", "rb") as stream:
        data = stream.read(16*MIB+1)
    require(len(data) <= 16*MIB and data.startswith(b"SPLMSSTR\x06"))
    doc, report = Path("part.cadir.json"), Path("report.json")
    subprocess.run(["/cadmpeg", "convert", "/input.prt", "--no-salvage", "--report", report, "-o", doc],
                   check=True, timeout=45, stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    require(doc.stat().st_size <= 64*MIB and report.stat().st_size <= 4*MIB)
    return decode(data, json.loads(doc.read_bytes()), json.loads(report.read_bytes()))
