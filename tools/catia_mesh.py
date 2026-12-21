"""Checked CATPart display packets, not a reconstruction of CATIA solids.

Layout reference: cadmpeg's CATIA specification §§3, 5 (CC BY 4.0).
See docs/catia.md. Only the single-3DRep, two-byte handle variant.
"""
import math
import re
import struct

from catia_visibility import check_visibility


def require(condition):
    if not condition:
        raise ValueError("Unsupported CATPart display layout")


def one(items):
    result, = items
    return result


def le(data, pos):
    return struct.unpack_from("<I", data, pos)[0]


def be(data, pos):
    return struct.unpack_from(">I", data, pos)[0]


MAGIC = b"V5_CFV2\0"
DELIMITER = b"\x10\x24\x04\xff\xff\0\0\0"
FRAME = b"\x04\xfd\xff\0\0\0\x01"
FBB = re.compile(rb"[\x30\xb0]\x04\x04\xff")


def streams(data):
    """Only contiguous, single-extent streams covering the data region once."""
    require(data.startswith(MAGIC) and data[16:56] == b"\xff" * 8 + bytes(32))
    offset, size = struct.unpack_from(">II", data, 8)
    require(64 < offset and offset + size == len(data) and 128 <= size <= 512 * 1024)
    d = data[offset:]
    require(d.startswith(b"CATIA_V5 CB0001\0") and d.endswith(b"CB__END\0")
            and be(d, size - 12) == size)
    entries = []
    previous = 0
    for marker in re.finditer(rb"\x00\x6a\x00\x00", d):
        pos = marker.start()
        require(len(entries) < 1024 and pos >= previous + 11 and d[pos-3:pos] == bytes(3))
        # UTF-16LE names include the NUL, then one padding byte. The
        # directory can have additional non-stream entries between them.
        starts = (i for i in range(max(previous, pos - 257), pos - 10)
                  if d[i] == pos - i - 3 and not d[i+1] and not any(d[i+3:pos-3:2]))
        start = one(starts)
        name = d[start+2:pos-3].decode("utf-16le")
        length = be(d, pos + 12)
        count, begin, physical, logical, at, reserved = struct.unpack_from(">6I", d, pos + 80)
        require(count == 1 and at == reserved == 0 and length == physical == logical > 0
                and 64 <= begin < begin + length <= offset)
        entries.append((begin, begin + length, name))
        previous = pos + 104
    require(previous + 12 == size)
    end = 64
    result = []
    for begin, stop, name in sorted(entries):
        require(begin == end)
        result.append((name, data[begin:stop]))
        end = stop
    require(end == offset)
    return result


def declared(outer, kind):
    """Resolve declaration -> metadata stream -> content, not a filename."""
    data = one(s for name, s in outer if name == "Data")
    pos = one(m.start() for m in re.finditer(kind + b"\0", data)
              if m.start() >= 40 and data[m.start()-32:m.start()-28] == b"\x01\0\x03\0"
              and data[m.start()-24:m.start()-16] == b"\x01\0\x6c\0\x02\0\0\0"
              and data[m.start()-8:m.start()-4] == b"\x02\0\x81\x20")
    classes = re.match(rb"[!-~]+\0[!-~]+\0+\x03\0\xf7\0\x03\0\0\0", data[pos:pos+256])
    require(classes)
    key = "%x_%x_%08x_%x" % struct.unpack_from(">4I", data, pos + classes.end())
    meta = one(s for name, s in outer if name == key)
    require(be(meta, 0) == len(meta) and be(meta, 8) == 3)
    values = []
    p = 12
    for _ in range(3):
        length, _, tag, n = struct.unpack_from(">IIHI", meta, p)
        require(tag == 2 and length == n + 14 and 2 <= n <= 256 and p + length <= len(meta))
        value = meta[p+14:p+length].decode("utf-16be")
        require(value.endswith("\0"))
        values.append(value[:-1])
        p += length
    require(p == len(meta) and values[:2] == ["\x03CATPropertySets", "\x03CATStorageProperty"]
            and values[2].startswith("Cont_"))
    return one(s for name, s in outer if name == values[2])


