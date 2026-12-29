"""Corroborate the saved compression button history, not feature replay."""

import math

from inventor_blends import indexed, require


TIMELINE = (22, 23, 24, 25, 26, 27, 28, 30, 12, 49, 13, 84, 14, 123,
            15, 16, 17, 18, 230, 19, 20)
ORDINALS = (1, 3, 5, 7, 9, 10, 12, 13, 14)
IDENTIFIERS = (181, 184, 187, 190, 192, 193, 195, 196, 198)
UNKNOWN_CLASS = "InventorClass:" + "0" * 32


def tag(kind, value):
    return {"kind": kind, "value": value}


def ref(index):
    return {"index": index, "qualified": index != 0}


def refs(*indices):
    return {"marker": 2, "metadata": {"values": [len(indices), 0], "width": "u32"} if indices else None,
            "references": [ref(i) for i in indices]}


def close(a, b):
    require(math.isclose(a, b, rel_tol=0, abs_tol=1e-8))


def point(x, y, z):
    return dict(x=x, y=y, z=z)


def placed(value):
    return dict(after=[], inputs=[], resolved=value, resolved_in={})


def current_history(design, native, body, product, feat, *, members=TIMELINE, ordinals=ORDINALS,
                    identifiers=IDENTIFIERS, steps=range(12, 20)):
    after = {i: tag("after", tag("feature", feat(i))) for i in range(12, 21)}
    name = lambda i: f"inventor:history:state#{i}"
    ev = lambda i: f"inventor:design:evaluation#{i}"
    states = [dict(id=name(i), ordinal=i, identifier=j) for i, j in zip(ordinals, identifiers, strict=True)]
    require(native["history_states"] == sorted(states, key=lambda s: s["id"]))
    scope, = design["scopes"]
    timeline = "inventor:document:timeline#root"
    require(design["containers"] == [tag("ordered", dict(id=timeline, kind="timeline", folders=[],
                members=[tag("feature", feat(i)) for i in members], rollback={"kind": "end"}))]
            and scope == dict(definition=product, roots=[timeline], occurrences={}, unproduced=[],
                              active_arrangements=[], current=[dict(at=after[20], bodies=[body], poses=[],
                              status="current", native_ref=name(ordinals[-1]))]))
    # IR arrays sort by ID, but deltas undo edits from newest to oldest in
    # numeric state order. Check every hop, including the terminal current base.
    evaluations = design["evaluations"]
    require([e["id"] for e in evaluations] == sorted(ev(i) for i in ordinals[:-1]))
    by_id = indexed(evaluations)
    for feature, ordinal, newer in zip(steps, ordinals[:-1], ordinals[1:], strict=True):
        entry = by_id[ev(ordinal)]
        base = tag("current", after[20]) if newer == ordinals[-1] else tag("evaluation", ev(newer))
        require(entry["native_ref"] == name(ordinal) and entry["scope"] == product
                and entry["status"] == "current" and entry["of"] == tag("state", after[feature])
                and entry["content"]["base"] == base)
        delta = entry["content"]["delta"]
        require(not delta["records"]["bodies"] and all(not delta[k] for k in (
                "names", "owners", "members", "instance_bodies", "poses"))
                and all(row["kind"] != "body" and row["value"] != body for row in delta["removed"]))


def warning_targets(report, feat, body, pattern):
    expected = {
        "feature.result-body-assumed": [f"Feature {feat(i)} result is read as the sole body {body} of "
            f"naming-bound history state {j}." for i, j in zip(range(12, 17), ORDINALS[:5])],
        "feature.circular-pattern-mode-unread": [f"Circular pattern {pattern} states mode 3, "
            "whose construction meaning is not established."],
        "feature.edge-selection-native": ["Retained 1 edge-treatment feature(s) with unresolved input-edge "
            "revision joins or construction controls."],
        "feature.thread-definition-layout-native": ["Retained 1 Inventor thread-definition record(s) whose "
            "payload does not consume exactly under the stated grammar; they stay native."],
    }
    actual = {code: [] for code in expected}
    for loss in report["decode_report"]["losses"]:
        code = loss["code"]["value"].get("code")
        if code in actual:
            require(loss["code"] == tag("namespaced", dict(namespace="inventor", code=code,
                    kind="feature_history_retained")) and loss["severity"] == "warning")
            actual[code].append(loss["message"])
    require(all(sorted(actual[code]) == sorted(messages) for code, messages in expected.items()))


