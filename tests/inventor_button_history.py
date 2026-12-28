"""Synthetic tests: python3 -I tests/inventor_button_history.py."""

from copy import deepcopy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from inventor_button_history import current_history, tag, warning_targets


BODY = "synthetic-body#81"
PRODUCT = "synthetic-part#1"


def feature(i):
    return f"synthetic-feature#{i}"


def after(i):
    return tag("after", tag("feature", feature(i)))


def design_history():
    states = {1: 181, 3: 184, 5: 187, 7: 190, 9: 192, 10: 193, 12: 195, 13: 196, 14: 198}
    ordinal_order = list(states)
    wire_order = [1, 10, 12, 13, 14, 3, 5, 7, 9]
    body_states = [dict(id=f"inventor:history:state#{i}", ordinal=i, identifier=states[i]) for i in wire_order]
    current = dict(at=after(20), bodies=[BODY], native_ref=body_states[4]["id"], poses=[], status="current")
    timeline = "inventor:document:timeline#root"
    features = [22, 23, 24, 25, 26, 27, 28, 30, 12, 49, 13, 84, 14, 123, 15, 16, 17, 18, 230, 19, 20]
    evaluations = []
    for i in wire_order:
        if i == 14:
            continue
        j = ordinal_order.index(i)
        nxt = ordinal_order[j+1]
        evaluations.append(dict(id=f"inventor:design:evaluation#{i}", native_ref=f"inventor:history:state#{i}",
            of=tag("state", after(j+12)), scope=PRODUCT, status="current", content=dict(
                base=tag("current", after(20)) if nxt == 14 else tag("evaluation", f"inventor:design:evaluation#{nxt}"),
                delta=dict(poses=[], names=[], records=dict(bodies=[]), owners={}, members={},
                           instance_bodies=[], removed=[]))))
    return dict(scopes=[dict(definition=PRODUCT, active_arrangements=[], roots=[timeline], occurrences={},
                unproduced=[], current=[current])], evaluations=evaluations,
                containers=[tag("ordered", dict(id=timeline, kind="timeline", folders=[], rollback={"kind": "end"},
                    members=[tag("feature", feature(i)) for i in features]))]), dict(history_states=body_states)


def reports():
    messages = [
        ("feature.result-body-assumed", f"Feature {feature(i)} result is read as the sole body {BODY} of "
         f"naming-bound history state {j}.") for i, j in zip(range(12, 17), range(1, 10, 2))]
    messages += [
        ("feature.circular-pattern-mode-unread", "Circular pattern synthetic-pattern states mode 3, whose "
         "construction meaning is not established."),
        ("feature.edge-selection-native", "Retained 1 edge-treatment feature(s) with unresolved input-edge "
         "revision joins or construction controls."),
        ("feature.thread-definition-layout-native", "Retained 1 Inventor thread-definition record(s) whose payload "
         "does not consume exactly under the stated grammar; they stay native."),
    ]
    return {"decode_report": {"losses": [dict(code=tag("namespaced", dict(namespace="inventor", code=code,
                       kind="feature_history_retained")), severity="warning", message=message)
                       for code, message in messages]}}


class ButtonHistoryTest(unittest.TestCase):
    def test_orders_current_and_all_bases(self):
        design, native = design_history()
        current_history(design, native, BODY, PRODUCT, feature)
        bad = deepcopy(native)
        bad["history_states"].sort(key=lambda s: s["ordinal"])
        with self.assertRaises(ValueError):
            current_history(design, bad, BODY, PRODUCT, feature)
        for index in range(len(design["evaluations"])):
            with self.subTest(index=index), self.assertRaises(ValueError):
                bad = deepcopy(design)
                bad["evaluations"][index]["content"]["base"] = tag("evaluation", "inventor:design:evaluation#0")
                current_history(bad, native, BODY, PRODUCT, feature)
        for mutation in (
            lambda d: d["scopes"][0]["current"][0].update(at=after(19)),
            lambda d: d["scopes"][0]["current"][0].update(bodies=["wrong-body"]),
            lambda d: d["containers"][0]["value"]["members"].reverse(),
            lambda d: d["evaluations"][0]["content"]["delta"]["removed"].append(tag("body", BODY)),
        ):
            bad = deepcopy(design)
            mutation(bad)
            with self.assertRaises(ValueError):
                current_history(bad, native, BODY, PRODUCT, feature)
        bad = deepcopy(native)
        bad["history_states"][4]["identifier"] = 0
        with self.assertRaises(ValueError):
            current_history(design, bad, BODY, PRODUCT, feature)

    def test_diagnostics(self):
        expected = reports()
        warning_targets(expected, feature, BODY, "synthetic-pattern")
        for index in range(len(expected["decode_report"]["losses"])):
            with self.subTest(index=index), self.assertRaises(ValueError):
                bad = deepcopy(expected)
                bad["decode_report"]["losses"][index]["message"] += "Wrong target."
                warning_targets(bad, feature, BODY, "synthetic-pattern")
        bad = reports()
        losses = bad["decode_report"]["losses"]
        losses.append(losses[0])
        with self.assertRaises(ValueError):
            warning_targets(bad, feature, BODY, "synthetic-pattern")


if __name__ == "__main__":
    unittest.main()