def representation(data):
    outer = streams(data)
    require(data.count(MAGIC) == 2)
    inner = streams(one(s for name, s in outer if name.startswith("Cont_") and s.startswith(MAGIC)))
    main = one(s for name, s in inner if name == "MainDataStream" and len(s) > 64)
    surf = one(s for name, s in inner if name == "SurfacicReps")
    require(len(main) <= 2 * 1024 * 1024 and surf[0] == 255 and le(surf, 1) == len(surf)
            and surf[12:14] == b"\x53\0")
    # Three auxiliary references and one shape. Do not select by order
    # alone: each allocation must agree with the visible body roster.
    seen = declared(outer, b"CATSeeBodyCont")
    require(len(seen) == 36 and le(seen, 0) == 4 and seen[20:] == bytes(16))
    slots = struct.unpack_from("<4I", seen, 4)
    require(0 not in slots and len(set(slots)) == 4)
    require(main.startswith(b"\xa3\xff") and le(main, 2) == len(main) - 2)

    def group(pos, prefix, children):
        require(main.startswith(prefix + FRAME, pos))
        h = pos + len(prefix)
        require(main[h+32:h+38] == b"\xff\x03\x01\0\0\xff"
                and le(main, h + 38) == children)
        return h + 42, le(main, h + 28)

    pos, root = group(6, b"\0\0\x05", 5)
    for slot in slots[:3]:
        pos, _ = group(pos, b"\0\x62\0\0\x04", 1)
        require(main.startswith(b"\0\x64\xff\x9a\xff\xff\xff\0\0\x04" + FRAME, pos)
                and le(main, pos + 38) == slot)
        pos += 103
    pos, body = group(pos, b"\0\x62\0\0\x04", 1)
    pos, feature = group(pos, b"\0\x62\0\x30\x04", 1)
    require(main.startswith(b"\0\x95\xff", pos))
    end = pos + 3 + le(main, pos + 3)
    h = pos + 10
    require(main.startswith(b"\0\x30\x04" + FRAME, pos + 7)
            and le(main, h + 28) == slots[-1] and h + 32 < end)
    # The final node is an empty hidden group, never another shape.
    require(end + 51 == len(main) and main.startswith(b"\0\x62\0\0\x14\x04\xff\xff\xff\xff\xff", end)
            and main[end+37:] == b"\xff\x03\0\0\0\xff" + bytes(6) + b"\x80\x3f")
    check_visibility(declared(outer, b"CATPrtCont"), [root, body, feature])
    return main[h+32:end], surf


