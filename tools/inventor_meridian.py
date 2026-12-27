"""Verify a closed axial section of the version-24 Inventor slide boot."""

from collections import Counter
import math

from inventor_blends import check_boundaries, indexed, require, verify_scale


def _box(x, points):
    radius = max(r for r, _ in points)
    ys = [y for _, y in points]
    return [x-radius, min(ys), -radius, x+radius, max(ys), radius]


def _axial(axis):
    require(abs(axis["y"]) == 1 and math.hypot(axis["x"], axis["z"]) < 1e-14)
    return axis["y"]


def _station(curve, x):
    c = curve["value"]
    center, ref = c["center"], c["ref_direction"]
    require(curve["kind"] == "solved" and c["kind"] == "circle"
            and math.hypot(center["x"]-x, center["z"]) < 1e-10
            and abs(ref["x"]) == 1 and math.hypot(ref["y"], ref["z"]) < 1e-14
            and 0.001 < c["radius"] < 1000 and abs(center["y"]) < 1000)
    return (c["radius"], center["y"]), _axial(c["axis"])


def _section(g, faces, surfaces, x):
    """Signed coedge uses determine the traversal, not face or edge order."""
    curves = indexed(g["curves"])
    check_boundaries(g, faces, surfaces, curves, {})
    edges, loops, uses = (indexed(g[k]) for k in ("edges", "loops", "coedges"))
    require(len(edges) == len(curves) == len({e["ends"]["start"] for e in edges.values()})
            == len({v["point"] for v in g["vertices"]}) == 36)
    stations = {}
    for key, edge in edges.items():
        carrier = edge["carrier"]
        require(edge["ends"]["start"] == edge["ends"]["end"]
                and carrier["param_range"] in ([0, math.tau], [-math.pi, math.pi]))
        stations[key] = _station(curves[carrier["curve"]]["geometry"], x)
    following = {}
    for key, face in faces.items():
        ends = {}
        require(face["loops"]["kind"] == "unspecified")
        for loop in face["loops"]["loops"]:
            boundary = loops[loop]["boundary"]
            require(not boundary["vertex_uses"])
            name, = boundary["coedges"]
            use = uses[name]
            edge = use["edge"]
            side = stations[edge][1] * (1 if use["sense"] == "forward" else -1)
            require(side not in ends)
            ends[side] = edge
        require(ends[1] not in following)
        following[ends[1]] = (key, ends[-1])
    start = current = next(iter(edges))
    while following:
        key, other = following.pop(current)
        yield key, stations[current][0], stations[other][0]
        current = other
    require(current == start)


def _arc(s, a, b, sign, params):
    """Integrate 2πr ds and πr² dy on the oriented minor arc."""
    major, minor = s["major_radius"], abs(s["minor_radius"])
    h = s["center"]["y"]
    require(0.001 <= minor < major <= 1000 and s["minor_radius"] == sign*minor
            and s["ref_direction"] == dict(x=0, y=0, z=1) and s["axis"]["y"] == 1
            and params["center"]["value"] == s["center"] and params["axis_direction"]["value"] == s["axis"]
            and params["minor_radius"]["value"] == minor and params["major_radius"]["value"] == major)
    for r, y in (a, b):
        require(abs(math.hypot(r-major, y-h)-minor) < 1e-10)
    t = math.atan2(a[1]-h, a[0]-major)
    sweep = math.remainder(math.atan2(b[1]-h, b[0]-major)-t, math.tau)
    require(0 < sweep*sign < math.pi)
    end = t+sweep

    def primitive(angle):
        u = math.sin(angle)
        return math.pi*minor*(major**2*u + major*minor*(angle+u*math.cos(angle))
                              + minor**2*(u-u**3/3))

    def point(angle):
        return major+minor*math.cos(angle), h+minor*math.sin(angle)

    area = math.tau*minor*abs(major*sweep+minor*(math.sin(end)-math.sin(t)))
    volume = primitive(end)-primitive(t)
    extrema = [point(i*math.pi/2) for i in range(-4, 5) if min(t, end) < i*math.pi/2 < max(t, end)]
    count = math.ceil(abs(sweep)*48/math.pi)
    half = abs(sweep)/(2*count)
    sag = minor*(1-math.cos(half))
    samples = []
    for j in range(count+1):
        angle = t+sweep*j/count
        # Preserve the shared native circle at each join, including creases.
        xy = a if j == 0 else b if j == count else point(angle)
        samples.append((*xy, sign*math.cos(angle), sign*math.sin(angle)))
    return area, volume, extrema, [(p, q, sag, half) for p, q in zip(samples, samples[1:])]


