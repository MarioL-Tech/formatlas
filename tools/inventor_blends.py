"""Corroborate saved Inventor geometry for unit and blend checks."""

from bisect import bisect_right
import json
import math
import struct
from pathlib import Path
import subprocess


def require(condition):
    if not condition:
        raise ValueError("Unverified saved Inventor geometry.")


def indexed(rows, key="id"):
    result = {r[key]: r for r in rows}
    require(len(result) == len(rows))
    return result


def knots(values, count, degree):
    # Clamped, continuous and nonperiodic. No full interior breaks.
    require(degree in (1, 3) and degree < count <= 64
            and len(values) == count + degree + 1 and all(abs(x) <= 10000 for x in values)
            and all(a == b or b-a > 1e-7 for a, b in zip(values, values[1:]))
            and values == sorted(values) and values[0] == values[degree]
            and values[-1] == values[count]
            and all(values[i] < values[i+degree] for i in range(1, count)))
    return values


def trim_points(curve, interval):
    """Enclose one UV trim by the convex hull of its control points."""
    form = curve["metadata"]["form"]
    cv = curve["geometry"]
    require(curve["metadata"]["kind"] == "general" and form["uv_offset"] == [0, 0]
            and cv["kind"] == "nurbs" and not cv["periodic"]
            and cv["poles"]["kind"] == "polynomial")
    points = cv["poles"]["points"]
    k = knots(cv["knots"], len(points), cv["degree"])
    uv = [(p["u"], p["v"]) for p in points]
    lo, hi = sorted(interval)
    require(k[0] <= lo < hi <= k[-1])
    if cv["degree"] == 1:
        # A straight pcurve can extend well outside its actual edge.
        a, b = uv
        return [tuple(x+(y-x)*((t-k[0])/(k[-1]-k[0])) for x, y in zip(a, b))
                for t in (lo, hi)]
    # Triple interior knots make each span a separate cubic Bezier.
    require((lo, hi) == (k[0], k[-1]) and len(uv) % 3 == 1
            and all(k[j] == k[j+2] for j in range(4, len(uv), 3)))
    return uv


def spline_record(surface, region):
    require(surface["kind"] == "nurbs" and surface["poles"]["kind"] == "polynomial"
            and not surface["normal_reversed"] and not surface["u_periodic"]
            and not surface["v_periodic"] and surface["u_degree"] == surface["v_degree"] == 3)
    net = surface["poles"]["rows"]
    rows, cols = len(net), len(net[0])
    u = knots(surface["u_knots"], rows, 3)
    v = knots(surface["v_knots"], cols, 3)
    u0, u1, v0, v1 = region
    require(u[0] == u0 < u1 == u[-1] and v[0] <= v0 < v1 <= v[-1]
            and all(len(row) == cols for row in net))
    # On a bicubic polynomial patch each V derivative is a nonnegative
    # combination of scaled first differences. Check the entire support
    # intersecting the trim, not just knots inside the range. If every
    # coordinate is strictly monotone, no extremum lies in the interior.
    active = [j for j in range(cols-1) if v[j+1] <= v1+1e-8 and v[j+4] >= v0-1e-8]
    for axis in "xyz":
        differences = [row[j+1][axis]-row[j][axis] for row in net for j in active]
        require(min(differences) > 1e-8 or max(differences) < -1e-8)
    values = u + v + [p[axis] for row in net for p in row for axis in "xyz"]
    require(all(abs(x) <= 10000 for x in values))
    # The native helper checks these against the imported knots and poles.
    return ["blend", rows, cols, *(format(x, ".12g") for x in values)]


def cubic(k, t, point):
    """de Boor evaluation on one clamped cubic knot span."""
    j = min(len(k)-5, bisect_right(k, t)-1)
    values = [point(i) for i in range(j-3, j+1)]
    for level in range(1, 4):
        for i in range(3, level-1, -1):
            a = j-3+i
            weight = (t-k[a])/(k[a+4-level]-k[a])
            values[i] = tuple(x+weight*(y-x) for x, y in zip(values[i-1], values[i]))
    return values[3]


def check_lift(surface, segments, bounds):
    """Bound S(trim) independently of the 3D edge curves, including between samples."""
    uk, vk = surface["u_knots"], surface["v_knots"]
    net = [[tuple(p[c] for c in "xyz") for p in row] for row in surface["poles"]["rows"]]

    def speed(rows, k):
        # Derivative control hull: an upper bound per unit of parameter.
        return max(3*abs(b-a)/(k[i+4]-k[i+1]) for row in rows
                   for i, pair in enumerate(zip(row, row[1:])) for a, b in zip(*pair))

    du, dv = speed(zip(*net), uk), speed(net, vk)
    require(max(du, dv) <= 1000)
    witnessed = set()
    # Reserve half the 0.001 mm check for STEP import and a numeric guard.
    tolerance = 0.00049
    for _ in range(8192):
        if not segments:
            require(len(witnessed) == 6)
            return
        curve = segments.pop()
        # de Casteljau: split the UV control polygon at t = 1/2.
        left, right = [], []
        layer = curve
        while layer:
            left.append(layer[0])
            right.append(layer[-1])
            layer = [((a+c)/2, (b+d)/2) for (a, b), (c, d) in zip(layer, layer[1:])]
        u, v = left[-1]
        xyz = cubic(uk, u, lambda i: cubic(vk, v, net[i].__getitem__))
        radius = max(du*abs(x-u)+dv*abs(y-v) for x, y in curve)
        split = False
        for i, target in enumerate(bounds):
            gap = (xyz[i % 3]-target) * (1 if i < 3 else -1)
            require(gap >= -tolerance)
            if gap <= tolerance:
                witnessed.add(i)
            if gap-radius < -tolerance or (i not in witnessed and gap-radius <= tolerance and radius > 1e-5):
                split = True
        if split:
            segments.extend((left, right[::-1]))
    raise ValueError("Blend trim subdivision limit exceeded.")


def corroborate(box, boxes):
    """Match the independent union to the saved boundary, never the full pole hull."""
    require(box["status"] == "measured" and box["kind"] == "conservative" and box["unit"] == "mm")
    result = []
    for end, op, start in (("min", min, 0), ("max", max, 3)):
        for i, axis in enumerate("xyz", start):
            value = op(b[i] for b in boxes)
            outer = box[end][axis]
            require(math.isfinite(outer) and op(outer, value) == outer
                    and abs(value-box["boundary"][end][axis]) < 1e-8)
            result.append(value)
    return result


def check_trim(face, surface, region, geometry, edges, tight_bounds):
    loop, = face["measures"]["loops"]
    native = geometry["loops"][loop["loop"]]
    uses = loop["coedges"]
    require(native["face"] == face["face"] and loop["role"] == "outer"
            and loop["listed_order"] == "traversal" and loop["net_shift"] == [0, 0]
            and 0 <= loop["max_gap"] <= 0.001 and len(uses) == 6
            and len({c["edge"] for c in uses}) == 6
            and native["boundary"]["coedges"] == [c["coedge"] for c in uses])
    u0, u1, v0, v1 = region
    ends, boxes, segments = [], [], []
    for use in uses:
        coedge = geometry["coedges"][use["coedge"]]
        edge = edges[use["edge"]]
        require(coedge["owner_loop"] == loop["loop"] and coedge["edge"] == edge["edge"]
                and not use["seam"] and use["uv_source"] == "pcurve"
                and edge["kind"] == "procedural" and edge["status"] == "measured"
                and face["face"] in edge["faces"] and len(edge["faces"]) == 2)
        pc, = coedge["pcurves"]
        uv = trim_points(geometry["pcurves"][pc["pcurve"]], pc["parameter_range"])
        require(all(u0 <= u <= u1 and v0-1e-8 <= v <= v1+1e-8
                    and surface["v_knots"][0] <= v <= surface["v_knots"][-1] for u, v in uv))
        segments.extend(uv[j:j+4] for j in range(0, len(uv)-1, 3))
        ends.append((uv[0], uv[-1]))
        boxes.append(tight_bounds(edge["bbox"]))
    # The pcurves can have opposite parameter senses. Both endpoints
    # must join the adjacent entries in this single, ordered outer loop.
    for i, pair in enumerate(ends):
        neighbors = (ends[i-1], ends[(i+1) % len(ends)])
        require(any(all(min(math.dist(p, q) for q in side) < 1e-8
                        for p, side in zip(order, neighbors)) for order in (pair, pair[::-1])))
    bounds = corroborate(face["measures"]["bbox"], boxes)
    check_lift(surface, segments, bounds)
    return bounds


def check_curves(geometry, curves, edges, tight_bounds):
    require(set(curves) == {e["curve"] for e in edges.values() if e["kind"] == "procedural"})
    for edge in edges.values():
        require(edge["status"] == "measured" and edge["placement"]["space"] == "model"
                and geometry["edges"][edge["edge"]]["carrier"]["curve"] == edge["curve"])
        tight_bounds(edge["bbox"])
    for key, record in curves.items():
        solved = geometry["curves"][key]["geometry"]
        curve = solved["value"]
        require(solved["kind"] == "solved" and curve["kind"] == "nurbs"
                and curve["degree"] == 3 and curve["poles"]["kind"] == "polynomial")
        definition = record["definition"]
        if definition["kind"] == "intersection":
            cache = definition["cache"]
        else:
            require(definition["kind"] == "surface_curve" and definition["family"]["kind"] == "blend")
            cache = definition["family"]["tail"]["form"]["cache"]
            require(cache["kind"] == "solved_cache")
        require(0 < cache["fit_tolerance"] <= 0.01)


def checked_part(doc, report, body, entities, version):
    counts = report["check_report"]["entity_counts"]
    require(doc["ir_version"] == "11" and doc["fragment"] is False
            and doc["source"]["identity"] == report["decode_report"]["identity"]
            and doc["units"]["length"] == "millimeter"
            and len(entities["faces"]) == body["faces"] == counts["faces"])
    g = doc["geometry"]
    solid, = g["bodies"]
    product, = doc["model"]["product_definitions"]
    active, = doc["native"]["inventor"]["active_carrier"]
    link, = doc["native"]["inventor"]["body_native_keys"]
    schema = {22: 41, 23: 42, 24: 43, 25: 43}[version]
    require(active["enabled"] is True and active["family"] == "asm" and active["state"] == "selected"
            and active["segment_version_major"] == version and active["schema"] == schema
            and link["source_brep"] == f'B{active["segment_token"]}:record:{active["record_ordinal"]}'
            and link["body"] == solid["id"] == body["body"] and solid["kind"] == "solid"
            and product["kind"] == "part" and product["bodies"] == [solid["id"]]
            and body["placement"]["space"] == "model" and body["caveats"] == [])
    return g


