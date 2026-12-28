"""Check the current Inventor clutch shoe, not a feature reconstruction."""

from collections import Counter
import math

from inventor_blends import analytic_curve, check_boundaries, check_edge_boxes, indexed, require, wrapper_link


def xyz(p):
    return tuple(p[k] for k in "xyz")


def cross(a, b):
    return tuple(a[i-2]*b[i-1]-a[i-1]*b[i-2] for i in range(3))


def validate_surface(surface):
    kind = surface["kind"]
    require(kind in ("plane", "cylinder", "torus"))
    axis = xyz(surface["normal" if kind == "plane" else "axis"])
    ref = xyz(surface["u_axis" if kind == "plane" else "ref_direction"])
    require(all(abs(math.hypot(*v)-1) < 1e-12 for v in (axis, ref, cross(axis, ref))))
    if kind == "torus":
        require(surface["major_radius"] > surface["minor_radius"] > 0)
    if kind == "cylinder":
        require(surface["radius"] > 0)


def on_surface(surface, point):
    kind = surface["kind"]
    axis = xyz(surface["normal" if kind == "plane" else "axis"])
    d = tuple(x-y for x, y in zip(point, xyz(surface["center" if kind == "torus" else "origin"])))
    height = sum(x*y for x, y in zip(d, axis))
    if kind == "plane":
        return abs(height) < 1e-9
    radius = math.hypot(*cross(d, axis))
    if kind == "cylinder":
        return abs(radius-surface["radius"]) < 1e-9
    return abs(math.hypot(radius-surface["major_radius"], height)-surface["minor_radius"]) < 1e-9


def analytic_box(curve, interval, supports):
    # A torus has implicit degree four: check through the fourth harmonic
    # on a circle, or a quartic on a line. Use full-period stations even
    # when only a short arc is trimmed from the carrier.
    point = analytic_curve(curve, interval)
    lo, hi = interval
    stations = [lo, hi]
    if curve["kind"] == "circle":
        u = xyz(curve["ref_direction"])
        v = cross(xyz(curve["axis"]), u)
        for a, b in zip(u, v):
            t = lo + (math.atan2(b, a)-lo) % math.pi
            for x in (t, t+math.pi):
                if x < hi:
                    stations.append(x)
        probes = [math.tau*i/9 for i in range(9)]
    else:
        require(curve["kind"] == "line" and abs(math.hypot(*xyz(curve["direction"]))-1) < 1e-12
                and all(s["kind"] != "torus" for s in supports))
        probes = (-1, 0, 1)
    require(all(on_surface(s, point(t)) for t in probes for s in supports))
    points = [point(t) for t in stations]
    return [fn(col) for fn in (min, max) for col in zip(*points)]


def diagnostics(report, copies, procedures):
    expected = {
        "geometry.construction-carrier-not-written": ("geometry_not_transferred",
            "4 construction-only geometry carrier(s) were not written; the written geometry does not "
            "depend on them: " + ", ".join(f"'{key}'" for key in sorted(copies))),
        "geometry.procedural-reduced-to-carrier": ("procedural_reduced",
            "0 procedural surface definition(s) and 4 procedural curve definition(s) were reduced to "
            "their solved STEP carriers: " + ", ".join(sorted(procedures))),
    }
    for loss in report["export"]["losses"]:
        value = loss["code"]["value"]
        if value["code"].startswith("geometry."):
            kind, message = expected.pop(value["code"])
            require(value["namespace"] == "step" and value["kind"] == kind
                    and loss["severity"] == "info" and loss["message"] == message)
    require(not expected)


def fitted(procedure, copies, curve, interval, ends, supports):
    import inventor_shoe_fit

    cylinder, torus = sorted(supports, key=lambda s: s["kind"])
    require(cylinder["kind"] == "cylinder" and torus["kind"] == "torus")
    definition = procedure["definition"]
    tolerance = definition["cache"]["fit_tolerance"]
    if definition["kind"] == "intersection":
        names = [procedure["id"] + f":support{i}" for i in range(2)]
        knots = curve["knots"]
        limits = [knots[4], knots[-5]]
        require(definition["context"] == {"sides": [{"surface": key} for key in names],
                "parameter_range": limits, "discontinuities": [[], limits, []]}
                and definition["asm"] == {"discontinuity_flag": False}
                and [copies.pop(key) for key in names] == [torus, cylinder])
    else:
        # The missing construction recipe is not used. Both incident faces
        # and the full solved fit must independently specify the same branch.
        require(definition == {"kind": "unknown", "native_kind": "int_int_cur",
                               "cache": {"fit_tolerance": tolerance}})
    box, spans = inventor_shoe_fit.verify(curve, interval, ends, torus, cylinder, tolerance)
    return box, (ends, spans, tolerance)


