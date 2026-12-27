"""Validate the twin-pin sensor dimensions in Inventor CADIR."""

import math


# Native model distances are in cm; normalized sketch coordinates are in mm.
_MM = 10
_TOL = 1e-10
# Parameter ordinal: (name, formula ordinal, literal value_type, display unit).
_PARAMETERS = {
    31: ("d0", 153, 0, "mm"), 37: ("d1", 159, 0, "mm"),
    38: ("d2", 161, 2, "deg"), 90: ("d4", 182, 1, "mm"),
    98: ("d", 187, 0, "mm"), 103: ("d6", 191, 65535, "mm"),
    110: ("d7", 200, 0, "mm"), 111: ("d8", 202, 2, "deg"),
}


def _require(ok, message):
    if not ok:
        raise ValueError(f"twin-pin: {message}")


def _unique(rows, field):
    result = {row[field]: row for row in rows}
    _require(len(result) == len(rows), f"duplicate {field}")
    return result


def _ref(ordinal, qualified=True):
    return {"index": ordinal + 1, "qualified": qualified}


def _tag(kind, value):
    return {"kind": kind, "value": value}


def _number(value):
    _require(type(value) in (int, float) and math.isfinite(value), "invalid number")
    return value


def _near(a, b):
    return math.isclose(a, b, rel_tol=0, abs_tol=_TOL)


def _uv(point):
    return _number(point["u"]), _number(point["v"])


def _occurrences(tree, target):
    if isinstance(tree, dict):
        return _occurrences(list(tree.values()), target)
    if isinstance(tree, list):
        return sum(_occurrences(item, target) for item in tree)
    return int(tree == target)


def _check(doc):
    _require(doc["units"]["length"] == "millimeter", "expected mm sketch geometry")
    native, design = doc["native"]["inventor"], doc["design"]
    params = _unique(native["pm_dc_parameters"], "record_ordinal")
    expressions = _unique(native["pm_dc_expressions"], "record_ordinal")
    _require(params.keys() == _PARAMETERS.keys() and
             expressions.keys() == {row[1] for row in _PARAMETERS.values()}, "parameter roster changed")
    token = params[98]["segment_token"]
    _require(isinstance(token, str) and bool(token), "missing PM DC segment")

    def ident(layer, kind, ordinal):
        return f"inventor:{layer}:{kind}#{token}-{ordinal}"

    def linked(rows, kind, ordinal):
        row = rows[ordinal]
        _require(row["id"] == ident("pmdc", kind, ordinal) and row["segment_token"] == token,
                 f"native {kind} {ordinal} identity changed")
        normalized = design_rows[kind][ident("design", kind, ordinal)]
        _require(normalized["native_ref"] == row["id"], f"{kind} {ordinal} native link changed")
        return row, normalized

    design_rows = {kind: _unique(design[collection], "id") for kind, collection in (
        ("parameter", "parameters"), ("sketch", "sketches"),
        ("sketch-constraint", "sketch_constraints"), ("sketch-entity", "sketch_entities"),
    )}
    _require(len(design_rows["parameter"]) == len(params), "design parameter roster changed")
    values = {}
    for ordinal, (name, formula, value_type, unit) in _PARAMETERS.items():
        p, dp = linked(params, "parameter", ordinal)
        x = expressions[formula]
        literal = x["kind"]
        model, nominal, value = map(_number, (p["model_value"], p["nominal_value"], literal["value"]))
        _require(p["name"] == dp["name"] == name and p["formula"] == _ref(formula, False) and
                 x["segment_token"] == token and x["id"] == ident("pmdc", "expression", formula) and
                 literal["form"] == "value" and literal["state"] == 0
                 and literal["value_type"] == value_type and model == nominal,
                 f"{name} parameter/formula record changed")
        if ordinal == 103:
            # Observed fingerprint only: neither the flags nor the squared
            # value are used to interpret the constraint or solve geometry.
            _require(p["flags"] == 16925184 and value != model and value == model ** 2,
                     "d6 native mismatch changed")
        else:
            _require(value == model, f"{name} literal differs from model/nominal")
        scalar = dp["value"]
        resolved = _number(scalar["value"])
        expected = model * _MM if unit == "mm" else math.degrees(model)
        _require(dp["unit"] == [{"symbol": unit, "power": 1}] and scalar["kind"] == "number" and
                 _near(resolved, expected), f"{name} design value/unit disagrees with native model")
        values[ordinal] = expected

    entity = _unique(native["pm_dc_sketch_entities"], "record_ordinal")
    constraints = _unique(native["pm_dc_sketch_constraints"], "record_ordinal")
    sketches = _unique(native["pm_dc_sketches"], "record_ordinal")
    for sketch in (21, 52):
        linked(sketches, "sketch", sketch)

    def sketch_link(rows, kind, ordinal, sketch):
        row, normalized = linked(rows, kind, ordinal)
        _require(normalized["sketch"] == ident("design", "sketch", sketch), f"{kind} {ordinal} in wrong sketch")
        return row, normalized

    def con(ordinal, form, *, sketch=52, parameter=None, relation=None, **refs):
        row = constraints[ordinal]
        header, kind = row["header"], row["kind"]
        _require(row["segment_token"] == token and header["group"] == _ref(30 if sketch == 21 else 92) and
                 header["parameter"] == (_ref(parameter) if parameter is not None else _ref(-1, False)) and
                 kind["form"] == form and all(kind[key] == _ref(i) for key, i in refs.items()),
                 f"native constraint {ordinal} changed")
        if relation is not None:
            _, normalized = sketch_link(constraints, "sketch-constraint", ordinal, sketch)
            _require(normalized["relation"] == relation, f"design constraint {ordinal} changed")

    def entity_id(i):
        return ident("design", "sketch-entity", i)

    def pick(i):
        return _tag("entity", entity_id(i))

    def param(i):
        return _tag("parameter", ident("design", "parameter", i))

    for ordinal, a, b in ((96, 88, 94), (97, 86, 93)):
        con(ordinal, "symmetric", first=a, second=b, axis=73,
            relation=_tag("symmetric", {"a": pick(a), "b": pick(b), "about": pick(73)}))
    for ordinal, a, b, p in ((99, 73, 86, 98), (104, 93, 86, 103)):
        con(ordinal, "distance", first=a, second=b, parameter=p,
            relation=_tag("distance", {"a": pick(a), "b": pick(b), "along": {"kind": "aligned"}, "value": param(p)}))
    for ordinal, circle, p, sketch in ((32, 28, 31, 21), (91, 88, 90, 52)):
        con(ordinal, "diameter", sketch=sketch, entity=circle, parameter=p,
            relation=_tag("radial", {"measure": "diameter", "of": entity_id(circle), "value": param(p)}))

    # The design ID occurs once in its definition and once in 104's parameter slot.
    _require(_occurrences(design, ident("design", "parameter", 103)) == 2,
             "d6 referenced outside design constraint 104")
    _require([i for i, row in constraints.items()
              if row["header"]["parameter"]["index"] == 104] == [104], "unexpected native d6 constraint use")

    def geometry(ordinal, form, sketch):
        row, normalized = sketch_link(entity, "sketch-entity", ordinal, sketch)
        raw, definition = row["kind"], normalized["definition"]
        _require(row["sketch"] == _ref(sketch) and raw["form"] == form and
                 definition["kind"] == "free" and definition["value"]["kind"] == form,
                 f"entity {ordinal} is not the expected {form}")
        return raw, definition["value"]["value"], normalized

    centers = {}
    body_radius, pin_radius, half_pitch = values[31] / 2, values[90] / 2, values[98]
    _require(min(body_radius, pin_radius, half_pitch) > _TOL, "nonpositive sketch dimension")
    for ordinal, point, circle, radius, sketch in ((29, 26, 28, body_radius, 21),
                                                   (89, 86, 88, pin_radius, 52),
                                                   (95, 93, 94, pin_radius, 52)):
        con(ordinal, "circle_center", sketch=sketch, center=point, entity=circle)
        np, dp, row = geometry(point, "point", sketch)
        nc, dc, _ = geometry(circle, "circle", sketch)
        center = _uv(dp)
        _require(nc["center"] == _ref(point) and np["center_of"]["references"] == [_ref(circle)] and
                 row["roles"] == [{"of": entity_id(circle), "role": {"kind": "center"}}] and
                 _near(math.dist(center, [_number(x) * _MM for x in np["position"]]), 0) and
                 _near(math.dist(center, _uv(dc["center"])), 0) and
                 _near(_number(nc["radius"]) * _MM, radius) and _near(_number(dc["radius"]), radius),
                 f"circle {circle} center or radius disagrees")
        centers[point] = center

    raw, line, row = geometry(73, "line", 52)
    _require(row["construction"] is True, "missing construction axis")
    _check_centers(raw, line, centers, half_pitch, values[103])
    return body_radius, pin_radius, half_pitch


