"""Verify the saved three-flat clutch bell, not a reconstruction for display."""

import math
from math import acos, acosh, cos, pi, sin, sqrt, tau

from inventor_bell_history import history
from inventor_blends import check_boundaries, check_edge_boxes, indexed, require
from inventor_button import arc, close, edge_box, frustum, native_trim, polar, quantity, ring, same_loop, xyz


def conic(curve, interval, ends, plane, cone):
    """Prove the entire rational quadratic lies on both supports."""
    lo, hi = interval
    require(0 <= lo < hi < 1 and curve["degree"] == 2 and curve["periodic"] is False
            and curve["knots"] == [lo]*3 + [hi]*3 and curve["poles"]["kind"] == "rational"
            and plane["kind"] == "plane" and plane["normal"]["z"] == 0
            and cone["kind"] == "cone" and cone["axis"]["z"] == 1)
    poles = curve["poles"]["points"]
    points = [xyz(p["point"]) for p in poles]
    require(len(points) == 3 and close(points[0], xyz(ends[0])) and close(points[2], xyz(ends[1]))
            and all(min(a, c) <= b <= max(a, c) for a, b, c in zip(*points))
            and min(points[0][2], points[2][2]) < points[1][2] < max(points[0][2], points[2][2]))
    controls = []
    for pole in poles:
        p, w = pole["point"], pole["weight"]
        require(0.5 < w < 2 and abs(sum((p[k]-plane["origin"][k])*plane["normal"][k] for k in "xyz")) < 1e-9)
        x, y, z = (p[k]-cone["origin"][k] for k in "xyz")
        require(cone["radius"]+z > 0)
        controls.append((w*x, w*y, w*(cone["radius"]+z)))
    # Homogeneous coefficients of X² + Y² - R² on a 45-degree cone.
    for k in range(5):
        residual = sum(math.comb(2, i)*math.comb(2, j)*(x*u+y*v-r*s)
                       for i, (x, y, r) in enumerate(controls)
                       for j, (u, v, s) in enumerate(controls) if i+j == k)
        require(abs(residual) < 1e-9)
    return [fn(axis) for fn in (min, max) for axis in zip(*points)]


def cone_circle(cone, curve):
    # Squared distance to the axis also accepts the opposite nappe.
    # These horizontal circles must have the positive signed radius.
    require(curve["kind"] == "circle")
    height = (curve["center"]["z"]-cone["origin"]["z"])*cone["axis"]["z"]
    radius = cone["radius"] + height*math.tan(cone["half_angle"])
    require(radius > 0 and abs(radius-curve["radius"]) < 1e-9)


def boundaries(native, geometry, surfaces, curves):
    exact = indexed(geometry["procedural_curves"], "curve")
    require(len(exact) == 6 and not geometry["procedural_surfaces"])
    points = indexed(geometry["points"])
    vertices = indexed(geometry["vertices"])
    require(len(vertices) == len(points) == len({xyz(p["position"]) for p in points.values()}) == 39
            and points.keys() == {v["point"] for v in vertices.values()}
            and vertices.keys() == {e["ends"][k] for e in geometry["edges"] for k in ("start", "end")})
    boxes = []
    trims = {}

    def check(edge, curve, ends, sides):
        carrier = edge["carrier"]
        key, interval = carrier["curve"], carrier["param_range"]
        kind = curve["kind"]
        require(curves[key]["geometry"]["kind"] == "solved" and kind in ("nurbs", "line", "circle"))
        if kind == "nurbs":
            require(exact.pop(key)["definition"] == {"kind": "exact", "cache": {"fit_tolerance": 0.0}})
            plane, cone = sorted((s for _, s, _ in sides.values()), key=lambda s: s["kind"], reverse=True)
            boxes.append((1409286144, conic(curve, interval, ends, plane, cone)))
        else:
            boxes.append((1375731712 if kind == "circle" else 1358954496, edge_box(curve, interval)))
        for sense, (use, support, _) in sides.items():
            if kind == "nurbs":
                a, b = map(xyz, ends if sense == "forward" else ends[::-1])
                trims[use["id"]] = (*a, *b, 1)
            else:
                if support["kind"] == "cone":
                    cone_circle(support, curve)
                trims[use["id"]] = native_trim(curve, interval, sense)

    faces = indexed(geometry["faces"])
    check_boundaries(geometry, faces, surfaces, curves, {}, rod=True, check_edge=check)
    require(not exact)
    check_edge_boxes(native, 26, 54, boxes, face_offset=5)
    # The face records follow key order with a surface-reference stride
    # of three. The next parent contains the edge boxes.
    rows = sorted(native["pm_graphics_faces"], key=lambda row: row["key"])
    for i, row in enumerate(rows[:26]):
        require(row["record_ordinal"] == rows[0]["record_ordinal"]+i
                and row["surface_reference"] == rows[0]["surface_reference"]+3*i
                and row["surface_reference_qualified"] is False)
    return trims


