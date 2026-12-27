"""Synthetic slide-boot history; no Autodesk documents required."""

from pathlib import Path
import sys
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from inventor_boot import history


def name(kind, i):
    return f"inventor:{kind}#design-{i}"


def ref(i):
    return dict(index=i, qualified=bool(i))


def literal(value):
    return dict(kind="literal", value=value)


def option(kind, value):
    return dict(kind=kind, value=literal(value))


def feature(i):
    return dict(kind="feature", value=name("design:feature", i))


def after(i):
    return dict(kind="after", value=feature(i))


def collection(*indices):
    return dict(marker=2, metadata=dict(values=[len(indices), 0], width="u32"), references=[ref(i) for i in indices])


def fixture():
    body, product, timeline = "synthetic-body", "inventor:document:product#root", "inventor:document:timeline#root"
    body_key = 420
    scope = dict(definition=product, roots=[timeline], occurrences={}, unproduced=[], active_arrangements=[],
                 current=[dict(at=after(16), bodies=[body], poses=[], status="current", native_ref="inventor:history:state#5")])
    native = dict(pm_dc_model_roots=[dict(id=name("pmdc:model-root", 0), name="Synthetic", segment_token="design",
                                        save_version_major=24, brep_segment="PmBRepSegment")],
                  segment_meta=[dict(kind="pm_brep", id="inventor:rse:segment-meta#brep", display_name="PmBRepSegment")],
                  active_carrier=[dict(segment_token="brep", segment_version_major=24, schema=43, header_state=0,
                                       record_ordinal=6, selected_key=0x80000007, history_reference=0x80000008,
                                       state="selected", enabled=True, family="asm", delta_state=27)],
                  body_native_keys=[dict(body=body, asm_body_key=body_key, body_ordinal=0, source_brep="Bbrep:record:6")],
                  body_wrapper_links=[dict(id=name("pmdc:body-wrapper-link", 8), wrapper=name("pmdc:feature-property", 8),
                                           reference=dict(index=4, qualified=False), link="inventor:pmdc:kernel-entity-link#brep-2")],
                  property_set_issues=[], pm_dc_kernel_entity_links=[dict(id="inventor:pmdc:kernel-entity-link#brep-2",
                      segment_token="brep", save_version_major=24, record_ordinal=2, selection_source=2, state=0, body=ref(7),
                      entity_type=43, entity_id=body_key, type_id="21750fccd1112780e38619962259017a")])

    def record(arena, record_kind, i, **values):
        native.setdefault(arena, []).append(dict(id=name("pmdc:" + record_kind, i), segment_token="design",
                                                record_ordinal=i, save_version_major=24, **values))

    order = (*range(18, 25), 12, 13, 14, 15, 229, 16)
    design = dict(scopes=[scope], containers=[dict(kind="ordered", value=dict(kind="timeline", id=timeline, folders=[],
                  members=[feature(i) for i in order], rollback=dict(kind="end")))], features=[], sketches=[],
                  evaluations=[], sketch_entities=[])
    native["history_states"] = [dict(id=f"inventor:history:state#{i}", ordinal=i, identifier=j)
                                for i, j in ((1, 21), (3, 25), (5, 0))]
    for ordinal, i, base in ((1, 14, dict(kind="evaluation", value="inventor:design:evaluation#3")),
                             (3, 15, dict(kind="current", value=after(16)))):
        design["evaluations"].append(dict(id=f"inventor:design:evaluation#{ordinal}", scope=product, status="current",
            native_ref=f"inventor:history:state#{ordinal}", of=dict(kind="state", value=after(i)),
            content=dict(base=base, delta=dict(records=dict(bodies=[]), instance_bodies=[], removed=[]))))
    unknown = "InventorClass:" + "0"*32
    at_input = dict(kind="input")
    pick = dict(at=at_input, picks=dict(kind="unread"))
    for i in order:
        nk, op = "feature-property", dict(kind="datum", value={})
        if i in (18, 19, 20):
            nk = "work-plane"
        if i in (12, 229):
            nk = "sketch"
            op = dict(kind="sketch", value=name("design:sketch", i))
            design["sketches"].append(dict(id=op["value"], owner=feature(i)["value"], native_ref=name("pmdc:sketch", i),
                solve=dict(status="current"), plane=dict(kind="placed", after=[], resolved_in={},
                inputs=[dict(reference=dict(kind="picks", value=pick))], resolved=dict(origin=dict(x=0, y=0, z=0),
                x_axis=dict(x=-1, y=0, z=0), y_axis=dict(x=0, y=0, z=1), z_axis=dict(x=0, y=1, z=0)))))
            record("pm_dc_sketches", "sketch", i, transform=ref(229), direction=ref(231),
                   entities=collection(233, 248, 249, 250, 251))
        if i in (14, 15, 16):
            nk = "feature"
            j = i-14
            record("pm_dc_features", nk, i, outline_value=j, state=(0, 0, 70)[j], header=dict(source_index=i, flags=25088),
                   properties=dict(marker=2, metadata=dict(values=[45, 0], width="u32"), references=[ref(x) for x in (
                       255, 252, 231, 258, 256, 257, 259, 260, *([0]*7), 261, 0, 0, 0, 262, 263, 264, 265, 252, 0, 0, 266, 0, 0, 0, 0)]))
            state = dict(id=name("pmdc:feature-history-state", i), feature=name("pmdc:feature", i), status="bound",
                         source_index=i, kind="native:" + unknown if i < 16 else "extrude",
                         state_before=(0, 2, 3)[j], state_after=dict(ordinal=(1, 3, 4)[j], state_id=(21, 25, 27)[j]))
            if i < 16:
                op = dict(kind="native", value=dict(kind="inventor:" + unknown, source_settings={}, native_options={
                    "inventor:step_effect": option("text", ("makes-or-removes-part-solid", "changes-solid")[j])}))
            else:
                state.update(body_key=body_key, result_key=body_key)
                inner, outer = ([dict(entity=name("design:sketch-entity", x))] for x in (248, 250))
                regions = [dict(target=dict(kind="sketch_region", value=dict(sketch=name("design:sketch", 229), region=r)))
                           for r in (dict(outer=outer, holes=[inner]), dict(outer=inner, holes=[]))]
                cut = dict(direction=dict(kind="profile_normal", reversed=literal(True)), native_options={
                    "inventor:property_20_boolean": option("bool", False), "inventor:property_22_boolean": option("bool", True)},
                    origin=dict(kind="profile_plane"), source_settings={},
                    span=dict(kind="between", start=dict(kind="at_origin"), end=dict(kind="through_all")),
                    profile=dict(at=at_input, picks=dict(kind="named", value=regions)), output=dict(body=dict(kind="solid"),
                    boolean=dict(kind="apply", op=dict(kind="cut"), targets=dict(kind="selected", **pick))))
                op = dict(kind="extrude", value=cut)
            native.setdefault("feature_history_states", []).append(state)
        design["features"].append(dict(id=feature(i)["value"], name=f"arbitrary {i}", native_ref=name("pmdc:"+nk, i),
                                      suppressed=literal(False), definition=dict(operation=op)))

    record("pm_dc_feature_properties", "feature-property", 8, type_id="474d8790d011f8d10008cabc0663dc09",
           kind=dict(form="surface_body", body=dict(index=4, qualified=False)))
    for i, kind in {251: dict(form="references", family="boundary_patch", items=collection(254)),
                    253: dict(form="profile_selection", entity_link=ref(419), value=0),
                    254: dict(form="enumeration", family="part_operation", type_value=5, value=2),
                    258: dict(form="enumeration", family="extent", type_value=12, value=5),
                    265: dict(form="references", family="object_collection", items=collection(9)),
                    **{i: dict(form="boolean", value=v) for i, v in ((257, True), (259, False), (262, False), (264, True))}}.items():
        record("pm_dc_feature_properties", "feature-property", i, kind=kind, header=dict(source_index=90))
    record("pm_dc_kernel_entity_links", "kernel-entity-link", 418, selection_source=90, body=ref(306),
           state=4, entity_id=77, entity_type=43)
    record("pm_dc_transforms", "transform", 228, matrix=[[-1, 0, 0, 0], [0, 0, 1, 0], [0, 1, 0, 0], [0, 0, 0, 1]])
    for i, radius in ((248, 4), (250, 5)):
        record("pm_dc_sketch_entities", "sketch-entity", i, sketch=ref(230),
               kind=dict(form="circle", center=ref(i), radius=radius/10))
        record("pm_dc_sketch_entities", "sketch-entity", i-1, sketch=ref(230),
               kind=dict(form="point", position=[0.6, 0.2], center_of=collection(i+1)))
        design["sketch_entities"].append(dict(id=name("design:sketch-entity", i), sketch=name("design:sketch", 229),
            native_ref=name("pmdc:sketch-entity", i), roles=[], definition=dict(kind="free", value=dict(kind="circle",
            value=dict(center=dict(u=6, v=2), radius=radius)))))
    losses = [
        ("record_not_typed", "rse.auxiliary-section-untyped", "Retained metadata section 6 as exact bytes with unresolved item semantics."),
        ("record_not_typed", "rse.segment-pair-untyped", "Retained 8 structurally paired RSe segment(s) without record semantics."),
        ("feature_history_retained", "feature.operation-graph-open", "2 typed Inventor feature record(s) have an operation graph that is "
         "not closed: each is retained as a native record, has no history placement, has a chamfer edge group that is unresolved, "
         "or is typed with a native profile or section selection."),
        ("feature_history_retained", "feature.native-class-unrecognized", "Retained 2 feature(s) of unrecognized feature-label class "
         "00000000000000000000000000000000 as native."),
        ("feature_history_retained", "feature.edge-inventory-unavailable", "The edge-naming and stored-edge joins have no archive records: archive."),
        ("metadata_not_transferred", "metadata.property-unmapped", "Retained 1 property value(s) without neutral metadata mapping."),
    ] + [("feature_history_retained", "feature.result-body-assumed",
          f"Feature {feature(i)['value']} result is read as the sole body {body} of naming-bound history state {j}.")
         for i, j in ((14, 1), (15, 3))]
    report = dict(decode_report=dict(losses=[dict(severity="warning", message=msg,
        code=dict(kind="namespaced", value=dict(namespace="inventor", kind=k, code=c))) for k, c, msg in losses]))
    cylinder = dict(kind="cylinder", radius=5, origin=dict(x=-6, y=0, z=2), axis=dict(x=0, y=-1, z=0))
    return dict(design=design, native=dict(inventor=native), geometry=dict(bodies=[dict(id=body, kind="solid")])), report, cylinder, cut


