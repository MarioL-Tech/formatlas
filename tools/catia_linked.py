"""Cross-check a V5R21 direct Solid against its saved, face-labelled display."""
from collections import Counter, defaultdict
import math
import struct

from catia_cgm import Shell, _float, references, require
from catia_trim import check_trim


def basis(data):
    """The six low flag bits omit zero components of the two basis vectors."""
    mask = data[24] & 63
    count = 6-mask.bit_count()
    values = iter(struct.unpack_from(f"<{count}d", data, 25))
    a, b, c, d, e, f = [0. if mask & (1 << i) else next(values) for i in range(6)]
    require(abs(math.hypot(a, b, c)-1) < 1e-14 and abs(math.hypot(d, e, f)-1) < 1e-14
            and abs(a*d+b*e+c*f) < 1e-14)
    return (a, b, c), (d, e, f), (b*f-c*e, c*d-a*f, a*e-b*d), 25+8*count


def signed_word(value):
    word = int(_float(value)*32767)
    for _ in range(3):
        word = int(_float(word*_float(1/32767))*32767)
    return word


class LinkedSolid(Shell):
    faces, edges, vertex_count, loop_count, max_loops = 17, 37, 24, 19, 2
    bottom_exception = False
    supports = {18: 20, 2: 16, 0: 1}
    curve_count = 80
    record_count = 511
    kinds = {6: 74, 24: 66, 94: 37, 37: 37, 93: 24, 5: 24, 98: 19, 95: 17,
             40: 9, 32: 8, 39: 7, 25: 6, 41: 2, 42: 2, 101: 1, 96: 1, 97: 1}

    def __init__(self, data, allocations, slot):
        super().__init__(data, allocations, slot)
        require(slot == 191 and len(self.records) == self.record_count
                and [k for k, (_, t, _) in self.records.items() if t == 91] == [3, 41, 79, 121, slot])
        require(Counter((flag, t) for k, (flag, t, _) in self.records.items() if k >= slot) ==
                {(3, t): n for t, n in self.kinds.items()} | {(19, 91): 1})
        self.roster = list(self.senses)
        require(min(self.roster + list(self.carriers.values()) + list(self.incidence)) > slot)
        self.paths = {}
        self.frames = {}
        self.trimmed = defaultdict(dict)
        self.loop_bits = []
        for face, carrier in self.carriers.items():
            (_, *loops), _ = references(face, self.record(face, 95))
            for loop in loops:
                require(loop > slot)
                ids, tail = references(loop, self.record(loop, 98), limit=self.loop_limit)
                bits = int.from_bytes(tail[2:-2], "little")
                uses = list(zip(ids[:-1:2], ids[1::2]))
                require(bits >> (3*len(uses)) == 0)
                self.loop_bits.append((face, uses, bits))
                for curve, edge in uses:
                    require(curve > slot and references(curve, self.records[curve][2], 1)[0] == [carrier])
                    self.trimmed[edge][face] = curve

    def check_bounds(self, points):
        x, _, _ = zip(*points)
        require(self.bounds[0] == (_float(min(x)-.1), _float(max(x)+.1)))
        for coords, (lo, hi) in zip(zip(*points), self.bounds):
            require(.09999 <= min(coords)-lo < .25 and .09999 <= hi-max(coords) < .25
                    and abs(lo+hi-min(coords)-max(coords)) < 1e-6)

    def face(self, tag, frame, surface, samples, sense):
        i = len(self.frames)
        require(tag == self.roster[i] and self.senses[tag] == sense)
        carrier = self.carriers[tag]
        kind = (40, 40, 39, 39, 39, 39, 39, 39, 40, 40, 41, 41, 39, 40, 40, 42, 42)[i]
        data = self.record(carrier, kind)
        origin = struct.unpack_from("<3d", data)
        require(carrier not in self.frames and all(abs(x) < 1000 for x in origin))
        if kind == 39:
            u, v, axis, end = basis(data)
            require(data[24] >= 192 and end == len(data) and surface is None
                    and frame == tuple(_float(sense*x) for x in axis))
            for point in samples:
                require(abs(sum((p-o)*n for p, o, n in zip(point, origin, axis))) < 5e-8)
            self.frames[carrier] = (origin, u, v)
            return
        require(frame is None and surface.sign == sense and origin[1:] == (0., 0.))
        x = origin[0]
        if kind == 42:
            values = struct.unpack("<19d", data)
            radius, a, b, low, high, scale, phase = values[12:]
            require(.01 < radius < 100 and values[3:12] == (radius, 0, 0, 0, radius, 0, 0, 0, radius)
                    and (a, b) == ((1.5*math.pi, math.tau) if i == 15 else (0., math.pi/2))
                    and (low, high, scale) == (-math.pi/2, math.pi/2, radius)
                    and abs(phase - (a-math.pi*.75)*radius) < 1e-12
                    and surface.origin == (_float(x), 0., 0.) and surface.radius == _float(radius))
            self.frames[carrier] = (x, radius, a, b)
            return

        require(surface.axis == (-1., 0., 0.))
        start = math.pi if i in (0, 8, 10, 13) else 0.
        if kind == 40:
            u, v, axis, end = basis(data)
            radius, lo, hi, low, high, code, phase = struct.unpack("<5dBd", data[end:])
            require(data[24] == 9 and axis == surface.axis and u[1] == 1 and v[2] == -1
                    and abs(u[2]) < 1e-14 and u[2] == v[1] and .01 < radius < 100
                    and (lo, hi) == (radius*start, radius*(start+math.pi))
                    and (low, high, code) == (-1e7, 1e7, 3)
                    and abs(phase-radius*(start-math.pi/2)) < 1e-12
                    and surface.origin == (_float(x), 0., 0.) and surface.radius == _float(radius))
            self.frames[carrier] = (origin, radius, u, v, lo, hi)
        else:
            values = struct.unpack("<23d", data)
            angle, radius, lo, hi, lower, upper, scale, factor, shift, a, b = values[12:]
            skew = values[5]
            require(abs(skew) < 1e-14 and values[3:12] == (0, 1, skew, 0, skew, -1, -1, 0, 0)
                    and abs(angle-math.pi/3) < 1e-14 and .01 < radius < 100
                    and (lo, hi) == (start, start+math.pi)
                    and abs(lower+radius/math.cos(angle)) < 1e-12
                    and (upper, scale, factor, shift) == (1e6, 100, 1, 0)
                    and (a, b) == (lo-math.pi/2, hi+math.pi/2)
                    and surface.origin == (_float(x+radius*math.tan(angle)), 0., 0.)
                    and surface.angle == _float(math.pi/2-angle))
            self.frames[carrier] = (x, radius, angle, scale, lo, hi)
        require(all(p[2] >= -1e-12 if start else p[2] <= 1e-12 for p in samples))

    def normals(self, face, surface, cells, points, tags, normals):
        ids = {i for tri in cells for i in tri}
        require(max(ids) < len(normals))
        expected = {}
        if self.records[self.carriers[face]][1] == 42:
            # Recover exact grid directions before quantizing. Inverting
            # rounded coordinates changes minor words near the poles.
            x, radius, lo, hi = self.frames[self.carriers[face]]
            require(len(ids) == 99)
            for h in range(8):
                lon = lo+(hi-lo)*h/7 if lo else hi-(hi-lo)*h/7
                for j in (range(1, 13) if h else range(15)):
                    lat = -math.pi/2 + math.pi*j/(13 if h else 14)
                    n = math.cos(lon)*math.cos(lat), math.sin(lon)*math.cos(lat), math.sin(lat)
                    p = tuple(_float(o+radius*w) for o, w in zip((x, 0., 0.), n))
                    index, = (i for i in ids if math.dist(p, points[i]) < 1e-12)
                    expected[index] = n
            require(expected.keys() == ids)
        for i in ids:
            n = expected[i] if expected else surface.normal(points[i])
            require(n)
            d = max(range(3), key=lambda k: (abs(n[k]), k))
            minor = [k for k in range(3) if k != d]
            axial = all(abs(n[k]) < 1e-10 for k in minor)
            require(tags[i] == 2*d + int(n[d] < 0) + 6*axial
                    and all(normals[i][k] == signed_word(n[k])/32767 for k in minor))

    def polyline(self, edge, line, left, surf, start, group):
        require(edge in self.incidence and edge not in self.paths and 2 <= len(line) <= 21)
        support = struct.unpack_from("<H", surf, start+5)[0]
        types = sorted(self.incidence[edge].values())
        require(group == (2 if edge in (198, 293, 400, 424, 444, 457, 508, 526, 571) else 1))
        if support == 18:
            circle = struct.unpack_from(">4f", surf, start+9)
        else:
            require((support == 2 and types == [24, 24] and len(line) <= 3) or
                    (support == 0 and edge == 357 and len(line) == 18 and types == [24, 32]))
            circle = None
        self.paths[edge] = (line, self.roster[left], circle)

    def curve(self, key):
        kind = self.records[key][1]
        (carrier,), data = references(key, self.record(key, kind), 1)
        if kind == 25:
            x, y, radius, lo, hi, flag, phase = struct.unpack("<5dBd", data)
            require(self.records[carrier][1] == 39 and flag == 1 and .01 < radius < 100
                    and abs(phase-((lo+hi)/2-math.pi*radius)) < 1e-10)
            def uv(t):
                return x+radius*math.cos(t/radius), y+radius*math.sin(t/radius)
        else:
            require(kind == 24 and data[1] == 0)
            if data[0] == 0:
                x, y, dx, dy, lo, hi = struct.unpack("<6d", data[2:])
                require(abs(math.hypot(dx, dy)-1) < 1e-12)
            else:
                require(data[0] in (1, 2))
                offset, lo, hi = struct.unpack("<3d", data[2:])
                x, y, dx, dy = (offset, 0, 0, 1) if data[0] == 1 else (0, offset, 1, 0)
            def uv(t):
                return x+dx*t, y+dy*t
        require(-1e6 <= lo < hi <= 1e6)
        surface = self.records[carrier][1]
        frame = self.frames[carrier]
        if surface == 40:
            base, cylinder_radius, axis_u, axis_v, lower, upper = frame
            axis = basis(self.record(carrier, 40))[2]

        def lift(t):
            u, v = uv(t)
            if surface == 39:
                origin, first, second = frame
                return tuple(o+u*a+v*b for o, a, b in zip(origin, first, second))
            if surface == 40:
                require(lower-1e-10 <= u <= upper+1e-10)
                a, b = math.cos(u/cylinder_radius), math.sin(u/cylinder_radius)
                return tuple(o+cylinder_radius*(a*f+b*s)+v*w for o, f, s, w in zip(base, axis_u, axis_v, axis))
            if surface == 41:
                x, radius, angle, scale, start, end = frame
                r = radius+v*math.cos(angle)
                require(r > 0 and start-1e-10 <= u/scale <= end+1e-10)
                return x-v*math.sin(angle), r*math.cos(u/scale), -r*math.sin(u/scale)
            x, r, start, end = frame
            a, b = u/r, v/r
            require(start-1e-10 <= a <= end+1e-10 and abs(b) <= math.pi/2+1e-10)
            return x+r*math.cos(a)*math.cos(b), r*math.sin(a)*math.cos(b), r*math.sin(b)

        return (lo, hi), lift, carrier

    def joint_records(self, edge, a, b):
        (joint, *curves), first = references(a, self.record(a, 6))
        other, last = references(b, self.record(b, 6))
        ids, data = references(joint, self.record(joint, 37))
        require(ids == curves and other == [joint, *ids] and len(ids) in (2, 3)
                and min(joint, *ids) > 191
                and set(ids[-2:]) == set(self.trimmed[edge].values()))
        return joint, ids, data, first, last

    def joint(self, edge, a, b, line):
        joint, ids, data, first, last = self.joint_records(edge, a, b)
        if len(ids) == 3:
            # Cylinder seams also retain a third, coincident chart.
            (base,), _ = references(ids[0], self.record(ids[0], 24), 1)
            (copy,), _ = references(ids[2], self.record(ids[2], 24), 1)
            require(base > 191 and base not in self.carriers.values()
                    and self.record(base, 40) == self.record(copy, 40))
            self.frames[base] = self.frames[copy]
        ranges, lifts, carriers = zip(*(self.curve(c) for c in ids if self.records[c][1] != 32))
        lo, hi = ranges[0]
        ends = [(lo, hi)]
        if len(ranges) == 1:
            require(len(ids) == 2 and self.records[ids[1]][1] == 32)
            (plane,), raw = references(ids[1], self.record(ids[1], 32), 1)
            origin, u, v = self.frames[plane]
            require(math.dist(u, (0, 1, 0)) < 1e-12 and math.dist(v, (0, 0, 1)) < 1e-12)
            tolerance = struct.unpack_from("<d", data, 19)[0]
            require(0 < tolerance < 2e-5 and self.records[carriers[0]][1] in (40, 41)
                    and self.records[plane][1] == 39)
            x, radius, *_ = self.frames[carriers[0]]
            if self.records[carriers[0]][1] == 41:
                radius -= (origin[0]-x)/math.tan(self.frames[carriers[0]][2])
            else:
                x = x[0]
            sign = 1 if line[0][1] < 0 else -1
            require(.01 < radius < 100 and all(abs(p[0]-origin[0]) < 5e-7
                    and abs(math.hypot(*p[1:])-radius) < 2e-7 for p in line))
            require(all(p[0] == _float(origin[0]) and sign*p[2] > 0 for p in line[1:-1]))
            end, span, segment = check_trim(raw, origin[1:], radius, sign, tolerance)
            require(data == struct.pack("<3B5dB7d", 10, 5, 0, lo, hi, tolerance, 0, end, 130,
                                        lo, hi, 0, end, lo, hi, tolerance))
            ends.append((0., span))
        else:
            require(len(ranges) == len(ids))
            segment = 1
            m, offset = affine(data, ranges)
            x, y = ranges[1]
            for t, target in zip((x, y), (lo, hi) if m > 0 else (hi, lo)):
                require(abs(m*t+offset-target) <= 16*math.ulp(max(1, abs(target), abs(offset), abs(m*t))))
            ends.append((x, y) if m > 0 else (y, x))
            ends.extend(ranges[2:])
        for i, payload in enumerate((first, last)):
            require(payload == b"".join(struct.pack("<dI", pair[i], segment if i and j == 2 else 1)
                                        for j, pair in enumerate([ends[0], *ends])))
        check_path(line, lifts, ends, self.paths[edge][2])
        return joint, {c: start < end for c, (start, end) in zip(ids, ends)}

    def check_edges(self, faces, edges, vertices):
        require(faces == self.roster and edges.keys() == self.incidence.keys()
                and len(vertices) == self.vertex_count
                and Counter(entry[4] for entry in edges.values()) == self.supports)
        corners = defaultdict(list)
        joints, curves = set(), set()
        senses = {}
        for edge, (left, right, *_) in edges.items():
            require({faces[left], faces[right]} == self.incidence[edge].keys())
            (u, w, a, b), tail = references(edge, self.record(edge, 94), 4)
            line, side, _ = self.paths[edge]
            require(tail == b"!" and min(u, w, a, b) > 191 and u != w
                    and {vertices[u], vertices[w]} == {line[0], line[-1]})
            if vertices[u] != line[0]:
                line = line[::-1]
                side, = self.incidence[edge].keys()-{side}
            joint, increasing = self.joint(edge, a, b, line)
            joints.add(joint)
            curves.update(increasing)
            senses[edge] = u, w, side, increasing
            corners[u].append(a)
            corners[w].append(b)
        require(len(joints) == self.edges and len(curves) == self.curve_count and corners.keys() == vertices.keys()
                and len({p for uses in corners.values() for p in uses}) == 2*self.edges)
        for vertex, uses in corners.items():
            (corner,), tail = references(vertex, self.record(vertex, 93), 1)
            require(corner > 191 and tail == b"\0"
                    and references(corner, self.record(corner, 5)) == (sorted(uses), b""))
        for face, uses, bits in self.loop_bits:
            chain = []
            for i, (curve, edge) in enumerate(uses):
                u, w, side, increasing = senses[edge]
                direct = face == side
                along = direct == (self.senses[face] > 0)
                positive = increasing[curve]
                require((bits >> (3*i)) & 7 == direct + 2*positive + 4*(positive == along))
                chain.append((u, w) if along else (w, u))
            require(all(previous[1] == current[0] for previous, current in zip(chain[-1:]+chain[:-1], chain)))


