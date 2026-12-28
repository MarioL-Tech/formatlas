"""R21 direct split ring: two planar caps, four cut sides and twenty cylinder patches."""
import math
import struct

from catia_cgm import _float, references, require, sleeve_word
from catia_linked import LinkedSolid, affine, basis, check_path
from catia_trim import check_arc


def seam_ends(data, ranges):
    """Two independent affine maps to the first chart, including reversed seams."""
    require(data[1:4] == b"\x82\3\0" and struct.unpack_from("<H", data, 60) == (3,))
    lo, hi = ranges[0]
    ends = [(lo, hi)]
    errors = []
    for pos, (x, y) in zip((4, 62), ranges[1:], strict=True):
        a, b, tol, c, d, m, offset = struct.unpack_from("<7d", data, pos)
        require((a, b, c, d) == (lo, hi, x, y) and 0 <= tol < 1e-14 and abs(abs(m)-1) < 1e-14)
        ends.append((x, y) if m > 0 else (y, x))
        require(math.dist(tuple(t*m+offset for t in ends[-1]), (lo, hi)) < 1e-14)
        errors.append(tol)
    error = max(errors)
    require(data[118:] == struct.pack("<dd", lo, hi) + (struct.pack("<d", 2*error) if error else b"")
            and data[0] == (2 if error else 3))
    return ends


def check_deviation(data, ends, lifts):
    # These straight/arc pairs store the maximum separation at tenths,
    # not an upper bound between samples. check_path also checks a
    # different, finer grid with an independent absolute ceiling.
    reported, = struct.unpack_from("<d", data, 19)
    def at(i, j):
        x, y = ends[i]
        return lifts[i](x+(y-x)*(j/10))
    require(abs(max(math.dist(at(0, j), at(1, j)) for j in range(11))-reported) < 1e-14)