def source_steps(native, features, body_key, raw):
    operations = ["native"] * 5 + ["hole", "chamfer", "hole", "pattern"]
    classes = ["native:" + UNKNOWN_CLASS] * 5 + operations[5:-1]
    states = (0, 0, 0, 0, 0, 25, 25, 27, 27)
    source_indices = (29, 70, 113, 151, 168, 699, 722, 768, 780)
    bindings = native["feature_history_states"]
    records = native["pm_dc_features"]
    pattern, = native["pm_dc_pattern_features"]
    require(len(records) == len(bindings) == 8)
    for i, (record, operation, state, source) in enumerate(
            zip([*records, pattern], operations, states, source_indices, strict=True), 12):
        kind = "pattern-feature" if i == 20 else "feature"
        step = features[i]
        header = record["header"]
        require(record["record_ordinal"] == i and step["native_ref"] == record["id"] == raw(kind, i)
                and record["save_version_major"] == 24 and record["segment_token"] == raw.owner
                and record["type_id"] == ("31719706d211323260002cab01f31bb0" if i == 20
                                           else "914d8790d011f8d10008cabc0663dc09")
                and record["state"] == state and record["value"] == 0
                and header["source_index"] == source and header["flags"] == 25088
                and header["context"] == ref(3) and header["next"] == ref(i + 359)
                and step["definition"]["operation"]["kind"] == operation)
        if i == 20:
            break
        k = i - 12
        binding = dict(id=raw("feature-history-state", i), feature=record["id"],
                       source_index=source, status="bound", kind=classes[k],
                       state_before=(0, 2, 4, 6, 8, 9, 11, 12)[k],
                       state_after=dict(ordinal=ORDINALS[k], state_id=IDENTIFIERS[k]))
        if i >= 17:
            binding.update(body_key=body_key, result_key=body_key)
        else:
            effect = "makes-or-removes-part-solid" if i == 12 else "changes-solid"
            require(step["definition"]["operation"]["value"] == dict(kind="inventor:" + UNKNOWN_CLASS,
                    native_options={"inventor:step_effect": tag("text", tag("literal", effect))},
                    source_settings={}))
        require(bindings[k] == binding)
    return records[-3:], pattern


class NativeIds:
    def __init__(self, owner):
        self.owner = owner

    def __call__(self, kind, i):
        return f"inventor:pmdc:{kind}#{self.owner}-{i}"

    def table(self, native, name):
        return indexed([r for r in native["pm_dc_" + name] if r["segment_token"] == self.owner],
                       "record_ordinal")


