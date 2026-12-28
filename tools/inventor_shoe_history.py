"""Corroborate the shoe's saved timeline without replaying native operations."""

import math
from collections import Counter

from inventor_blends import indexed, require


# Feature ordinal, ASM state identifier, PMDC source index, and the native
# result-list / selection / profile ordinals (absent where not applicable).
STEPS = (
    (12, 154, 78, 359, 361, 30),
    (13, 156, 102, 369, None, None),
    (14, 158, 129, 377, None, None),
    (16, 161, 165, 381, 383, 132),
    (17, 164, 217, 387, 389, 159),
    (18, 166, 246, 397, None, None),
    (19, 168, 320, 405, None, None),
)
TIMELINE = (22, 23, 24, 25, 26, 27, 28, 30, 12, 13, 14, 15, 132, 16, 159, 17, 18, 19, 20)
CLASS_ID = "0" * 32
NATIVE_CLASS = "InventorClass:" + CLASS_ID
TYPES = {
    "feature": "914d8790d011f8d10008cabc0663dc09",
    "feature-label": "2ba4482bd2115864600074b79b49ebb0",
    "work-plane": "42df52ced011d0d20008ccbc0663dc09",
    "sketch": "114d8790d011f8d10008cabc0663dc09",
    "transform": "184d8790d011f8d10008cabc0663dc09",
    "direction": "40df52ced011d0d20008ccbc0663dc09",
}


def tag(kind, value):
    return dict(kind=kind, value=value)


def ref(index):
    return dict(index=index, qualified=index != 0)


def refs(total, *indices):
    return dict(marker=2, metadata=dict(values=[total, 0], width="u32") if total else None,
                references=[ref(i) for i in indices])


def state_id(ordinal):
    return f"inventor:history:state#{ordinal}"


def evaluation_id(ordinal):
    return f"inventor:design:evaluation#{ordinal}"


def point(coords, scale=1):
    require(len(coords) == 3 and all(math.isfinite(x) and abs(x) <= 10000 for x in coords))
    return dict(zip("xyz", (scale * x for x in coords), strict=True))


class Records:
    def __init__(self, native, owner):
        self.native = native
        self.owner = owner
        self.tables = {}

    def get(self, kind, i, type_id=None):
        if kind not in self.tables:
            name = {"feature-property": "feature_properties", "sketch": "sketches"}.get(
                kind, kind.replace("-", "_") + "s")
            table = self.native["pm_dc_" + name]
            require(len(table) <= 161)
            self.tables[kind] = indexed(table, "record_ordinal")
        row = self.tables[kind][i]
        require(row["id"] == f"inventor:pmdc:{kind}#{self.owner}-{i}"
                and row["save_version_major"] == 24 and row["segment_token"] == self.owner
                and row["type_id"] == (type_id or TYPES[kind]))
        return row

    def design_id(self, kind, i):
        return f"inventor:design:{kind}#{self.owner}-{i}"

    def label(self, row, i, label_index, participants):
        require(row["header"]["next"] == ref(label_index))
        self.label_owner(label_index, i, participants)

    def label_owner(self, index, i, participants):
        label = self.get("feature-label", index - 1)
        require(label["header"]["owner"] == ref(i + 1) and label["header"]["parent"] == ref(0)
                and label["class_id"] == CLASS_ID and label["participants"] == refs(*participants))


def operation(step, row, expected):
    require(step["native_ref"] == row["id"] and step["suppressed"] == tag("literal", False)
            and step["definition"] == dict(operation=expected))


def placed(frame):
    return dict(after=[], inputs=[], resolved=frame, resolved_in={})


def check_datums(raw, steps):
    for i, u, v, normal in (
        (22, [0, 1, 0], [0, 0, 1], [1, 0, 0]),
        (23, [-1, 0, 0], [0, 0, 1], [0, 1, 0]),
        (24, [1, 0, 0], [0, 1, 0], [0, 0, 1]),
        (15, [1, 0, 0], [0, 1, 0], [0, 0, 1]),
    ):
        row = raw.get("work-plane", i)
        origin = i != 15
        require(row["u_axis"] == u and row["v_axis"] == v and row["marker"] is not origin
                and row["entity_flags"] == (163840 if origin else 32768) and row["values"] == [0] * 4)
        if origin:
            require(row["origin"] == [0, 0, 0])
        frame = dict(origin=point(row["origin"], 10), x_axis=point(u), normal=point(normal))
        datum(raw, steps[i], row, i, tag("plane", placed(frame)), origin)
    for i, span, origin in (
        (25, [2, 0, 0], [-1, 0, 0]), (26, [0, 2, 0], [0, -1, 0]), (27, [0, 0, 2], [0, 0, -1]),
        (20, [0, 0, -1], None),
    ):
        row = raw.get("feature-property", i, "896cf08ed1113c0460007cb801f31bb0")
        k, standard = row["kind"], origin is not None
        require(k["form"] == "work_axis" and k["state"] == 0 and k["marker"] is False
                and k["entity_flags"] == (4341760 if standard else 4210688)
                and k["span"] == span and k["references"] == refs(0) and k["values"] == [0] * 3)
        if standard:
            require(k["origin"] == origin)
        frame = dict(origin=point(k["origin"], 10), direction=point(span, 1 / math.hypot(*span)))
        datum(raw, steps[i], row, i, tag("axis", placed(frame)), standard)
    row = raw.get("feature-property", 28, "3edf52ced011d0d20008ccbc0663dc09")
    require(row["kind"] == dict(form="work_point", origin=[0, 0, 0], entity_flags=139264,
                                references=[refs(0), refs(0)], values=[0] * 3))
    datum(raw, steps[28], row, 28, tag("points", [placed(point([0, 0, 0]))]), True)


