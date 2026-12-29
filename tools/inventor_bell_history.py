"""Verify the current Inventor clutch bell. Never replay the native pattern."""

import math

from inventor_blends import indexed, require, wrapper_link
from inventor_button_history import NativeIds, UNKNOWN_CLASS, close, current_history, point, ref, refs, tag


TIMELINE = (22, 23, 24, 25, 26, 27, 28, 30, 12, 13, 57, 14, 92, 15, 16, 146, 17, 181, 18, 208, 19, 20)
BOUND = (12, 13, 14, 15, 17, 18, 19, 20)
ORDINALS = (1, 3, 5, 7, 11, 13, 15, 16)
DELTAS = (221, 223, 226, 229, 235, 238, 241, 242)


def extrusion(slots, props, links, dimensions, sketch, length, operation, link_id, entity):
    """Follow a sketch's direction, selected profile and two extent parameters."""
    # Native slots are one-based; the property table uses zero-based
    # ordinals. The operation immediately precedes the length parameter.
    op = length-1
    require(slots[:8] == [ref(i) for i in (length, op-2, sketch+2, length+3, length+1,
                                          length+2, length+4, length+5)]
            and slots[15] == ref(length+6)
            and props[op]["kind"] == dict(form="enumeration", family="part_operation",
                                          type_value=4, value=operation)
            and props[length+2]["kind"]["form"] == props[length+4]["kind"]["form"] == "boolean"
            and props[length+2]["kind"]["value"] is (operation == 2)
            and props[length+3]["kind"] == dict(form="enumeration", family="extent", type_value=12,
                                                value=5 if sketch == 208 else 1)
            and props[length+4]["kind"]["value"] is False
            and props[op-3]["kind"] == dict(form="references", family="boundary_patch", items=refs(op))
            and props[op-1]["kind"] == dict(form="profile_selection", value=0, entity_link=ref(link_id+1)))
    link = links[link_id]
    require(link["body"] == ref(401) and link["state"] == 4 and link["entity_type"] == 43
            and link["entity_id"] == entity and link["selection_source"] == props[op-1]["header"]["source_index"])
    group = props[length+5]["kind"]
    require(group["form"] == "references" and group["family"] == "feature_dimensions")
    first, second = group["items"]["references"]
    for item, parameter in ((first, length), (second, length+1)):
        require(item["qualified"] is True and dimensions[item["index"]-1]["parameter"] == ref(parameter+1))


