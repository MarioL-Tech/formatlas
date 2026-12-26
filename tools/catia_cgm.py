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
        require(len(trailer) == 31 and trailer[:5] == b"\1\0\0\0\1" and trailer[-2:] == b"\xea\x0f")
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
            require(1 <= len(members) <= self.max_loops
                    and sense == struct.pack("<h", 1 if bottom else self.senses[face]))
            self.carriers[face] = carrier
            for index, loop in enumerate(members):
                require(loop not in loops)
                loops.add(loop)
                links, tail = references(loop, self.record(loop, 0x62))
                n = len(links)//2
                require(n >= 2 and len(links) == 2*n+1 and links[-1] == carrier
                        and len(tail) == 4+(3*n+7)//8 and tail[0] == 128+n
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
            require(not tail and len(incident) == 3 and len(set(params)) == len(params)
                    and set(params) == set(incident))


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
