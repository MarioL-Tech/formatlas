"""Corroborate the slide boot's saved history without replaying it."""

from collections import Counter
import math

from inventor_blends import check_terminal_history, indexed, require, wrapper_link


def history(doc, report, cylinder):
    native, design = doc["native"]["inventor"], doc["design"]
    version, owner, key, active = wrapper_link(native, 3)

    def name(arena, number):
        return f"inventor:{arena}#{owner}-{number}"

    def member(number):
        return {"kind": "feature", "value": name("design:feature", number)}

    def ref(index):
        return {"index": index, "qualified": index != 0}

    def literal(value):
        return {"kind": "literal", "value": value}

    def option(kind, value):
        return {"kind": kind, "value": literal(value)}

    def record(arena, kind, number):
        row = indexed(native[arena])[name("pmdc:" + kind, number)]
        require(row["segment_token"] == owner and row["record_ordinal"] == number
                and row["save_version_major"] == version)
        return row

    body = key["body"]
    solid, = doc["geometry"]["bodies"]
    wrapper, = native["body_wrapper_links"]
    root, = native["pm_dc_model_roots"]
    require(root["id"] == name("pmdc:model-root", 0)
            and wrapper["id"] == name("pmdc:body-wrapper-link", 8)
            and active["state"] == "selected" and active["enabled"] is True and active["family"] == "asm"
            and key["source_brep"] == f'B{active["segment_token"]}:record:{active["record_ordinal"]}'
            and solid["id"] == body and solid["kind"] == "solid")
    scope, = design["scopes"]
    timeline, = design["containers"]
    order = (*range(18, 25), 12, 13, 14, 15, 229, 16)
    features = indexed(design["features"])
    members = [member(i) for i in order]
    require(timeline["value"] == {"kind": "timeline", "id": "inventor:document:timeline#root",
                                  "folders": [], "members": members, "rollback": {"kind": "end"}}
            and features.keys() == {m["value"] for m in members}
            and scope["occurrences"] == {} and scope["unproduced"] == [] and scope["active_arrangements"] == [])
    operations = {}
    for i, kind in zip(order, ("datum",)*7 + ("sketch", "datum", "native", "native", "sketch", "extrude"), strict=True):
        feature = features[member(i)["value"]]
        op = feature["definition"]["operation"]
        native_kind = ({18: "work-plane", 19: "work-plane", 20: "work-plane"}.get(i, "feature-property")
                       if kind == "datum" else "sketch" if kind == "sketch" else "feature")
        require(op["kind"] == kind and feature["suppressed"] == literal(False)
                and feature["native_ref"] == name("pmdc:" + native_kind, i))
        operations[i] = op["value"]
    sketches = indexed(design["sketches"])
    require(sketches.keys() == {name("design:sketch", i) for i in (12, 229)})
    for i in (12, 229):
        sketch = sketches[name("design:sketch", i)]
        require(operations[i] == sketch["id"] and sketch["owner"] == member(i)["value"]
                and sketch["native_ref"] == record("pm_dc_sketches", "sketch", i)["id"]
                and sketch["solve"] == {"status": "current"})

    states = native["history_states"]
    require([s["ordinal"] for s in states] == [1, 3, 5]
            and 0 < states[0]["identifier"] < states[1]["identifier"] < active["delta_state"])
    steps = [features[member(i)["value"]] for i in (14, 15, 16)]
    check_terminal_history(design, states, body, steps, 5)
    # These are reverse deltas anchored to current geometry, not two more current bodies.
    for evaluation in design["evaluations"]:
        delta = evaluation["content"]["delta"]
        require(delta["records"]["bodies"] == delta["instance_bodies"] == []
                and not any(r["kind"] == "body" for r in delta["removed"]))
    unknown = "InventorClass:" + "0"*32
    previous_source = -1
    for i, source, state in zip((14, 15, 16), native["pm_dc_features"],
                                 native["feature_history_states"], strict=True):
        offset = i-14
        source_index = source["header"]["source_index"]
        identifier = states[offset]["identifier"] if i < 16 else active["delta_state"]
        require(source["id"] == name("pmdc:feature", i) and source["record_ordinal"] == i
                and source["segment_token"] == owner and source["save_version_major"] == version
                and source["state"] == (0, 0, 70)[offset] and source["outline_value"] == offset
                and source_index > previous_source and source["header"]["flags"] == 25088)
        previous_source = source_index
        expected = dict(id=name("pmdc:feature-history-state", i), feature=source["id"], status="bound",
                        kind="native:" + unknown if i < 16 else "extrude", source_index=source_index,
                        state_before=(0, 2, 3)[offset], state_after=dict(ordinal=(1, 3, 4)[offset],
                                                                        state_id=identifier))
        if i == 16:
            expected.update(body_key=key["asm_body_key"], result_key=key["asm_body_key"])
            cut = source
        else:
            effect = ("makes-or-removes-part-solid", "changes-solid")[offset]
            require(operations[i] == {"kind": "inventor:" + unknown, "source_settings": {},
                                      "native_options": {"inventor:step_effect": option("text", effect)}})
        require(state == expected)

    inner, outer = ([{"entity": name("design:sketch-entity", i)}] for i in (248, 250))
    sketch = sketches[name("design:sketch", 229)]
    profile = [{"target": {"kind": "sketch_region", "value": {"sketch": sketch["id"], "region": region}}}
               for region in (dict(outer=outer, holes=[inner]), dict(outer=inner, holes=[]))]
    at_input = {"kind": "input"}
    # The target picks are unread; the bound input/result key and native result
    # collection corroborate the sole wrapper, not a decoded target selector.
    require(operations[16] == {
        "direction": {"kind": "profile_normal", "reversed": literal(True)},
        "native_options": {"inventor:property_20_boolean": option("bool", False),
                           "inventor:property_22_boolean": option("bool", True)},
        "origin": {"kind": "profile_plane"}, "source_settings": {},
        "span": {"kind": "between", "start": {"kind": "at_origin"}, "end": {"kind": "through_all"}},
        "profile": {"at": at_input, "picks": {"kind": "named", "value": profile}},
        "output": {"body": {"kind": "solid"}, "boolean": {"kind": "apply", "op": {"kind": "cut"},
                   "targets": {"at": at_input, "kind": "selected", "picks": {"kind": "unread"}}}},
    })
    require(cut["properties"] == {"marker": 2, "metadata": {"values": [45, 0], "width": "u32"},
            "references": [ref(i) for i in (255, 252, 231, 258, 256, 257, 259, 260,
                0, 0, 0, 0, 0, 0, 0, 261, 0, 0, 0, 262, 263, 264, 265, 252, 0, 0, 266, 0, 0, 0, 0)]})
    for i, kind in {
        251: dict(family="boundary_patch", form="references", items=dict(
            marker=2, metadata=dict(values=[1, 0], width="u32"), references=[ref(254)])),
        253: dict(form="profile_selection", entity_link=ref(419), value=0),
        254: dict(family="part_operation", form="enumeration", type_value=5, value=2),
        258: dict(family="extent", form="enumeration", type_value=12, value=5),
        265: dict(family="object_collection", form="references", items=dict(
            marker=2, metadata=dict(values=[1, 0], width="u32"), references=[ref(9)])),
    }.items():
        require(record("pm_dc_feature_properties", "feature-property", i)["kind"] == kind)
    for i, value in ((257, True), (259, False), (262, False), (264, True)):
        prop = record("pm_dc_feature_properties", "feature-property", i)["kind"]
        require(prop["form"] == "boolean" and prop["value"] is value)
    selection = record("pm_dc_feature_properties", "feature-property", 253)
    select = record("pm_dc_kernel_entity_links", "kernel-entity-link", selection["kind"]["entity_link"]["index"]-1)
    require(select["selection_source"] == selection["header"]["source_index"]
            and select["body"] == ref(306) and select["entity_id"] > 0
            and select["entity_type"] == active["schema"] and select["state"] == 4)

    raw_sketch = record("pm_dc_sketches", "sketch", 229)
    require(raw_sketch["transform"] == ref(229) and raw_sketch["direction"] == ref(231)
            and raw_sketch["entities"]["references"] == [ref(i) for i in (233, 248, 249, 250, 251)]
            and record("pm_dc_transforms", "transform", 228)["matrix"] == [
                [-1, 0, 0, 0], [0, 0, 1, 0], [0, 1, 0, 0], [0, 0, 0, 1]])
    require(sketch["plane"] == dict(kind="placed", after=[], resolved_in={}, inputs=[{
                "reference": {"kind": "picks", "value": {"at": at_input, "picks": {"kind": "unread"}}}}],
                resolved=dict(origin=dict(x=0, y=0, z=0), x_axis=dict(x=-1, y=0, z=0),
                              y_axis=dict(x=0, y=0, z=1), z_axis=dict(x=0, y=1, z=0))))
    radii, centers = [], []
    entities = indexed(design["sketch_entities"])
    for i in (248, 250):
        entity = entities[name("design:sketch-entity", i)]
        raw = record("pm_dc_sketch_entities", "sketch-entity", i)
        point = record("pm_dc_sketch_entities", "sketch-entity", i-1)
        shape = entity["definition"]["value"]
        circle, center = raw["kind"], point["kind"]
        uv = shape["value"]["center"]
        radius = shape["value"]["radius"]
        require(entity["native_ref"] == raw["id"] and entity["sketch"] == sketch["id"] and entity["roles"] == []
                and entity["definition"]["kind"] == "free" and shape["kind"] == "circle"
                and raw["sketch"] == point["sketch"] == ref(230) and circle["form"] == "circle"
                and circle["center"] == ref(i) and center["form"] == "point"
                and center["center_of"]["references"] == [ref(i+1)]
                and math.dist([10*v for v in center["position"]], [uv["u"], uv["v"]]) < 1e-9
                and abs(10*circle["radius"]-radius) < 1e-9)
        centers.append(uv)
        radii.append(radius)
    require(centers[0] == centers[1] and 0 < radii[0] < radii[1]
            and cylinder["kind"] == "cylinder" and cylinder["axis"] == dict(x=0, y=-1, z=0)
            and math.dist([cylinder["origin"][k] for k in "xyz"], [-centers[1]["u"], 0, centers[1]["v"]]) < 1e-9
            and abs(cylinder["radius"]-radii[1]) < 1e-9)

    expected = [
        ("record_not_typed", "rse.auxiliary-section-untyped",
         "Retained metadata section 6 as exact bytes with unresolved item semantics."),
        ("record_not_typed", "rse.segment-pair-untyped",
         "Retained 8 structurally paired RSe segment(s) without record semantics."),
        ("feature_history_retained", "feature.operation-graph-open",
         "2 typed Inventor feature record(s) have an operation graph that is not closed: each is retained "
         "as a native record, has no history placement, has a chamfer edge group that is unresolved, "
         "or is typed with a native profile or section selection."),
        ("feature_history_retained", "feature.native-class-unrecognized",
         f"Retained 2 feature(s) of unrecognized feature-label class {'0'*32} as native."),
        ("feature_history_retained", "feature.edge-inventory-unavailable",
         "The edge-naming and stored-edge joins have no archive records: archive."),
        ("metadata_not_transferred", "metadata.property-unmapped",
         "Retained 1 property value(s) without neutral metadata mapping."),
    ]
    expected.extend(("feature_history_retained", "feature.result-body-assumed",
                     f"Feature {member(i)['value']} result is read as the sole body {body} of "
                     f"naming-bound history state {ordinal}.") for i, ordinal in ((14, 1), (15, 3)))
    actual = []
    for loss in report["decode_report"]["losses"]:
        code = loss["code"]["value"]
        require(loss["severity"] == "warning" and loss["code"]["kind"] == "namespaced"
                and code["namespace"] == "inventor")
        actual.append((code["kind"], code["code"], loss["message"]))
    require(Counter(actual) == Counter(expected))
