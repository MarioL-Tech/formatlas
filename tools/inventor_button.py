"""Corroborate the saved compression button's analytic solid and trims."""

import math

from inventor_blends import analytic_curve, check_boundaries, indexed, require, wrapper_link
from inventor_button_history import history


EPS = 1e-9


def xyz(p):
    point = tuple(p[k] for k in "xyz")
    require(all(math.isfinite(x) for x in point))
    return point


def close(a, b):
    return len(a) == len(b) and math.dist(a, b) < EPS


def polar(center, radius, angle, z):
    x, y = center
    return x + radius * math.cos(angle), y + radius * math.sin(angle), z


# A horizontal circle is identified by center, radius, signed sweep and
# (unless full) midpoint. Together these specify the entire directed trim.
def arc(center, radius, z, angle, sweep):
    return (*center, z, radius, sweep,
            *(polar(center, radius, angle + sweep/2, z) if abs(sweep) < math.tau else ()))


def ring(center, radius, z, sign):
    return [arc(center, radius, z, 0, sign * math.tau)]


def vertical(start, end):
    return (*start, *end)


def native_trim(curve, interval, sense):
    lo, hi = interval
    require(math.isfinite(lo) and math.isfinite(hi) and lo < hi
            and sense in ("forward", "reversed"))
    sign = 1 if sense == "forward" else -1
    at = analytic_curve(curve, interval)
    if curve["kind"] == "line":
        require(abs(math.hypot(*xyz(curve["direction"]))-1) < EPS)
        xyz(curve["origin"])
        a, b = tuple(at(lo)), tuple(at(hi))
        return vertical(a, b) if sign > 0 else vertical(b, a)
    x, y, z = xyz(curve["center"])
    axis = xyz(curve["axis"])
    require(close(axis, (0, 0, 1)) or close(axis, (0, 0, -1)))
    sweep = sign * math.copysign(hi-lo, axis[2])
    return (x, y, z, curve["radius"], sweep,
            *(at(lo + (hi-lo)/2) if abs(abs(sweep)-math.tau) >= EPS else ()))


def match(items, expected, same):
    remaining = list(items)
    for target in expected:
        i, = (i for i, item in enumerate(remaining) if same(item, target))
        remaining.pop(i)
    require(not remaining)


def same_loop(actual, expected):
    return len(actual) == len(expected) and any(
        all(close(a, b) for a, b in zip(actual, expected[i:] + expected[:i]))
        for i in range(len(expected)))


def quantity(record, value, unit):
    require(record["status"] == "measured" and record["unit"] == unit and 0 < value < math.inf
            and math.isclose(record["value"], value, rel_tol=1e-9))


def read_faces(geometry, body, entities):
    faces, surfaces, loops, uses, edges, curves = (
        indexed(geometry[k]) for k in ("faces", "surfaces", "loops", "coedges", "edges", "curves"))
    measured = indexed(entities["faces"], "face")
    require(faces.keys() == measured.keys() and len(faces) == body["faces"]
            and {face["surface"] for face in faces.values()} == surfaces.keys()
            and not geometry["procedural_surfaces"] and not geometry["procedural_curves"])
    for face in faces.values():
        row = measured[face["id"]]
        surface = surfaces[face["surface"]]["geometry"]
        s = surface["value"]
        kind = s["kind"]
        origin = xyz(s["origin"])
        axis = xyz(s["normal" if kind == "plane" else "axis"])
        ref = xyz(s["u_axis" if kind == "plane" else "ref_direction"])
        sense = face["sense"]
        require(surface["kind"] == "solved" and kind in ("plane", "cylinder", "cone")
                and (close(axis, (0, 0, 1)) or close(axis, (0, 0, -1)))
                and abs(ref[2]) < EPS and abs(math.hypot(*ref)-1) < EPS
                and sense in ("forward", "reversed") and row["sense"] == sense
                and row["body"] == body["body"] and row["status"] == "measured"
                and row["placement"]["space"] == "model"
                and row["carrier"]["surface"] == face["surface"]
                and row["carrier"]["kind"] == kind and row["carrier"]["analytic"] is True
                and face["loops"]["kind"] == "unspecified")
        sign = 1 if sense == "forward" else -1
        if kind == "plane" and axis[2] < 0:
            sign = -sign
        trims = []
        for name in face["loops"]["loops"]:
            loop = loops.pop(name)
            boundary = loop["boundary"]
            require(loop["face"] == face["id"] and boundary["kind"] == "ring")
            chain = []
            for key in boundary["coedges"]:
                use = uses.pop(key)
                carrier = edges[use["edge"]]["carrier"]
                c = curves[carrier["curve"]]["geometry"]
                require(use["owner_loop"] == name and not use["pcurves"]
                        and c["kind"] == "solved" and c["value"]["kind"] in ("circle", "line"))
                chain.append(native_trim(c["value"], carrier["param_range"], use["sense"]))
            require(chain)
            trims.append(chain)
        require(trims)
        yield s, origin, sign, trims, row["measures"]["area"]
    require(not loops and not uses)