def verify_symmetry(doc, report, warnings):
    """Only native symmetric sketch relations, not missing result geometry."""
    design = doc["design"]
    constraints = indexed(design["sketch_constraints"])
    require(len(constraints) == report["check_report"]["entity_counts"]["design.sketch_constraints"])
    native = indexed(doc["native"]["inventor"]["pm_dc_sketch_constraints"])
    entities = indexed(design["sketch_entities"])
    expected = set()
    for name, constraint in constraints.items():
        relation = constraint["relation"]
        if relation["kind"] != "native":
            continue
        record = native[constraint["native_ref"]]
        token = record["segment_token"]
        suffix = f'{token}-{record["record_ordinal"]}'
        require(record["save_version_major"] == 22 and record["kind"]["form"] == "symmetric"
                and name == f"inventor:design:sketch-constraint#{suffix}"
                and record["id"] == f"inventor:pmdc:sketch-constraint#{suffix}")
        operands = []
        for field in ("first", "second", "axis"):
            ref = record["kind"][field]
            key = f'inventor:design:sketch-entity#{token}-{ref["index"] - 1}'
            require(ref["qualified"] is True and ref["index"] > 0
                    and entities[key]["sketch"] == constraint["sketch"])
            operands.append({"kind": "entity", "value": key})
        require(relation["value"] == {"kind": "inventor:symmetric", "operands": operands, "values": []})
        expected.add(("sketch.design-constraint-native",
                      f"Sketch constraint {name} (inventor:symmetric): Native relation semantics "
                      "and source details without a typed home are not stated."))
    require(expected)
    expected.add(("sketch.constraint-map-native",
                  f"Transferred {len(expected)} Inventor sketch relation(s) as native relations with their "
                  "operands: the constraint maps stay native, their locus semantics outside the solved "
                  "solver hints unresolved."))
    require(len(warnings) == len(expected)
            and {(w["code"]["value"]["code"], w["message"]) for w in warnings} == expected)


def check_terminal_history(design, states, body, features, terminal, identifier=0, *, trailing=None):
    # Some chains end one record after the final naming-bound feature.
    # The cover instead ends on the named delta. Never treat zero as a wildcard.
    last = states[-1]
    scope, = design["scopes"]
    timeline, = design["containers"]
    members = timeline["value"]["members"]
    steps = [{"kind": "feature", "value": f["id"]} for f in features]
    tail = [steps[-1]]
    if trailing is not None:
        tail.append({"kind": "feature", "value": trailing})
    at = {"kind": "after", "value": tail[-1]}
    require(last == {"id": f"inventor:history:state#{terminal}", "ordinal": terminal, "identifier": identifier}
            and timeline["kind"] == "ordered" and timeline["value"]["kind"] == "timeline"
            and scope["roots"] == [timeline["value"]["id"]]
            and members[-len(tail):] == tail and [m for m in members if m in steps] == steps
            and (terminal != 4 or members[-2:] == steps)
            and scope["current"] == [{"at": at, "bodies": [body], "poses": [],
                                      "status": "current", "native_ref": last["id"]}])
    base = {"kind": "current", "value": at}
    for state, step, evaluation in zip(reversed(states[:-1]), reversed(steps[:-1]),
                                       reversed(design["evaluations"]), strict=True):
        require(state["id"] == evaluation["native_ref"] == f'inventor:history:state#{state["ordinal"]}'
                and evaluation["scope"] == scope["definition"] == "inventor:document:product#root"
                and evaluation["status"] == "current"
                and evaluation["of"] == {"kind": "state", "value": {"kind": "after", "value": step}}
                and evaluation["content"]["base"] == base)
        if terminal in (5, 8, 9):
            require(evaluation["id"] == f'inventor:design:evaluation#{state["ordinal"]}')
            base = {"kind": "evaluation", "value": evaluation["id"]}


def wrapper_link(native, count, *, twin=False):
    """Bind the saved solid without inferring which operation produced it."""
    root, = native["pm_dc_model_roots"]
    segment, = (s for s in native["segment_meta"] if s["kind"] == "pm_brep")
    active, = native["active_carrier"]
    key, = native["body_native_keys"]
    version = active["segment_version_major"]
    token = active["segment_token"]
    owner = root["segment_token"]
    require(count in (1, 2, 3, 4, 5, 7, 9))
    ordinal = count+3
    if count == 4:
        require(version == 23 and active["schema"] == 42)
    elif count > 1:
        require(version == 24 and active["schema"] == 43)
    require(version in (23, 24) and owner and token and token != owner
            and root["save_version_major"] == version
            and root["brep_segment"] == segment["display_name"] == "PmBRepSegment"
            and segment["id"] == f"inventor:rse:segment-meta#{token}"
            and active["header_state"] == 0 and active["record_ordinal"] == ordinal
            and active["history_reference"] == active["selected_key"] + (2 if count == 9 else 1)
            and not native["property_set_issues"])

    # The unqualified wrapper reference crosses into the root's BRep
    # segment. Its kernel link must identify both the selected record
    # and the original ASM body key, not just a single available body.
    prop, = (p for p in native["pm_dc_feature_properties"] if p["kind"]["form"] == "surface_body")
    wrapper, = native["body_wrapper_links"]
    link = indexed(native["pm_dc_kernel_entity_links"])[wrapper["link"]]
    number, reference = (6, 3) if twin else (8, 4)
    require(prop["id"] == wrapper["wrapper"] == f"inventor:pmdc:feature-property#{owner}-{number}"
            and prop["segment_token"] == owner and prop["record_ordinal"] == number
            and prop["save_version_major"] == link["save_version_major"] == version
            and prop["type_id"] == "474d8790d011f8d10008cabc0663dc09"
            and prop["kind"]["body"] == wrapper["reference"] == {"index": reference, "qualified": False}
            and link["id"] == f"inventor:pmdc:kernel-entity-link#{token}-2"
            and link["type_id"] == "21750fccd1112780e38619962259017a"
            and link["segment_token"] == token and link["record_ordinal"] == 2
            and link["selection_source"] == 2 and link["state"] == 0
            and link["body"] == {"index": ordinal+1, "qualified": True}
            and active["selected_key"] == 0x80000001+ordinal and link["entity_type"] == active["schema"]
            and link["entity_id"] == key["asm_body_key"] > 0 and key["body_ordinal"] == 0)
    return version, owner, key, active


def twin_history(doc):
    """Both native result lists name the same wrapper, including the join
    whose neutral target picks are unread for a single-body document."""
    native, design = doc["native"]["inventor"], doc["design"]
    _, owner, key, active = wrapper_link(native, 2, twin=True)
    steps = design["features"][:2]
    states = native["history_states"]
    require(active["delta_state"] == 18 and states[0]["ordinal"] == 1 and states[0]["identifier"] == 3)
    check_terminal_history(design, states, key["body"], steps, 9, 18)
    def name(kind, i):
        return f"inventor:design:{kind}#{owner}-{i}"
    timeline, = design["containers"]
    require(timeline["value"]["members"] == [
        {"kind": "feature", "value": name("feature", i)} for i in (*range(13, 20), 21, 10, 52, 11)])
    props = indexed(native["pm_dc_feature_properties"], "record_ordinal")
    parameters = indexed(native["pm_dc_parameters"], "record_ordinal")
    heights = []
    for i, (step, feature, state, sketch) in enumerate(zip(
            steps, native["pm_dc_features"], native["feature_history_states"], design["sketches"], strict=True)):
        number, sid, length, result, after = (11, 52, 110, 120, 13) if i else (10, 21, 37, 47, 3)
        refs = feature["properties"]["references"]
        expected = [110, 106, 54, 113, 111, 112, 114, 115] if i else [37, 34, 23, 40, 38, 39, 41, 42]
        require(len(refs) == 31 and refs[:8] == [dict(index=j, qualified=True) for j in expected]
                and refs[23] == refs[1] and refs[24:26] == [dict(index=0, qualified=False)]*2
                and props[length+3]["kind"] == dict(family="extent", form="enumeration", type_value=12, value=1)
                and all(props[j]["kind"]["form"] == "boolean" and props[j]["kind"]["value"] is False
                        for j in (length+2, length+4)))
        collection = props[result]
        mode = props[refs[0]["index"]-1]
        require(step["id"] == name("feature", number)
                and step["suppressed"] == {"kind": "literal", "value": False}
                and feature["id"] == step["native_ref"] == state["feature"] == f"inventor:pmdc:feature#{owner}-{number}"
                and feature["record_ordinal"] == number and feature["state"] == 2400
                and feature["header"]["flags"] == 25088 and feature["header"]["source_index"] == state["source_index"]
                and state["id"] == f"inventor:pmdc:feature-history-state#{owner}-{number}"
                and state["status"] == "bound" and state["kind"] == "extrude"
                and state["body_key"] == state["result_key"] == key["asm_body_key"]
                and state["state_before"] == (5 if i else 0)
                and state["state_after"] == {"ordinal": 6 if i else 1, "state_id": after}
                and refs[26] == {"index": result+1, "qualified": True}
                and mode["segment_token"] == collection["segment_token"] == feature["segment_token"] == owner
                and mode["kind"] == dict(family="part_operation", form="enumeration", type_value=5, value=1+2*i)
                and collection["type_id"] == "ae70680ed14a1e86d76248b03c2a96e1"
                and collection["kind"] == dict(family="object_collection", form="references", items=dict(
                    marker=2, metadata=dict(values=[1, 0], width="u32"), references=[dict(index=7, qualified=True)])))
        op = step["definition"]["operation"]
        data = op["value"]
        boolean = data["output"]["boolean"]
        require(op["kind"] == "extrude" and data["output"]["body"] == {"kind": "solid"}
                and (boolean == {"kind": "new_body"} if not i else
                     boolean == dict(kind="apply", op=dict(kind="join"), targets=dict(
                         kind="selected", at=dict(kind="input"), picks=dict(kind="unread"))))
                and data["direction"] == dict(kind="profile_normal", reversed=dict(kind="literal", value=False))
                and data["origin"] == dict(kind="profile_plane")
                and data["span"] == dict(kind="between", start=dict(kind="at_origin"), end=dict(
                    kind="amount", value=dict(kind="parameter", value=name("parameter", length))))
                and parameters[length+1]["model_value"] == 0)
        require(sketch["id"] == name("sketch", sid) and sketch["owner"] == name("feature", sid)
                and sketch["plane"]["resolved"] == dict(
                    origin=dict(x=0, y=sum(heights), z=0), x_axis=dict(x=2*i-1, y=0, z=0),
                    y_axis=dict(x=0, y=0, z=1-2*i), z_axis=dict(x=0, y=1, z=0))
                and data["profile"] == dict(at=dict(kind="input"), picks=dict(kind="named", value=[
                    dict(target=dict(kind="sketch_region", value=dict(sketch=sketch["id"], region=dict(
                        outer=[dict(entity=name("sketch-entity", e))], holes=[]))))
                    for e in ((94, 88) if i else (28,))])))
        heights.append(10*parameters[length]["model_value"])
    return heights