def steps(native, design, report, body, raw):
    features = indexed(design["features"])
    product = "inventor:document:product#root"

    def feat(i):
        return f"inventor:design:feature#{raw.owner}-{i}"

    require(set(features) == {feat(i) for i in TIMELINE}
            and all(s["suppressed"] == tag("literal", False) for s in features.values()))
    for i in TIMELINE:
        if i <= 20:
            continue
        step = features[feat(i)]
        op = step["definition"]["operation"]
        kind = "work-plane" if i <= 24 else "feature-property" if i <= 28 else "sketch"
        require(step["native_ref"] == raw(kind, i))
        require(op["kind"] == "datum" if i <= 28 else op == tag("sketch", feat(i).replace(":feature#", ":sketch#")))

    # Eight bound edits, but only seven prior evaluations. Ordinal 17 is
    # the current position *after* the chamfer (16), not another edit.
    current_history(design, native, body, product, feat, members=TIMELINE,
                    ordinals=ORDINALS[:-1] + (17,), identifiers=DELTAS[:-1] + (0,), steps=BOUND[:-1])
    pattern, = native["pm_dc_pattern_features"]
    records = indexed(native["pm_dc_features"], "record_ordinal")
    require(set(records) == set(BOUND))
    sources = (35, 43, 84, 130, 138, 187, 242, 280, 310)
    collections = (311, 317, 321, 327, 355, 333, 339, 345, 351)
    props = raw.table(native, "feature_properties")
    labels = raw.table(native, "feature_labels")
    links = raw.table(native, "kernel_entity_links")
    dimensions = raw.table(native, "feature_dimensions")
    # Feature 15 is the seed of pattern 16. The label names its sketch;
    # a separate property chain selects a native profile, not a result body.
    profiles = {12: (30, 42, 1, 430, 171), 14: (57, 85, 3, 454, 173),
                15: (92, 124, 2, 476, 172), 17: (146, 174, 2, 504, 174),
                18: (181, 201, 2, 520, 176), 19: (208, 236, 2, 541, 177)}
    for i, source, collection in zip(range(12, 21), sources, collections):
        row = pattern if i == 16 else records[i]
        kind = "pattern-feature" if i == 16 else "feature"
        header = row["header"]
        require(row["id"] == features[feat(i)]["native_ref"] == raw(kind, i)
                and row["save_version_major"] == 24 and row["segment_token"] == raw.owner
                and row["type_id"] == ("31719706d211323260002cab01f31bb0" if i == 16
                                       else "914d8790d011f8d10008cabc0663dc09")
                and row["record_ordinal"] == i and row["state"] == row["value"] == 0
                and header["flags"] == 25088 and header["context"] == ref(3)
                and header["next"] == ref(i + 394) and header["source_index"] == source)
        effect = "makes-or-removes-part-solid" if i == 12 else "changes-solid"
        options = {} if i == 16 else {"inventor:step_effect": tag("text", tag("literal", effect))}
        require(features[feat(i)]["definition"]["operation"] == tag("native", dict(
                kind="inventor:" + UNKNOWN_CLASS, native_options=options, source_settings={})))
        # All nine object collections reference the same wrapper.
        slots = pattern["property_slots"] if i == 16 else row["properties"]["references"]
        slot = 9 if i in (13, 16) else 11 if i == 20 else 26
        prop = props[collection-1]
        require(slots[slot] == ref(collection) and prop["id"] == raw("feature-property", collection-1)
                and prop["kind"] == dict(form="references", family="object_collection", items=refs(9)))
        label = labels[header["next"]["index"]-1]
        require(label["header"]["owner"] == ref(i+1) and label["class_id"] == "0"*32
                and label["participants"] == (refs(profiles[i][0]+1) if i in profiles else refs()))
        if i in profiles:
            extrusion(slots, props, links, dimensions, *profiles[i])
            require(slots[24] == ref(collection+2)
                    and props[collection+1]["kind"] == dict(form="references", family="body_selection", items=refs(9)))
        elif i == 13:
            require(slots[3] == ref(55) and slots[5] == ref(272)
                    and props[271]["kind"]["items"] == refs(561) and dimensions[560]["parameter"] == ref(55))
        elif i == 20:
            require(slots[2:5] == [ref(246), ref(247), ref(245)] and slots[8] == ref(273)
                    and props[244]["kind"] == dict(form="enumeration", family="chamfer", type_value=2, value=0)
                    and props[272]["kind"]["items"] == refs(562, 563)
                    and [dimensions[j]["parameter"] for j in (561, 562)] == slots[2:4])

    warnings = [
        ("feature.operation-graph-open", "9 typed Inventor feature record(s) have an operation graph that is "
         "not closed: each is retained as a native record, has no history placement, has a chamfer edge "
         "group that is unresolved, or is typed with a native profile or section selection."),
        ("feature.native-class-unrecognized", "Retained 9 feature(s) of unrecognized feature-label class "
         + "0"*32 + " as native."),
        ("feature.circular-pattern-operands-native", f"Circular pattern {pattern['id']} stays native: "
         "its control byte states no field layout."),
        ("sketch.design-constraint-native", f"Sketch constraint inventor:design:sketch-constraint#{raw.owner}-78 "
         "(inventor:circle_center_alignment): Native relation semantics and source details without a typed "
         "home are not stated."),
    ]
    for i, ordinal, delta, state in zip(BOUND, ORDINALS, DELTAS, native["feature_history_states"], strict=True):
        require(state == dict(id=raw("feature-history-state", i), feature=raw("feature", i),
                source_index=records[i]["header"]["source_index"], kind="native:" + UNKNOWN_CLASS,
                status="bound", state_before=ordinal-1, state_after=dict(ordinal=ordinal, state_id=delta)))
        warnings.append(("feature.result-body-assumed", f"Feature {feat(i)} result is read as the sole body "
                         f"{body} of naming-bound history state {ordinal}."))
    require(sorted(warnings) == sorted((w["code"]["value"]["code"], w["message"])
            for w in report["decode_report"]["losses"] if w["code"]["value"]["kind"] == "feature_history_retained"))
    return pattern, props