def datum(raw, step, row, i, element, origin):
    header = row["header"]
    require(header["context"] == ref(3) and header["flags"] == 131584)
    raw.label(row, i, i + 509, (0,))
    opts = {"inventor:work_item_shown": tag("bool", tag("literal", False))}
    if origin:
        opts["inventor:origin_folder"] = tag("bool", tag("literal", True))
    operation(step, row, tag("datum", dict(element=element, native_options=opts, source_settings={})))


def check_sketches(raw, design, steps):
    sketches = indexed(design["sketches"])
    require(len(sketches) == 3)
    for i, label, sign in ((30, 538, 1), (132, 597, 1), (159, 616, -1)):
        row = raw.get("sketch", i)
        raw.label(row, i, label, (0,))
        require(row["state"] == -1 and row["header"]["context"] == ref(3)
                and row["transform"] == ref(i) and row["direction"] == ref(i + 2))
        matrix = raw.get("transform", i - 1)["matrix"]
        u, v, w = [sign, 0, 0], [0, 1, 0], [0, 0, sign]
        require([len(m) for m in matrix] == [4] * 4 and matrix[3] == [0, 0, 0, 1]
                and [m[:3] for m in matrix[:3]] == [u, v, w]
                and raw.get("direction", i + 1)["direction"] == w)
        origin = [m[3] for m in matrix[:3]]
        if i == 30:
            require(origin == [0, 0, 0])
        if i == 132:
            require(origin == raw.get("work-plane", 15)["origin"])
        key = raw.design_id("sketch", i)
        operation(steps[i], row, tag("sketch", key))
        sketch = sketches[key]
        frame = dict(origin=point(origin, 10), x_axis=point(u), y_axis=point(v), z_axis=point(w))
        loc = placed(frame)
        loc.update(kind="placed", inputs=[dict(reference=tag("picks", dict(at={"kind": "input"},
                                                                              picks={"kind": "unread"})))])
        require(sketch["owner"] == steps[i]["id"] and sketch["native_ref"] == row["id"]
                and sketch["solve"] == {"status": "current"} and sketch["plane"] == loc)


def check_features(raw, steps, native):
    bindings = indexed(native["feature_history_states"])
    require(len(bindings) == len(native["pm_dc_features"]) == len(STEPS)
            and not native["pm_dc_pattern_features"] and not native["feature_record_issues"]
            and not native["design_record_issues"])
    raw.label_owner(2, 0, (16, *range(10, 23)))
    raw.label_owner(520, 11, (8, *range(23, 30)))
    for pos, (i, state, source, result, selection, sketch) in enumerate(STEPS):
        row = raw.get("feature", i)
        header = row["header"]
        raw.label(row, i, i + 509, (1, sketch + 1) if sketch else (0,))
        require(row["state"] == row["value"] == 0 and row["outline_value"] == int(not sketch)
                and header["flags"] == 25088 and header["context"] == ref(3) and header["source_index"] == source)
        key = f"inventor:pmdc:feature-history-state#{raw.owner}-{i}"
        require(bindings[key] == dict(id=key, feature=row["id"], source_index=source, status="bound",
                kind="native:" + NATIVE_CLASS, state_before=2 * pos,
                state_after=dict(ordinal=2 * pos + 1, state_id=state)))
        effect = "makes-or-removes-part-solid" if pos == 0 else "changes-solid"
        operation(steps[i], row, tag("native", {"kind": "inventor:" + NATIVE_CLASS, "source_settings": {},
                  "native_options": {"inventor:step_effect": tag("text", tag("literal", effect))}}))
        # The native result lists name the wrapper, but the neutral bindings
        # still only assume a result body. These are not verified operations.
        props = row["properties"]
        slots = props["references"]
        require(props["marker"] == 2 and props["metadata"] == dict(values=[32 if sketch else 33, 0], width="u32")
                and len(slots) == (31 if sketch else 17)
                and all(0 <= r["index"] <= 406 and r == ref(r["index"]) for r in slots))
        require(slots[26 if sketch else 15] == ref(result + 1))
        check_wrapper_collection(raw, result, "object_collection", "ae70680ed14a1e86d76248b03c2a96e1")
        if sketch:
            require(slots[24] == ref(selection + 1) and slots[2] == ref(sketch + 2))
            check_wrapper_collection(raw, selection, "body_selection", "83aadad54f4375dacd1003b260a8a422")