def verify_twin(doc, body, entities):
    """Compare the saved trims to two independently constrained circular bosses."""
    from inventor_pitch import check_pitch
    radius, pin, offset = check_pitch(doc)
    height, length = twin_history(doc)
    require(0.001 <= pin < offset and offset+pin < radius <= 10000
            and 0.001 <= min(height, length) <= max(height, length) <= 10000)
    g = doc["geometry"]
    faces, curves, loops, uses, edges = (indexed(g[k]) for k in ("faces", "curves", "loops", "coedges", "edges"))
    surfaces = {s["id"]: s["geometry"]["value"] for s in g["surfaces"]}
    check_boundaries(g, faces, surfaces, curves, {}, rod=True)
    areas = indexed(entities["faces"], "face")
    # Each cylinder has a top and a bottom circle. The common shoulder
    # is the only plane with holes. Orient the circles in their own frames.
    rings = {}
    patches = {}
    for x, y, h, r in ((0, 0, height, radius), (-offset, height, length, pin), (offset, height, length, pin)):
        top, bottom = (x, y+h), (x, y)
        rings[top], rings[bottom] = (r, 1), (r, -1 if x else 1)
        patches[frozenset((top, bottom))] = ("cylinder", bottom, math.tau*r*h)
        if x:
            patches[frozenset([top])] = ("plane", top, math.pi*r*r)
    patches[frozenset([(0, 0)])] = ("plane", (0, 0), math.pi*radius**2)
    patches[frozenset([(0, height), (-offset, height), (offset, height)])] = (
        "plane", (0, height), math.pi*(radius**2-2*pin**2))
    require(len({e["ends"]["start"] for e in edges.values()}) == len({v["point"] for v in g["vertices"]}) == 6)
    stations = {}
    up = dict(x=0, y=1, z=0)
    for edge in edges.values():
        carrier = edge["carrier"]
        curve = curves[carrier["curve"]]["geometry"]
        c = curve["value"]
        point = c["center"]
        xy = (point["x"], point["y"])
        r, sign = rings.pop(xy)
        require(curve["kind"] == "solved" and c["kind"] == "circle"
                and abs(point["z"]) < 1e-10 and abs(c["radius"]-r) < 1e-10
                and c["axis"] == dict(x=0, y=sign, z=0)
                and c["ref_direction"] == dict(x=1 if xy[0] else -1, y=0, z=0)
                and carrier["param_range"] == [0, math.tau] and edge["ends"]["start"] == edge["ends"]["end"])
        stations[edge["id"]] = xy
    for face in faces.values():
        boundaries = []
        for loop in face["loops"]["loops"]:
            name, = loops[loop]["boundary"]["coedges"]
            use = uses[name]
            station = stations[use["edge"]]
            # The bottom rim of the main cylinder is the only circle
            # whose forward use belongs to a wall instead of a cap.
            wall = surfaces[face["surface"]]["kind"] == "cylinder"
            require(use["sense"] == ("forward" if wall == (station == (0, 0)) else "reversed"))
            boundaries.append(station)
        kind, (x, y), area = patches.pop(frozenset(boundaries))
        s = surfaces[face["surface"]]
        require(s["kind"] == kind and s["origin"]["x"] == x and s["origin"]["y"] == y
                and abs(s["origin"]["z"]) < 1e-10
                and face["sense"] == ("reversed" if kind == "plane" and y == 0 else "forward")
                and math.isclose(areas[face["id"]]["measures"]["area"]["value"], area, rel_tol=1e-10))
        if kind == "plane":
            require(s["normal"] == up and s["u_axis"] == dict(x=0, y=0, z=1))
        else:
            require(s["axis"] == up and abs(s["radius"]-(pin if x else radius)) < 1e-10
                    and s["ref_direction"] == dict(x=1 if x else -1, y=0, z=0))
    volume = math.pi*(radius**2*height+2*pin**2*length)
    require(not rings and not patches and math.isclose(body["volume"]["value"], volume, rel_tol=1e-10))


def rod_datum(native, datum, owner):
    """The last timeline member is a hidden work plane, not a solid operation."""
    plane = indexed(native["pm_dc_work_planes"])[datum["native_ref"]]
    op = datum["definition"]["operation"]["value"]
    require(datum["id"] == f"inventor:design:feature#{owner}-17"
            and datum["native_ref"] == f"inventor:pmdc:work-plane#{owner}-17"
            and datum["suppressed"] == {"kind": "literal", "value": False}
            and plane["segment_token"] == owner and plane["record_ordinal"] == 17
            and plane["save_version_major"] == 24 and not plane["header"]["flags"] & 0x4004
            and plane["u_axis"] == [1, 0, 0] and plane["v_axis"] == [0, 1, 0]
            and op["native_options"] == {"inventor:work_item_shown": {
                "kind": "bool", "value": {"kind": "literal", "value": False}}}
            and op["element"]["kind"] == "plane")
    frame = op["element"]["value"]["resolved"]
    require(frame["normal"] == dict(x=0, y=0, z=1) and frame["x_axis"] == dict(x=1, y=0, z=0)
            and [10*x for x in plane["origin"]] == [frame["origin"][k] for k in "xyz"])


def rod_alignment(doc, owner):
    """Check both independent center records, not just the relation's name."""
    native, design = doc["native"]["inventor"], doc["design"]
    relation, = (c for c in design["sketch_constraints"] if c["relation"]["kind"] == "native")
    raw = indexed(native["pm_dc_sketch_constraints"])[relation["native_ref"]]
    sketch = indexed(design["sketches"])[relation["sketch"]]
    options = {"native_flags": 16904, "native_state": 0xffffffff}
    for i, field, index in ((0, "entity", 32), (1, "center", 50)):
        options[f"operand.{i}.field"] = field
        options[f"operand.{i}.index"] = index
        options[f"operand.{i}.kind"] = "record_reference"
    require(relation["id"] == f"inventor:design:sketch-constraint#{owner}-226"
            and raw["id"] == f"inventor:pmdc:sketch-constraint#{owner}-226"
            and raw["segment_token"] == owner and raw["record_ordinal"] == 226
            and raw["save_version_major"] == 24 and raw["type_id"] == "008c10e1d11102e680006db1e13554c7"
            and raw["header"]["content"]["flags"] == 16904 and raw["header"]["state"] == -1
            and relation["native_options"] == {
                "inventor:"+k: {"kind": "text" if isinstance(v, str) else "integer",
                                "value": {"kind": "literal", "value": v}} for k, v in options.items()}
            and raw["kind"] == dict(form="circle_center", entity=dict(index=32, qualified=True),
                                    center=dict(index=50, qualified=True))
            and sketch["id"] == f"inventor:design:sketch#{owner}-27" and sketch["solve"]["status"] == "current"
            and sketch["plane"]["resolved"] == dict(origin=dict(x=0, y=0, z=0), x_axis=dict(x=1, y=0, z=0),
                                                    y_axis=dict(x=0, y=1, z=0), z_axis=dict(x=0, y=0, z=1)))
    records = indexed(native["pm_dc_sketch_entities"])
    entities = indexed(design["sketch_entities"])
    surfaces = [s["geometry"]["value"] for s in doc["geometry"]["surfaces"]]
    operands, centers = [], []
    for i, kind in ((31, "circle"), (49, "arc")):
        entity = entities[f"inventor:design:sketch-entity#{owner}-{i}"]
        operands.append({"kind": "entity", "value": entity["id"]})
        circle = records[f"inventor:pmdc:sketch-entity#{owner}-{i}"]
        record = records[f"inventor:pmdc:sketch-entity#{owner}-{i-1}"]
        point = record["kind"]
        shape = entity["definition"]["value"]
        center = shape["value"]["center"]
        radius = shape["value"]["radius"]
        require(entity["native_ref"] == circle["id"] and entity["sketch"] == sketch["id"]
                and circle["sketch"] == record["sketch"] == {"index": 28, "qualified": True}
                and circle["record_ordinal"] == i and record["record_ordinal"] == i-1
                and entity["definition"]["kind"] == "free" and shape["kind"] == kind
                and circle["kind"]["form"] == "circle" and point["form"] == "point"
                and circle["kind"]["center"] == {"index": i, "qualified": True}
                and point["center_of"]["references"] == [{"index": i+1, "qualified": True}]
                and math.dist([10*x for x in point["position"]], [center["u"], center["v"]]) < 1e-9
                and abs(10*circle["kind"]["radius"]-radius) < 1e-9)
        cylinder, = (s for s in surfaces if s["kind"] == "cylinder" and abs(s["radius"]-radius) < 1e-9)
        require(cylinder["origin"] == dict(x=center["u"], y=center["v"], z=0)
                and cylinder["axis"] == dict(x=0, y=0, z=1))
        centers.append(center)
    require(centers[0] == centers[1] and relation["relation"]["value"] ==
            {"kind": "inventor:circle_center_alignment", "operands": operands, "values": []})
    return ("sketch.design-constraint-native", f"Sketch constraint {relation['id']} "
            "(inventor:circle_center_alignment): Native relation semantics and source details without a typed "
            "home are not stated.")