def dimensions(design, native, raw):
    params = raw.table(native, "parameters")
    neutral = indexed(design["parameters"])
    require(len(params) == len(neutral) == 24)
    result = {}
    for i, row in params.items():
        value = row["model_value"]
        param = neutral[f"inventor:design:parameter#{raw.owner}-{i}"]
        angle = i in (43, 86, 125, 141, 175, 202, 237, 302)
        length = not angle and i not in (138, 305)
        unit = "in" if length else "deg"
        require(row["id"] == param["native_ref"] == raw("parameter", i) and row["save_version_major"] == 24
                and value == row["nominal_value"] and math.isfinite(value)
                and param["scope"] == "inventor:document:product#root"
                and param["unit"] == ([dict(symbol=unit, power=1)] if length or angle else [])
                and param["kind"] == tag("quantity", dict(length=int(length), angle=int(angle), mass=0, time=0))
                and param["value"]["kind"] == "number")
        # The display unit can be inches. Model and neutral coordinates
        # are nevertheless in centimetres and millimetres respectively.
        result[i] = value * (10 if length else 1)
        close(result[i], param["value"]["value"])
    require(all(result[i] == 0 for i in (43, 86, 125, 175, 202, 237)))
    close(result[141], math.tau)
    close(result[302], math.pi/4)
    for i, j in ((54, 124), (174, 201), (245, 246)):
        close(result[i], result[j])
    return result