def measured_surface(surface, parameters):
    kind = surface["kind"]
    for field, value in surface.items():
        if field == "kind" or (kind == "torus" and field == "ref_direction"):
            continue
        if field == "axis":
            field = "axis_direction"
        elif kind == "cylinder" and field == "origin":
            field = "axis_point"
        require(parameters[field]["status"] == "measured" and parameters[field]["value"] == value)


def verify(doc, report, entities, tight_bounds):
    import inventor_shoe_history

    native, geometry = doc["native"]["inventor"], doc["geometry"]
    wrapper_link(native, 7)
    inventor_shoe_history.verify(doc, report)
    faces, surfaces, curves, vertices, points, loops = (indexed(geometry[k]) for k in
            ("faces", "surfaces", "curves", "vertices", "points", "loops"))
    body, = geometry["bodies"]
    region, = geometry["regions"]
    shell, = geometry["shells"]
    require(region["body"] == body["id"] and region["shells"] == [shell["id"]]
            and shell["region"] == region["id"] and not shell["members"]
            and all(face["shell"] == shell["id"] for face in faces.values()))
    require(len(faces) == 54 and len(surfaces) == 52 and len(curves) == 120
            and len(loops) == 60 and len(geometry["coedges"]) == 252 and len(geometry["edges"]) == 126
            and len(vertices) == len(points) == 76 and {v["point"] for v in vertices.values()} == points.keys()
            and {e["ends"][k] for e in geometry["edges"] for k in ("start", "end")} == vertices.keys()
            and not geometry["procedural_surfaces"] and not geometry["pcurves"]
            and all(s["geometry"]["kind"] == "solved" for s in (*surfaces.values(), *curves.values()))
            and all(not row["boundary"]["vertex_uses"] for row in loops.values()))
    values = {key: surface["geometry"]["value"] for key, surface in surfaces.items()}
    active = {face["surface"] for face in faces.values()}
    copies = {key: s for key, s in values.items() if key not in active}
    require(len(copies) == 4 and Counter(values[key]["kind"] for key in active)
            == {"plane": 7, "cylinder": 21, "torus": 20})
    for key in active:
        validate_surface(values[key])
    procedures = indexed(geometry["procedural_curves"], "curve")
    require(len(procedures) == 4)
    diagnostics(report, copies, indexed(geometry["procedural_curves"]))
    bounds = {}
    for row in entities["faces"]:
        face = faces[row["face"]]
        measured_surface(values[face["surface"]], row["carrier"]["parameters"])
        require(row["sense"] == face["sense"] in ("forward", "reversed")
                and face["loops"]["kind"] == "unspecified" and face["loops"]["loops"])
        bounds[row["face"]] = tight_bounds(row["measures"]["bbox"])
    boxes, fits = [], {}

    def edge_check(edge, curve, ends, sides):
        carrier = edge["carrier"]
        interval = carrier["param_range"]
        supports = [s for _, s, _ in sides.values()]
        kind = curve["kind"]
        if kind == "nurbs":
            owners = tuple(loops[sides[k][0]["owner_loop"]]["face"] for k in ("forward", "reversed"))
            require(owners not in fits and owners[0] != owners[1])
            procedure = procedures.pop(carrier["curve"])
            require(procedure["id"] == procedure["curve"].replace(":entity#", ":procedural_curve#"))
            box, fits[owners] = fitted(procedure, copies, curve, interval, list(map(xyz, ends)), supports)
            for name in owners:
                bounds[name] = [min(x, y) if i < 3 else max(x, y)
                                for i, (x, y) in enumerate(zip(bounds[name], box, strict=True))]
        else:
            box = analytic_box(curve, interval, supports)
        flags = {"circle": 1375731712, "line": 1358954496, "nurbs": 1409286144}
        boxes.append((flags[kind], box))

    check_boundaries(geometry, faces, values, curves, {}, check_edge=edge_check)
    require(not copies and not procedures and len(fits) == 4)
    check_edge_boxes(native, 54, 126, boxes)
    return bounds, fits