def verify_wrapper(doc, report, *, count=1):
    native = doc["native"]["inventor"]
    version, owner, key, active = wrapper_link(native, count)
    features = doc["design"]["features"]
    operations = [f["definition"]["operation"]["kind"] for f in features]
    cover = count == 5 and report["export"]["census"]["counts"].get("TOROIDAL_SURFACE") == 18
    rod = count == 5 and report["export"]["census"]["counts"].get("CONICAL_SURFACE") == 4
    if count == 5:
        if rod:
            require(operations == ["native"]*3 + ["sketch", "native", "native"] + ["datum"]*8 + ["sketch"]*2)
            datum = features[6]
            rod_datum(native, datum, owner)
            features = [features[i] for i in (0, 1, 2, 4, 5)]
            order = (19, 20, 21, 22, 23, 24, 25, 27, 12, 98, 13, 142, 14, 15, 16, 17)
        elif cover:
            require(operations == ["native"]*5 + ["sketch", "datum", "datum", "sketch"] + ["datum"]*5 + ["sketch"])
            order = (18, 19, 20, 21, 22, 23, 24, 26, 12, 13, 169, 14, 198, 15, 16)
        else:
            require(operations == ["sketch", "native", "native", "datum", "datum", "native", "native",
                                   "sketch", "native"] + ["datum"]*5 + ["sketch", "datum", "datum", "sketch"])
            features = [features[i] for i in (1, 2, 5, 6, 8)]
            order = (20, 21, 22, 23, 24, 25, 26, 28, 12, 102, 13, 14, 15, 174, 16, 17, 244, 18)
        members = doc["design"]["containers"][0]["value"]["members"]
        require(members == [{"kind": "feature", "value": f"inventor:design:feature#{owner}-{i}"} for i in order]
                and {m["value"] for m in members} == indexed(doc["design"]["features"]).keys())
    elif count == 4:
        require(operations == ["native", "sketch", "native", "datum", "native", "native"]
                + ["datum"]*7 + ["sketch"]*2)
        features = [features[i] for i in (0, 2, 4, 5)]
    else:
        require(operations == ["native"]*count + ["datum"]*7 + ["sketch"]*(3 if count == 3 else 1))
    kind = "InventorClass:" + "0"*32
    expected = [
        ("feature.operation-graph-open", f"{count} typed Inventor feature record(s) have an operation graph that is "
         "not closed: each is retained as a native record, has no history placement, has a chamfer edge "
         "group that is unresolved, or is typed with a native profile or section selection."),
        ("feature.native-class-unrecognized", f"Retained {count} feature(s) of unrecognized feature-label class "
         + "0"*32 + " as native."),
        ("metadata.property-unmapped", "Retained 1 property value(s) without neutral metadata mapping."),
    ]
    pin = count == 2 and report["export"]["census"]["counts"].get("CONICAL_SURFACE") == 2
    intake = count == 5 and not (cover or rod)
    if rod:
        expected.append(rod_alignment(doc, owner))
        check_terminal_history(doc["design"], native["history_states"], key["body"],
                               features, 8, active["delta_state"], trailing=datum["id"])
    elif cover:
        check_terminal_history(doc["design"], native["history_states"], key["body"],
                               features[:count], 9, active["delta_state"])
    elif pin or intake:
        check_terminal_history(doc["design"], native["history_states"], key["body"],
                               features[:count], 4 if pin else 8)
    previous = 0
    sources = set()
    records = (12, 13, 16, 17, 18) if intake else (12, 13, 15, 16) if count == 4 else range(12, 12+count)
    for i, (feature, source, history, state) in enumerate(zip(
            features[:count], native["pm_dc_features"], native["feature_history_states"],
            native["history_states"], strict=True)):
        record = records[i]
        suffix = f"{owner}-{record}"
        after = (1, 3, 4, 6, 7)[i] if intake else (1, 3, 5, 6, 8)[i] if rod else 2*i+1
        if pin or count == 5:
            require(history["id"] == f"inventor:pmdc:feature-history-state#{suffix}")
        require(feature["suppressed"] == {"kind": "literal", "value": False}
                and feature["definition"]["operation"]["value"]["kind"] == "inventor:" + kind
                and feature["id"] == f"inventor:design:feature#{suffix}"
                and feature["native_ref"] == source["id"] == history["feature"] == f"inventor:pmdc:feature#{suffix}"
                and source["segment_token"] == owner and source["save_version_major"] == version
                and source["record_ordinal"] == record and source["state"] == 0
                and source["header"]["source_index"] == history["source_index"]
                and history["source_index"] not in sources
                and history["kind"] == "native:" + kind and history["status"] == "bound"
                and history["state_before"] == after-1)
        if (pin or intake) and i == count-1:
            identifier = active["delta_state"]
        else:
            require(state["ordinal"] == after)
            identifier = state["identifier"]
        require(identifier > previous and history["state_after"] == {"ordinal": after, "state_id": identifier})
        previous = identifier
        sources.add(history["source_index"])
        expected.append(("feature.result-body-assumed", f"Feature {feature['id']} result is read as the sole body "
                         f"{key['body']} of naming-bound history state {after}."))
    require(previous == active["delta_state"])
    codes = {code for code, _ in expected}
    warnings = [(l["code"]["value"]["code"], l["message"]) for l in report["decode_report"]["losses"]
                if l["code"]["value"]["code"] in codes]
    require(sorted(warnings) == sorted(expected))
    return version


def verify_thread(doc):
    """Corroborate a retained note on a revolved solid, not a modeled helix."""
    native = doc["native"]["inventor"]
    note, = native["pm_dc_thread_definitions"]
    features = doc["design"]["features"]
    operations = [f["definition"]["operation"]["kind"] for f in features]
    require([k for k in operations if k not in ("datum", "sketch")] == ["revolve", "thread", "chamfer"])
    feature = features[operations.index("thread")]
    thread = feature["definition"]["operation"]["value"]
    token = note["segment_token"]
    owner = note["header"]["owner"]
    suffix = f'{token}-{owner["index"] - 1}'
    require(note["save_version_major"] == 23 and owner["qualified"] is True and owner["index"] > 0
            and feature["id"] == f"inventor:design:feature#{suffix}"
            and feature["native_ref"] == f"inventor:pmdc:feature#{suffix}"
            and feature["suppressed"] == {"kind": "literal", "value": False}
            and thread["face"]["picks"] == {"kind": "unread"}
            and thread["face"]["at"] == {"kind": "input"}
            and note["standard"] and note["designation"]
            and thread["spec"]["standard"] == {"standard": note["standard"],
                                                "size": {"kind": "literal", "value": note["designation"]}})
    prop, = thread["face"]["native"]
    selection = indexed(native["pm_dc_feature_properties"])[prop]
    source = indexed(native["pm_dc_features"])[feature["native_ref"]]
    require(source["segment_token"] == selection["segment_token"] == token
            and source["save_version_major"] == selection["save_version_major"] == 23
            and source["record_ordinal"] == owner["index"] - 1
            and source["properties"]["references"][0] == {
                "index": selection["record_ordinal"] + 1, "qualified": True}
            and selection["kind"]["family"] == "face_collection")


def check_washer(surfaces, body):
    """Cross-check a coaxial annulus with equal rounds on the top rims."""
    values = [s["geometry"]["value"] for s in surfaces.values()]
    inner, outer = sorted((s for s in values if s["kind"] == "cylinder"), key=lambda s: s["radius"])
    low, high = sorted(s["origin"]["z"] for s in values if s["kind"] == "plane")
    r, R = inner["radius"], outer["radius"]
    h = high-low
    small, large = sorted((s for s in values if s["kind"] == "torus"), key=lambda s: s["major_radius"])
    f = small["minor_radius"]
    require(0 < r < R and 0 < f < min(h, (R-r)/2) and f == large["minor_radius"]
            and math.isclose(small["major_radius"], r+f, rel_tol=1e-12)
            and math.isclose(large["major_radius"], R-f, rel_tol=1e-12))
    for s in values:
        axis = s["normal"] if s["kind"] == "plane" else s["axis"]
        require(axis["x"] == axis["y"] == 0 and abs(axis["z"]) == 1)
        if s["kind"] != "plane":
            p = s["center"] if s["kind"] == "torus" else s["origin"]
            require(all(p[k] == inner["origin"][k] for k in ("x", "y")))
            if s["kind"] == "torus":
                require(math.isclose(high-p["z"], f, rel_tol=1e-12))
    # The two removed corners are mirror images about the mean radius.
    circumference = math.pi*(R+r)
    volume = circumference*((R-r)*h - (2-math.pi/2)*f*f)
    area = circumference*(2*(R-r+h) + (math.pi-4)*f)
    require(math.isclose(volume, body["volume"]["value"], rel_tol=1e-8)
            and math.isclose(area, body["area"]["value"], rel_tol=1e-8))


def coupling_history(native, warning, *, elbow=False):
    # The converter requests an edge inventory for any nonzero slot 12.
    # Here each such reference is a Boolean, not a selected edge.
    require(warning["message"] == "The edge-naming and stored-edge joins have no archive records: archive.")
    features = native["pm_dc_features"]
    refs = [feature["properties"]["references"][12] for feature in features]
    n = 2 if elbow else 1
    require(len(refs) == 2*n and refs[n:] == [{"index": 0, "qualified": False}]*n
            and len({ref["index"] for ref in refs[:n]}) == n)
    for ref in refs[:n]:
        boolean_property(native, features[0]["segment_token"], ref, 23 if elbow else 24, False)


def boolean_property(native, token, ref, version, expected):
    require(ref["qualified"] is True and ref["index"] > 0)
    ordinal = ref["index"] - 1
    prop, = (p for p in native["pm_dc_feature_properties"]
             if p["segment_token"] == token and p["record_ordinal"] == ordinal)
    require(prop["id"] == f"inventor:pmdc:feature-property#{token}-{ordinal}"
            and prop["save_version_major"] == version and prop["type_id"] == "284d8790d011f8d10008cabc0663dc09"
            and prop["kind"] == {"form": "boolean", "name": "", "name_value": 0, "value": expected}
            and prop["kind"]["value"] is expected)


def check_coupling(surfaces, body):
    """Straight bore, equal outside rounds at opposite ends of the sleeve."""
    values = [s["geometry"]["value"] for s in surfaces.values()]
    inner, outer = sorted((s for s in values if s["kind"] == "cylinder"), key=lambda s: s["radius"])
    left, right = sorted((s for s in values if s["kind"] == "plane"), key=lambda s: s["origin"]["x"])
    start, end = left["origin"]["x"], right["origin"]["x"]
    low, high = sorted((s for s in values if s["kind"] == "torus"), key=lambda s: s["center"]["x"])
    r, R, h = inner["radius"], outer["radius"], end-start
    f = low["minor_radius"]
    a = R-f
    axis = {"x": 1, "y": 0, "z": 0}
    require(0 < r < a < R and h > 2*f and left["normal"] == dict(axis, x=-1)
            and right["normal"] == axis and outer["origin"] == inner["origin"])
    for s, x in ((low, start+f), (high, end-f)):
        require(s["minor_radius"] == f and math.isclose(s["major_radius"], a, rel_tol=1e-12)
                and math.isclose(s["center"]["x"], x, abs_tol=1e-10, rel_tol=0)
                and all(s["center"][k] == inner["origin"][k] for k in ("y", "z")))
    require(all(s["axis"] == axis for s in (inner, outer, low, high)))
    coupling_integrals(body, r, R, h, f)


def coupling_integrals(body, r, R, h, f):
    # The annular bend has the same integrals as its unrolled centerline.
    a = R-f
    # Integrate each rounded end with outside radius a + sqrt(f² - x²).
    pi = math.pi
    volume = pi*((R*R-r*r)*(h-2*f) + 2*f*(a*a-r*r + pi*a*f/2 + 2*f*f/3))
    area = 2*pi*(a*a-r*r + r*h + R*(h-2*f) + pi*a*f + 2*f*f)
    require(math.isclose(volume, body["volume"]["value"], rel_tol=1e-8)
            and math.isclose(area, body["area"]["value"], rel_tol=1e-8))


