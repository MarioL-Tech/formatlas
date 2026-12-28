"""Prove that saved strips and converted triangles preserve native edge contacts.

This is deliberately limited to the small, planar/cylindrical imported part
profile. IDs here join parsed topology; native stream ownership is checked by
the caller. No mesh coordinates or connectivity are changed for display.
"""

from collections import Counter, defaultdict
import math
import re
import struct


POSITION = 1e-6  # mm: carrier, trim and vertex comparisons
NORMAL = 5e-6
ANALYTIC = 1e-10
MAX_FACES = 64
MAX_EDGES = 256
MAX_TRIANGLES = 8192
MAX_VERTICES = 16384


def require(ok, reason):
    if not ok:
        raise ValueError(f"Unverified imported SOLIDWORKS contacts: {reason}.")


def number(x):
    require(type(x) in (float, int) and math.isfinite(x) and abs(x) <= 1e6,
            "nonfinite or out-of-range geometry")
    return x


def vector(x):
    return tuple(number(x[a]) for a in "xyz")


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def mul(a, s):
    return tuple(x * s for x in a)


def cross(a, b):
    return tuple(a[i-2] * b[i-1] - a[i-1] * b[i-2] for i in range(3))


def unit(x):
    v = vector(x)
    require(abs(math.hypot(*v) - 1) < ANALYTIC, "nonunit carrier direction")
    return v


def radial(p, axis):
    return sub(p, mul(axis, math.fsum(x * y for x, y in zip(p, axis))))


def key(p):
    # The proof allows only exact-position incidence apart from signed zeros
    # and residuals below 1e-12 mm; the comparison tolerance is NOT a weld.
    return tuple(0.0 if abs(x) < 1e-12 else x for x in p)


def index(rows, limit, field="id"):
    require(isinstance(rows, list) and 0 < len(rows) <= limit, "entity count")
    out = {}
    for row in rows:
        name = row[field]
        require(isinstance(name, str) and name and name not in out, "duplicate or invalid entity")
        out[name] = row
    return out


def solved(entity):
    g = entity["geometry"]
    require(g["kind"] == "solved", "unresolved carrier")
    return g["value"]


def surface(entity, sense):
    g = solved(entity)
    kind = g["kind"]
    require(kind in ("plane", "cylinder") and sense in ("forward", "reversed"),
            "unsupported face carrier or orientation")
    radius = 0 if kind == "plane" else number(g["radius"])
    require(kind == "plane" or radius > POSITION, "invalid cylinder radius")
    return (kind, vector(g["origin"]), unit(g["normal" if kind == "plane" else "axis"]),
            radius, -1 if sense == "reversed" else 1)


def fits(sample, surf, box):
    p, normal = sample
    if not all(box[i] - POSITION <= p[i] <= box[i+3] + POSITION for i in range(3)):
        return False
    kind, origin, axis, radius, sign = surf
    q = sub(p, origin)
    if kind == "plane":
        error, expected = abs(math.fsum(x * y for x, y in zip(q, axis))), axis
    else:
        v = radial(q, axis)
        size = math.hypot(*v)
        if size == 0:
            return False
        error, expected = abs(size - radius), mul(v, 1 / size)
    return error < POSITION and math.dist(normal, mul(expected, sign)) < NORMAL