def _straight(s, a, b, sign, params):
    r, y = a
    R, Y = b
    axis = s["axis"]["y"]
    if s["kind"] == "cone":
        angle = s["half_angle"]
        require(0 < angle < math.pi/2 and s["ratio"] == 1 and s["ref_direction"] == dict(x=-1, y=0, z=0)
                and params["reference_point"]["value"] == s["origin"]
                and params["opening_direction"]["value"] == s["axis"]
                and params["reference_radius"]["value"] == s["radius"] and params["half_angle"]["value"] == angle)
    else:
        angle = 0
        require(sign == axis == -1 and s["ref_direction"] == dict(x=1, y=0, z=0)
                and params["axis_point"]["value"] == s["origin"] and params["axis_direction"]["value"] == s["axis"]
                and params["radius"]["value"] == s["radius"])
    length = math.hypot(R-r, Y-y)
    normal = sign*math.cos(angle), -sign*axis*math.sin(angle)
    require(0 < s["radius"] < 1000 and length > 1e-6
            and math.dist(normal, ((Y-y)/length, (r-R)/length)) < 1e-9)
    for radius, height in (a, b):
        require(abs((radius-s["radius"])*normal[0]+(height-s["origin"]["y"])*normal[1]) < 1e-10)
    area = math.pi*(r+R)*length
    volume = math.pi*(Y-y)*(r*r+r*R+R*R)/3
    return area, volume, [], [((*a, *normal), (*b, *normal), 0, 0)]


def _limits(s, x, a, b, extrema, box, tight_bounds):
    boundary = [box["boundary"][end][k] for end in ("min", "max") for k in "xyz"]
    require(math.dist(boundary, _box(x, [a, b])) < 1e-9)
    actual = _box(x, [a, b, *extrema])
    expected = actual.copy()
    if s["kind"] == "cone":
        # cadmpeg 0.7.11's periodic extent includes an off-trim apex
        # within 0.01 mm. Verify that result independently; use only the
        # two original circles for graphics comparison and tessellation.
        apex = s["origin"]["y"]-s["axis"]["y"]*s["radius"]/math.tan(s["half_angle"])
        require(apex < actual[1] or apex > actual[4])
        if min(abs(apex-a[1]), abs(apex-b[1])) <= 0.01:
            expected[1] = min(expected[1], apex)
            expected[4] = max(expected[4], apex)
    require(math.dist(tight_bounds(box), expected) < 1e-9)
    return actual


def profile(doc, body, entities, tight_bounds):
    g = doc["geometry"]
    region, = g["regions"]
    shell, = g["shells"]
    require(doc["tolerances"]["angular"] == 1e-10
            and math.isclose(doc["tolerances"]["linear"], 1e-5, rel_tol=1e-14)
            and region["body"] == body["body"] and region["shells"] == [shell["id"]]
            and shell["region"] == region["id"] and not shell["members"])
    faces = indexed(g["faces"])
    rows = indexed(entities["faces"], "face")
    surfaces = {k: v["geometry"]["value"] for k, v in indexed(g["surfaces"]).items()}
    require(Counter(s["kind"] for s in surfaces.values()) == dict(cone=22, torus=13, cylinder=1)
            and sum(s.get("minor_radius", 0) < 0 for s in surfaces.values()) == 6)
    cylinder, = (s for s in surfaces.values() if s["kind"] == "cylinder")
    x = cylinder["origin"]["x"]
    bounds, segments = {}, []
    area = volume = 0
    for key, a, b in _section(g, faces, surfaces, x):
        face, row = faces[key], rows[key]
        s = surfaces[face["surface"]]
        carrier = row["carrier"]
        origin = s.get("origin", s.get("center"))
        _axial(s["axis"])
        normal = "surface" if face["sense"] == "forward" else "reversed"
        require(math.hypot(origin["x"]-x, origin["z"]) < 1e-10 and face["sense"] in ("forward", "reversed")
                and row["orientation"]["declared_normal"] == row["orientation"]["loop_normal"] == normal
                and carrier["kind"] == s["kind"] and carrier["surface"] == face["surface"])
        integrate = _arc if s["kind"] == "torus" else _straight
        da, dv, extrema, spans = integrate(s, a, b, 1 if face["sense"] == "forward" else -1, carrier["parameters"])
        require(math.isclose(da, row["measures"]["area"]["value"], rel_tol=1e-9))
        area += da
        volume += dv
        segments.extend(spans)
        bounds[key] = _limits(s, x, a, b, extrema, row["measures"]["bbox"], tight_bounds)
    overall = [min(col) if i < 3 else max(col) for i, col in enumerate(zip(*bounds.values()))]
    require(math.dist(overall, tight_bounds(body["bbox"])) < 1e-9
            and body["area"]["status"] == "measured" and body["area"]["unit"] == "mm2"
            and math.isclose(area, body["area"]["value"], rel_tol=1e-10)
            and volume > 0 and body["volume"]["status"] == "measured" and body["volume"]["unit"] == "mm3"
            and math.isclose(volume, body["volume"]["value"], rel_tol=1e-10))
    return cylinder, bounds, segments


def preview(doc, report, measured, entities, tight_bounds):
    from inventor_boot import history
    from inventor_revolve import mesh
    body, = measured["bodies"]
    require(body["volume"]["value"] == measured["document"]["closed_volume"]["value"])
    cylinder, bounds, segments = profile(doc, body, entities, tight_bounds)
    verify_scale(doc, report, measured, entities, tight_bounds, meridian_bounds=bounds)
    history(doc, report, cylinder)
    return mesh(segments)