def check_elbow(geometry, surfaces, body):
    """Two tangent legs joined by a 45-degree circular sweep in the XY plane."""
    def xyz(p):
        return p["x"], p["y"], p["z"]

    def shift(p, axis, distance):
        return tuple(v + d*distance for v, d in zip(p, axis))

    faces = geometry["faces"]
    values = [surfaces[face["surface"]]["geometry"]["value"] for face in faces]
    require([face["sense"] for face in faces] ==
            ["reversed" if i in (0, 5, 8, 9) else "forward" for i in range(10)])
    require([s["kind"] for s in values] == ["plane", "torus", "plane", "torus", "cylinder",
            "cylinder", "cylinder", "torus", "torus", "cylinder"])
    end, first, start, last, outer, bore2, outer2, bend, bore, bore1 = values
    c = math.sqrt(.5)
    x, diagonal, z = (1, 0, 0), (c, c, 0), (0, 0, 1)
    require([xyz(s["axis"] if "axis" in s else s["normal"]) for s in values]
            == [(-c, -c, 0), x, (-1, 0, 0), (-c, -c, 0), x, diagonal, diagonal, z, z, x])
    r, R, radius = bore["minor_radius"], bend["minor_radius"], bend["major_radius"]
    f = first["minor_radius"]
    require(0 < r < R-f < R < radius and f == last["minor_radius"]
            and bend["center"] == bore["center"] and radius == bore["major_radius"]
            and all(math.isclose(s["major_radius"], R-f, rel_tol=1e-12) for s in (first, last)))
    center = xyz(bend["center"])
    a = shift(center, (0, -1, 0), radius)
    b = shift(center, (c, -c, 0), radius)
    left = shift(xyz(first["center"]), x, -f)
    right = shift(xyz(last["center"]), diagonal, f)
    l1, l2 = math.dist(left, a), math.dist(b, right)
    require(min(l1, l2) > f and math.dist(shift(left, x, l1), a) < 1e-9
            and math.dist(shift(b, diagonal, l2), right) < 1e-9)
    for plane, point, axis in ((start, left, x), (end, right, diagonal)):
        require(abs(sum((u-v)*w for u, v, w in zip(xyz(plane["origin"]), point, axis))) < 1e-9)
    for s, point, axis, size in ((outer, a, x, R), (bore1, a, x, r),
                                (outer2, b, diagonal, R), (bore2, b, diagonal, r)):
        origin = xyz(s["origin"])
        require(math.isclose(s["radius"], size, rel_tol=1e-12)
                and math.dist(shift(origin, axis, (point[0]-origin[0])/axis[0]), point) < 1e-9)
    coupling_integrals(body, r, R, l1 + radius*math.pi/4 + l2, f)

    # Each ring is a full circle shared by exactly two adjacent trims.
    rings = [(left, r, x), (left, R-f, x), (xyz(first["center"]), R, x),
             (a, R, x), (a, r, x), (b, R, diagonal), (b, r, diagonal),
             (xyz(last["center"]), R, diagonal), (right, R-f, diagonal), (right, r, diagonal)]
    joins = [(9, 8), (1, 2), (0, 1), (8, 7), (3, 2), (9, 6), (5, 7), (5, 3), (6, 4), (0, 4)]
    senses = ("fr", "ff", "fr", "ff", "rr", "rf", "rr", "ff", "rr", "rf")
    rings = [(p, r, tuple(-v for v in axis) if i in (2, 5, 6, 8, 9) else axis)
             for i, (p, r, axis) in enumerate(rings)]
    check_rings(geometry, rings, joins, senses)


def check_rings(geometry, rings, joins, senses):
    loops, uses, edges, curves = (indexed(geometry[k]) for k in ("loops", "coedges", "edges", "curves"))
    pairs = [[] for _ in rings]
    for face, pair, signs in zip(geometry["faces"], joins, senses, strict=True):
        for loop, i, sign in zip(face["loops"]["loops"], pair, signs, strict=True):
            entry = loops.pop(loop)
            use, = entry["boundary"]["coedges"]
            side = uses.pop(use)
            require(entry["face"] == face["id"] and entry["boundary"]["kind"] == "ring"
                    and side["owner_loop"] == loop and side["sense"] == ("forward" if sign == "f" else "reversed"))
            pairs[i].append(side)
    for i, ((a, b), (point, radius, axis)) in enumerate(zip(pairs, rings)):
        require(a["edge"] == b["edge"] and a["radial_next"] == b["id"] and b["radial_next"] == a["id"]
                and {a["sense"], b["sense"]} == {"forward", "reversed"})
        edge = edges.pop(a["edge"])
        lo, hi = edge["carrier"]["param_range"]
        curve = curves.pop(edge["carrier"]["curve"])["geometry"]
        s = curve["value"]
        require(edge["ends"]["start"] == edge["ends"]["end"] and abs(hi-lo-math.tau) < 1e-10
                and curve["kind"] == "solved" and s["kind"] == "circle"
                and abs(s["radius"]-radius) < 1e-9
                and math.dist(point, [s["center"][k] for k in "xyz"]) < 1e-9
                and tuple(s["axis"][k] for k in "xyz") == axis)
    require(not (loops or uses or edges or curves))


def check_pin(geometry, surfaces, body):
    """Two equal 45-degree chamfers and four complete circular joins."""
    low, upper, high, lower, shaft = [
        surfaces[f["surface"]]["geometry"]["value"] for f in geometry["faces"]]
    require(len(surfaces) == 5 and low["kind"] == high["kind"] == "plane"
            and upper["kind"] == lower["kind"] == "cone" and shaft["kind"] == "cylinder"
            and [f["sense"] for f in geometry["faces"]] == ["forward"]*2 + ["reversed"] + ["forward"]*2)
    x, y, top = (shaft["origin"][k] for k in "xyz")
    bottom = low["origin"]["z"]
    R = shaft["radius"]
    d = 2*(top-upper["origin"]["z"])
    h = top-bottom
    r = R-d
    up, down = (0, 0, 1), (0, 0, -1)
    ref = dict(x=-1, y=0, z=0)
    require(0 < d < min(h/2, R) and high["origin"]["z"] == top
            and all(f["loops"]["kind"] == "unspecified" for f in geometry["faces"])
            and all(p["origin"]["x"] == x and p["origin"]["y"] == y for p in (low, high))
            and low["u_axis"] == high["u_axis"] == shaft["ref_direction"]
            == lower["ref_direction"] == upper["ref_direction"] == ref
            and shaft["axis"] == low["normal"] == high["normal"] == dict(x=0, y=0, z=-1))
    for cone, z, axis in ((lower, bottom+d/2, up), (upper, top-d/2, down)):
        require(tuple(cone["axis"][k] for k in "xyz") == axis and cone["ratio"] == 1
                and abs(cone["half_angle"]-math.pi/4) < 1e-12
                and abs(cone["radius"]-(R+r)/2) < 1e-9
                and math.dist([cone["origin"][k] for k in "xyz"], (x, y, z)) < 1e-9)
    rings = [((x, y, bottom), r, up), ((x, y, bottom+d), R, down),
             ((x, y, top-d), R, up), ((x, y, top), r, down)]
    check_rings(geometry, rings, [(0,), (3, 2), (3,), (0, 1), (2, 1)], ("r", "ff", "r", "ff", "rr"))
    vertices, points, curves = (indexed(geometry[k]) for k in ("vertices", "points", "curves"))
    for edge in geometry["edges"]:
        vertex = vertices.pop(edge["ends"]["start"])
        point = points.pop(vertex["point"])["position"]
        curve = curves.pop(edge["carrier"]["curve"])["geometry"]["value"]
        # With a -X reference, both ends of [-pi, pi] are at +X.
        require(edge["carrier"]["param_range"] == [-math.pi, math.pi] and curve["ref_direction"] == ref
                and math.dist([point[k] for k in "xyz"], (x+curve["radius"], y, curve["center"]["z"])) < 1e-9)
    require(not (vertices or points or curves))
    volume = math.pi*(R*R*(h-2*d) + 2*d*(R*R+R*r+r*r)/3)
    area = 2*math.pi*(r*r + R*(h-2*d) + (R+r)*math.sqrt(2)*d)
    require(math.isclose(volume, body["volume"]["value"], rel_tol=1e-8)
            and math.isclose(area, body["area"]["value"], rel_tol=1e-8))


def cone_trim(curve, interval, ends, side, radius, slope, height):
    """Prove a single rational quadratic spans the slot on the negative-Y side."""
    lo, hi = interval
    require(curve["kind"] == "nurbs" and curve["degree"] == 2 and curve["periodic"] is False
            and curve["poles"]["kind"] == "rational" and 0 == lo < hi < 1e6
            and curve["knots"] == [lo]*3 + [hi]*3)
    poles = curve["poles"]["points"]
    require(len(poles) == 3)
    for pole, end in zip(poles[::2], ends, strict=True):
        require(all(abs(pole["point"][k]-end[k]) < 1e-9 for k in "xyz"))
    z = [p["point"]["z"] for p in poles]
    require(abs(min(z)) < 1e-9 and abs(max(z)-height) < 1e-9
            and (z[0] < z[1] < z[2] or z[2] < z[1] < z[0]))
    # In homogeneous coordinates X² + Y² - (R W - slope Z)² must
    # vanish on the entire span. Check all five Bernstein coefficients.
    controls = []
    for pole in poles:
        p, w = pole["point"], pole["weight"]
        require(1 <= w <= 2 and abs(p["x"]-side) < 1e-9 and p["y"] < 0)
        controls.append((w*p["x"], w*p["y"], w*(radius-slope*p["z"])))
    for k in range(5):
        value = math.fsum(math.comb(2, i)*math.comb(2, j)*(x*u+y*v-z*t)
                          for i, (x, y, z) in enumerate(controls)
                          for j, (u, v, t) in enumerate(controls) if i+j == k)
        require(abs(value) < 1e-9)


def check_collar(geometry, faces, surfaces):
    """Both exact trim curves must connect the cone to opposite slot walls."""
    values = {k: s["geometry"]["value"] for k, s in surfaces.items()}
    cone, = (s for s in values.values() if s["kind"] == "cone")
    bore, = (s for s in values.values() if s["kind"] == "cylinder")
    planes = [s for s in values.values() if s["kind"] == "plane"]
    bottom, height = sorted(s["origin"]["z"] for s in planes if s["normal"] == dict(x=0, y=0, z=-1))
    require(len(values) == len(faces) == 6 and len(planes) == 4 and bottom == 0 < height
            and cone["origin"] == bore["origin"] == dict(x=0, y=0, z=0)
            and cone["axis"] == dict(x=0, y=0, z=-1) and bore["axis"] == dict(x=0, y=0, z=1)
            and cone["ratio"] == 1 and 0 < cone["half_angle"] < math.pi/2)
    slope = math.tan(cone["half_angle"])
    radius = cone["radius"]
    require(radius-height*slope > bore["radius"] > 0)
    curves = indexed(geometry["curves"])
    exact = indexed(geometry["procedural_curves"], "curve")
    require(len(exact) == 2 and len(curves) == 12
            and exact.keys() == {k for k, c in curves.items() if c["geometry"]["value"]["kind"] == "nurbs"})
    loops = indexed(geometry["loops"])
    vertices = indexed(geometry["vertices"])
    points = indexed(geometry["points"])
    edges = indexed(geometry["edges"], "id")
    sides = []
    for key, record in exact.items():
        require(record["definition"] == {"kind": "exact", "cache": {"fit_tolerance": 0.0}}
                and curves[key]["geometry"]["kind"] == "solved")
        edge, = (e for e in edges.values() if e["carrier"]["curve"] == key)
        uses = [c for c in geometry["coedges"] if c["edge"] == edge["id"]]
        a, b = sorted(uses, key=lambda c: c["sense"])
        require(a["sense"] == "forward" and b["sense"] == "reversed"
                and a["radial_next"] == b["id"] and b["radial_next"] == a["id"])
        owners = []
        for use in (a, b):
            loop = loops[use["owner_loop"]]
            face = faces[loop["face"]]
            require(face["loops"]["loops"] == [loop["id"]] and face["sense"] == use["sense"]
                    and use["id"] in loop["boundary"]["coedges"] and not use["pcurves"])
            owners.append(values[face["surface"]])
        wall = owners[1]
        require(owners[0] is cone and wall["kind"] == "plane"
                and abs(wall["normal"]["x"]) == 1 and abs(wall["normal"]["y"]) < 1e-14
                and wall["normal"]["z"] == 0)
        side = wall["origin"]["x"]
        require(0 < side*wall["normal"]["x"] < bore["radius"])
        sides.append(side)
        ends = [points[vertices[edge["ends"][k]]["point"]]["position"] for k in ("start", "end")]
        cone_trim(curves[key]["geometry"]["value"], edge["carrier"]["param_range"], ends,
                  side, radius, slope, height)
    require(abs(sum(sides)) < 1e-9 and min(sides) < 0 < max(sides))