class Edge:
    def __init__(self, row, curves, vertices):
        self.name = row["id"]
        self.generated = "#seam:" in self.name
        self.ends = tuple(row["ends"][k] for k in ("start", "end"))
        self.a, self.b = (vertices[end] for end in self.ends)
        self.uses = []
        c = solved(curves[row["carrier"]["curve"]])
        self.kind = c["kind"]
        self.length = math.dist(self.a, self.b)
        if self.kind == "line":
            self.origin, self.axis = vector(c["origin"]), unit(c["direction"])
            require(self.length > POSITION, "collapsed native line")
        elif self.kind == "circle":
            self.origin, self.axis = vector(c["center"]), unit(c["axis"])
            self.ref, self.radius = unit(c["ref_direction"]), number(c["radius"])
            require(abs(math.fsum(x * y for x, y in zip(self.ref, self.axis))) < ANALYTIC
                    and self.radius > POSITION, "invalid native circle")
            self.lo, self.hi = map(number, row["carrier"]["param_range"])
            self.slack = 2 * POSITION / self.radius
            span = self.hi - self.lo
            closed = self.ends[0] == self.ends[1]
            require(self.slack < span <= math.tau + self.slack
                    and (abs(span - math.tau) < self.slack if closed else self.length > POSITION),
                    "invalid circle trim")
            require(abs(math.remainder(self.angle(self.a) - self.lo, math.tau)) < self.slack
                    and abs(math.remainder(self.angle(self.b) - self.hi, math.tau)) < self.slack,
                    "circle endpoints disagree with trim")
        else:
            raise ValueError("Unsupported imported edge carrier.")
        require(self.on(self.a) and self.on(self.b), "native endpoints off carrier")

    def angle(self, p):
        q = sub(p, self.origin)
        return math.atan2(sum(x * y for x, y in zip(q, cross(self.axis, self.ref))),
                          sum(x * y for x, y in zip(q, self.ref)))

    def on(self, p):
        q = sub(p, self.origin)
        if self.kind == "line":
            return (math.hypot(*cross(q, self.axis)) < POSITION
                    and math.dist(self.a, p) + math.dist(self.b, p) < self.length + 2 * POSITION)
        t = (self.angle(p) - self.lo) % math.tau
        return (abs(sum(x * y for x, y in zip(q, self.axis))) < POSITION
                and abs(math.hypot(*q) - self.radius) < POSITION
                and (t <= self.hi - self.lo + self.slack or t >= math.tau - self.slack))

    @property
    def pair(self):
        return tuple(sorted(use[0] for use in self.uses))


def topology(doc, faces, bounds):
    g = doc["geometry"]
    native = index(g["faces"], MAX_FACES)
    measured = index(faces, MAX_FACES, "face")
    require(native.keys() == measured.keys(), "missing native face bounds")
    surfaces = index(g["surfaces"], MAX_FACES)
    carriers, boxes, owners = {}, {}, {}
    for fid, f in native.items():
        carriers[fid] = surface(surfaces[f["surface"]], f["sense"])
        box = tuple(map(number, bounds(measured[fid]["measures"]["bbox"])))
        require(len(box) == 6 and all(box[i] <= box[i+3] for i in range(3)), "invalid tight bounds")
        boxes[fid] = box
        loops = f["loops"]["loops"]
        require(0 < len(loops) <= MAX_EDGES, "invalid face loop count")
        for lid in loops:
            require(lid not in owners, "duplicate face loop")
            owners[lid] = fid
    loops = index(g["loops"], MAX_EDGES)
    require(loops.keys() == owners.keys(), "orphan face loop")
    points = index(g["points"], 2 * MAX_EDGES)
    vertices = {vid: vector(points[v["point"]]["position"])
                for vid, v in index(g["vertices"], 2 * MAX_EDGES).items()}
    curves = index(g["curves"], MAX_EDGES)
    edges = {eid: Edge(e, curves, vertices) for eid, e in index(g["edges"], MAX_EDGES).items()}
    coedges = index(g["coedges"], 2 * MAX_EDGES)
    seen = set()
    for lid, loop in loops.items():
        f = owners[lid]
        ring = loop["boundary"]["coedges"]
        require(loop["face"] == f and loop["boundary"]["kind"] == "ring"
                and 0 < len(ring) <= len(coedges), "invalid native loop")
        walk = []
        for cid in ring:
            co = coedges[cid]
            require(cid not in seen and co["owner_loop"] == lid
                    and co["sense"] in ("forward", "reversed"), "invalid coedge ownership")
            seen.add(cid)
            edge = edges[co["edge"]]
            edge.uses.append((f, co))
            walk.append(edge.ends if co["sense"] == "forward" else edge.ends[::-1])
        require(all(a[1] == b[0] for a, b in zip(walk, walk[1:] + walk[:1])), "open native loop")
    require(seen == coedges.keys(), "orphan native coedge")
    for edge in edges.values():
        require(len(edge.uses) == 2, "native edge incidence")
        (f, co), (g, other) = edge.uses
        require(co["sense"] != other["sense"] and co["radial_next"] == other["id"]
                and other["radial_next"] == co["id"], "invalid radial pair")
        if edge.generated:
            require(f == g and carriers[f][0] == "cylinder" and edge.kind == "line",
                    "invalid generated periodic seam")
    euler = len(vertices) - len(edges) + 2 * len(native) - len(loops)
    return carriers, boxes, vertices, edges, euler