def check_wrapper_collection(raw, i, family, type_id):
    require(raw.get("feature-property", i, type_id)["kind"] ==
            dict(form="references", family=family, items=refs(1, 9)))


def check_states(native, design, steps, product, body):
    active, = native["active_carrier"]
    states = indexed(native["history_states"], "ordinal")
    require(len(states) == len(STEPS) and active["state"] == "selected" and active["delta_state"] == STEPS[-1][1])
    timeline = "inventor:document:timeline#root"
    members = [tag("feature", steps[i]["id"]) for i in TIMELINE]
    current = tag("after", members[-1])
    require(design["containers"] == [tag("ordered", dict(id=timeline, kind="timeline", members=members,
                    folders=[], rollback={"kind": "end"}))]
            and design["scopes"] == [dict(definition=product, roots=[timeline], occurrences={}, unproduced=[],
                    active_arrangements=[], current=[dict(at=current, bodies=[body], poses=[],
                                                         status="current", native_ref=state_id(13))])])
    evaluations = indexed(design["evaluations"])
    require(len(evaluations) == len(STEPS) - 1)
    # Undo deltas use numeric state order, not lexicographic IR ID order.
    base = tag("current", current)
    for ordinal, (i, identifier, *_) in reversed(list(zip(range(1, 14, 2), STEPS, strict=True))):
        require(states[ordinal] == dict(id=state_id(ordinal), ordinal=ordinal, identifier=identifier))
        if ordinal == 13:
            continue
        eid = evaluation_id(ordinal)
        ev = evaluations[eid]
        require(ev["scope"] == product and ev["status"] == "current" and ev["native_ref"] == state_id(ordinal)
                and ev["of"] == tag("state", tag("after", tag("feature", steps[i]["id"])))
                and ev["content"]["base"] == base)
        delta = ev["content"]["delta"]
        require(not delta["records"]["bodies"] and all(not delta[k] for k in (
            "names", "owners", "members", "instance_bodies", "poses"))
            and 0 < len(delta["removed"]) <= 678
            and all(row["kind"] != "body" and row["value"] != body for row in delta["removed"]))
        base = tag("evaluation", eid)


def check_warnings(report, steps, body):
    expected = [
        ("feature.operation-graph-open", "7 typed Inventor feature record(s) have an operation graph that is "
         "not closed: each is retained as a native record, has no history placement, has a chamfer edge "
         "group that is unresolved, or is typed with a native profile or section selection."),
        ("feature.native-class-unrecognized", f"Retained 7 feature(s) of unrecognized feature-label class "
         f"{CLASS_ID} as native."),
    ]
    for pos, (i, *_) in enumerate(STEPS):
        expected.append(("feature.result-body-assumed", f"Feature {steps[i]['id']} result is read as the sole body "
                         f"{body} of naming-bound history state {2 * pos + 1}."))
    actual = []
    for loss in report["decode_report"]["losses"]:
        code = loss["code"]["value"].get("code", "")
        if code.startswith("feature."):
            require(loss["code"] == tag("namespaced", dict(namespace="inventor", code=code,
                    kind="feature_history_retained")) and loss["severity"] == "warning")
            actual.append((code, loss["message"]))
    require(Counter(actual) == Counter(expected))


def verify(doc, report):
    """Check the complete retained IPT42 history for the selected solid."""
    design, native = doc["design"], doc["native"]["inventor"]
    root, = native["pm_dc_model_roots"]
    body, = doc["geometry"]["bodies"]
    part, = doc["model"]["product_definitions"]
    key, = native["body_native_keys"]
    require(body["id"] == key["body"] and part["bodies"] == [body["id"]] and part["kind"] == "part"
            and not part["occurrences"] and not part["instance_bodies"] and doc["units"]["length"] == "millimeter")
    require(len(design["features"]) == len(TIMELINE) and not design["arrangements"] and not design["configurations"])
    raw = Records(native, root["segment_token"])
    features = indexed(design["features"])
    steps = {i: features[raw.design_id("feature", i)] for i in TIMELINE}
    check_features(raw, steps, native)
    check_datums(raw, steps)
    check_sketches(raw, design, steps)
    check_states(native, design, steps, part["id"], body["id"])
    check_warnings(report, steps, body["id"])