def positions(rep):
    require(rep.startswith(b"\xff\xff\x02\0\x01\xff") and rep[10] == 255
            and rep[15:19] == bytes(4))
    n = le(rep, 6)
    require(4 <= n <= 65535 and le(rep, 11) == n)
    p = 19 + (n + 3) // 4
    require(rep[p] == 255)
    stop = p + 5 + 4 * le(rep, p + 1)
    require(stop < len(rep))
    points = []
    previous = (0., 0., 0.)
    p += 5
    for i in range(n):
        control = (rep[19+i//4] >> (2 * (i % 4))) & 3
        keep = (0, 3, 2, 1)[control]
        point = previous[:keep] + struct.unpack_from(f"<{3-keep}f", rep, p)
        require(all(abs(x) <= 1e6 for x in point))
        p += 4 * (3 - keep)
        points.append(point)
        previous = point
    require(p == stop)
    return points, stop


def packet(rep, pos, wide):
    require(rep[pos] == 1 and 0x41 <= rep[pos+1] <= 0x4f)
    flags = rep[pos+1]
    pos += 2

    def count():
        nonlocal pos
        small = rep[pos]
        pos += 1
        if small != 255:
            return small
        pos += 4
        return le(rep, pos - 4)

    single, strips, fans = (count() if flags & bit else 0 for bit in (1, 2, 4))
    require(rep[pos] == 255)
    handles = le(rep, pos + 1)
    require(3 <= handles <= 100_000 and 3 * (single + strips + fans) <= handles)
    pos += 5
    normal = None
    if flags & 8:
        normal = struct.unpack_from("<3f", rep, pos)
        require(abs(sum(x*x for x in normal) - 1) < 1e-6)
        pos += 12
    n = strips + fans
    if flags == 0x42 and strips == 2 and sum(rep[pos:pos+2]) == handles:
        lengths = rep[pos:pos+2]
        pos += 2
    elif wide:
        lengths = struct.unpack_from(f">{n}H", rep, pos)
        pos += 2*n
    else:
        lengths = [count() for _ in range(n)]
    require(all(k >= 3 for k in lengths) and 3*single + sum(lengths) == handles)
    ids = struct.unpack_from(f">{handles}H", rep, pos)
    triangles = [ids[i:i+3] for i in range(0, 3*single, 3)]
    p = 3*single
    for i, size in enumerate(lengths):
        for j in range(p, p+size-2):
            if i < strips:
                odd = (j-p) % 2
                triangles.append((ids[j+odd], ids[j+1-odd], ids[j+2]))
            else:
                triangles.append((ids[p], ids[j+1], ids[j+2]))
        p += size
    return pos + 2*handles, triangles, normal


def trim_faces(rep, start):
    # This variant declares one short count immediately before the chain.
    marker = one(m.start() for m in re.finditer(rb"\0\x04\x02\x0a", rep) if m.start() >= start)
    n = rep[marker+4]
    require(4 <= n < 255)
    rows = [m.start() for m in FBB.finditer(rep)]
    require(len(rows) == n and rows[-1] == rows[0] + 8*(n-1))
    candidates = []
    for wide in (False, True):
        pos = marker + 5
        faces = []
        total = 0
        try:
            for _ in rows:
                pos, triangles, normal = packet(rep, pos, wide)
                total += len(triangles)
                require(total <= 100_000 and pos <= rows[0])
                faces.append((triangles, normal))
            if pos == rows[0] and faces not in candidates:
                candidates.append(faces)
        except (ValueError, IndexError, struct.error):
            continue
    return one(candidates), rows[-1] + 8


def check_face(surf, pos, cells, frame, points):
    """Match the saved display against the parallel analytic face roster."""
    length, zero, marker, kind = struct.unpack_from("4B", surf, pos+4)
    require(zero == 0 and marker == 0x33 and length == {0x32: 2, 0x33: 26, 0x34: 26}.get(kind))
    bounds = pos + 6 + length
    box = struct.unpack_from("<10f", surf, bounds)
    require(surf[bounds+40] in (1, 255) and all(math.isfinite(x) for x in box)
            and min(box[3:6]) >= 0 and box[9] > 0)
    tolerance = 2e-6 * math.hypot(*box[3:6])
    require(tolerance > 0)
    samples = {points[i] for triangle in cells for i in triangle}
    for xyz, center, half in zip(zip(*samples), box[:3], box[3:6]):
        require(abs(min(xyz) - (center-half)) <= tolerance
                and abs(max(xyz) - (center+half)) <= tolerance)
    require(all(math.dist(p, box[6:9]) <= box[9] + tolerance for p in samples))
    if kind == 0x32:
        require(frame is not None)
        require(all(abs(dot(subtract(p, box[6:9]), frame)) <= tolerance for p in samples))
    else:
        origin_x, origin_y, origin_z, x, y, value = struct.unpack_from(">6f", surf, pos+8)
        require(x*x + y*y <= 1.0001 and math.isfinite(value) and value != 0)
        axis = (x, y, math.copysign(math.sqrt(max(0, 1-x*x-y*y)), value))
        for p in samples:
            r = subtract(p, (origin_x, origin_y, origin_z))
            radius = math.hypot(*cross_product(r, axis))
            if kind == 0x33:
                error = radius - abs(value)
            else:
                require(abs(value) < math.pi/2)
                error = radius*math.cos(value) - dot(r, axis)*math.sin(abs(value))
            require(abs(error) <= tolerance)
    return bounds + 41


def edge_support(surf, pos, line, boundaries, circles):
    """Each native edge lists the two faces sharing its display segments."""
    require(surf[pos] == 0x60 and le(surf, pos + 1) != 0)
    kind = struct.unpack_from("<H", surf, pos+5)[0]
    pos += 7
    if kind:
        require(kind in (2, 18) and surf[pos:pos+2] == (b"\x33\x36" if kind == 2 else b"\x33\x37"))
        pos += 2
        if kind == 18:
            circle = struct.unpack_from(">4f", surf, pos)
            tolerance = max(1e-6, circle[3]*1e-6)
            require(math.isfinite(circle[3]) and circle[3] > 0 and all(
                abs(math.dist(p, circle[:3]) - circle[3]) <= tolerance for p in line))
            for a, b in zip(line, line[1:]):
                circles[tuple(sorted((a, b)))] = circle[:3], circle[3]
            pos += 16
    left, right = surf[pos], surf[pos+1]
    require(left != right)
    for a, b in zip(line, line[1:]):
        require({boundaries.pop((a, b)), boundaries.pop((b, a))} == {left, right})
    return pos + 2


def check_edges(rep, pos, points, boundaries, surf, support):
    """Match both directed uses of every polyline and its original endpoints."""
    endpoints = set()
    circles = {}
    tags = set()
    for kind in (1, 2):
        require(rep.startswith(bytes([1, kind]), pos))
        n = rep[pos+2]
        require(0 < n < 255)
        pos += 3
        for _ in range(n):
            require(rep[pos] == 2)
            size = rep[pos+1]
            require(size >= 2)
            ids = struct.unpack_from(f">{size}H", rep, pos+2)
            pos += 2 + size*2
            line = [points[i] for i in ids]
            endpoints.update([line[0], line[-1]])
            tag = le(surf, support+1)
            require(tag not in tags)
            tags.add(tag)
            support = edge_support(surf, support, line, boundaries, circles)
        require(rep.startswith(DELIMITER, pos))
        pos += len(DELIMITER)
    require(not boundaries and rep.startswith(b"\x01\x06", pos)
            and rep[pos+2] == len(endpoints) < 255)
    pos += 3
    previous = 0
    for _ in range(len(endpoints)):
        require(surf[support] == 0x54 and surf[support+5:support+7] == bytes(2)
                and le(surf, support+1) > previous)
        previous = le(surf, support+1)
        support += 7
        require(rep.startswith(b"\x05\x08\x01", pos))
        endpoints.remove(struct.unpack_from("<3f", rep, pos+3))
        pos += 15
    require(rep[pos:] == DELIMITER + b"\0" and support == len(surf))
    return circles


def subtract(a, b):
    return tuple(x-y for x, y in zip(a, b))


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross_product(u, v):
    return tuple(u[i-2]*v[i-1] - u[i-1]*v[i-2] for i in range(3))


def unit(v):
    size = math.hypot(*v)
    return tuple(x/size for x in v) if size else None


class Revolution:
    """A verified cylinder or cone in the saved coordinate frame."""

    def __init__(self, surf, pos):
        self.origin = struct.unpack_from(">3f", surf, pos+8)
        x, y, value = struct.unpack_from(">3f", surf, pos+20)
        self.axis = unit((x, y, math.copysign(math.sqrt(max(0, 1-x*x-y*y)), value)))
        self.radius = abs(value) if surf[pos+7] == 0x33 else None
        self.angle = 0 if self.radius else abs(value)
        self.sign = 1 if surf[pos+72] == 1 else -1

    def radial(self, p):
        return unit(cross_product(self.axis, cross_product(subtract(p, self.origin), self.axis)))

    def normal(self, p):
        radial = self.radial(p)
        if not radial:  # cone apex: no unique normal
            return None
        return tuple(self.sign * (r*math.cos(self.angle) - z*math.sin(self.angle))
                     for r, z in zip(radial, self.axis))

    def midpoint(self, a, b):
        u, v = self.radial(a), self.radial(b)
        if not u or not v or not 0.5 <= dot(u, v) < math.cos(math.radians(2)):
            return None
        mid = tuple((x+y)/2 for x, y in zip(a, b))
        height = dot(subtract(mid, self.origin), self.axis)
        radius = self.radius or height*math.tan(self.angle)
        direction = self.radial(mid)
        if not direction or radius <= 0:
            return None
        return tuple(o + z*height + r*radius
                     for o, z, r in zip(self.origin, self.axis, direction))


def area_vector(a, b, c):
    return cross_product(subtract(b, a), subtract(c, a))


def safe_split(a, b, c, p, surface):
    # A growing rim can overtake a thin triangle or cross a hole.
    reference = unit(area_vector(a, b, c))
    for x, y in ((a, p), (p, b)):
        n = unit(area_vector(x, y, c))
        if not n or dot(reference, n) <= 0:
            return False
        if surface:
            if any(dot(surface.normal(q) or n, n) < 0.25 for q in (x, y, c)):
                return False
        elif dot(reference, n) < 0.99999:
            return False
    return True


def refine(triangles, surfaces, circles):
    """Split both sides together. Never change a straight or unknown trim."""
    if not any(surfaces):
        return triangles
    pairs = {}

    def add(a, b, c, face):
        pairs[a, b] = c, face
        pairs[b, c] = a, face
        pairs[c, a] = b, face

    for a, b, c, face in triangles:
        add(a, b, c, face)
    for level in range(7):
        # Shorten interior diagonals on planar caps so thin annular
        # shoulders can follow both rims without folding across a trim.
        flipped = False
        for a, b in list(pairs):
            if a > b or (a, b) not in pairs:
                continue
            c, left = pairs[a, b]
            d, right = pairs[b, a]
            if left != right or surfaces[left] or (c, d) in pairs:
                continue
            if math.dist(c, d) >= math.dist(a, b)*0.99999:
                continue
            n = area_vector(a, b, c)
            if dot(n, area_vector(c, d, b)) <= 0 or dot(n, area_vector(d, c, a)) <= 0:
                continue
            del pairs[a, b], pairs[b, a]
            add(c, d, b, left)
            add(d, c, a, left)
            flipped = True
        before = len(pairs)
        for a, b in list(pairs):
            if a > b or len(pairs) + 6 > 300_000:
                continue
            c, left = pairs[a, b]
            d, right = pairs[b, a]
            surface = surfaces[left] or surfaces[right]
            if not surface:
                continue
            circle = circles.get((a, b))
            if not circle and (left != right or level >= 4):
                continue
            p = surface.midpoint(a, b)
            if p is None:
                continue
            if circle:
                center, radius = circle
                tolerance = max(1e-6, radius*1e-6)
                if abs(math.dist(p, center) - radius) > tolerance:
                    continue
                if abs(dot(subtract(p, center), surface.axis)) > tolerance:
                    continue
                if surfaces[left] and surfaces[right]:
                    other = surfaces[right].midpoint(a, b)
                    if not other or math.dist(other, p) > tolerance:
                        continue
            if (not safe_split(a, b, c, p, surfaces[left])
                    or not safe_split(b, a, d, p, surfaces[right])
                    or any((p, q) in pairs for q in (a, b, c, d))):
                continue
            del pairs[a, b], pairs[b, a]
            add(a, p, c, left)
            add(p, b, c, left)
            add(b, p, d, right)
            add(p, a, d, right)
            if circle:
                circles[tuple(sorted((a, p)))] = circles[tuple(sorted((p, b)))] = circle
        if before == len(pairs) and not flipped:
            break
    return [(a, b, c, face) for (a, b), (c, face) in pairs.items() if a < b and a < c]


def mesh(rep, surf):
    points, start = positions(rep)
    faces, pos = trim_faces(rep, start)
    used = set()
    edges = {}
    triangles = []
    surfaces = []
    boundaries = {}
    support = 14
    previous = 0
    for face, (cells, frame) in enumerate(faces):
        require(le(surf, support) > previous)
        previous = le(surf, support)
        next_face = check_face(surf, support, cells, frame, points)
        surfaces.append(None if surf[support+7] == 0x32 else Revolution(surf, support))
        support = next_face
        local = set()
        for ids in cells:
            a, b, c = (points[i] for i in ids)
            used.update(ids)
            u, v = subtract(b, a), subtract(c, a)
            cross = cross_product(u, v)
            require(math.hypot(*cross) > 0 and (frame is None or dot(frame, cross) > 0))
            for edge in ((a, b), (b, c), (c, a)):
                require(edge not in edges)
                edges[edge] = len(triangles)
                local.add(edge)
            triangles.append((a, b, c, face))
        boundaries.update({(x, y): face for x, y in local if (y, x) not in local})
    require(len(used) == len(points))
    circles = check_edges(rep, pos, points, boundaries, surf, support)
    # No missing, detached or multiply-covered surfaces.
    reached = set()
    pending = [0]
    while pending:
        i = pending.pop()
        if i not in reached:
            reached.add(i)
            a, b, c, _ = triangles[i]
            pending.extend(edges[e] for e in ((b, a), (c, b), (a, c)))
    require(len(reached) == len(triangles))

    center = tuple((min(axis) + max(axis)) / 2 for axis in zip(*points))
    require(math.fsum(dot(subtract(a, center), area_vector(a, b, c))
                      for a, b, c, _ in triangles) > 0)
    triangles = refine(triangles, surfaces, circles)
    scale = math.hypot(*(max(axis) - min(axis) for axis in zip(*points))) / 2
    require(1e-6 <= scale <= 1e6)
    count = 3 * len(triangles)
    output = bytearray(f"formatlas-mesh-v4\n{len(triangles)} {count} detail mm {scale}\n".encode())
    for a, b, c, face in triangles:
        flat = unit(area_vector(a, b, c))
        surface = surfaces[face]
        for p in (a, b, c):
            normal = (surface.normal(p) if surface else None) or flat
            require(dot(normal, flat) > 0)
            output.extend(struct.pack("<6f", *(x/scale for x in subtract(p, center)), *normal))
    output.extend(struct.pack(f"<{count}I", *range(count)))
    return output


def preview(data):
    return mesh(*representation(data))