def saved_triangles(doc, surfaces, boxes):
    triangles, seen = [], set()
    tess = doc["model"]["tessellations"]
    require(len(tess) == len(surfaces), "saved face patch count")
    for t in tess:
        fid, = t["of"]["faces"]
        mesh = t["mesh"]
        require(fid not in seen and fid in surfaces and mesh["kind"] == "shaded_strips",
                "invalid saved face patch")
        seen.add(fid)
        strips = mesh["strips"]
        require(0 < len(strips) <= MAX_TRIANGLES, "saved strip count")
        for strip in strips:
            require(len(strip) >= 3 and len(triangles) + len(strip) - 2 <= MAX_TRIANGLES,
                    "saved triangle count")
            samples = [(vector(item["position"]), vector(item["normal"])) for item in strip]
            require(all(fits(s, surfaces[fid], boxes[fid]) for s in samples), "saved station off face")
            for i in range(len(samples) - 2):
                triangles.append((fid, (samples[i + i%2], samples[i + 1 - i%2], samples[i+2])))
    return triangles


def converted_triangles(mesh, surfaces, boxes):
    require(isinstance(mesh, bytes) and mesh.startswith(b"formatlas-mesh-v4\n"), "mesh version")
    header_end = mesh.find(b"\n", 18, 110)
    require(header_end > 0, "mesh header")
    header = re.fullmatch(rb"([1-9][0-9]{0,4}) ([1-9][0-9]{0,4}) detail mm ([0-9.eE+\-]+)",
                          mesh[18:header_end])
    require(header is not None, "mesh framing")
    nt, nv = map(int, header.group(1, 2))
    scale = number(float(header[3]))
    start = header_end + 1
    require(0 < scale and nt <= MAX_TRIANGLES and nv <= MAX_VERTICES
            and len(mesh) == start + 24 * nv + 12 * nt, "mesh size or scale")
    center = tuple((min(b[i] for b in boxes.values()) + max(b[i+3] for b in boxes.values())) / 2
                   for i in range(3))
    data = memoryview(mesh)
    samples = [(tuple(number(number(x) * scale + y) for x, y in zip(row[:3], center)),
                tuple(map(number, row[3:])))
               for row in struct.iter_unpack("<6f", data[start:start + 24 * nv])]
    indices = list(struct.iter_unpack("<3I", data[start + 24 * nv:]))
    links = [[] for _ in samples]
    for i, tri in enumerate(indices):
        require(len(set(tri)) == 3 and max(tri) < nv, "invalid mesh indices")
        for j in tri:
            links[j].append(i)
    require(all(links), "unused mesh vertices")
    islands, todo = [], set(range(nt))
    while todo:
        require(len(islands) < len(surfaces), "too many converted face patches")
        queue, face_nodes, tris = [next(iter(todo))], set(), []
        while queue:
            i = queue.pop()
            if i not in todo:
                continue
            todo.remove(i)
            tris.append(i)
            for j in indices[i]:
                if j not in face_nodes:
                    face_nodes.add(j)
                    queue.extend(links[j])
        islands.append((tris, {fid for fid, surf in surfaces.items()
                              if all(fits(samples[j], surf, boxes[fid]) for j in face_nodes)}))
    require(len(islands) == len(surfaces), "converted face patch count")
    output = [None] * nt
    while islands:
        i = next((i for i, (_, choices) in enumerate(islands) if len(choices) == 1), None)
        require(i is not None, "ambiguous or missing converted native face assignment")
        tris, (fid,) = islands.pop(i)
        for t in tris:
            output[t] = (fid, tuple(samples[j] for j in indices[t]))
        for _, choices in islands:
            choices.discard(fid)
    return output



def same_span(a, b):
    return any(max(math.dist(a.a, x), math.dist(a.b, y)) < POSITION
               for x, y in ((b.a, b.b), (b.b, b.a)))