class SplitRing(LinkedSolid):
    faces, edges, vertex_count, loop_count, max_loops = 26, 72, 48, 30, 3
    loop_limit = 41  # 20 pairs plus the plane, only on the two outside cap loops.
    supports = {18: 40, 2: 32}
    curve_count = 156
    record_count = 811
    kinds = {6: 144, 24: 116, 94: 72, 37: 72, 93: 48, 5: 48, 98: 30, 95: 26,
             40: 30, 32: 20, 39: 6, 25: 20, 101: 1, 96: 1, 97: 1}
    triangles = [22, 50, 167, 2, 167, 22, 2, 2, 8, 8, 4, 6, 8, 12, 56, 12, 8, 6, 4, 8, 8, 2, 20, 20, 20, 20]

    def check_bounds(self, points):
        # The XY padding is asymmetric; this is a conservative native box,
        # not a tight box or a source for dimensions.
        x, y, z = self.bounds
        require(x[0] == -x[1] and z == (_float(-.1), _float(1.1)))
        for values, bounds, margins in zip(zip(*points), (x, y), ((.282806, .282806), (.257522, .1))):
            require(math.dist((min(values)-bounds[0], bounds[1]-max(values)), margins) < 2e-6)

    def face(self, tag, frame, wall, samples, sense):
        i = len(self.frames)
        carrier = self.carriers[tag]
        require(tag == self.roster[i] and self.senses[tag] == sense and carrier not in self.frames)
        plane = i in (2, 3, 4, 6, 7, 21)
        raw = self.record(carrier, 39 if plane else 40)
        u, v, axis, end = basis(raw)
        origin = struct.unpack_from("<3d", raw)
        require(all(abs(x) < 1000 for x in origin))
        loops = [len(uses) for face, uses, _ in self.loop_bits if tag == face]
        require(loops == ([20, 2, 2] if i in (2, 4) else [4]))
        if plane:
            require(wall is None and raw[24] in (193, 195, 204) and len(raw) == end
                    and frame == tuple(_float(sense*x) for x in axis))
            for p in samples:
                require(abs(sum((a-b)*n for a, b, n in zip(p, origin, axis))) < 3e-7)
            self.frames[carrier] = origin, u, v
            return
        radius, lo, hi, low, high, code, phase = struct.unpack("<5dBd", raw[end:])
        require(frame is None and wall.sign == sense and raw[24] in (46, 34)
                and wall.origin == tuple(map(_float, origin)) and wall.radius == _float(radius)
                and wall.axis == tuple(map(_float, axis)) and math.hypot(*axis[:2]) < 1e-14
                and .01 < radius < 100 and (low, high, code) == (-1e7, 1e7, 3)
                and lo in (0., math.pi*radius) and hi == lo+math.pi*radius
                and abs(phase-(lo-math.pi*radius/2)) < 1e-12)
        self.frames[carrier] = origin, radius, u, v, lo, hi

    def normals(self, face, surface, cells, points, tags, normals):
        origin, radius, u, v, lo, hi = self.frames[self.carriers[face]]
        # Two axial lines in the cylinder chart delimit the angular grid.
        ends = []
        for uses in self.trimmed.values():
            if face not in uses:
                continue
            _, raw = references(uses[face], self.record(uses[face], 24), 1)
            if raw[:2] == b"\1\0":
                ends.append(struct.unpack_from("<d", raw, 2)[0])
            elif raw[:2] == bytes(2):
                x, _, dx, _, _, _ = struct.unpack("<6d", raw[2:])
                if abs(dx) < 1e-14:
                    ends.append(x)
        start, stop = sorted(ends)
        require(lo-1e-12 <= start < stop <= hi+1e-12)
        count = len(cells)//2
        ids = {i for tri in cells for i in tri}
        require(len(ids) == 2*(count+1) and max(ids) < len(normals))
        steps = {}
        for j in range(count+1):
            t = start/radius + (stop/radius-start/radius)*j/count
            direction = tuple(a*math.cos(t)+b*math.sin(t) for a, b in zip(u, v))
            xy = tuple(_float(o+radius*d) for o, d in zip(origin[:2], direction[:2]))
            n = tuple(surface.sign*d for d in direction)
            dominant = max(range(3), key=lambda k: (abs(_float(n[k])), k))
            minor = [k for k in range(3) if k != dominant]
            axial = all(abs(n[k]) < 1e-10 for k in minor)
            tag = 2*dominant + int(n[dominant] < 0) + 6*axial
            for z in (0, 1):
                i, = (i for i in ids if math.dist(points[i], (*xy, z)) < 1e-12)
                require(i not in steps and tags[i] == tag
                        and all(normals[i][k] == sleeve_word(n[k], 2)/32767 for k in minor))
                steps[i] = j
        for tri in cells:
            a, b = sorted({steps[i] for i in tri})
            require(b == a+1)

    def polyline(self, edge, line, left, surf, start, group):
        require(edge not in self.paths and edge in self.incidence)
        pair = sorted(self.records[self.carriers[f]][1] for f in self.incidence[edge])
        require(group == (2 if pair == [40, 40] else 1))
        support, = struct.unpack_from("<H", surf, start+5)
        circle = None
        if support == 18:
            require(pair == [39, 40] and 3 <= len(line) <= 29)
            circle = struct.unpack_from(">4f", surf, start+9)
        else:
            require(support == 2 and len(line) == 2)
        self.paths[edge] = line, self.roster[left], circle

    def trim(self, curve, carrier, lift, lo, hi, data):
        (plane,), raw = references(curve, self.record(curve, 32), 1)
        origin, u, v = self.frames[plane]
        center, radius, *_ = self.frames[carrier]
        tolerance, = struct.unpack_from("<d", data, 19)
        require(0 < tolerance < .001 and abs(origin[2]-lift(lo)[2]) < 1e-12
                and abs(origin[2]-lift(hi)[2]) < 1e-12 and u[2] == v[2] == 0)

        def project(p):
            return tuple(sum((a-b)*d for a, b, d in zip(p, origin, axis)) for axis in (u, v))

        first, last = project(lift(lo)), project(lift(hi))
        # The interior may deviate by the native tolerance, but both
        # endpoint stations must agree to the affine joint precision.
        n, = struct.unpack_from("<I", raw, 4)
        require(2 <= n <= 8)
        for i, point in ((0, first), (n-1, last)):
            station = tuple(struct.unpack_from("<d", raw, 14+8*(j*n+i))[0] for j in (1, 2))
            require(math.dist(point, station) < 2e-9)
        sweep = -(hi-lo)/radius
        require(-math.pi-1e-12 <= sweep < 0)
        end, span, segment = check_arc(raw, project(center), radius, first, last, sweep, tolerance)
        require(data == struct.pack("<3B5dB7d", 10, 5, 0, lo, hi, tolerance, 0, end, 130,
                                    lo, hi, 0, end, lo, hi, tolerance))
        return span, segment

    def joint(self, edge, a, b, line):
        joint, ids, data, first, last = self.joint_records(edge, a, b)
        circle = self.paths[edge][2]
        if len(ids) == 3:
            owners = [references(key, self.record(key, 24), 1)[0][0] for key in ids]
            base = owners[0]
            copy, = (k for k in owners[1:] if self.record(k, 40) == self.record(base, 40))
            require(not circle and base > 191 and base not in self.carriers.values())
            self.frames[base] = self.frames[copy]
        ranges, lifts, carriers = zip(*(self.curve(c) for c in ids if self.records[c][1] != 32))
        lo, hi = ranges[0]
        segment = 1
        if len(ranges) == 1:
            require(circle and len(ids) == 2 and self.records[ids[0]][1] == 24
                    and self.records[carriers[0]][1] == 40)
            span, segment = self.trim(ids[1], carriers[0], lifts[0], lo, hi, data)
            ends = [(lo, hi), (0., span)]
        elif len(ids) == 3:
            ends = seam_ends(data, ranges)
        else:
            require(sorted(self.records[c][1] for c in ids) == ([24, 25] if circle else [24, 24]))
            m, offset = affine(data, ranges)
            x, y = ranges[1]
            pair = (x, y) if m > 0 else (y, x)
            require(math.dist((m*pair[0]+offset, m*pair[1]+offset), (lo, hi)) < 1e-13)
            ends = [(lo, hi), pair]
            check_deviation(data, ends, lifts)
        if circle:
            # The saved circle is attached to the first chart, which can
            # be the plane arc rather than the cylinder.
            if self.records[ids[0]][1] == 25:
                _, raw = references(ids[0], self.record(ids[0], 25), 1)
                x, y, radius = struct.unpack_from("<3d", raw)
                origin, u, v = self.frames[carriers[0]]
                center = tuple(o+x*s+y*t for o, s, t in zip(origin, u, v))
            else:
                center, radius, *_ = self.frames[carriers[0]]
            require(circle[:2] == tuple(map(_float, center[:2])) and circle[3] == _float(radius)
                    and abs(circle[2]-lifts[0](lo)[2]) < 1e-12)
        for i, payload in enumerate((first, last)):
            require(payload == b"".join(struct.pack("<dI", pair[i], segment if i and j == 2 else 1)
                                        for j, pair in enumerate([ends[0], *ends])))
        check_path(line, lifts, ends, None, agreement=2e-9)
        return joint, {c: start < end for c, (start, end) in zip(ids, ends, strict=True)}

    def check_edges(self, faces, edges, vertices):
        super().check_edges(faces, edges, vertices)
        # All ten additional cylinder allocations must actually be used
        # as duplicate seam charts, not just counted in the directory.
        require(self.frames.keys() == {k for k, (_, t, _) in self.records.items()
                                       if k > 191 and t in (39, 40)})