def section(center, dims):
    """Return the expected oriented loops, areas and volume in millimetres."""
    outer, height, wall = dims[36]/2, dims[42], dims[54]
    hub, length, seat = dims[79]/2, dims[85], dims[168]/2
    depth, bevel = dims[174], dims[245]
    bore, inner, flat = seat-dims[230], outer-wall, outer-dims[118]
    require(0 < bore < seat < seat+bevel < hub-bevel < hub < flat < inner
            and inner+bevel < outer-bevel < outer < 10000 and flat > outer/2
            and 0 < bevel < wall < height-bevel < 10000 and bevel < depth < (length+wall)/2
            and depth > wall and length < 10000)
    bottom, top = -length, height-bevel
    lo, hi = bottom+depth, wall-depth
    rim = outer-bevel
    faces = []

    def circle(r, z, sign):
        return ring(center, r, z, sign)

    def annulus(z, a, b, up):
        faces.append(("plane", (0, 0, up), pi*(b*b-a*a), [circle(b, z, up), circle(a, z, -up)]))

    def band(z0, z1, a, b, sign):
        area = pi*(a+b)*math.hypot(z1-z0, b-a)
        faces.append(("cylinder" if a == b else "cone", (sign,), area,
                      [circle(a, z0, sign), circle(b, z1, -sign)]))

    # Stepped through bore, outside of the hub and the two lip chamfers.
    annulus(bottom, seat+bevel, hub-bevel, -1)
    band(bottom, bottom+bevel, hub-bevel, hub, 1)
    band(bottom+bevel, 0, hub, hub, 1)
    band(bottom, bottom+bevel, seat+bevel, seat, -1)
    band(bottom+bevel, lo, seat, seat, -1)
    annulus(lo, bore, seat, -1)
    band(lo, hi, bore, bore, -1)
    annulus(hi, bore, seat, 1)
    band(hi, wall-bevel, seat, seat, -1)
    band(wall-bevel, wall, seat, seat+bevel, -1)
    band(top, height, inner, inner+bevel, -1)
    annulus(height, inner+bevel, rim, 1)
    band(top, height, outer, rim, 1)

    # The three flats clip the base only, including its taper. Integrate
    # circular segments up the taper, not a constant-width approximation.
    def width(r):
        return sqrt(r*r-flat*flat)

    def cap(r):
        return r*r*acos(flat/r)-flat*width(r)

    def clipped(r):
        return pi*r*r-3*cap(r)

    def integral(r):
        return r**3*(pi/3-acos(flat/r))+2*flat*r*width(r)-flat**3*acosh(r/flat)

    def side(r):
        return r*width(r)-flat*flat*acosh(r/flat)

    wall_area = side(outer)-side(rim)+2*(wall-bevel)*width(outer)
    taper_area = sqrt(2)*(clipped(outer)-clipped(rim))/3
    outer_area = outer*(tau*(top-bevel)-6*acos(flat/outer)*(wall-bevel))
    low, high, outside, inside = [], [], [], []
    pitch = tau/3
    for i in range(3):
        angle = pi/2 + i*pitch

        def ends(r, z):
            alpha = acos(flat/r)
            return (polar(center, r, angle-alpha, z), polar(center, r, angle+alpha, z))

        def span(r, z, start, sweep):
            return arc(center, r, z, angle+start, sweep)

        a, b, c = (acos(flat/r) for r in (rim, outer, inner))
        p, q = ends(rim, 0)
        u, v = ends(outer, bevel)
        x, y = ends(outer, wall)
        s, t = ends(inner, wall)
        # A seventh field distinguishes a conic from a straight segment.
        faces.append(("plane", (cos(angle), sin(angle), 0), wall_area, [[
            (*q, *v, 1), (*v, *y), (*y, *t), (*t, *s), (*s, *x), (*x, *u), (*u, *p, 1), (*p, *q)]]))
        faces.append(("plane", (0, 0, -1), cap(outer)-cap(inner), [[
            span(inner, wall, -c, 2*c), (*t, *y), span(outer, wall, b, -2*b), (*x, *s)]]))
        next_p = polar(center, rim, angle+pitch-a, 0)
        next_u = polar(center, outer, angle+pitch-b, bevel)
        faces.append(("cone", (1,), taper_area, [[
            (*v, *q, 1), span(rim, 0, a, pitch-2*a), (*next_p, *next_u, 1),
            span(outer, bevel, pitch-b, 2*b-pitch)]]))
        outside.extend([(*u, *x), span(outer, wall, -b, 2*b), (*y, *v),
                        span(outer, bevel, b, pitch-2*b)])
        high.extend([(*s, *t), span(inner, wall, c, pitch-2*c)])
        low[:0] = [span(rim, 0, pitch-a, 2*a-pitch), (*q, *p)]
        inside[:0] = [span(inner, wall, pitch-c, 2*c-pitch), span(inner, wall, c, -2*c)]

    faces.extend([
        ("cylinder", (1,), outer_area, [outside, circle(outer, top, -1)]),
        ("cylinder", (-1,), tau*inner*(top-wall), [inside, circle(inner, top, 1)]),
        ("plane", (0, 0, -1), clipped(rim)-pi*hub**2, [low, circle(hub, 0, 1)]),
        ("plane", (0, 0, 1), clipped(inner)-pi*(seat+bevel)**2, [high, circle(seat+bevel, wall, -1)]),
    ])
    volume = math.fsum((integral(outer)-integral(rim), clipped(outer)*(wall-bevel),
        pi*(outer**2-inner**2)*(top-wall), frustum(outer, rim, bevel), -frustum(inner, inner+bevel, bevel),
        frustum(hub-bevel, hub, bevel), pi*hub**2*(length-bevel), -2*frustum(seat+bevel, seat, bevel),
        -2*pi*seat**2*(depth-bevel), -pi*bore**2*(hi-lo)))
    return faces, volume