def native_contacts(edges, surfaces):
    result = set()
    lines = [e for e in edges.values() if not e.generated and e.kind == "line"]
    for i, a in enumerate(lines):
        for b in lines[i+1:]:
            if not same_span(a, b):
                continue
            first, second = sorted((a, b), key=lambda e: e.pair[0] != e.pair[1])
            x, y = first.pair
            z, w = second.pair
            require(x == y and z != w and x not in (z, w), "unclassified coincident native lines")
            s, t, u = (surfaces[f] for f in (x, z, w))
            require(all(c[0] == "cylinder" for c in (s, t, u)), "contact is not cylindrical")
            axis = s[2]
            require(all(math.hypot(*cross(axis, v)) < ANALYTIC for v in (a.axis, b.axis, t[2], u[2]))
                    and math.hypot(*radial(sub(t[1], u[1]), axis)) < ANALYTIC
                    and abs(t[3] - u[3]) < ANALYTIC
                    and abs(math.hypot(*radial(sub(s[1], t[1]), axis)) - s[3] - t[3]) < ANALYTIC,
                    "native cylinders are not externally tangent")
            result.add(frozenset((a.name, b.name)))
    require(len(set().union(*result)) == 2 * len(result), "overlapping native contact lines")
    return result


def pair_uses(uses, normals):
    forward, reverse = uses
    require(len(forward) == len(reverse) and len(forward) in (1, 2), "unbalanced edge incidence")
    if len(forward) == 1:
        return list(zip(forward, reverse))

    def agree(i, j):
        return (math.dist(normals[i], normals[next_corner(j)]) < 2 * NORMAL
                and math.dist(normals[next_corner(i)], normals[j]) < 2 * NORMAL)

    # The two forward uses must face opposite ways at both stations. Pair
    # only reverse-directed uses whose normals agree at BOTH ends.
    require(all(math.dist(normals[i], mul(normals[j], -1)) < 2 * NORMAL
                for i, j in ((forward[0], forward[1]),
                             (next_corner(forward[0]), next_corner(forward[1])))),
            "contact normals are not opposed")
    if not agree(forward[0], reverse[0]):
        reverse = reverse[::-1]
    require(all(agree(i, j) and not agree(i, other)
                for i, j, other in zip(forward, reverse, reverse[::-1])), "ambiguous contact pairing")
    return list(zip(forward, reverse))


def next_corner(i):
    return i + 1 if i % 3 != 2 else i - 2


def connected(graph, face_ids):
    seen, todo = set(), [0]
    while todo:
        i = todo.pop()
        if i not in seen:
            seen.add(i)
            todo.extend(graph[i])
    require(len(seen) == len(face_ids), "disconnected contact-paired surface")
    seen.clear()
    faces = set()
    for i, fid in enumerate(face_ids):
        if i in seen:
            continue
        require(fid not in faces, "disconnected native face patch")
        faces.add(fid)
        todo = [i]
        while todo:
            j = todo.pop()
            if j not in seen:
                seen.add(j)
                todo.extend(k for k in graph[j] if face_ids[k] == fid)


def fan_cycles(across, positions):
    cycles = [-1] * len(across)
    count = 0
    for start in range(len(across)):
        if cycles[start] != -1:
            continue
        i = start
        while cycles[i] == -1:
            require(positions[i] == positions[start], "fan changes station")
            cycles[i] = count
            i = across[i]
        require(i == start, "open or overlapping vertex fan")
        count += 1
    return cycles, count


def check_path(edge, segments, fans, native_fans):
    links = defaultdict(set)
    corners = defaultdict(set)
    for a, b, i, j in segments:
        require(b not in links[a], "repeated segment on native edge")
        links[a].add(b)
        links[b].add(a)
        corners[a].add(fans[i])
        corners[b].add(fans[j])
    located = []
    for end, p in zip(edge.ends, (edge.a, edge.b)):
        matches = [q for q in links if math.dist(p, q) < POSITION]
        require(len(matches) == 1, "missing or ambiguous native path endpoint")
        q = matches[0]
        require(len(corners[q]) == 1, "native endpoint splits a vertex fan")
        fan, = corners[q]
        require(native_fans.setdefault(end, fan) == fan, "inconsistent native endpoint fan")
        located.append(q)
    start, finish = located
    closed = edge.ends[0] == edge.ends[1]
    require((start == finish) == closed
            and all(len(neighbors) == (1 if not closed and q in located else 2)
                    and len(corners[q]) == 1 for q, neighbors in links.items()),
            "branched or split native edge path")
    if edge.kind == "circle":
        def step(p, q):
            return math.remainder(edge.angle(q) - edge.angle(p), math.tau)
        choices = [q for q in links[start] if step(start, q) > 0]
        require(len(choices) == 1, "ambiguous circle path direction")
        nxt, = choices
    else:
        def step(p, q):
            return math.dist(start, q) - math.dist(start, p)
        nxt, = links[start]
    seen, acc, p = {start}, 0, start
    while True:
        delta = step(p, nxt)
        require(delta > 0 and (edge.kind == "line" or delta < math.pi - edge.slack),
                "native path reverses direction or has an ambiguous arc segment")
        acc += delta
        if nxt == finish:
            break
        require(nxt not in seen, "native path loops early")
        seen.add(nxt)
        after, = links[nxt] - {p}
        p, nxt = nxt, after
    seen.add(finish)
    require(len(seen) == len(links), "disconnected native edge path")
    if edge.kind == "circle":
        require(abs(acc - (edge.hi - edge.lo)) < edge.slack, "circle path does not cover its trim")