def affine(data, ranges):
    lo, hi = ranges[0]
    x, y = ranges[1]
    if len(ranges) == 2:
        require(data[:3] == b"\x0a\3\0")
        a, b, tol, c, d, m, offset, u, v, t = struct.unpack("<10d", data[3:])
        require((u, v, t) == (a, b, tol))
    else:
        require(ranges[2] == ranges[0] and data[1:4] == b"\x82\3\0")
        a, b, tol, c, d, m, offset = struct.unpack_from("<7d", data, 4)
        require(data[60:134] == struct.pack("<H9d", 3, lo, hi, 0, lo, hi, 1, 0, lo, hi)
                and ((data[0] == 3 and tol == 0 and len(data) == 134)
                     or (data[0] == 2 and data[134:] == struct.pack("<d", 2*tol))))
    require((a, b, c, d) == (lo, hi, x, y) and 0 <= tol < 2e-9 and 0 < abs(m) < 51)
    return m, offset


def check_path(line, lifts, ends, circle, *, agreement=1.1e-9):
    """Compare the original samples in order, never resample the display."""
    def at(i, fraction):
        a, b = ends[i]
        return lifts[i](a+(b-a)*fraction)

    for j in range(65):
        p = at(0, j/64)
        require(all(math.dist(p, at(i, j/64)) < agreement for i in range(1, len(lifts))))
    if circle:
        x, y, z = at(0, 0)
        require(circle == (_float(x), 0., 0., _float(math.hypot(y, z)))
                and all(abs(math.dist(p, circle[:3])-circle[3]) < 5e-7 for p in line))
    previous = -1.
    for j, point in enumerate(line):
        if j == 0 or j+1 == len(line):
            fraction = float(j != 0)
        else:
            # Lines and arcs no longer than a half-turn have a single
            # nearest station for a sample on the same trimmed interval.
            low, high = 0., 1.
            for _ in range(48):
                a, b = (2*low+high)/3, (low+2*high)/3
                if math.dist(at(0, a), point) < math.dist(at(0, b), point):
                    high = b
                else:
                    low = a
            fraction = (low+high)/2
        require(previous < fraction and all(math.dist(point, at(i, fraction)) < 5e-7 for i in range(len(lifts))))
        previous = fraction