def intake_trim(curve, interval, ends, cone):
    """The plate's bottom cuts the inclined cone along one rational quadratic."""
    lo, hi = interval
    require(curve["kind"] == "nurbs" and curve["degree"] == 2 and curve["periodic"] is False
            and curve["knots"] == [lo]*3 + [hi]*3 and 0 < lo < hi < 1
            and curve["poles"]["kind"] == "rational")
    poles = curve["poles"]["points"]
    require(len(poles) == 3 and poles[0]["point"]["x"] < poles[1]["point"]["x"] < poles[2]["point"]["x"])
    for pole, end in zip(poles[::2], ends, strict=True):
        require(all(abs(pole["point"][k]-end[k]) < 1e-9 for k in "xyz"))

    # In homogeneous coordinates |D|² - axial² - (R*w + axial*tan(a))²
    # must vanish identically, not just at the two shared vertices.
    controls = []
    for pole in poles:
        w = pole["weight"]
        require(0.5 < w < 2 and pole["point"]["z"] == 0)
        d = {k: w*(pole["point"][k]-cone["origin"][k]) for k in "xyz"}
        axial = sum(d[k]*cone["axis"][k] for k in "xyz")
        radius = w*cone["radius"] + axial*math.tan(cone["half_angle"])
        require(radius > 0)
        controls.append((d, axial, radius))
    for k in range(5):
        residual = sum(math.comb(2, i)*math.comb(2, j)*(sum(d[c]*e[c] for c in "xyz")-a*b-r*s)
                       for i, (d, a, r) in enumerate(controls)
                       for j, (e, b, s) in enumerate(controls) if i+j == k)
        require(abs(residual) < 1e-9)


def analytic_curve(curve, interval):
    def xyz(p):
        return tuple(p[k] for k in "xyz")

    lo, hi = interval
    require(lo < hi)
    if curve["kind"] == "line":
        return lambda t: [curve["origin"][k]+t*curve["direction"][k] for k in "xyz"]
    circle = curve["kind"] == "circle"
    u = xyz(curve["ref_direction" if circle else "major_direction"])
    axis = xyz(curve["axis"])
    v = [axis[i-2]*u[i-1]-axis[i-1]*u[i-2] for i in range(3)]
    a = curve["radius" if circle else "major_radius"]
    b = a if circle else curve["minor_radius"]
    require(0 < b <= a and hi-lo <= math.tau+1e-12
            and all(abs(math.hypot(*d)-1) < 1e-12 for d in (axis, u, v)))
    return lambda t: [x+a*math.cos(t)*y+b*math.sin(t)*z for x, y, z in zip(xyz(curve["center"]), u, v)]


def check_edge_boxes(native, faces, edges, boxes, *, face_offset=1):
    """Match the second graphics parent by type and unique trimmed edge box."""
    require(len(boxes) == edges)
    face_keys = indexed(native["face_native_keys"], "asm_face_key")
    rows = indexed(native["pm_graphics_faces"], "key")
    key, = native["body_native_keys"]
    first = key["asm_body_key"]+face_offset
    require(sorted(face_keys) == list(range(first, first+faces))
            and sorted(rows) == list(range(first, first+faces+edges)))
    base = rows[first]
    for i in range(faces, faces+edges):
        row = rows[first+i]
        require(row["segment_token"] == base["segment_token"] and row["segment_version_major"] == 24
                and row["parent_reference"] == base["parent_reference"]+1
                and row["parent_reference_qualified"] is True and row["surface_reference"] == 0
                and row["surface_reference_qualified"] is False
                and row["record_ordinal"] == base["record_ordinal"]+i+1
                and row["state"] == row["visibility_state"] == 0 and len(row["bounds"]) == 6)
        match, = (j for j, (flags, box) in enumerate(boxes) if flags == row["flags"]
                  and all(abs(10*x-y) <= 1e-6 for x, y in zip(row["bounds"], box)))
        boxes.pop(match)
    require(not boxes)


def check_intake(geometry, faces, surfaces):
    values = {k: s["geometry"]["value"] for k, s in surfaces.items()}
    shared, = (s for s in values if sum(f["surface"] == s for f in faces.values()) == 2)
    require(len(faces) == 22 and len(values) == 21 and values[shared]["kind"] == "plane"
            and values[shared]["normal"] == dict(x=0, y=0, z=1) and values[shared]["origin"]["z"] > 0)
    cone, = (s for s in values.values() if s["kind"] == "cone")
    axis = cone["axis"]
    require(cone["ratio"] == 1 and 0 < cone["half_angle"] < math.pi/2 and cone["radius"] > 0
            and cone["ref_direction"] == dict(x=1, y=0, z=0)
            and axis["x"] == 0 and 0 < axis["z"] < axis["y"]
            and abs(math.hypot(axis["y"], axis["z"])-1) < 1e-12)
    curves = indexed(geometry["curves"])
    exact, = geometry["procedural_curves"]
    special = {}
    for key, curve in curves.items():
        require(curve["geometry"]["kind"] == "solved")
        kind = curve["geometry"]["value"]["kind"]
        if kind not in ("line", "circle", "ellipse"):
            require(kind in ("nurbs", "degenerate") and kind not in special)
            special[kind] = key
    require(exact["curve"] == special["nurbs"]
            and exact["definition"] == {"kind": "exact", "cache": {"fit_tolerance": 0.0}})
    require(special.keys() == {"nurbs", "degenerate"})
    check_boundaries(geometry, faces, values, curves, special, cone)


def check_boundaries(geometry, faces, values, curves, special, cone=None, *, rod=False, check_edge=None):
    vertices, points, loops, uses = (indexed(geometry[k]) for k in ("vertices", "points", "loops", "coedges"))
    edges = indexed(geometry["edges"])
    require(curves.keys() == {e["carrier"]["curve"] for e in edges.values()})
    incident = {key: {} for key in edges}
    for face in faces.values():
        for loop_id in face["loops"]["loops"]:
            loop = loops.pop(loop_id)
            chain = loop["boundary"]["coedges"]
            require(loop["face"] == face["id"] and loop["boundary"]["kind"] == "ring" and chain)
            path = []
            for name in chain:
                use = uses.pop(name)
                key, sense = use["edge"], use["sense"]
                require(use["owner_loop"] == loop_id and not use["pcurves"]
                        and sense in ("forward", "reversed") and sense not in incident[key])
                incident[key][sense] = (use, values[face["surface"]], len(chain))
                ends = edges[key]["ends"]
                pair = (ends["start"], ends["end"])
                path.append(pair if sense == "forward" else pair[::-1])
            require(all(segment[1] == path[(i+1) % len(path)][0] for i, segment in enumerate(path)))
    require(not loops and not uses)
    for key, sides in incident.items():
        if edges[key]["carrier"]["curve"] != special.get("degenerate"):
            a, b = sides["forward"][0], sides["reversed"][0]
            require(a["radial_next"] == b["id"] and b["radial_next"] == a["id"])
    for edge in edges.values():
        key = edge["carrier"]["curve"]
        ends = [points[vertices[edge["ends"][k]]["point"]]["position"] for k in ("start", "end")]
        sides = incident[edge["id"]]
        curve = curves[key]["geometry"]["value"]
        kind = curve["kind"]
        if check_edge is not None:
            check_edge(edge, curve, ends, sides)
            if kind == "nurbs":
                continue
        if kind not in special:
            interval = edge["carrier"]["param_range"]
            point = analytic_curve(curve, interval)
            for t, end in zip(interval, ends, strict=True):
                require(math.dist(point(t), [end[k] for k in "xyz"]) < 1e-9)
            if rod:
                rod_incidence(kind, point, [support for _, support, _ in sides.values()])
            continue
        require(sum(e["carrier"]["curve"] == key for e in edges.values()) == 1)
        if kind == "degenerate":
            side, support, length = sides["reversed"]
            distance = cone["radius"]/math.tan(cone["half_angle"])
            require(len(sides) == length == 1 and support is cone and side["radial_next"] == side["id"]
                    and edge["ends"]["start"] == edge["ends"]["end"]
                    and all(abs(p[k]-(cone["origin"][k]-distance*cone["axis"][k])) < 1e-9
                            for p in (ends[0], curve["point"]) for k in "xyz"))
        else:
            bottom = sides["forward"][1]
            require(sides["reversed"][1] is cone and bottom["kind"] == "plane" and bottom["origin"]["z"] == 0
                    and bottom["normal"] == dict(x=0, y=0, z=1))
            intake_trim(curve, edge["carrier"]["param_range"], ends, cone)


def rod_incidence(kind, point, supports):
    # Substituting a line into a quadric gives a quadratic. A circle or
    # ellipse gives harmonics through order two: check five full-period
    # stations even for short arcs, not five almost coincident samples.
    stations = (-1, 0, 1) if kind == "line" else [math.tau*i/5 for i in range(5)]
    if kind == "ellipse":
        require(sorted(s["kind"] for s in supports) == ["cylinder", "plane"])
    for s in supports:
        plane = s["kind"] == "plane"
        axis = s["normal"] if plane else s["axis"]
        require(abs(math.hypot(*(axis[k] for k in "xyz"))-1) < 1e-12)
        for t in stations:
            d = [x-s["origin"][k] for k, x in zip("xyz", point(t))]
            h = sum(x*axis[k] for k, x in zip("xyz", d))
            if plane:
                require(abs(h) < 1e-9)
            else:
                radius = s["radius"] + (h if s["kind"] == "cone" else 0)
                require(abs(sum(x*x for x in d)-h*h-radius*radius) < 1e-9)


def check_rod(geometry, faces, surfaces, entities):
    values = {k: s["geometry"]["value"] for k, s in surfaces.items()}
    curves, edges, loops, uses = (indexed(geometry[k]) for k in ("curves", "edges", "loops", "coedges"))
    require(len(faces) == len(values) == 28 and len(curves) == len(edges) == 60
            and all(c["geometry"]["kind"] == "solved" for c in curves.values())
            and not geometry["procedural_curves"] and not geometry["procedural_surfaces"])
    kinds = [c["geometry"]["value"]["kind"] for c in curves.values()]
    require(kinds.count("line") == 32 and kinds.count("circle") == 20 and kinds.count("ellipse") == 8)
    check_boundaries(geometry, faces, values, curves, {}, rod=True)
    measured = indexed(entities["faces"], "face")
    cones = [f for f in faces.values() if values[f["surface"]]["kind"] == "cone"]
    require(len(cones) == 4)
    for face in cones:
        s = values[face["surface"]]
        require(face["sense"] == "reversed" and s["ratio"] == 1 and s["radius"] > 0
                and abs(s["half_angle"]-math.pi/4) < 1e-12 and abs(s["axis"]["z"]) == 1
                and s["ref_direction"]["z"] == 0
                and abs(math.hypot(*s["ref_direction"].values())-1) < 1e-12)
        loop, = face["loops"]["loops"]
        chain = [edges[uses[u]["edge"]]["carrier"] for u in loops[loop]["boundary"]["coedges"]]
        require([curves[e["curve"]]["geometry"]["value"]["kind"] for e in chain] == ["line", "circle"]*2)
        arcs = [curves[e["curve"]]["geometry"]["value"] for e in chain[1::2]]
        span, other = (hi-lo for lo, hi in (e["param_range"] for e in chain[1::2]))
        a, b = arcs
        height = abs(a["center"]["z"]-b["center"]["z"])
        area = span*(a["radius"]+b["radius"])*height/math.sqrt(2)
        require(abs(span-other) < 1e-12 and 0 < span < math.pi and height > 0
                and abs(abs(a["radius"]-b["radius"])-height) < 1e-9
                and math.isclose(area, measured[face["id"]]["measures"]["area"]["value"], rel_tol=1e-9))