def checked(face, area, *loops):
    match(face[3], loops, same_loop)
    quantity(face[4], area, "mm2")
    return area


def annulus(outer, inner):
    return math.pi * (outer**2 - inner**2)


def frustum(low, high, height):
    return math.pi * height * (low**2 + low*high + high**2) / 3


def cone_radius(face, z):
    s, origin, *_ = face
    angle = s["half_angle"]
    require(s["ratio"] == 1 and 0 < angle < math.pi/2 and s["radius"] > 0)
    return s["radius"] + (z-origin[2]) * s["axis"]["z"] * math.tan(angle)


def full_bounds(face):
    a, b = face[3]
    aa, = a
    bb, = b
    require(len(aa) == len(bb) == 5)
    return sorted((aa[2], bb[2]))


def check(geometry, body, entities, pattern):
    """Check only the visible saved solid; history is not a geometry source."""
    require(body["visible"] is True and body["status"] == "measured" and body["kind"] == "solid"
            and body["placement"]["space"] == "model")
    center, seed, hole, depth = pattern
    x, y = center
    pitch = math.dist(center, seed[:2])
    require(all(math.isfinite(v) for v in (*center, *seed, hole, depth)) and 0 < hole < pitch/math.sqrt(2))
    planes, outer, inner, steps, holes, cones = [], [], [], [], [], []
    for face in read_faces(geometry, body, entities):
        s, origin, sign, trims, _ = face
        coaxial = close(origin[:2], center)
        if s["kind"] == "plane":
            planes.append(face)
        elif s["kind"] == "cone":
            require(coaxial)
            cones.append(face)
        elif not coaxial:
            require(sign == -1 and abs(s["radius"]-hole) < EPS)
            holes.append(face)
        elif sign == 1:
            outer.append(face)
        elif len(trims) == 1:
            steps.append(face)
        else:
            inner.append(face)

    base, lip, ledge, shoulder, cap = sorted(planes, key=lambda face: face[1][2])
    z_base, z_lip, z_ledge, z_shoulder, z_cap = (p[1][2] for p in (base, lip, ledge, shoulder, cap))
    require([p[2] for p in (base, lip, ledge, shoulder, cap)] == [-1, -1, -1, 1, 1])
    boss_low, rim, boss_high = sorted(outer, key=full_bounds)
    bore, = inner
    bevel, countersink = sorted(cones, key=lambda face: -face[2])
    require(bevel[2] == 1 and countersink[2] == -1 and len(steps) == len(holes) == 4)
    z_rim = full_bounds(rim)[0]
    z_bore = full_bounds(bore)[1]
    require(z_base < z_lip < z_ledge < z_rim < z_shoulder < z_bore < z_cap)
    require(abs(seed[2]-z_shoulder) < EPS and seed[2]-depth < z_lip)

    low, large, high, small, step = (face[0]["radius"] for face in (boss_low, rim, boss_high, bore, steps[0]))
    lip_radius = cone_radius(bevel, z_lip)
    mouth = cone_radius(countersink, z_cap)
    require(0 < small < low < pitch-hole < step < pitch+hole < lip_radius < large
            and small < mouth < high < pitch-hole
            and abs(cone_radius(bevel, z_rim)-large) < EPS
            and abs(cone_radius(countersink, z_bore)-small) < EPS
            and all(abs(f[0]["radius"]-step) < EPS for f in steps))

    def r(radius, z, sign):
        return ring(center, radius, z, sign)

    def band(face, a, b, lo, hi):
        sign = face[2]
        return checked(face, math.pi*(a+b)*math.hypot(hi-lo, b-a), r(a, lo, sign), r(b, hi, -sign))

    areas = [band(boss_low, low, low, z_base, z_ledge), band(rim, large, large, z_rim, z_shoulder),
             band(boss_high, high, high, z_shoulder, z_cap), band(bore, small, small, z_base, z_bore),
             band(bevel, lip_radius, large, z_lip, z_rim), band(countersink, small, mouth, z_bore, z_cap),
             checked(base, annulus(low, small), r(low, z_base, -1), r(small, z_base, 1)),
             checked(cap, annulus(high, mouth), r(high, z_cap, 1), r(mouth, z_cap, -1))]

    # Triangle formed by the button axis, hole axis and either crossing.
    alpha = math.acos((pitch**2 + step**2 - hole**2)/(2*pitch*step))
    beta = math.acos((pitch**2 + hole**2 - step**2)/(2*pitch*hole))
    gap = math.pi/2 - 2*alpha
    require(gap > EPS and min(alpha, beta, math.pi-beta) > EPS)
    lens = (step**2*(alpha - math.sin(alpha)*math.cos(alpha))
            + hole**2*(beta - math.sin(beta)*math.cos(beta)))
    disk = math.pi * hole**2
    require(0 < lens < disk)

    phase = math.atan2(seed[1]-y, seed[0]-x)
    lip_path, ledge_path, shoulder_holes, hole_specs, step_specs = [], [], [], [], []
    height = z_ledge-z_lip
    short, long = 2*beta, math.tau-2*beta

    def wall(bottom, top, start, end):
        return [bottom, vertical(polar(center, step, end, z_lip), polar(center, step, end, z_ledge)),
                top, vertical(polar(center, step, start, z_ledge), polar(center, step, start, z_lip))]

    for i in range(4):
        a = phase + i*math.pi/2
        h = polar(center, pitch, a, 0)[:2]
        plus, minus = a+alpha, a-alpha
        start = a+math.pi-beta
        lip_path.extend((arc(h, hole, z_lip, start+short, long), arc(center, step, z_lip, plus, gap)))
        # The downward ledge contour visits the four pairs clockwise.
        ledge_path[0:0] = [arc(center, step, z_ledge, plus+gap, -gap), arc(h, hole, z_ledge, start, short)]
        shoulder_holes.append(ring(h, hole, z_shoulder, -1))

        cut = wall(arc(h, hole, z_lip, start, -long),
                   arc(h, hole, z_ledge, start+short, -short), plus, minus)
        hole_specs.append((h, cut, ring(h, hole, z_shoulder, 1)))
        step_specs.append(wall(arc(center, step, z_lip, plus+gap, -gap),
                               arc(center, step, z_ledge, plus, gap), plus+gap, plus))

    for h, cut, top_ring in hole_specs:
        face, = (f for f in holes if close(f[1][:2], h))
        areas.append(checked(face, hole*(math.tau*(z_shoulder-z_ledge) + long*height), cut, top_ring))
    match([f[3] for f in steps], step_specs, lambda loops, path: len(loops) == 1 and same_loop(loops[0], path))
    for face in steps:
        area = step*gap*height
        quantity(face[4], area, "mm2")
        areas.append(area)
    areas.extend((checked(lip, annulus(lip_radius, step)-4*(disk-lens), r(lip_radius, z_lip, -1), lip_path),
                  checked(ledge, annulus(step, low)-4*lens, r(low, z_ledge, 1), ledge_path),
                  checked(shoulder, annulus(large, high)-4*disk,
                          r(large, z_shoulder, 1), r(high, z_shoulder, -1), *shoulder_holes)))

    # Start with the flange envelope; add the bosses and remove the
    # underside recess, bore, countersink and the four clipped holes.
    volume = math.fsum((frustum(lip_radius, large, z_rim-z_lip), frustum(large, large, z_shoulder-z_rim),
                        frustum(low, low, z_ledge-z_base), frustum(high, high, z_cap-z_shoulder),
                        -frustum(step, step, height), -frustum(small, small, z_bore-z_base),
                        -frustum(small, mouth, z_cap-z_bore), -4*disk*(z_shoulder-z_ledge),
                        -4*(disk-lens)*height))
    quantity(body["area"], math.fsum(areas), "mm2")
    quantity(body["volume"], volume, "mm3")


