"""V5R21 display checks against the selected CGM shell.

Allocation references: cadmpeg's CATIA specification §6 (CC BY 4.0).
This is a display witness, not a reconstruction of a measurable solid.
"""
import math
import struct
from collections import defaultdict


def require(ok):
    if not ok:
        raise ValueError("Inconsistent CATIA shell display")


def references(address, data, count=None):
    """Relative to this allocation for back references, the next for forward."""
    at = 0
    if count is None:
        count = data[0] - 128
        at = 1
    require(1 <= count <= 32)
    result = []
    for _ in range(count):
        token = data[at]
        at += 1
        distance = token >> 2
        if not token & 1:
            width = distance
            require(1 <= width <= 2 and at + width <= len(data))
            distance = int.from_bytes(data[at:at+width], "little")
            require(distance >= (64 if width == 1 else 256))
            at += width
        target = address + 1 + distance if token & 2 else address - distance
        require(target > 0 and target != address)
        result.append(target)
    return result, data[at:]


def check_normal(normal, tag, decoded, *, ring):
    """Reproduce the signed words, not just the angle of the decoded vector.

    A binary32 round-trip followed by truncation can lose another unit.
    The complete outer ring matches three encodings; the later cuts match
    two. Never search for a pass count per handle or change the divisor.
    """
    dominant = max(range(3), key=lambda k: (abs(normal[k]), k))
    expected = 2*dominant + (normal[dominant] < 0)
    if max(abs(x) for k, x in enumerate(normal) if k != dominant) < 1e-10:
        expected += 6
    require(tag == expected)
    for k, x in enumerate(normal):
        if k != dominant:
            for _ in range(3 if ring else 2):
                rounded, = struct.unpack("<f", struct.pack("<f", x))
                x = math.trunc(rounded*32767)/32767
            require(decoded[k] == x)


def check_ring(wall, cells, points, upper):
    """Verify one half of a 24-station outside cylinder, on both end planes."""
    require(wall.axis == (0., 0., 1.) and wall.sign == 1 and wall.origin[:2] == (0., 0.))
    ids = {i for triangle in cells for i in triangle}
    heights = {points[i][2] for i in ids}
    require(len(cells) == 24 and len(ids) == 26 and len(heights) == 2
            and sum(heights)/2 == wall.origin[2])
    stations = {}
    for i in ids:
        x, y, z = points[i]
        step = round(math.atan2(y, x)*12/math.pi) % 24
        angle = step*math.pi/12
        for sample, value in ((x, math.cos(angle)), (y, math.sin(angle))):
            target = wall.radius*value
            require(abs(sample) < 1e-10 if abs(value) < 1e-12
                    else struct.pack("<f", sample) == struct.pack("<f", target))
        stations[i] = step, z
    steps = {k for k, _ in stations.values()}
    require(len(set(stations.values())) == 26
            and steps == (set(range(13)) if upper else {0, *range(12, 24)}))
    for triangle in cells:
        a, b = {stations[i][0] for i in triangle}
        require(abs(a-b) in (1, 23))