def cover_round(s, circles, area):
    """Signed ASM radius, with the reversal already folded into the face sense."""
    x, y, z = (s["center"][k] for k in "xyz")
    R, r = s["major_radius"], -s["minor_radius"]
    require(R > r > 0 and s["axis"] == dict(x=0, y=0, z=-1)
            and s["ref_direction"] == dict(x=-1, y=0, z=0))
    for circle, height, radius, sign in zip(circles, (z, z+r), (R+r, R), (-1, 1), strict=True):
        require(circle["kind"] == "circle" and circle["axis"] == dict(x=0, y=0, z=sign)
                and abs(circle["radius"]-radius) < 1e-9
                and math.dist([circle["center"][k] for k in "xyz"], (x, y, height)) < 1e-9)
    require(math.isclose(area, math.tau*r*(R*math.pi/2+r), rel_tol=1e-9))


def check_cover(geometry, faces, surfaces, entities):
    values = {k: s["geometry"]["value"] for k, s in surfaces.items()}
    tori = {k: s for k, s in values.items() if s["kind"] == "torus"}
    require(len(faces) == len(values) == 44 and len(tori) == 18)
    signed, = (k for k, s in tori.items() if s["minor_radius"] < 0)
    radius = -tori[signed]["minor_radius"]
    for row in entities["faces"]:
        name = row["carrier"]["surface"]
        if name in tori:
            s = tori[name]
            params = row["carrier"]["parameters"]
            sign = s["axis"]["z"]
            require(sign in (-1, 1) and s["axis"] == params["axis_direction"]["value"] == dict(x=0, y=0, z=sign)
                    and s["ref_direction"] == dict(x=sign, y=0, z=0)
                    and s["center"] == params["center"]["value"]
                    and faces[row["face"]]["sense"] == ("reversed" if name == signed else "forward")
                    and s["major_radius"] == params["major_radius"]["value"] > radius
                    and abs(s["minor_radius"]) == params["minor_radius"]["value"] == radius)
    curves = indexed(geometry["curves"])
    require(len(curves) == 94 and not geometry["procedural_curves"] and not geometry["procedural_surfaces"]
            and all(c["geometry"]["kind"] == "solved" and c["geometry"]["value"]["kind"] in ("circle", "line")
                    for c in curves.values())
            and sum(c["geometry"]["value"]["kind"] == "circle" for c in curves.values()) == 78)
    check_boundaries(geometry, faces, values, curves, {})
    face, = (f for f in faces.values() if f["surface"] == signed)
    require(face["sense"] == "reversed")
    loops, uses, edges = (indexed(geometry[k]) for k in ("loops", "coedges", "edges"))
    circles = []
    for loop in face["loops"]["loops"]:
        name, = loops[loop]["boundary"]["coedges"]
        side = uses[name]
        edge = edges[side["edge"]]
        require(side["sense"] == "forward" and edge["ends"]["start"] == edge["ends"]["end"]
                and edge["carrier"]["param_range"] == [-math.pi, math.pi])
        circles.append(curves[edge["carrier"]["curve"]]["geometry"]["value"])
    measured, = (row for row in entities["faces"] if row["face"] == face["id"])
    cover_round(tori[signed], circles, measured["measures"]["area"]["value"])


def verify_scale(doc, report, measured, entities, tight_bounds, *, version=24, states=0, ring=False,
                 meridian_bounds=None, shoe_bounds=None):
    """Match the selected ASM trims (mm) to their saved PmGraphics boxes (cm)."""
    body, = measured["bodies"]
    summary = measured["document"]
    # Long, thin parts can have unresolved principal directions. None of
    # these axes supply the part placement, scale, or a displayed dimension.
    require(measured["caveats"] == [] and summary["work"]["exhausted"] is False
            and (summary["unavailable"] == {} or version in (23, 24) and
                 summary["unavailable"] == {"undefined": {"mass.principal-axes-degenerate": 2}})
            and tight_bounds(summary["bbox"]) == tight_bounds(body["bbox"]))
    geometry = checked_part(doc, report, body, entities, version)
    native = doc["native"]["inventor"]
    active, = native["active_carrier"]
    require(active["selected_key"] == 0x80000001 + active["record_ordinal"])
    shell, = body["shells"]
    require(shell["open_edges"] == [] and shell["open_edge_count"] == 0
            and shell["natural_edge_faces"] == [])
    faces = indexed(geometry["faces"])
    surfaces = indexed(geometry["surfaces"])
    links = indexed(native["face_native_keys"], "face")
    keys = indexed(native["face_native_keys"], "asm_face_key")
    # Other graphics can belong to history. Never choose between duplicate
    # allocations of a current face or use the graphics as the rendered solid.
    graphics = indexed([x for x in native["pm_graphics_faces"] if x["key"] in keys], "key")
    require(faces.keys() == links.keys() == indexed(entities["faces"], "face").keys()
            and graphics.keys() == keys.keys()
            and len({(g["segment_token"], g["parent_reference"]) for g in graphics.values()}) == 1
            and len({g["surface_reference"] for g in graphics.values()}) == len(faces))
    kinds = {"plane": 1161822208, "cylinder": 1178599424}
    step = report["export"]["census"]["counts"]
    pin = states == 2 and step.get("CONICAL_SURFACE") == 2
    cover = states == 5 and step.get("TOROIDAL_SURFACE") == 18
    if meridian_bounds is not None:
        require(version == 24 and not states and not ring and len(faces) == len(surfaces) == 36
                and faces.keys() == meridian_bounds.keys())
        kinds.update(torus=1279262720, cone=1212153856)
    elif ring:
        require(version == 24 and not states)
        kinds = {"torus": 1279262720}
    elif states == 7:
        require(version == 24 and faces.keys() == shoe_bounds.keys())
        # Four construction copies were checked against the actual faces.
        used = {face["surface"] for face in faces.values()}
        require(len(surfaces) == 52 and len(used) == 48)
        surfaces = {key: surfaces[key] for key in used}
        kinds["torus"] = 1279262720
    elif cover:
        require(version == 24)
        kinds["torus"] = 1279262720
    elif pin or states in (5, 8, 9):
        require(version == 24)
        kinds["cone"] = 1212153856
    elif states in (2, 4):
        require(version == (23 if states == 4 else 24))
        kinds["torus"] = 1279262720
    elif version == 23 or states == 3:
        kinds["cone"] = 1212153856
    saved_bounds = shoe_bounds if states == 7 else meridian_bounds
    for face in entities["faces"]:
        name, carrier = face["face"], face["carrier"]
        g = graphics[links[name]["asm_face_key"]]
        surface = surfaces[carrier["surface"]]["geometry"]
        require(faces[name]["shell"] == shell["shell"]
                and faces[name]["surface"] == carrier["surface"]
                and surface["kind"] == "solved" and carrier["placement"] == {"class": "identity"}
                and surface["value"]["kind"] == carrier["kind"] in kinds
                and g["segment_version_major"] == version and g["parent_reference_qualified"] is True
                and g["parent_reference"] > 0 and g["surface_reference"] > 0
                and g["state"] == g["visibility_state"] == 0 and g["flags"] == kinds[carrier["kind"]])
        bounds = saved_bounds[name] if saved_bounds is not None else tight_bounds(face["measures"]["bbox"])
        require(len(g["bounds"]) == 6 and all(abs(10*x-y) <= 1e-6 for x, y in zip(g["bounds"], bounds)))
    # Two distinct trimmed faces can occupy the same cylinder. Count the
    # source carriers, then let OCCT verify each of the trims individually.
    require(surfaces.keys() == {f["surface"] for f in faces.values()})
    if meridian_bounds is not None:
        return
    if ring:
        require(len(faces) == len(surfaces) == step["TOROIDAL_SURFACE"] == 1)
        return
    if pin:
        check_pin(geometry, surfaces, body)
    elif cover:
        check_cover(geometry, faces, surfaces, entities)
    elif states == 5 and step.get("CONICAL_SURFACE") == 4:
        check_rod(geometry, faces, surfaces, entities)
    elif states == 5:
        require(step["CONICAL_SURFACE"] == step["VERTEX_LOOP"] == 1)
        check_intake(geometry, faces, surfaces)
    elif states == 3:
        require(version == 24 and step["CONICAL_SURFACE"] == 1)
        check_collar(geometry, faces, surfaces)
    elif states in (2, 4):
        require(len(faces) == len(surfaces) == 2 + 2*states and step["TOROIDAL_SURFACE"] == states
                and all(sum(s["geometry"]["value"]["kind"] == k for s in surfaces.values()) == (2 if k == "plane" else states)
                        for k in kinds))
        warnings = [l for l in report["decode_report"]["losses"]
                    if l["code"]["value"]["code"] == "feature.edge-inventory-unavailable"]
        if states == 4:
            warning, = warnings
            coupling_history(native, warning, elbow=True)
            check_elbow(geometry, surfaces, body)
        elif warnings:
            warning, = warnings
            coupling_history(native, warning)
            check_coupling(surfaces, body)
        else:
            check_washer(surfaces, body)
    for kind, entity in (("plane", "PLANE"), ("cylinder", "CYLINDRICAL_SURFACE")):
        require(sum(s["geometry"]["value"]["kind"] == kind for s in surfaces.values()) == step[entity])