class BootTests(unittest.TestCase):
    def test_synthetic_history(self):
        doc, report, cylinder, _ = fixture()
        history(doc, report, cylinder)

    def test_wrong_joins(self):
        for label in ("current", "key", "prior", "base", "rollback", "target", "profile", "cylinder", "warning"):
            with self.subTest(label=label):
                doc, report, cylinder, cut = fixture()
                native = doc["native"]["inventor"]
                design = doc["design"]
                if label == "current":
                    design["scopes"][0]["current"][0]["native_ref"] = "inventor:history:state#4"
                elif label == "key":
                    native["body_native_keys"][0]["asm_body_key"] += 1
                elif label == "prior":
                    native["feature_history_states"][1]["result_key"] = native["body_native_keys"][0]["asm_body_key"]
                elif label == "base":
                    design["evaluations"][0]["content"]["base"]["value"] = "inventor:design:evaluation#1"
                elif label == "rollback":
                    design["containers"][0]["value"]["rollback"]["kind"] = "start"
                elif label == "target":
                    cut["output"]["boolean"]["targets"]["picks"]["kind"] = "all"
                elif label == "profile":
                    cut["profile"]["picks"]["value"].pop()
                elif label == "cylinder":
                    cylinder["radius"] = 4
                else:
                    report["decode_report"]["losses"][-1]["message"] = report["decode_report"]["losses"][-1]["message"].replace("state 3", "state 5")
                with self.assertRaises(ValueError):
                    history(doc, report, cylinder)


if __name__ == "__main__":
    unittest.main()