def edge_box(curve, interval):
    """Include the quadrant extrema inside the directed circle interval."""
    lo, hi = interval
    at = analytic_curve(curve, interval)
    stations = [lo, hi]
    if curve["kind"] == "circle":
        axis = curve["axis"]["z"]
        ref = curve["ref_direction"]
        require(abs(axis) == 1 and ref["z"] == 0)
        phase = math.atan2(ref["y"], ref["x"])
        for i in range(4):
            t = lo + ((i*math.pi/2-phase)*axis-lo) % math.tau
            if t <= hi:
                stations.append(t)
    else:
        require(curve["kind"] == "line")
    points = [at(t) for t in stations]
    return [fn(axis) for fn in (min, max) for axis in zip(*points)]


def graphics(native, geometry, curves):
    # The second graphics parent has no surface references. Account for
    # every record by its curve type and unique trimmed model-space box.
    face_keys = indexed(native["face_native_keys"], "asm_face_key")
    rows = indexed(native["pm_graphics_faces"], "key")
    key, = native["body_native_keys"]
    first = key["asm_body_key"] + 1
    require(sorted(face_keys) == list(range(first, first+19))
            and sorted(rows) == list(range(first, first+57)))
    base = rows[first]
    remaining = []
    for edge in geometry["edges"]:
        carrier = edge["carrier"]
        curve = curves[carrier["curve"]]["geometry"]["value"]
        flags = {"circle": 1375731712, "line": 1358954496}[curve["kind"]]
        remaining.append((flags, edge_box(curve, carrier["param_range"])))
    for i in range(19, 57):
        row = rows[first+i]
        require(row["segment_token"] == base["segment_token"] and row["segment_version_major"] == 24
                and row["parent_reference"] == base["parent_reference"]+1
                and row["parent_reference_qualified"] is True and row["surface_reference"] == 0
                and row["surface_reference_qualified"] is False
                and row["record_ordinal"] == base["record_ordinal"]+i+1
                and row["state"] == row["visibility_state"] == 0 and len(row["bounds"]) == 6)
        match, = (j for j, (flags, box) in enumerate(remaining) if flags == row["flags"]
                  and all(abs(10*x-y) <= 1e-6 for x, y in zip(row["bounds"], box)))
        remaining.pop(match)
    require(not remaining)


def verify(doc, report, body, entities):
    native, geometry = doc["native"]["inventor"], doc["geometry"]
    _, _, _, active = wrapper_link(native, 9)
    # Unlike the shorter chains, one more record intervenes before
    # the history table. Check the actual referenced RSe types.
    records = indexed([r for r in native["rse_records"] if r["token"] == active["segment_token"]], "ordinal")
    require(records[12]["type_id"] == "5c5945f6d5113313100060a6bba647b5"
            and records[13]["type_id"] == "b9b797d780471e8a79d34ebd1476eab0"
            and records[14]["type_id"] == "d5088bf77546a3443532fa8e4d94abf5"
            and records[14]["payload_len"] == 230)
    pattern = history(doc, report)
    curves = indexed(geometry["curves"])
    values = {s["id"]: s["geometry"]["value"] for s in geometry["surfaces"]}
    check_boundaries(geometry, indexed(geometry["faces"]), values, curves, {}, rod=True)
    check(geometry, body, entities, pattern)
    graphics(native, geometry, curves)