def verify(doc, report, body, entities):
    center, dims = history(doc, report)
    expected, volume = section(center, dims)
    quantity(body["volume"], volume, "mm3")
    quantity(body["area"], math.fsum(area for _, _, area, _ in expected), "mm2")
    geometry = doc["geometry"]
    surfaces = {s["id"]: s["geometry"]["value"] for s in geometry["surfaces"]}
    curves = indexed(geometry["curves"])
    require(len(surfaces) == len(geometry["surfaces"]) == 26 and len(curves) == 46)
    for s in surfaces.values():
        kind = s["kind"]
        require(kind in ("plane", "cylinder", "cone"))
        plane = kind == "plane"
        origin = xyz(s["origin"])
        axis = xyz(s["normal" if plane else "axis"])
        ref = xyz(s["u_axis" if plane else "ref_direction"])
        require(abs(math.hypot(*axis)-1) < 1e-12 and abs(math.hypot(*ref)-1) < 1e-12
                and abs(sum(a*b for a, b in zip(axis, ref))) < 1e-12)
        if not plane:
            require(close(origin[:2], center) and abs(axis[2]) == 1 and axis[:2] == (0, 0) and s["radius"] > 0)
        if kind == "cone":
            require(s["ratio"] == 1 and abs(s["half_angle"]-pi/4) < 1e-12)
    trims = boundaries(doc["native"]["inventor"], geometry, surfaces, curves)
    measured = indexed(entities["faces"], "face")
    loops = indexed(geometry["loops"])
    for face in geometry["faces"]:
        s = surfaces[face["surface"]]
        row = measured[face["id"]]
        require(row["sense"] == face["sense"] in ("forward", "reversed")
                and face["loops"]["kind"] == "unspecified")
        sign = 1 if face["sense"] == "forward" else -1
        axis = tuple(sign*x for x in xyz(s["normal"])) if s["kind"] == "plane" else (sign,)
        paths = [[trims[k] for k in loops[j]["boundary"]["coedges"]] for j in face["loops"]["loops"]]
        i, = (i for i, (kind, direction, _, target) in enumerate(expected)
              if kind == s["kind"] and close(axis, direction) and len(paths) == len(target)
              and all(any(same_loop(chain, path) for path in paths) for chain in target))
        quantity(row["measures"]["area"], expected.pop(i)[2], "mm2")
    require(not expected)
