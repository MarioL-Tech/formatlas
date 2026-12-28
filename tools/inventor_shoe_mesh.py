"""Check the clutch shoe's OCCT display mesh without changing its bytes."""

from collections import defaultdict
import math
import struct

from inventor_blends import indexed, require


EPS = 1e-6  # mm
FACE_COUNT = 54
MAGIC = b"formatlas-mesh-v4\n"


def sub(a, b):
    return tuple(x-y for x, y in zip(a, b))


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    x, y, z = a
    u, v, w = b
    return y*w-z*v, z*u-x*w, x*v-y*u


def xyz(p):
    return tuple(p[k] for k in "xyz")


def decode(data):
    end = data.find(b"\n", len(MAGIC), len(MAGIC)+128)
    require(data.startswith(MAGIC) and end > 0)
    header = data[len(MAGIC):end].split(b" ")
    require(len(header) == 5 and header[2:4] == [b"detail", b"mm"]
            and header[0].isdigit() and header[1].isdigit())
    nt, nv = map(int, header[:2])
    scale = float(header[4])
    require(FACE_COUNT <= nt <= 30000 and 3*FACE_COUNT <= nv <= 20000
            and 0 < scale <= 10000 and len(data) == end+1+24*nv+12*nt)
    raw = memoryview(data)[end+1:]
    vertices = list(struct.iter_unpack("<6f", raw[:24*nv]))
    for v in vertices:
        require(math.hypot(*v[:3]) <= 1+EPS and abs(math.hypot(*v[3:])-1) <= EPS)
    return scale, [v[:3] for v in vertices], [v[3:] for v in vertices], raw[24*nv:]


def mesh_patches(points, normals, triangles):
    """Recover the writer's contiguous index blocks and closed directed edges."""
    parents = list(range(len(points)))

    def root(i):
        while i != parents[i]:
            parents[i] = parents[parents[i]]
            i = parents[i]
        return i

    edges = {}
    starts = []
    for ia, ib, ic in struct.iter_unpack("<III", triangles):
        require(max(ia, ib, ic) < len(points))
        a, b, c = points[ia], points[ib], points[ic]
        normal = cross(sub(b, a), sub(c, a))
        length = math.hypot(*normal)
        require(length > 0 and all(dot(normal, normals[i]) > .85*length for i in (ia, ib, ic)))
        starts.append(ia)
        for u, v in ((ia, ib), (ib, ic)):
            x, y = sorted((root(u), root(v)))
            parents[y] = x
        for pair in ((a, b), (b, c), (c, a)):
            require(pair not in edges)
            edges[pair] = ia

    owners = [root(i) for i in range(len(points))]
    blocks = defaultdict(list)
    for i, owner in enumerate(owners):
        blocks[owner].append(i)
    require(len(blocks) == FACE_COUNT and owners == sorted(owners)
            and all(len(block) >= 3 for block in blocks.values()))
    order = [owners[i] for i in starts]
    require(order == sorted(order))
    for edge, i in edges.items():
        edges[edge] = owners[i]
    neighbors = defaultdict(set)
    for (a, b), owner in edges.items():
        require((b, a) in edges)
        neighbors[owner].add(edges[b, a])
    # The source has one solid: index patches must meet across the shell.
    pending, visited = [0], set()
    while pending:
        owner = pending.pop()
        if owner not in visited:
            visited.add(owner)
            pending.extend(neighbors[owner] - visited)
    require(len(visited) == FACE_COUNT)
    return list(blocks.values()), edges


def shared_path(points, forward, reverse, edges):
    """The two patches must use the same simple boundary chain in reverse."""
    common = {points[i] for i in forward} & {points[i] for i in reverse}
    require(3 <= len(common) <= 64)
    path = {}
    for (a, b), owner in edges.items():
        if a in common and b in common and owner == forward[0] and edges[b, a] == reverse[0]:
            require(a not in path)
            path[a] = b
    first = common.difference(path.values())
    require(len(path) == len(common)-1 and len(first) == 1)
    chain = [next(iter(first))]
    for _ in range(len(path)):
        require(chain[-1] in path)
        chain.append(path.pop(chain[-1]))
    require(set(chain) == common)
    return chain


def bezier(span, t):
    s = 1-t
    return tuple(s**3*a+3*s*s*t*b+3*s*t*t*c+t**3*d for a, b, c, d in zip(*span))