def sketches(design, native, raw, center, dims):
    """Resolve the six profiles in model space, including the offset bore sketch."""
    sketches = indexed(design["sketches"])
    rows = raw.table(native, "sketches")
    transforms = raw.table(native, "transforms")
    directions = raw.table(native, "directions")
    entities = indexed(design["sketch_entities"])
    records = raw.table(native, "sketch_entities")
    require(len(sketches) == len(rows) == 6 and len(entities) == len(records) == 21)
    radius, hub, seat = dims[36]/2, dims[79]/2, dims[168]/2
    offset = radius-dims[118]
    cx, cy = center
    frames = {}
    for i, z in ((30, 0), (57, 0), (92, 0), (146, -dims[85]), (181, dims[54]), (208, dims[174]-dims[85])):
        sketch = sketches[f"inventor:design:sketch#{raw.owner}-{i}"]
        frame = sketch["plane"]
        sign = 1 if i in (30, 181) else -1
        matrix = transforms[i-1]["matrix"]
        x, y, height, scale = (10*r[3] for r in matrix)
        close(height, z)
        require(sketch["native_ref"] == rows[i]["id"] == raw("sketch", i)
                and rows[i]["state"] == -1 and rows[i]["transform"] == ref(i)
                and rows[i]["direction"] == ref(i+2) and directions[i+1]["direction"] == [0, 0, sign]
                and [r[:3] for r in matrix] == [[sign, 0, 0], [0, 1, 0], [0, 0, sign], [0, 0, 0]]
                and scale == 10 and sketch["solve"]["status"] == "current"
                and frame["kind"] == "placed" and frame["resolved"] == dict(origin=point(x, y, height),
                    x_axis=point(sign, 0, 0), y_axis=point(0, 1, 0), z_axis=point(0, 0, sign)))
        frames[i] = x, y, sign

    def entity(i, sketch):
        entity = entities[f"inventor:design:sketch-entity#{raw.owner}-{i}"]
        record = records[i]
        require(record["id"] == entity["native_ref"] == raw("sketch-entity", i)
                and record["sketch"] == ref(sketch+1) and ref(i+1) in rows[sketch]["entities"]["references"]
                and entity["sketch"] == f"inventor:design:sketch#{raw.owner}-{sketch}")
        return record["kind"], entity["definition"]

    for i, sketch, r in ((34, 30, radius), (73, 57, radius), (76, 57, hub), (108, 92, radius),
                         (162, 146, hub), (166, 146, seat), (195, 181, seat),
                         (224, 208, seat), (228, 208, seat-dims[230])):
        circle, definition = entity(i, sketch)
        index = i-2 if i in (166, 228) else i-1
        origin, position = entity(index, sketch)
        x, y, sign = frames[sketch]
        u, v = (10*t for t in origin["position"])
        close(x+sign*u, cx)
        close(y+v, cy)
        require(circle["form"] == "circle" and circle["center"] == ref(index+1)
                and origin["form"] == "point" and (sketch != 92 or u == v == 0)
                and origin["center_of"] == refs(i+1)
                and position == tag("free", tag("point", dict(u=u, v=v))))
        close(10*circle["radius"], r)
        if i in (34, 76, 166, 228):
            require(definition["kind"] == "free")
            solved = definition["value"]
        else:
            require(definition["kind"] == "defined" and definition["value"]["form"]["kind"] == "derived")
            solved = definition["value"]["solved"]
        require(solved["kind"] == "circle" and solved["value"]["center"] == dict(u=u, v=v))
        close(solved["value"]["radius"], r)
    constraints = raw.table(native, "sketch_constraints")
    neutral = indexed(design["sketch_constraints"])
    for i, sketch, a, b in ((37, 30, 34, None), (80, 57, 76, None), (119, 92, 108, 113),
                            (169, 146, 166, None), (231, 208, 224, 228)):
        row = neutral[f"inventor:design:sketch-constraint#{raw.owner}-{i}"]
        item = constraints[i]
        value = tag("parameter", f"inventor:design:parameter#{raw.owner}-{i-1}")
        first = f"inventor:design:sketch-entity#{raw.owner}-{a}"
        if b is None:
            relation = tag("radial", dict(of=first, measure="diameter", value=value))
            require(item["kind"]["form"] == "diameter" and item["kind"]["entity"] == ref(a+1))
        else:
            second = f"inventor:design:sketch-entity#{raw.owner}-{b}"
            relation = tag("distance", dict(a=tag("entity", first), b=tag("entity", second),
                                            along=dict(kind="aligned"), value=value))
            require(item["kind"]["form"] == "distance" and item["kind"]["first"] == ref(a+1)
                    and item["kind"]["second"] == ref(b+1))
        require(row["relation"] == relation and item["header"]["parameter"] == ref(i)
                and row["native_ref"] == item["id"] == raw("sketch-constraint", i)
                and row["sketch"] == f"inventor:design:sketch#{raw.owner}-{sketch}")
    constraint, = (c for c in design["sketch_constraints"] if c["relation"]["kind"] == "native")
    item = constraints[78]
    operands = [tag("entity", f"inventor:design:sketch-entity#{raw.owner}-{i}") for i in (76, 73)]
    require(item["id"] == constraint["native_ref"] == raw("sketch-constraint", 78)
            and constraint["id"] == f"inventor:design:sketch-constraint#{raw.owner}-78"
            and constraint["sketch"] == f"inventor:design:sketch#{raw.owner}-57"
            and item["save_version_major"] == 24 and item["type_id"] == "008c10e1d11102e680006db1e13554c7"
            and item["header"]["content"]["flags"] == 16904 and item["header"]["state"] == -1
            and item["kind"] == dict(form="circle_center", center=ref(74), entity=ref(77))
            and constraint["relation"]["value"] == dict(kind="inventor:circle_center_alignment",
                                                       operands=operands, values=[]))

    line, definition = entity(113, 92)
    require(line["form"] == "line" and line["direction"] == [1, 0] and line["points"] == refs(111, 113)
            and definition["kind"] == "free" and definition["value"]["kind"] == "line")
    close(10*line["origin"][1], offset)
    half = math.sqrt(radius**2 - offset**2)
    for i, field, u in ((110, "start", -half), (112, "end", half)):
        p, position = entity(i, 92)
        uv = definition["value"]["value"][field]
        require(p["form"] == "point" and position == tag("free", tag("point", uv))
                and p["endpoint_of"] in (refs(109, 114), refs(114, 109)))
        close(uv["u"], u)
        close(uv["v"], offset)
        close(10*p["position"][0], u)
        close(10*p["position"][1], offset)