def prove(triangles, vertices, edges, contacts, euler):
    positions, normals, face_ids = [], [], []
    groups = defaultdict(lambda: ([], []))
    for fid, tri in triangles:
        ps, ns = zip(*tri)
        a, b, c = map(key, ps)
        area = cross(sub(b, a), sub(c, a))
        require(all(sum(x * y for x, y in zip(n, area)) > 0 for n in ns),
                "zero-area or inconsistently wound triangle")
        indices = range(len(positions), len(positions) + 3)
        positions.extend((a, b, c))
        normals.extend(ns)
        face_ids.append(fid)
        for p, q, j in zip((a, b, c), (b, c, a), indices):
            forward = p < q
            group = groups[(p, q) if forward else (q, p)][not forward]
            require(len(group) < 2, "excessive edge incidence")
            group.append(j)

    by_face = defaultdict(list)
    for e in edges.values():
        if not e.generated:
            by_face[e.pair].append(e)
    across = [-1] * len(positions)
    adj = [[] for _ in triangles]
    segments = defaultdict(list)
    observed = defaultdict(set)
    for (a, b), uses in groups.items():
        pairs = pair_uses(uses, normals)
        routes = []
        for i, j in pairs:
            across[i], across[j] = next_corner(j), next_corner(i)
            adj[i//3].append(j//3)
            adj[j//3].append(i//3)
            pair = tuple(sorted((face_ids[i//3], face_ids[j//3])))
            if len(pairs) == 1 and pair[0] == pair[1]:
                # Interior triangle edges (including generated periodic seams).
                continue
            matches = [e.name for e in by_face.get(pair, ()) if e.on(a) and e.on(b)]
            require(len(matches) == 1, "unmatched or ambiguous native edge segment")
            eid, = matches
            routes.append(eid)
            segments[eid].append((a, b, i, next_corner(i)))
        if len(pairs) == 2:
            contact = frozenset(routes)
            require(contact in contacts, "unexpected four-facet contact")
            observed[contact].add((a, b))
    require(observed.keys() == contacts and segments.keys() == {e.name for e in edges.values() if not e.generated},
            "missing native edge path or tangent contact")
    for contact, occurrences in observed.items():
        require(all({(a, b) for a, b, _, _ in segments[e]} == occurrences for e in contact),
                "incomplete contact incidence")
    connected(adj, face_ids)
    fans, count = fan_cycles(across, positions)
    require(2 * (count - euler) == len(triangles), "native Euler characteristic mismatch")
    native_fans = {}
    for eid, pieces in segments.items():
        check_path(edges[eid], pieces, fans, native_fans)
    require(native_fans.keys() == vertices.keys() and len(set(native_fans.values())) == len(vertices),
            "native vertex multiplicities do not match mesh fans")
    station_fans = defaultdict(set)
    for p, f in zip(positions, fans):
        station_fans[p].add(f)
    known_fans = set(native_fans.values())
    require(all(len(fs) == 1 or fs <= known_fans for fs in station_fans.values()), "extra coincident vertex fan")


def verify(doc, faces, bounds, mesh):
    """Return normally only when both representations match the native topology."""
    try:
        surfaces, boxes, vertices, edges, euler = topology(doc, faces, bounds)
        contacts = native_contacts(edges, surfaces)
        prove(saved_triangles(doc, surfaces, boxes), vertices, edges, contacts, euler)
        prove(converted_triangles(mesh, surfaces, boxes), vertices, edges, contacts, euler)
    except (KeyError, TypeError, IndexError, OverflowError) as err:
        raise ValueError("Invalid imported SOLIDWORKS contact data.") from err
