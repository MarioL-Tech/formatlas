"""Synthetic checks of the clutch shoe's boundary and carrier joins."""

import math
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from inventor_shoe import analytic_box, diagnostics, measured_surface, validate_surface
from inventor_blends import check_edge_boxes


def xyz(x, y, z):
    return dict(x=x, y=y, z=z)


class ShoeTests(unittest.TestCase):
    def test_vertical_quarter_crosses_torus_outer_extreme(self):
        torus = dict(kind="torus", center=xyz(1, 2, 3), major_radius=4, minor_radius=1,
                     axis=xyz(0, 0, 1), ref_direction=xyz(1, 0, 0))
        c = dict(kind="circle", center=xyz(5, 2, 3), axis=xyz(0, -1, 0),
                 ref_direction=xyz(1, 0, 0), radius=1)
        validate_surface(torus)
        angle = math.pi/4
        box = analytic_box(c, (-angle, angle), [torus])
        expected = [5+math.cos(angle), 2, 3-math.sin(angle), 6, 2, 3+math.sin(angle)]
        self.assertLess(math.dist(box, expected), 1e-12)
        with patch.dict(torus, minor_radius=.99), self.assertRaises(ValueError):
            analytic_box(c, (-angle, angle), [torus])
        with patch.dict(torus, axis=torus["ref_direction"]), self.assertRaises(ValueError):
            validate_surface(torus)

    def test_axis_and_origin_map_to_separate_measured_fields(self):
        c = dict(kind="cylinder", origin=xyz(0, 0, 1), axis=xyz(0, 1, 0), radius=3)
        p = {k: dict(value=v, status="measured") for k, v in
             (("axis_point", c["origin"]), ("axis_direction", c["axis"]), ("radius", 3))}
        measured_surface(c, p)
        for k in p:
            with patch.dict(p[k], status="unavailable"), self.assertRaises(ValueError):
                measured_surface(c, p)

    def test_distinct_edge_ownership(self):
        a = dict(key=101, segment_token="token", record_ordinal=10, parent_reference=3)
        b = dict(key=102, segment_token="token", record_ordinal=12, parent_reference=4,
                 segment_version_major=24, parent_reference_qualified=True, surface_reference=0,
                 surface_reference_qualified=False, state=0, visibility_state=0, flags=7,
                 bounds=[0, 0, 0, 0, 1, 0])
        c = dict(b, key=103, record_ordinal=13, flags=8)
        native = dict(body_native_keys=[dict(asm_body_key=100)], face_native_keys=[dict(asm_face_key=101)],
                      pm_graphics_faces=[c, a, b])
        box = [0, 0, 0, 0, 10, 0]
        check_edge_boxes(native, 1, 2, [(8, box), (7, box)])
        for change in (dict(parent_reference=3), dict(surface_reference=1), dict(key=102), dict(flags=7)):
            with patch.dict(c, change), self.assertRaises(ValueError):
                check_edge_boxes(native, 1, 2, [(8, box), (7, box)])
        with self.assertRaises(ValueError):
            check_edge_boxes(native, 1, 2, [(7, box), (7, box)])

    def test_export_notes_must_name_the_checked_supports_and_curves(self):
        def note(code, kind, message):
            return dict(code=dict(value=dict(code=code, kind=kind, namespace="step")),
                        message=message, severity="info")
        copies = ["a", "b", "c", "d"]
        curves = ["1", "2", "3", "4"]
        a = note("geometry.construction-carrier-not-written", "geometry_not_transferred",
                 "4 construction-only geometry carrier(s) were not written; the written geometry does not "
                 "depend on them: 'a', 'b', 'c', 'd'")
        b = note("geometry.procedural-reduced-to-carrier", "procedural_reduced",
                 "0 procedural surface definition(s) and 4 procedural curve definition(s) were reduced to "
                 "their solved STEP carriers: 1, 2, 3, 4")
        report = dict(export=dict(losses=[a, b]))
        diagnostics(report, copies, curves)
        for names, ids in ((copies[:-1], curves), (copies, curves+["5"])):
            with self.assertRaises(ValueError):
                diagnostics(report, names, ids)


if __name__ == "__main__":
    unittest.main()