def _check_centers(raw, line, centers, half_pitch, recorded_pitch):
    start, end = _uv(line["start"]), _uv(line["end"])
    length = math.dist(start, end)
    _require(start[1] > _TOL and end[1] < -_TOL and
             _near(start[0], 0) and _near(end[0], 0) and _near(start[1] + end[1], 0),
             "symmetry line 73 is not vertically centered")
    u, v = ((b - a) / length for a, b in zip(start, end))

    def offset(point):
        x, y = point
        return u * (y - start[1]) - v * (x - start[0])

    du, dv = map(_number, raw["direction"])
    _require(_near(abs(u * du + v * dv), 1) and _near(u * dv - v * du, 0) and
             _near(offset(tuple(_number(x) * _MM for x in raw["origin"])), 0), "native axis disagrees with line 73")
    a, b = centers[86], centers[93]
    pitch = 2 * half_pitch  # Constraint 99 locates one center; 96/97 reflect it across 73.
    _require(_near(math.dist(centers[26], (0, 0)), 0) and
             _near(math.dist(a, (-half_pitch, 0)), 0) and _near(math.dist(b, (half_pitch, 0)), 0) and
             _near(abs(offset(a)), half_pitch) and _near(offset(a) + offset(b), 0) and
             _near(u * (b[0] - a[0]) + v * (b[1] - a[1]), 0) and _near(math.dist(a, b), pitch),
             "sketch centers disagree with constraint 99 and symmetry 96/97")
    _require(_near(recorded_pitch, pitch), "d6 model/nominal disagrees with independently established pitch")


def check_pitch(doc):
    """Return (body radius, pin radius, half pitch) in mm, or raise ValueError."""
    try:
        return _check(doc)
    except (AttributeError, KeyError, TypeError, OverflowError) as exc:
        raise ValueError(f"twin-pin: malformed pitch evidence ({exc})") from exc