class Shell:
    """A selected region with a complete face, loop and edge inventory."""

    def __init__(self, data, allocations, slot):
        self.records = {}
        for address, flag, kind, pos, size in allocations:
            require(len(self.records) < 4096)
            self.records[address] = flag, kind, data[pos:pos+size]
        (region,), trailer = references(slot, self.record(slot, 0x5b, 0x13))
        chamfer = isinstance(self, ChamferRing)
        require(len(trailer) == 31 and trailer[:5] == b"\1\0\0\0\1"
                and trailer[-2:] == (bytes(2) if chamfer else b"\xea\x0f"))
        box = struct.unpack_from("<6f", trailer, 5)
        require(all(math.isfinite(x) and abs(x) <= 1e6 for x in box))
        self.bounds = tuple(zip(box[::2], box[1::2]))
        require(all(a < b for a, b in self.bounds))
        (shell,), trailer = references(region, self.record(region, 0x65))
        require(trailer == b"\1\0\0\0\3\0")
        (roster,), trailer = references(shell, self.record(shell, 0x60))
        require(not trailer)
        faces, bits = references(roster, self.record(roster, 0x61))
        require(len(faces) == len(set(faces)) == self.faces
                and len(bits) == (self.faces+11)//8+2 and bits[-2:] == b"\xff\xff")
        mask = int.from_bytes(bits[:-2], "little")
        require(mask & 15 == 1 and mask >> (self.faces+4) == 0)
        self.senses = {tag: -1 if mask & (16 << i) else 1 for i, tag in enumerate(faces)}
        self.carriers = {}
        self.incidence = defaultdict(dict)
        self.loops = []
        loops = set()
        for face in faces:
            (carrier, *members), sense = references(face, self.record(face, 0x5f))
            # The bottom plane is reversed by the shell, not by its face.
            bottom = (self.bottom_exception and self.records[carrier][1] == 0x27
                      and self.records[carrier][2][:24] == bytes(24))
            bevel = chamfer and self.records[carrier][1] == 0x3b
            expected = (-1 if bevel else 1) if chamfer else (1 if bottom else self.senses[face])
            require(1 <= len(members) <= self.max_loops and sense == struct.pack("<h", expected))
            self.carriers[face] = carrier
            for index, loop in enumerate(members):
                require(loop not in loops)
                loops.add(loop)
                links, tail = references(loop, self.record(loop, 0x62))
                n = len(links)//2
                require(n >= 2 and len(links) == 2*n+1 and links[-1] == carrier)
                if bevel:
                    require(n == 4 and len(tail) == 79 and tail.startswith(b"\x84\xc1\xbf\4\3\0"))
                    require(face not in self.trims)
                    self.trims[face] = tail[6:]
                else:
                    require(len(tail) == 4+(3*n+7)//8 and tail[0] == 128+n
                            and tail[1] == (0x50 if index else 0x41) and tail[-2:] == bytes(2))
                self.loops.append(links[1::2])
                for curve, edge in zip(links[:-1:2], links[1::2]):
                    require(self.records[curve][1] in (0x18, 0x19, 0x20)
                            and face not in self.incidence[edge])
                    self.incidence[edge][face] = self.records[curve][1]
        require(len(loops) == self.loop_count and len(self.incidence) == self.edges
                and all(len(pair) == 2 for pair in self.incidence.values()))

    def record(self, address, kind, flag=3):
        actual_flag, actual_kind, raw = self.records[address]
        require(actual_flag == flag and actual_kind == kind)
        return raw

    def check_edges(self, faces, edges, vertices):
        require(set(faces) == self.senses.keys() and set(edges) == self.incidence.keys()
                and len(vertices) == self.vertex_count)
        endpoints = defaultdict(list)
        corners = {}
        expected = {0: [0x20, 0x20], 2: [0x18, 0x18], 18: [0x18, 0x19]}
        for tag, (left, right, a, b, support, group) in edges.items():
            uses = self.incidence[tag]
            require({faces[left], faces[right]} == uses.keys())
            # The two parameter-space curves for a circular trim are a
            # line on the cylinder and an arc on the adjoining plane.
            if isinstance(self, ChamferRing):
                types = sorted(self.records[self.carriers[f]][1] for f in uses)
                require((support, group) == ((2, 2) if types[0] == types[1] else (18, 1))
                        and sorted(uses.values()) == [24, 25 if types[0] == 39 else 24])
            else:
                require(sorted(uses.values()) == expected[support] and (group == 1 or support == 2))
            (start, end, u, v), tail = references(tag, self.record(tag, 0x5e), 4)
            require(tail == self.edge_tail(a, b, group, support) and start != end
                    and {vertices[start], vertices[end]} == {a, b})
            self.record(u, 6)
            self.record(v, 6)
            endpoints[start].append(u)
            endpoints[end].append(v)
            corners[tag] = {start, end}
        for loop in self.loops:
            # A two-arc loop shares both endpoints. Otherwise each
            # consecutive pair of edges meets at just one native vertex.
            shared = 2 if len(loop) == 2 else 1
            require(all(len(corners[edge] & corners[loop[i-1]]) == shared
                        for i, edge in enumerate(loop)))
        require(endpoints.keys() == vertices.keys())
        for tag, incident in endpoints.items():
            (point,), tail = references(tag, self.record(tag, 0x5d), 1)
            require(tail == b"\0")
            params, tail = references(point, self.record(point, 5))
            degree = len(incident) in (3, 4) if isinstance(self, ChamferRing) else len(incident) == 3
            require(not tail and degree and len(set(params)) == len(params)
                    and set(params) == set(incident))


class ChamferRing(Shell):
    """Two half-cones on an annular Pad with an axial bore."""
    faces, loop_count, edges, vertex_count = 8, 10, 16, 10
    max_loops, bottom_exception = 2, False
    angle = math.radians(37.5)
    height, bore, outer, bevel = .5, 1.6, 3.5, .1875
    divisions = 30, 42
    handles = 228

    @property
    def shoulder(self):
        return self.height - self.bevel*math.tan(self.angle)

    def __init__(self, data, allocations, slot):
        self.trims = {}
        super().__init__(data, allocations, slot)
        require(len(self.trims) == 2 and len(set(self.carriers.values())) == 6)
        r = self.outer+.1
        require(self.bounds == tuple(struct.iter_unpack("<ff", struct.pack("<6f", -.1, self.height+.1, -r, r, -r, r))))
        n, m = self.divisions
        self.rings = [(0., self.bore, n), (self.height, self.bore, n), (0., self.outer, m),
                      (self.shoulder, self.outer, m), (self.height, self.outer-self.bevel, m)]
        self.stations = set()
        self.bases = set()
        self.patches = set()

    @staticmethod
    def edge_tail(a, b, group, support):
        return b"\1"

    def face(self, tag, frame, wall, samples, sense):
        require(sense == self.senses[tag])
        carrier = self.carriers[tag]
        if frame:
            x = 0. if sense == -1 else self.height
            require(frame == (sense, 0., 0.) and self.record(carrier, 39, 3 if x else 19)
                    == struct.pack("<3dB2d", x, 0., 0., 0xdd, 1., 1.))
            pair = (0, 2) if not x else (1, 4)
        elif wall.radius:
            r = self.bore if sense == -1 else self.outer
            mid = self.height/2
            raw = self.record(carrier, 40)
            require(struct.pack("<3f", *wall.origin) == struct.pack("<f8x", mid) and wall.axis == (1., 0., 0.)
                    and abs(wall.radius-r) < 1e-7 and len(raw) == 82
                    and raw[:49] == struct.pack("<3dB3d", mid, 0., 0., 29, 1., 1., r)
                    and raw[49:] == struct.pack("<4dB", 0., math.tau*r, -mid, mid, 7))
            pair = (0, 1) if sense == -1 else (2, 3)
        else:
            (base, plane, cylinder, arc, line), tail = references(carrier, self.record(carrier, 59))
            require(plane in self.carriers.values() and cylinder in self.carriers.values()
                    and self.record(plane, 39)[:8] == struct.pack("<d", self.height)
                    and self.record(cylinder, 40)[41:49] == struct.pack("<d", self.outer)
                    and self.record(arc, 25) and self.record(line, 24)
                    and tail == struct.pack("<IBiI2d", 1, 1, -1, 4, self.bevel, self.angle))
            require(base not in self.bases)
            self.bases.add(base)
            self.cone(struct.unpack("<23d", self.record(base, 41)), wall, self.trims[tag], samples)
            pair = (3, 4)
        stations = set()
        for x, y, z in samples:
            i, = (i for i in pair if struct.pack("<f", self.rings[i][0]) == struct.pack("<f", x)
                  and abs(self.rings[i][1]-math.hypot(y, z)) < 1.3e-7)
            _, r, count = self.rings[i]
            step = round(math.atan2(z, y)*count/math.tau) % count
            theta = step*math.tau/count
            require(math.hypot(y-r*math.cos(theta), z-r*math.sin(theta)) < 1.3e-7)
            stations.add((i, step))
        require(len(stations) == len(samples))
        side = 0 if frame else (1 if sum(p[2] for p in samples) > 0 else -1)
        expected = set()
        for i in pair:
            count = self.rings[i][2]
            start = count//2 if side < 0 else 0
            for step in range(count if frame else count//2+1):
                expected.add((i, (start+step) % count))
        require(stations == expected and (pair, side) not in self.patches)
        self.patches.add((pair, side))
        self.stations.update(stations)

    def cone(self, values, wall, trim, samples):
        # The native cone uses a left-handed basis. Its negative shell
        # sense therefore selects the outward profile derivative.
        rim = self.outer-self.bevel
        apex = (self.height + rim*math.tan(self.angle), 0., 0.)
        u, v, axis = values[3:6], values[6:9], values[9:12]
        start, low, end, high = struct.unpack_from("<4d", trim)
        side = 1 if u[1] > 0 else -1
        r = self.outer+.1
        zrange = (-.1, r) if side == 1 else (-r, .1)
        require(all(math.isfinite(x) for x in values) and values[18] == 100
                and abs((end-start)/values[18]-math.pi) < 1e-10
                and (low, high) == values[16:18]
                and trim[32:] == struct.pack("<4IB6f", 1, 1, 1, 1, 1, self.shoulder-.1, self.height+.1, -r, r, *zrange)
                and all(side*p[2] >= -1e-10 for p in samples))
        angle = start/values[18]
        direction = tuple(a*math.cos(angle)+b*math.sin(angle) for a, b in zip(u, v))
        require(math.dist(direction, (0., side, 0.)) < 1e-9)
        require(math.dist(values[:3], apex) < 1e-9 and math.dist(axis, (-1., 0., 0.)) < 1e-9
                and abs(math.hypot(*u)-1) < 1e-9 and math.dist(v, (0., -u[2], u[1])) < 1e-9
                and abs(u[0]) < 1e-9 and abs(values[12]-self.angle) < 1e-9
                and abs(values[16]*math.cos(self.angle)-rim) < 1e-9
                and abs(values[17]*math.cos(self.angle)-self.outer) < 1e-9
                and wall.sign == -1 and math.dist(wall.axis, axis) < 1e-9
            and struct.pack("<3f", *wall.origin) == struct.pack("<3f", *values[:3])
                and abs(wall.angle + self.angle - math.pi/2) < 1e-7)
        wall.sign = 1


class RootRing(ChamferRing):
    """Appearance on the part root, with split handles along half-turn seams."""
    handles = 236

    @staticmethod
    def check_seams(faces, points, normals):
        # A cap can borrow a wall handle. Along a half-turn seam the
        # two patches can share one handle or use adjacent identical ones.
        owners = defaultdict(list)
        shared = defaultdict(list)
        for i, (cells, frame) in enumerate(faces):
            ids = {k for triangle in cells for k in triangle}
            require(len(ids) == len({points[k] for k in ids}))
            if frame is None:
                for k in ids:
                    owners[k].append(i)
        for k, pair in enumerate(zip(points, normals, strict=True)):
            require(k in owners)
            shared[pair].append(k)
        splits = []
        joins = []
        for ids in shared.values():
            if len(ids) > 1:
                require(len(ids) == 2 and ids[1] == ids[0]+1 and all(len(owners[k]) == 1 for k in ids))
                splits.append(tuple(sorted(owners[k][0] for k in ids)))
            elif len(owners[ids[0]]) > 1:
                joins.append(tuple(owners[ids[0]]))
        require(sorted(splits) == [(0, 1)]*2 + [(3, 4)]*4 + [(5, 6)]*2)
        require(sorted(joins) == [(0, 1)]*2 + [(5, 6)]*2)


class CompactRing(ChamferRing):
    handles = 200
    height, bore, outer, bevel = .3, 1.1, 2.5, .1125
    divisions = 24, 36

    def __init__(self, data, allocations, slot):
        super().__init__(data, allocations, slot)
        # Both arcs of the outer base rim share one periodic curve.
        # The two saves differ by half a period. Check the corresponding
        # edge markers as a set, never as independent optional flags.
        base, = (tag for tag in self.carriers.values() if self.records[tag][:2] == (19, 39))
        face, = (f for f, tag in self.carriers.items() if tag == base)
        (_, rim, bore), _ = references(face, self.record(face, 95))
        (arc, _, other, _, owner), _ = references(rim, self.record(rim, 98))
        require(arc == other and owner == base and bore != rim)
        (owner,), raw = references(arc, self.record(arc, 25), 1)
        require(owner == base and len(raw) == 49)
        radius, phase, period = struct.unpack_from("<3d", raw, 16)
        require(radius == self.outer and period == math.tau*radius and phase in (0., period/2))
        self.shifted = phase != 0

    def edge_tail(self, a, b, group, support):
        if group == 1:
            radii = [struct.pack("<f", r) for r in (self.bore, self.outer, self.outer-self.bevel)]
            radius = struct.pack("<f", math.hypot(*a[1:]))
            require(radius in radii and radius == struct.pack("<f", math.hypot(*b[1:])))
            if self.shifted and radius != radii[0]:
                return b"\x21"
        return b"\1"


class SmallRootRing(CompactRing):
    """Unsplit seams; only the outer base rim has the half-period shift."""
    handles = 192

    def edge_tail(self, a, b, group, support):
        require(self.shifted)
        marker = super().edge_tail(a, b, group, support)
        return marker if a[0] == b[0] == 0 else b"\1"


class Socket(Shell):
    """One stepped body, one axial bore and one transverse cut."""
    faces, loop_count, edges, vertex_count = 22, 24, 66, 44
    max_loops, bottom_exception = 2, True

    def face(self, tag, frame, wall, samples, sense):
        """Check the carrier independently of the binary32 graphics packet."""
        require(sense == self.senses[tag])
        raw = self.record(self.carriers[tag], 0x28 if wall else 0x27)
        origin = struct.unpack_from("<3d", raw)
        x, y = struct.unpack_from("<2d", raw, 25)
        require(abs(x) == abs(y) == 1 and origin[0] == 0 and all(math.isfinite(c) for c in origin))
        if wall:
            radius, u0, u1, v0, v1 = struct.unpack_from("<5d", raw, 41)
            axial = raw[24] == 0x2e
            require((axial and len(raw) == 82 and raw[81] == 7)
                    or (raw[24] == 0x1d and len(raw) == 90 and raw[81] == 3))
            require(x == 1 and wall.origin == origin and wall.radius == radius and wall.sign == sense
                    and wall.axis == ((0., 0., y) if axial else (1., 0., 0.))
                    and math.isfinite(v0) and v0 < 0 and v1 == -v0
                    and math.isclose(u1-u0, math.pi*radius*(2 if axial else 1), rel_tol=1e-12))
            if axial:
                require(u0 == 0 and (min(p[2] for p in samples), max(p[2] for p in samples))
                        == (origin[2]+v0, origin[2]+v1))
            else:
                require(all(v0 <= p[0] <= v1 for p in samples))
        elif raw[24] == 0xee:
            require(len(raw) == 41 and x == 1 and origin[1] == 0 and frame == (0., 0., y*sense)
                    and all(p[2] == origin[2] for p in samples))
        else:
            require(raw[24] == 0x73 and len(raw) == 73 and y == sense == -1 and frame == (0., x, 0.)
                    and all(p[1] == origin[1] for p in samples))

    @staticmethod
    def edge_tail(a, b, group, support):
        return b"\x21" if group == 2 or support == 18 else b"\1"


class Support(Shell):
    """Rectangular base with two parallel stepped shafts."""
    faces, loop_count, edges, vertex_count = 18, 22, 36, 24
    max_loops, bottom_exception = 3, False

    @staticmethod
    def stations(wall, cells, points, tags, normals):
        # Each half-cylinder is a strip between two rings. Validate the
        # original station positions and both stored signed normal words.
        n = len(cells)
        require(n in (18, 24))
        stations = {}
        for i in {i for tri in cells for i in tri}:
            x, y, z = points[i]
            angle = math.atan2(z-wall.origin[2], y-wall.origin[1])
            k = round(angle*n/math.tau) % n
            normal = (0., math.cos(k*math.tau/n), math.sin(k*math.tau/n))
            for axis in (1, 2):
                target = wall.origin[axis] + wall.radius*normal[axis]
                sample = points[i][axis]
                require(abs(sample) < 1e-10 if abs(target) < 1e-10 else
                        struct.pack("<f", sample) == struct.pack("<f", target))
            dominant = tags[i] % 6 // 2
            for axis in range(3):
                if axis != dominant:
                    require(normals[i][axis] == math.trunc(normal[axis]*32767)/32767)
            stations[i] = k, x
        require(len(stations) == len(set(stations.values())) == n+2
                and len({x for _, x in stations.values()}) == 2
                and len({k for k, _ in stations.values()}) == n//2+1)
        for tri in cells:
            a, b = {stations[i][0] for i in tri}
            require(abs(a-b) in (1, n-1))

    @staticmethod
    def edge_tail(a, b, group, support):
        require(support in (2, 18))
        return b"\x22" if support == 2 and a[0] == b[0] else b"\x21"

    def face(self, tag, frame, wall, samples, sense):
        require(sense == self.senses[tag])
        raw = self.record(self.carriers[tag], 0x28 if wall else 0x27)
        origin = struct.unpack_from("<3d", raw)
        x, y = struct.unpack_from("<2d", raw, 25)
        if not wall:
            axis, sign = {0xdd: (0, 1), 0xf3: (1, x), 0xe5: (2, -1), 0xf5: (2, -x)}[raw[24]]
            require(len(raw) == (49 if raw[24] == 0xe5 else 41) and abs(x) == y == 1
                    and (raw[24] == 0xf3 or x == (-1 if raw[24] == 0xf5 else 1))
                    and (origin[1:] == (0., 0.) if axis == 0 else origin[0] == 0.)
                    and (len(raw) == 41 or struct.unpack_from("<d", raw, 41) == (0.,))
                    and all(math.isfinite(c) for c in origin)
                    and frame == tuple(sense*sign if i == axis else 0 for i in range(3))
                    and all(p[axis] == origin[axis] for p in samples))
            return
        rotated = raw[24] == 9
        if rotated:
            # The second pair is rotated half a turn around X.
            z, w = struct.unpack_from("<2d", raw, 41)
            require(x == w == -1 and z == -y and abs(y) < 1e-14)
        else:
            require(raw[24] == 0x1d and x == y == 1)
        start = 57 if rotated else 41
        radius, u0, u1, v0, v1 = struct.unpack_from("<5d", raw, start)
        require(len(raw) == start+49 and raw[start+40] == 3
                and wall.origin == origin and wall.axis == (1., 0., 0.)
                and wall.sign == sense == 1 and radius == wall.radius
                and (v0, v1) == (-1e7, 1e7) and u0 >= 0
                and math.isclose(u1-u0, math.pi*radius, rel_tol=1e-12)
                and (u0 == 0 or math.isclose(u0, math.pi*radius, rel_tol=1e-12)))
        upper = (u0 == 0) != rotated
        require(all((p[2]-origin[2])*(1 if upper else -1) >= -1e-10 for p in samples))