def fit_stations(ends, spans, stations, tolerance):
    """Witness each interior station on an original (not end-corrected) span."""
    require(1 <= len(spans) <= 20 and all(len(s) == 4 for s in spans)
            and all(a[-1] == b[0] for a, b in zip(spans, spans[1:]))
            and all(math.dist(a, b) <= tolerance for a, b in zip(ends, (spans[0][0], spans[-1][-1]))))
    # The source fits are transverse in XY, including at the tangencies.
    # Invert the dominant transverse coordinate to find an ordered witness.
    axis = max(range(2), key=lambda k: abs(ends[1][k]-ends[0][k]))
    sign = 1 if ends[0][axis] < ends[1][axis] else -1
    controls = [[sign*p[axis] for p in span] for span in spans]
    require(all(a < b for row in controls for a, b in zip(row, row[1:])))
    targets = [sign*p[axis] for p in stations]
    require(all(a < b for a, b in zip(targets, targets[1:])))
    for point, target in zip(stations, targets):
        require(min(math.dist(point, end) for end in ends) > EPS
                and controls[0][0] < target < controls[-1][-1])
        j = next(i for i, row in enumerate(controls) if target <= row[-1])
        lo, hi = 0., 1.
        for _ in range(32):
            mid = (lo+hi)*.5
            if sign*bezier(spans[j], mid)[axis] < target:
                lo = mid
            else:
                hi = mid
        require(math.dist(point, bezier(spans[j], (lo+hi)*.5)) <= EPS)


def check_patch(surface, sense, bbox, indices, world, normals, allowed):
    kind = surface["kind"]
    require(kind in ("plane", "cylinder", "torus") and sense in ("forward", "reversed"))
    axis = xyz(surface["normal" if kind == "plane" else "axis"])
    length = math.hypot(*axis)
    require(abs(length-1) <= EPS)
    axis = tuple(v/length for v in axis)
    base = xyz(surface["center" if kind == "torus" else "origin"])
    sign = 1 if sense == "forward" else -1
    low, high = (xyz(bbox["boundary"][end]) for end in ("min", "max"))
    for i in indices:
        point = world[i]
        require(all(a-EPS <= x <= b+EPS for x, a, b in zip(point, low, high)))
        q = sub(point, base)
        h = dot(q, axis)
        if kind == "plane":
            normal, residual = axis, abs(h)
        else:
            radial = sub(q, tuple(h*a for a in axis))
            rho = math.hypot(*radial)
            require(rho > 0)
            if kind == "cylinder":
                normal, residual = radial, abs(rho-surface["radius"])
            else:
                ring = surface["major_radius"]
                normal = tuple(r*(1-ring/rho)+h*a for r, a in zip(radial, axis))
                residual = abs(math.hypot(rho-ring, h)-abs(surface["minor_radius"]))
        length = math.hypot(*normal)
        require(length > 0 and sign*dot(normal, normals[i]) > .99999*length
                and residual <= allowed.get(i, EPS))


def verify(data, geometry, entities, fits):
    """Verify ordered source carriers without modifying data.

    Source-checked fits map (forward face, reversed face) to native ends,
    original cubic spans in parameter order, and a local tolerance in mm.
    """
    faces = indexed(geometry["faces"])
    rows = entities["faces"]
    require(len(faces) == len(rows) == FACE_COUNT and set(indexed(rows, "face")) == faces.keys()
            and len(fits) == 4)
    surfaces = indexed(geometry["surfaces"])
    scale, points, normals, triangles = decode(data)
    patches, edges = mesh_patches(points, normals, triangles)
    by_face = {row["face"]: block for row, block in zip(rows, patches)}

    # Recover only a translation, from all eight directed seam endpoints.
    # The helper's scale is visible in the header; the origin isn't.
    offsets, paths = [], []
    for (forward, reverse), (ends, spans, tolerance) in fits.items():
        require(forward != reverse and len(ends) == 2 and 0 < tolerance <= .01)
        chain = shared_path(points, by_face[forward], by_face[reverse], edges)
        for end, point in zip(ends, (chain[0], chain[-1])):
            offsets.append(sub(end, tuple(x*scale for x in point)))
        paths.append((chain, ends, spans, tolerance, by_face[forward], by_face[reverse]))
    offset = tuple(math.fsum(col)/len(offsets) for col in zip(*offsets))
    require(all(math.dist(offset, shift) <= EPS for shift in offsets))

    def place(point):
        return tuple(x*scale+y for x, y in zip(point, offset))

    allowed = {}
    for chain, ends, spans, tolerance, forward, reverse in paths:
        fit_stations(ends, spans, [place(p) for p in chain[1:-1]], tolerance)
        stations = set(chain[1:-1])
        for patch in (forward, reverse):
            for i in patch:
                if points[i] in stations:
                    require(i not in allowed)
                    allowed[i] = tolerance
    world = [place(p) for p in points]
    for row, patch in zip(rows, patches):
        face = faces[row["face"]]
        carrier = surfaces[face["surface"]]["geometry"]["value"]
        require(row["carrier"]["surface"] == face["surface"] and row["sense"] == face["sense"])
        check_patch(carrier, face["sense"], row["measures"]["bbox"], patch, world, normals, allowed)