def history(doc, report):
    native, design = doc["native"]["inventor"], doc["design"]
    _, owner, key, active = wrapper_link(native, 9)
    raw = NativeIds(owner)
    records = indexed([x for x in native["rse_records"] if x["token"] == active["segment_token"]], "ordinal")
    product, = doc["model"]["product_definitions"]
    require(product["id"] == "inventor:document:product#root"
            and product["occurrences"] == product["instance_bodies"] == []
            and not native["design_record_issues"] and not native["feature_record_issues"]
            and not native["sketch_record_issues"]
            and active["delta_state"] == DELTAS[-1]
            and records[12]["type_id"] == "5c5945f6d5113313100060a6bba647b5"
            and records[13]["type_id"] == "355b0866e843452001ca34ad61f9c8aa"
            and records[14]["type_id"] == "d5088bf77546a3443532fa8e4d94abf5"
            and records[14]["payload_len"] == 254)
    pattern, props = steps(native, design, report, key["body"], raw)
    dims = dimensions(design, native, raw)
    # No typed pattern operation or standalone history result. Check the
    # participant and raw controls against the three cuts in the final solid.
    slots = [131, 305, 304, 144, 132, 145, 0, 0, 0, 355, 0, 357, 0, 0, 0, 0, 0, 0, 140, 142, 135, 134, 143, 0, 358, 0]
    require(pattern["participants"] == refs(16) and pattern["family"] == "circular"
            and pattern["properties"] == refs() and pattern["control"] == 1
            and pattern["outline_value"] == 2 and pattern["extension_values"] == []
            and pattern["property_slots"] == [ref(i) for i in slots]
            and raw.table(native, "transforms")[130]["matrix"] == [
                [1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]])
    count = props[139]["kind"]
    axis = props[134]["kind"]
    require(count["form"] == "rdx_variable" and count["model_value"] == count["nominal_value"] == dims[138] == 3
            and props[133]["kind"] == dict(form="circular_pattern_mode", type_value=3, value=3, values=[])
            and props[144]["kind"]["family"] == "feature_dimensions"
            and props[144]["kind"]["items"] == refs(489, 490)
            and raw.table(native, "feature_dimensions")[488]["parameter"] == ref(142)
            and axis["form"] == "work_axis" and axis["span"] == [0, 0, 1]
            and axis["state"] == axis["entity_flags"] == 0 and axis["marker"] is False
            and axis["references"] == refs() and axis["values"] == [0, 0, 0])
    for i in (142, 143, 356, 357):
        require(props[i]["kind"]["form"] == "boolean" and props[i]["kind"]["value"] is False)
    x, y, z = axis["origin"]
    require(z == 0 and math.isfinite(x) and math.isfinite(y))
    center = (10*x, 10*y)
    radius = dims[36]/2
    require(0 < dims[118] < radius < 10000)
    sketches(design, native, raw, center, dims)
    return center, dims