def verify_operands(native, design, features, records, pattern, raw, product):
    props = raw.table(native, "feature_properties")
    params = raw.table(native, "parameters")
    def prop(i):
        row = props[i]
        require(row["id"] == raw("feature-property", i) and row["save_version_major"] == 24)
        return row["kind"]

    def native_parameter(i):
        row = params[i]
        require(row["id"] == raw("parameter", i) and row["save_version_major"] == 24)
        close(row["model_value"], row["nominal_value"])
        return row["model_value"]

    def collection(family, *items):
        return dict(form="references", family=family, items=refs(*items))

    def op(i):
        return features[i]["definition"]["operation"]["value"]

    def slot(rows, i):
        return rows[i] - 1

    # Check the typed operands and the unresolved chamfer selector. The
    # thread layout warning is aggregate, not a resolved hole/thread join.
    first, chamfer, hole = records
    for record, total, slots in (
        (first, 47, [203,198,204,200,201,202,205,0,226,206,0,0,0,0,0,0,222,207,0,208,199,229,0,0,322,0,0,0]),
        (chamfer, 23, [213,0,215,216,211,209,210,0,220,212,217,326,0]),
        (hole, 47, [266,261,267,263,264,265,268,290,230,269,0,0,0,0,0,0,232,270,0,271,262,0,0,0,330,0,0,0]),
    ):
        require(record["properties"] == dict(marker=2, metadata=dict(values=[total, 0], width="u32"),
                                             references=[ref(i) for i in slots]))
    require(op(17)["extent"] == {"kind": "through_all"}
            and prop(212) == collection("edge_collection", 218)
            and prop(217) == dict(form="edge_item", value=0, index_reference_value=-1,
                index_references=dict(marker=2, metadata=dict(values=[1, 268435456], width="u32"), values=[721])))
    edge_set, = op(18)["sets"]
    require(edge_set["edges"] == dict(at={"kind": "input"}, native=[raw("feature-property", 212)],
                                       picks={"kind": "unread"}))

    result, = native["body_wrapper_links"]
    require(result["wrapper"] == raw("feature-property", 8))
    for i in (321, 325, 329, 333):
        require(prop(i) == collection("object_collection", 9))
    require(pattern["participants"] == refs(20) and pattern["properties"] == refs()
            and pattern["family"] == "circular" and pattern["outline_value"] == 3
            and pattern["control"] == 0 and pattern["extension_values"] == [])
    pattern_slots = [272,273,286,287,274,289,288,0,0,334,0,336,0,0,0,0,0,0,282,281,276,275,284,285,337,0]
    require(pattern["property_slots"] == [ref(i) for i in pattern_slots]
            and prop(slot(pattern_slots, 21)) == dict(form="circular_pattern_mode", type_value=3, value=3, values=[]))
    for j in (3, 6, 11, 22, 23, 24):
        require(prop(slot(pattern_slots, j))["form"] == "boolean"
                and prop(slot(pattern_slots, j))["value"] is False)
    for j, value in ((18, 4), (2, 0)):
        variable = prop(slot(pattern_slots, j))
        require(variable["form"] == "rdx_variable" and variable["model_value"] == variable["nominal_value"] == value)
    # The angle and RDx count come straight from slots. The dimension
    # also references the angle parameter. Mode 3 remains uninterpreted.
    require(prop(slot(pattern_slots, 5)) == collection("feature_dimensions", 552, 553))
    dimension = raw.table(native, "feature_dimensions")[551]
    require(dimension["parameter"] == ref(281))
    close(native_parameter(279), 4)
    close(native_parameter(slot(pattern_slots, 19)), math.tau)
    axis = prop(slot(pattern_slots, 20))
    require(axis["form"] == "work_axis" and axis["span"] == [0, 0, 1]
            and axis["references"] == refs() and axis["state"] == axis["entity_flags"] == 0
            and axis["marker"] is False and axis["values"] == [0, 0, 0])
    cx, cy, cz = (10 * f for f in axis["origin"])
    pattern_op = op(20)
    require(pattern_op == dict(instances=tag("implicit", []), native_options={}, source_settings={},
        seeds=dict(kind="features", features=dict(at={"kind": "input"}, picks=tag("named", [
            {"target": tag("feature_result", features[19]["id"])}]))),
        layout=tag("circular", dict(angular=dict(increments=[], sides={"kind": "one"},
            spacing=tag("fit", dict(count=tag("literal", 4)))),
            axis=placed(dict(direction=point(0, 0, 1), origin=point(cx, cy, cz)))))))

    require(prop(265) == dict(form="enumeration", family="hole", type_value=3, value=0)
            and prop(268) == dict(form="enumeration", family="extent", type_value=12, value=1)
            and prop(269)["form"] == "boolean" and prop(269)["value"] is False
            and prop(289) == collection("hole_centers", 258))
    sx, sy, sz = seed_point(native, design, raw)
    require(all(math.isfinite(x) for x in (cx, cy, cz, sx, sy, sz)))
    close(sy, cy)
    require(sx < cx)
    neutral_params = indexed(design["parameters"])
    def quantity(i, unit, length, angle, scale):
        row = neutral_params[f"inventor:design:parameter#{raw.owner}-{i}"]
        require(row["native_ref"] == raw("parameter", i) and row["scope"] == product
                and row["unit"] == [dict(power=1, symbol=unit)]
                and row["kind"] == tag("quantity", dict(length=length, angle=angle, mass=0, time=0))
                and row["value"]["kind"] == "number")
        value = row["value"]["value"]
        close(value, scale * native_parameter(i))
        return tag("parameter", row["id"]), value

    diameter, d = quantity(260, "mm", 1, 0, 10)
    depth, height = quantity(266, "mm", 1, 0, 10)
    tip, angle = quantity(267, "deg", 0, 1, 1)
    require(op(19) == dict(direction=placed(point(0, 0, -1)), extent=tag("amount", depth),
        native_options={}, source_settings={}, positions=tag("placed", [placed(point(sx, sy, sz))]),
        series=[], shape=dict(kind="bore", diameter=diameter, head={"kind": "plain"},
            bottom=tag("drill_point", dict(angle=tip))),
        targets=dict(at={"kind": "input"}, kind="selected", picks={"kind": "unread"})))
    radius, pitch = d / 2, math.hypot(sx-cx, sy-cy)
    require(0.001 <= radius < pitch <= 10000 and radius < height <= 10000 and 0 < angle < math.pi)
    # Even allowing for a drill point at the stated depth, require the
    # cylindrical portion to clear the entire flange in the solid check.
    return (cx, cy), (sx, sy, sz), radius, height-radius/math.tan(angle/2)