def ring_history(doc, report, surface):
    native, design = doc["native"]["inventor"], doc["design"]
    version, owner, key, active = wrapper_link(native, 1)
    feature, = native["pm_dc_features"]
    binding, = native["feature_history_states"]
    face_key, = native["face_native_keys"]
    source = f"inventor:pmdc:feature#{owner}-12"
    require(version == 24 and active["schema"] == 43 and active["delta_state"] > 0
            and key["record_index"] == 1 and key["id"] == "inventor:asm:body-native-key#1"
            and key["body"] == "inventor:brep:entity#1"
            and face_key["record_index"] == 4 and face_key["id"] == "inventor:asm:face-native-key#4"
            and face_key["face"] == "inventor:brep:entity#4" and face_key["asm_face_key"] > 0
            and binding["id"] == f"inventor:pmdc:feature-history-state#{owner}-12"
            and feature["id"] == source and feature["segment_token"] == owner
            and feature["save_version_major"] == 24 and feature["record_ordinal"] == 12
            and feature["type_id"] == "914d8790d011f8d10008cabc0663dc09" and feature["state"] == 27
            and binding["feature"] == source and binding["status"] == "bound" and binding["kind"] == "revolve"
            and binding["source_index"] == feature["header"]["source_index"] > 0
            and binding["state_before"] == 0 and binding["state_after"] == {
                "ordinal": 1, "state_id": active["delta_state"]}
            and binding["body_key"] == binding["result_key"] == key["asm_body_key"])
    # Slot 12 triggered the edge inventory warning, but both references
    # are Booleans. Never infer the meaning of the true revolve control.
    refs = feature["properties"]["references"]
    require(len(refs) == 20)
    boolean_property(native, owner, refs[12], version, False)
    boolean_property(native, owner, refs[16], version, True)
    warnings = {l["code"]["value"]["code"]: l["message"] for l in report["decode_report"]["losses"]}
    require(warnings["feature.edge-inventory-unavailable"] ==
            "The edge-naming and stored-edge joins have no archive records: selectors."
            and warnings["feature.revolve-control-unresolved"] ==
            "Projected Inventor revolve with its true slot-16 control retained natively with unresolved meaning.")
    features = indexed(design["features"])
    timeline, = design["containers"]
    order = [14, 15, 16, 17, 18, 19, 20, 22, 12]
    ids = [f"inventor:design:feature#{owner}-{i}" for i in order]
    require(features.keys() == set(ids) and timeline["value"]["members"] ==
            [{"kind": "feature", "value": name} for name in ids]
            and [features[name]["definition"]["operation"]["kind"] for name in ids] ==
            ["datum"]*7 + ["sketch", "revolve"])
    last = features[ids[-1]]
    missing, = (l for l in report["export"]["losses"] if l["code"]["value"]["code"] == "evaluation.missing")
    require(missing["message"] == "the STEP write does not state all operands of these features (1): " + last["id"])
    check_terminal_history(design, native["history_states"], key["body"], [last], 2)
    require(last["native_ref"] == source and last["suppressed"] == {"kind": "literal", "value": False})
    # Corroboration only: a full turn of one circle about the Y axis.
    op = last["definition"]["operation"]["value"]
    require(op["span"] == {"kind": "between", "start": {"kind": "at_origin"},
                           "end": {"kind": "amount", "value": {"kind": "literal", "value": math.tau}}}
            and op["output"] == {"body": {"kind": "solid"}, "boolean": {"kind": "new_body"}}
            and op["axis"]["resolved"]["direction"] == dict(x=0, y=1, z=0)
            and op["axis"]["resolved"]["origin"]["x"] == op["axis"]["resolved"]["origin"]["z"] == 0)
    sketch, = design["sketches"]
    circle = indexed(design["sketch_entities"])[f"inventor:design:sketch-entity#{owner}-31"]
    pick = {"sketch": sketch["id"], "region": {"outer": [{"entity": circle["id"]}], "holes": []}}
    require(sketch["owner"] == ids[-2] and sketch["id"] == circle["sketch"] == f"inventor:design:sketch#{owner}-22"
            and sketch["solve"]["status"] == "current" and sketch["plane"]["kind"] == "placed"
            and sketch["plane"]["resolved"] == dict(origin=dict(x=0, y=0, z=0), x_axis=dict(x=1, y=0, z=0),
                                                    y_axis=dict(x=0, y=1, z=0), z_axis=dict(x=0, y=0, z=1))
            and op["profile"] == {"at": {"kind": "input"}, "picks": {"kind": "named", "value": [
                {"target": {"kind": "sketch_region", "value": pick}}]}}
            and circle["definition"] == {"kind": "free", "value": {"kind": "circle", "value": {
                "center": {"u": surface["major_radius"], "v": surface["center"]["y"]},
                "radius": surface["minor_radius"]}}})


def ring_mesh(R, r):
    """Periodic in both directions. Share both joins, including the corner."""
    require(0.001 <= r and 2*r <= R <= min(100*r, 10000))
    scale = math.hypot(R+r, r, R+r)
    n, m = 192, 64
    data = bytearray(f"formatlas-mesh-v4\n{2*n*m} {n*m} detail mm {scale}\n".encode())
    for i in range(n):
        x, z = math.sin(math.tau*i/n), -math.cos(math.tau*i/n)
        for j in range(m):
            c, y = math.cos(math.tau*j/m), -math.sin(math.tau*j/m)
            d = (R+r*c)/scale
            data.extend(struct.pack("<6f", x*d, r*y/scale, z*d, x*c, y, z*c))
    for i in range(n):
        a, b = i*m, ((i+1) % n)*m
        for j in range(m):
            k = (j+1) % m
            data.extend(struct.pack("<6I", a+j, b+j, b+k, a+j, b+k, a+k))
    return data


def ring_preview(doc, report, measured, entities, tight_bounds):
    verify_scale(doc, report, measured, entities, tight_bounds, ring=True)
    geometry = doc["geometry"]
    face, = geometry["faces"]
    surface, = geometry["surfaces"]
    s = surface["geometry"]["value"]
    body, = measured["bodies"]
    row, = entities["faces"]
    region, = geometry["regions"]
    shell, = geometry["shells"]
    require(region["body"] == body["body"] and region["shells"] == [shell["id"]]
            and shell["region"] == region["id"] and shell["id"] == face["shell"] and shell["members"] == [])
    # No loops exist to supply a loop normal. Require the forward,
    # complete ring face and positive analytic mass instead.
    require(not any(geometry[k] for k in ("edges", "loops", "vertices", "coedges", "points", "curves",
                                         "pcurves", "procedural_curves", "procedural_surfaces", "subds"))
            and face["sense"] == "forward" and face["loops"] == {"kind": "unspecified", "loops": []}
            and row["body"] == body["body"] and row["status"] == "measured" and row["caveats"] == []
            and row["orientation"] == dict(declared_normal="surface", loop_normal="not_determinable",
                                           witness=None, consistent=None, classification="unspecified")
            and s["axis"] == dict(x=0, y=-1, z=0) and s["ref_direction"] == dict(x=0, y=0, z=-1)
            and s["center"]["x"] == s["center"]["z"] == 0)
    ring_history(doc, report, s)
    R, r = s["major_radius"], s["minor_radius"]
    params = row["carrier"]["parameters"]
    require(row["carrier"]["analytic"] is True and params["form"] == "ring"
            and all(params[k]["status"] == "measured" and params[k]["unit"] == "mm"
                    for k in ("major_radius", "minor_radius", "center"))
            and all(params[k]["value"] == s[k] for k in ("major_radius", "minor_radius", "center"))
            and params["axis_direction"]["value"] == s["axis"])
    y = s["center"]["y"]
    bounds = [-R-r, y-r, -R-r, R+r, y+r, R+r]
    for record in (body, row["measures"]):
        area = record["area"]
        require(area["status"] == "measured" and area["unit"] == "mm2"
                and math.isclose(area["value"], math.tau**2*R*r, rel_tol=1e-10)
                and all(abs(x-z) < 1e-9 for x, z in zip(tight_bounds(record["bbox"]), bounds)))
    require(math.isclose(body["volume"]["value"], math.tau*R*math.pi*r*r, rel_tol=1e-10))
    return ring_mesh(R, r)


def verify(doc, report, body, entities, tight_bounds):
    g = checked_part(doc, report, body, entities, 25)
    counts = report["check_report"]["entity_counts"]
    require(len(entities["edges"]) == counts["edges"])
    geometry = {k: indexed(g[k]) for k in ("faces", "surfaces", "loops", "coedges", "pcurves",
                                          "edges", "curves")}
    blends = indexed(g["procedural_surfaces"], "surface")
    curves = indexed(g["procedural_curves"], "curve")
    edges = indexed(entities["edges"], "edge")
    require(1 <= len(blends) == counts["procedural_surfaces"] <= 4
            and len(curves) == counts["procedural_curves"]
            and set(edges) == set(geometry["edges"])
            and set(geometry["faces"]) == {f["face"] for f in entities["faces"]})
    check_curves(geometry, curves, edges, tight_bounds)
    analytic, records, omitted = [], {}, []
    for face in entities["faces"]:
        carrier = face["carrier"]
        key = carrier["surface"]
        require(geometry["faces"][face["face"]]["surface"] == key and face["placement"]["space"] == "model"
                and carrier["placement"]["class"] == "identity")
        if carrier["kind"] != "procedural":
            analytic.append(tight_bounds(face["measures"]["bbox"]))
            continue
        blend = blends.pop(key)
        definition = blend["definition"]
        form = definition["cache"]["form"]
        solved = geometry["surfaces"][key]["geometry"]
        require(carrier["chain"] == ["procedural", "cache:nurbs"] and carrier["analytic"] is False
                and definition["kind"] == "blend" and definition["cross_section"] == "circular"
                and definition["radius"]["kind"] == "constant" and definition["radius"]["signed_radius"] > 0
                and definition["cache"]["kind"] == "revision" and form["revision"] == 22220
                and form["cache"]["kind"] == "solved_cache"
                and 0 < form["cache"]["fit_tolerance"] <= 0.01 and solved["kind"] == "solved")
        side0, side1 = definition["supports"]
        auxiliary = [side0["surface"], side1["surface"], form["slice"], definition["spine"]]
        require(auxiliary == [blend["id"]+":"+s for s in ("native_side0:surface", "native_side1:surface",
                                                          "native_slice", "spine")])
        omitted.extend(auxiliary)
        region = blend["record_bounds"]
        record = spline_record(solved["value"], region)
        bounds = check_trim(face, solved["value"], region, geometry, edges, tight_bounds)
        records[face["face"]] = record, bounds
    loss, = (l for l in report["export"]["losses"]
             if l["code"]["value"]["code"] == "geometry.carrier-not-written")
    expected = ", ".join(f"'{name}'" for name in sorted(omitted))
    require(not blends and loss["code"]["value"]["kind"] == "geometry_not_transferred"
            and loss["message"] == f"{len(omitted)} geometry carrier(s) were not written: {expected}")
    # Only admit blends strictly inside the box attained by the analytic
    # faces. Their trim uncertainty cannot determine an overall extremum.
    bounds = corroborate(body["bbox"], analytic)
    for _, box in records.values():
        require(all(bounds[i]+0.001 < box[i] <= box[i+3] < bounds[i+3]-0.001 for i in range(3)))
    return bounds, records


def read_geometry(report):
    doc, audit = Path("/tmp/part.cadir.json"), Path("/tmp/audit.json")
    subprocess.run(["/cadmpeg", "convert", "/input.ipt", "--no-salvage", "--report", audit, "-o", doc],
                   check=True, timeout=60, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                   stderr=subprocess.DEVNULL)
    require(doc.stat().st_size <= 32*1024*1024 and audit.stat().st_size <= 4*1024*1024)
    other = json.loads(audit.read_bytes())
    require(other["status"] == "ok" and other["refusal"] is None and not other["export"]["losses"]
            and all(other[key] == report[key] for key in ("generator", "decode_report", "check_report")))
    return json.loads(doc.read_bytes())
