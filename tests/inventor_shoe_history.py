#!/usr/bin/env python3
"""Synthetic retained-history joins and fail-closed mutations."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from inventor_shoe_history import TYPES, refs, tag, verify


OWNER = "synthetic-segment"
BODY = "body-not-one"
PART = "synthetic-product"
TIMELINE = (22, 23, 24, 25, 26, 27, 28, 30, 12, 13, 14, 15, 132, 16, 159, 17, 18, 19, 20)
CLASS_ID = "0" * 32


def ref(i):
    return {"index": i, "qualified": bool(i)}


def xyz(p):
    return dict(zip("xyz", p))


def loc(p):
    return dict(after=[], inputs=[], resolved=p, resolved_in={})


def id_(i, kind="feature", layer="design"):
    return f"inventor:{layer}:{kind}#{OWNER}-{i}"


def state(i):
    return f"inventor:history:state#{i}"


def evaluation(i):
    return f"inventor:design:evaluation#{i}"


def after(i):
    return tag("after", tag("feature", id_(i)))


def example():
    timeline = "inventor:document:timeline#root"
    native = dict(pm_dc_model_roots=[dict(segment_token=OWNER)], body_native_keys=[dict(body=BODY)],
                  active_carrier=[dict(state="selected", delta_state=168)], history_states=[],
                  feature_history_states=[], pm_dc_pattern_features=[], feature_record_issues=[], design_record_issues=[])
    design = dict(features=[], sketches=[], evaluations=[], arrangements=[], configurations=[],
                  containers=[tag("ordered", dict(id=timeline, kind="timeline", folders=[], rollback={"kind": "end"},
                                                   members=[tag("feature", id_(i)) for i in TIMELINE]))],
                  scopes=[dict(definition=PART, roots=[timeline], occurrences={}, unproduced=[], active_arrangements=[],
                               current=[dict(at=after(20), bodies=[BODY], poses=[], status="current", native_ref=state(13))])])
    doc = dict(native={"inventor": native}, design=design, geometry=dict(bodies=[dict(id=BODY)]),
               model=dict(product_definitions=[dict(id=PART, kind="part", bodies=[BODY], occurrences=[],
                                                   instance_bodies=[])]), units=dict(length="millimeter"))
    losses = []

    def record(kind, ordinal, type_id=None, /, **extra):
        table = {"feature-property": "feature_properties", "sketch": "sketches"}.get(kind, kind.replace("-", "_")+"s")
        row = dict(id=id_(ordinal, kind, "pmdc"), record_ordinal=ordinal, segment_token=OWNER,
                   save_version_major=24, type_id=type_id or TYPES[kind], **extra)
        native.setdefault("pm_dc_" + table, []).append(row)
        return row

    def label(i, index, participants=()):
        record("feature-label", index - 1, class_id=CLASS_ID, name=f"arbitrary label {i}",
               header=dict(owner=ref(i + 1), parent=ref(0)), participants=refs(len(participants), *participants))
        return dict(context=ref(3), next=ref(index))

    def feature(i, row, op):
        design["features"].append(dict(id=id_(i), name=f"other label {i}", native_ref=row["id"],
                                       suppressed=tag("literal", False), definition=dict(operation=op)))

    def datum(i, row, element):
        options = {"inventor:work_item_shown": tag("bool", tag("literal", False))}
        if i >= 22:
            options["inventor:origin_folder"] = tag("bool", tag("literal", True))
        feature(i, row, tag("datum", dict(element=element, native_options=options, source_settings={})))

    def warning(code, text):
        losses.append(dict(code=tag("namespaced", dict(namespace="inventor", kind="feature_history_retained", code=code)),
                           message=text, severity="warning"))

    label(0, 2, tuple(range(10, 23)))
    native["pm_dc_feature_labels"][-1]["participants"]["metadata"]["values"][0] = 16
    label(11, 520, tuple(range(23, 30)))
    native["pm_dc_feature_labels"][-1]["participants"]["metadata"]["values"][0] = 8
    for i, u, v, w in ((22, [0, 1, 0], [0, 0, 1], [1, 0, 0]), (23, [-1, 0, 0], [0, 0, 1], [0, 1, 0]),
                       (24, [1, 0, 0], [0, 1, 0], [0, 0, 1]), (15, [1, 0, 0], [0, 1, 0], [0, 0, 1])):
        origin = [0, 0, 0] if i >= 22 else [0, 1, 2]
        row = record("work-plane", i, header=dict(label(i, i + 509), flags=131584), marker=i == 15,
                     entity_flags=32768 if i == 15 else 163840, origin=origin, u_axis=u, v_axis=v, values=[0] * 4)
        datum(i, row, tag("plane", loc(dict(origin=xyz([10 * x for x in origin]), x_axis=xyz(u), normal=xyz(w)))))
    for i, origin, axis in ((25, [-1, 0, 0], [1, 0, 0]), (26, [0, -1, 0], [0, 1, 0]),
                            (27, [0, 0, -1], [0, 0, 1]), (20, [1, 2, 3], [0, 0, -1])):
        row = record("feature-property", i, "896cf08ed1113c0460007cb801f31bb0",
                     header=dict(label(i, i + 509), flags=131584),
                     kind=dict(form="work_axis", origin=origin, span=[(2 if i >= 22 else 1) * x for x in axis], state=0,
                               marker=False, entity_flags=4341760 if i >= 22 else 4210688, references=refs(0), values=[0]*3))
        datum(i, row, tag("axis", loc(dict(origin=xyz([10*x for x in origin]), direction=xyz(axis)))))
    row = record("feature-property", 28, "3edf52ced011d0d20008ccbc0663dc09", header=dict(label(28, 537), flags=131584),
                 kind=dict(form="work_point", origin=[0, 0, 0], entity_flags=139264, references=[refs(0)]*2, values=[0]*3))
    datum(28, row, tag("points", [loc(xyz([0, 0, 0]))]))
    for i, j, y, z, sign in ((30, 538, 0, 0, 1), (132, 597, 1, 2, 1), (159, 616, 1, 3, -1)):
        row = record("sketch", i, header=label(i, j), state=-1, direction=ref(i + 2), transform=ref(i))
        record("direction", i + 1, direction=[0, 0, sign])
        record("transform", i - 1, matrix=[[sign, 0, 0, 0], [0, 1, 0, y], [0, 0, sign, z], [0, 0, 0, 1]])
        key = id_(i, "sketch")
        feature(i, row, tag("sketch", key))
        frame = dict(origin=xyz([0, y*10, z*10]), x_axis=xyz([sign, 0, 0]), y_axis=xyz([0, 1, 0]), z_axis=xyz([0, 0, sign]))
        design["sketches"].append(dict(id=key, owner=id_(i), native_ref=row["id"], solve=dict(status="current"),
             plane=dict(loc(frame), kind="placed", inputs=[dict(reference=tag("picks", dict(at={"kind": "input"},
                                                                                           picks={"kind": "unread"})))])))
    solids = [(12, 154, 78, 359, 361, 30), (13, 156, 102, 369, 0, 0), (14, 158, 129, 377, 0, 0),
              (16, 161, 165, 381, 383, 132), (17, 164, 217, 387, 389, 159),
              (18, 166, 246, 397, 0, 0), (19, 168, 320, 405, 0, 0)]
    for j, (i, identifier, source, result, selection, sketch) in enumerate(solids):
        ordinal = 2*j + 1
        hdr = dict(label(i, i+509, (sketch + 1,) if sketch else ()), flags=25088, source_index=source)
        slots = [0] * (31 if sketch else 17)
        slots[26 if sketch else 15] = result + 1
        if sketch:
            slots[24], slots[2] = selection+1, sketch+2
        for k, family, guid in ((result, "object_collection", "ae70680ed14a1e86d76248b03c2a96e1"),
                                (selection, "body_selection", "83aadad54f4375dacd1003b260a8a422")):
            if k:
                record("feature-property", k, guid, kind=dict(form="references", family=family, items=refs(1, 9)))
        row = record("feature", i, header=hdr, state=0, value=0, outline_value=int(not sketch),
                     properties=refs(32 if sketch else 33, *slots))
        effect = "makes-or-removes-part-solid" if j == 0 else "changes-solid"
        feature(i, row, tag("native", {"kind": f"inventor:InventorClass:{CLASS_ID}", "source_settings": {},
                                      "native_options": {"inventor:step_effect": tag("text", tag("literal", effect))}}))
        native["feature_history_states"].append(dict(id=id_(i, "feature-history-state", "pmdc"), feature=row["id"],
             source_index=source, status="bound", kind=f"native:InventorClass:{CLASS_ID}", state_before=ordinal-1,
             state_after=dict(ordinal=ordinal, state_id=identifier)))
        native["history_states"].append(dict(id=state(ordinal), ordinal=ordinal, identifier=identifier))
        if ordinal < 13:
            base = tag("evaluation", evaluation(ordinal + 2)) if ordinal < 11 else tag("current", after(20))
            delta = dict(records=dict(bodies=[]), names=[], owners=[], members=[], instance_bodies=[], poses=[],
                         removed=[tag("point", "synthetic-removed-point")])
            design["evaluations"].append(dict(id=evaluation(ordinal), native_ref=state(ordinal),
                 status="current", of=tag("state", after(i)), scope=PART, content=dict(base=base, delta=delta)))
        warning("feature.result-body-assumed", f"Feature {id_(i)} result is read as the sole body {BODY} of "
                f"naming-bound history state {ordinal}.")
    for table in (design["features"], design["evaluations"], native["history_states"]):
        table.sort(key=lambda r: r["id"])
    warning("feature.native-class-unrecognized", f"Retained 7 feature(s) of unrecognized feature-label class {CLASS_ID} as native.")
    warning("feature.operation-graph-open", "7 typed Inventor feature record(s) have an operation graph that is not closed: "
            "each is retained as a native record, has no history placement, has a chamfer edge group that is unresolved, "
            "or is typed with a native profile or section selection.")
    return doc, dict(decode_report=dict(losses=losses))


class SavedHistory(unittest.TestCase):
    def test_numeric_history_and_arbitrary_identity(self):
        doc, report = example()
        verify(doc, report)
        doc["design"]["evaluations"].reverse()
        doc["native"]["inventor"]["history_states"].reverse()
        verify(doc, report)

    def test_mutations(self):
        for trial in range(13):
            with self.subTest(trial=trial):
                doc, report = example()
                d, n = doc["design"], doc["native"]["inventor"]
                losses = report["decode_report"]["losses"]
                if trial == 0:
                    d["scopes"][0]["current"][0]["at"] = after(19)
                elif trial == 1:
                    d["containers"][0]["value"]["members"].remove(tag("feature", id_(15)))
                elif trial == 2:
                    n["pm_dc_work_planes"][-1]["header"]["flags"] |= 4
                elif trial == 3:
                    n["pm_dc_feature_properties"][3]["kind"]["entity_flags"] |= 4
                elif trial == 4:
                    n["pm_dc_features"][0]["header"]["next"]["qualified"] = False
                elif trial == 5:
                    n["pm_dc_feature_labels"][0]["participants"]["references"][0]["qualified"] = False
                elif trial == 6:
                    n["pm_dc_feature_properties"][-1]["kind"]["items"]["references"][0]["qualified"] = False
                elif trial == 7:
                    n["feature_history_states"][-1]["state_after"]["ordinal"] = 11
                elif trial == 8:
                    d["evaluations"][0]["content"]["base"] = tag("evaluation", evaluation(11))
                elif trial == 9:
                    d["evaluations"][1]["content"]["base"] = tag("current", after(19))
                elif trial == 10:
                    n["active_carrier"][0]["delta_state"] = 166
                elif trial == 11:
                    losses[0]["message"] = losses[1]["message"]
                else:
                    d["evaluations"][0]["content"]["delta"]["removed"].append(tag("body", BODY))
                with self.assertRaises(ValueError):
                    verify(doc, report)


if __name__ == "__main__":
    unittest.main()