def seed_point(native, design, raw):
    sketch = raw.table(native, "sketches")[230]
    transform = raw.table(native, "transforms")[229]
    direction = raw.table(native, "directions")[231]
    entity = raw.table(native, "sketch_entities")[257]
    require(sketch["id"] == raw("sketch", 230) and sketch["transform"] == ref(230)
            and sketch["direction"] == ref(232) and ref(258) in sketch["entities"]["references"]
            and transform["id"] == raw("transform", 229) and direction["id"] == raw("direction", 231)
            and entity["id"] == raw("sketch-entity", 257) and entity["sketch"] == ref(231)
            and entity["kind"]["form"] == "point" and direction["direction"] == [0, 0, 1])
    matrix = transform["matrix"]
    require([row[:3] for row in matrix] == [[1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0]]
            and all(len(row) == 4 for row in matrix) and matrix[3][3] == 1)
    xyz = [row[3] * 10 for row in matrix[:3]]
    uv = [x * 10 for x in entity["kind"]["position"]]
    sid = f"inventor:design:sketch#{raw.owner}-230"
    neutral = indexed(design["sketches"])[sid]
    loc = neutral["plane"]
    require(neutral["native_ref"] == sketch["id"] and neutral["owner"] == sid.replace(":sketch#", ":feature#")
            and loc["kind"] == "placed" and loc["resolved"] == dict(origin=point(*xyz),
                    x_axis=point(1, 0, 0), y_axis=point(0, 1, 0), z_axis=point(0, 0, 1)))
    pick = indexed(design["sketch_entities"])[f"inventor:design:sketch-entity#{raw.owner}-257"]
    require(pick["sketch"] == sid and pick["native_ref"] == entity["id"]
            and pick["definition"] == tag("free", tag("point", dict(u=uv[0], v=uv[1]))))
    return xyz[0] + uv[0], xyz[1] + uv[1], xyz[2]


def history(doc, report):
    """Return the axis XY, seed XYZ, radius and conservative bore depth in mm."""
    design, native = doc["design"], doc["native"]["inventor"]
    root, = native["pm_dc_model_roots"]
    raw = NativeIds(root["segment_token"])
    product, = doc["model"]["product_definitions"]
    solid, = doc["geometry"]["bodies"]
    key, = native["body_native_keys"]
    active, = native["active_carrier"]
    body = solid["id"]
    require(doc["units"]["length"] == "millimeter" and product["id"] == "inventor:document:product#root"
            and product["kind"] == "part" and product["bodies"] == [body]
            and product["occurrences"] == product["instance_bodies"] == []
            and solid["kind"] == "solid" and key["body"] == body and key["asm_body_key"] > 0
            and active["state"] == "selected" and active["delta_state"] == IDENTIFIERS[-1]
            and not native["feature_record_issues"] and not native["design_record_issues"])
    counts = report["check_report"]["entity_counts"]
    require(counts["bodies"] == 1)
    for prefix, rows, fields in (("design.", design, ("evaluations", "features")),
            ("native.inventor.", native, ("history_states", "feature_history_states", "pm_dc_features",
                                        "pm_dc_pattern_features"))):
        require(all(counts[prefix + k] == len(rows[k]) for k in fields))
    def feat(i):
        return f"inventor:design:feature#{raw.owner}-{i}"
    features = indexed(design["features"])
    require(list(features) == sorted(feat(i) for i in TIMELINE))
    features = {i: features[feat(i)] for i in TIMELINE}
    require(all(f["suppressed"] == tag("literal", False) for f in features.values()))
    for i in (22, 23, 24, 25, 26, 27, 28, 30, 49, 84, 123, 230):
        kind = "work-plane" if i <= 24 else "feature-property" if i <= 28 else "sketch"
        feature = features[i]
        require(feature["native_ref"] == raw(kind, i))
        operation = feature["definition"]["operation"]
        require(operation["kind"] == "datum" if i <= 28 else operation == tag(
            "sketch", f"inventor:design:sketch#{raw.owner}-{i}"))
    current_history(design, native, body, product["id"], feat)
    records, pattern = source_steps(native, features, key["asm_body_key"], raw)
    warning_targets(report, feat, body, pattern["id"])
    return verify_operands(native, design, features, records, pattern, raw, product["id"])
